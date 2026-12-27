//! Asks GitHub once a day whether a new version is out. It only tells, it never installs anything.

use crate::app::{App, S};
use crate::channels::Event;
use crate::error::Result;
use crate::health::{note, set_note};
use crate::log::Category;
use crate::settings::{DAY, HOUR};
use crate::users::Admin;
use axum::Json;
use bs_client::{Base, Call, Method};
use bs_core::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

/// Changed only by tests.
pub const RELEASES: &str = "https://api.github.com/repos/Noted5/BulkShare/releases/latest";
const LONGEST: usize = 1 << 20;
const LONGEST_NOTES: usize = 20_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    version: String,
    /// What changed, as written on GitHub
    notes: String,
    url: String,
    /// Such as 2027-01-31T12:00:00Z
    published: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Known {
    checked: i64,
    /// Whether GitHub answered
    ok: bool,
    release: Option<Release>,
    told: Option<String>,
}

pub async fn round(app: &App, now: i64) -> Result<()> {
    if !app.settings().update_check {
        return Ok(());
    }
    let known: Known = note(app, "release").await?.unwrap_or_default();
    let pause = if known.ok { DAY } else { HOUR };
    if (0..pause).contains(&(now - known.checked)) {
        return Ok(());
    }
    check(app, known, now).await
}

async fn check(app: &App, mut known: Known, now: i64) -> Result<()> {
    known.checked = now;
    let answer = ask(app).await;
    known.ok = answer.is_some();
    if let Some(release) = answer {
        known.release = release;
    }
    let new = known.release.clone().filter(|r| is_newer(&r.version, bs_core::VERSION));
    if let Some(release) = new
        && known.told.as_ref() != Some(&release.version)
    {
        let title = format!("BulkShare {} is out", release.version);
        app.log(Category::System, title.clone()).await;
        let text = format!("This server runs {}. The settings show what changed.", bs_core::VERSION);
        app.tell(Event::Update, &title, &text).await;
        known.told = Some(release.version);
    }
    set_note(app, "release", &known).await
}

/// `None`: no answer. `Some(None)`: there is no release.
async fn ask(app: &App) -> Option<Option<Release>> {
    #[derive(Deserialize)]
    struct Answer {
        tag_name: String,
        body: Option<String>,
        html_url: String,
        published_at: Option<String>,
    }
    let address = &app.config.releases;
    let base = Base::parse(address)?;
    let path = address.split_once("://")?.1;
    let call = Call {
        method: Method::GET,
        base: &base,
        path: &path[path.find('/')?..],
        headers: &[
            ("accept", "application/vnd.github+json"),
            ("x-github-api-version", "2026-03-10"),
        ],
        body: Vec::new(),
        to: None,
        allowed: |_| true,
    };
    let reply = app
        .http()
        .ok()?
        .call(call, LONGEST, Duration::from_secs(20))
        .await
        .ok()?;
    if reply.status == 404 {
        return Some(None);
    }
    let answer: Answer = (reply.status == 200).then(|| serde_json::from_slice(&reply.body).ok())??;
    Some(Some(Release {
        version: answer.tag_name.trim_start_matches('v').chars().take(40).collect(),
        notes: answer.body.unwrap_or_default().chars().take(LONGEST_NOTES).collect(),
        url: Some(answer.html_url)
            .filter(|url| url.starts_with("https://"))
            .unwrap_or_default(),
        published: answer.published_at,
    }))
}

/// Compares versions such as 1.10.0. Test versions such as 1.2.0-beta never count as newer.
fn is_newer(other: &str, own: &str) -> bool {
    let numbers = |text: &str| -> Option<Vec<u64>> { text.split('.').map(|part| part.parse().ok()).collect() };
    let own = own.split(['-', '+']).next().unwrap_or(own);
    matches!((numbers(other), numbers(own)), (Some(other), Some(own)) if other.len() == 3 && other > own)
}

/// The release that is newer than this server
pub async fn newer(app: &App) -> Result<Option<Release>> {
    if !app.settings().update_check {
        return Ok(None);
    }
    known_newer(app).await
}

async fn known_newer(app: &App) -> Result<Option<Release>> {
    let known: Known = note(app, "release").await?.unwrap_or_default();
    Ok(known.release.filter(|r| is_newer(&r.version, bs_core::VERSION)))
}

pub async fn checked(app: &App) -> Result<Option<Value>> {
    let known: Option<Known> = note(app, "release").await?;
    Ok(known.map(|known| json!({ "at": known.checked, "ok": known.ok })))
}

/// Somebody does not want to wait until tomorrow. The limit of GitHub is 60 questions an hour, so not more than one
/// a minute.
pub async fn check_now(app: S, _: Admin) -> Result<Json<Value>> {
    let (now, known) = (now_ms(), note::<Known>(&app, "release").await?.unwrap_or_default());
    if !(0..60_000).contains(&(now - known.checked)) || !known.ok {
        check(&app, known, now).await?;
    }
    // Whoever asks gets an answer, also if the daily question is switched off.
    let update = known_newer(&app).await?;
    Ok(Json(
        json!({ "update": update, "update_checked": checked(&app).await? }),
    ))
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn versions() {
        for (other, own) in [
            ("0.2.0", "0.1.0"),
            ("0.10.0", "0.9.9"),
            ("1.0.0", "0.9.0"),
            ("1.0.1", "1.0.0-beta"),
        ] {
            assert!(is_newer(other, own), "{other} {own}");
        }
        for (other, own) in [
            ("0.1.0", "0.1.0"),
            ("0.1.0", "0.2.0"),
            ("1.0.0-beta", "0.1.0"),
            ("latest", "0.1.0"),
            ("9", "0.1.0"),
        ] {
            assert!(!is_newer(other, own), "{other} {own}");
        }
    }
}
