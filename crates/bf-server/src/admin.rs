//! Settings, storage, log and moderation.

use crate::app::{App, S};
use crate::config;
use crate::crypt;
use crate::error::{Fail, Result};
use crate::log::{Category, Change, Entry, Level};
use crate::settings::Settings;
use crate::shares::Share;
use crate::storage;
use crate::users::Admin;
use crate::web::{self, In, Visitor};
use axum::Json;
use axum::extract::{Path, Query};
use axum::http::header;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse as _, Response};
use bf_core::now_ms;
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::convert::Infallible;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

pub async fn settings(app: S, _: Admin) -> Json<Value> {
    show_settings(&app)
}

fn show_settings(app: &App) -> Json<Value> {
    let settings = app.settings();
    let locked: Vec<&str> = [("public_url", &app.config.public_url), ("lan_url", &app.config.lan_url)]
        .iter()
        .filter_map(|(name, value)| value.is_some().then_some(*name))
        .collect();
    Json(json!({ "settings": &*settings, "locked": locked, "warnings": settings.warnings() }))
}

pub async fn save_settings(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    In(new): In<Settings>,
) -> Result<Json<Value>> {
    admin.confirmed()?;
    let new = new.checked().map_err(Fail::invalid)?;
    let old = app.settings();
    // Tried now, and not with the first upload of somebody.
    for at in new
        .folders
        .all()
        .filter(|at| !old.folders.all().any(|known| known == *at))
    {
        if at.is_cloud() {
            if app.s3().is_none() {
                return Err(Fail::invalid("The S3 storage is not set up yet"));
            }
            continue;
        }
        let folder = app
            .folder(at, "")
            .map_err(|_| Fail::invalid("This disk is not connected to the server"))?;
        let shown = app.place(&at.place).map(|place| place.name.clone()).unwrap_or_default();
        storage::probe(&folder).map_err(|e| {
            Fail::invalid(format!(
                "The server cannot write to {shown}: {e}. On the computer, give this folder to the user in PUID and PGID"
            ))
        })?;
    }
    if new.scan && !old.scan && app.config.scanner.is_none() {
        return Err(Fail::invalid(
            "There is no virus scanner yet. The guide for the server says how to add it",
        ));
    }
    let scan = (old.scan, old.scan_trouble) != (new.scan, new.scan_trouble);
    for (name, fixed, wish) in [
        ("BULKFERRY_PUBLIC_URL", &app.config.public_url, &new.public_url),
        ("BULKFERRY_LAN_URL", &app.config.lan_url, &new.lan_url),
    ] {
        if fixed.is_some() && fixed != wish {
            return Err(Fail::conflict(
                "locked",
                format!("This address is set by {name} where the server is started. Change it there"),
            ));
        }
    }
    let (before, after) = (
        serde_json::to_value(&*old).map_err(Fail::internal)?,
        serde_json::to_value(&new).map_err(Fail::internal)?,
    );
    let changes: Vec<String> = after
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, value)| before[name.as_str()] != **value)
        .map(|(name, value)| format!("{name}: {} to {value}", before[name.as_str()]))
        .collect();
    if !changes.is_empty() {
        app.save_settings(new).await?;
        if scan {
            crate::scan::switched(&app).await?;
        }
        app.audit(&admin, &visitor, "settings.change", "", &changes.join(", "))
            .await?;
        app.log(Category::Settings, "The settings were changed")
            .user(Some(&admin.id))
            .ip(visitor.ip)
            .await;
    }
    Ok(show_settings(&app))
}

pub async fn storage(app: S, _: Admin) -> Result<Json<Value>> {
    let (used, links): (i64, i64) =
        sqlx::query_as("SELECT coalesce(sum(size), 0), count(*) FROM shares WHERE deleted IS NULL")
            .fetch_one(&app.db)
            .await?;
    let owners: Vec<(Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT u.name, sum(s.size), count(*) FROM shares s LEFT JOIN users u ON u.id = s.owner WHERE s.deleted IS NULL GROUP BY s.owner ORDER BY 2 DESC",
    )
    .fetch_all(&app.db)
    .await?;
    let owners: Vec<Value> = owners
        .into_iter()
        .map(|(name, used, links)| json!({ "name": name, "used": used, "links": links }))
        .collect();
    let disks = storage::disks(&app).await?;
    let mut places: Vec<Value> = app
        .config
        .places
        .iter()
        .map(|place| json!({ "id": place.id, "name": place.name, "there": disks.iter().any(|disk| disk.place == place.id) }))
        .collect();
    if let Some(cloud) = app.s3() {
        places.push(json!({ "id": crate::s3::PLACE, "name": format!("S3, {}", cloud.account.bucket), "there": true }));
    }
    let moving = crate::mover::state(&app).await?;
    let by_place: Vec<(String, i64)> = sqlx::query_as(
        "SELECT f.place, sum(f.size) FROM files f JOIN shares s ON s.id = f.share_id WHERE s.deleted IS NULL GROUP BY f.place",
    )
    .fetch_all(&app.db)
    .await?;
    let stored: HashMap<String, i64> = by_place.into_iter().collect();
    Ok(Json(
        json!({ "moving": moving, "disks": disks, "places": places, "stored": stored, "used": used, "links": links, "limit": app.settings().storage_limit, "owners": owners }),
    ))
}

#[derive(Clone, Deserialize)]
pub struct Filter {
    level: Option<Level>,
    category: Option<Category>,
    share: Option<String>,
    user: Option<String>,
    #[serde(default)]
    search: String,
    /// For the next page: `id` of the last entry
    before: Option<i64>,
}

async fn entries(app: &App, filter: &Filter, most: i64) -> Result<Vec<Entry>> {
    Ok(sqlx::query_as(
        "SELECT * FROM logs WHERE (?1 IS NULL OR level = ?1) AND (?2 IS NULL OR category = ?2) AND (?3 IS NULL OR share_id = ?3)
           AND (?4 IS NULL OR user_id = ?4) AND (?5 = '' OR instr(lower(message), ?5) OR instr(coalesce(ip, ''), ?5)) AND id < ?6
         ORDER BY id DESC LIMIT ?7",
    )
    .bind(filter.level)
    .bind(filter.category)
    .bind(&filter.share)
    .bind(&filter.user)
    .bind(filter.search.trim().to_lowercase())
    .bind(filter.before.unwrap_or(i64::MAX))
    .bind(most)
    .fetch_all(&app.db)
    .await?)
}

pub async fn logs(app: S, _: Admin, Query(filter): Query<Filter>) -> Result<Json<Value>> {
    Ok(Json(json!({ "entries": entries(&app, &filter, 200).await? })))
}

/// New entries as they happen. The page filters them itself.
pub async fn live_logs(app: S, Admin(admin): Admin) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let start = (app.live_log.subscribe(), app.0.clone(), admin.session()?.to_vec());
    let stream = futures_util::stream::unfold(start, |(mut entries, app, session)| async move {
        loop {
            let entry = tokio::select! { () = app.stop.cancelled() => return None, entry = entries.recv() => entry };
            match entry {
                Ok(entry) => {
                    // The page can stay open for days. Meanwhile, somebody may have been signed out.
                    if !is_admin_still(&app, &session).await {
                        return None;
                    }
                    let event = Event::default().event("entry").json_data(&entry).ok()?;
                    return Some((Ok(event), (entries, app, session)));
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return None,
            }
        }
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20))))
}

async fn is_admin_still(app: &App, session: &[u8]) -> bool {
    let found: Result<i64, _> = sqlx::query_scalar(
        "SELECT count(*) FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.hash = ? AND s.expires > ? AND u.active AND u.role = 'admin'",
    )
    .bind(session)
    .bind(now_ms())
    .fetch_one(&app.db)
    .await;
    found.is_ok_and(|found| found == 1)
}

pub async fn export_logs(app: S, _: Admin, Query(filter): Query<Filter>) -> Result<Response> {
    let mut csv = String::from("time,level,category,message,share,user,ip\r\n");
    for e in entries(&app, &filter, 100_000).await? {
        let name = |v: Value| v.as_str().unwrap_or_default().to_owned();
        let time = jiff::Timestamp::from_millisecond(e.time)
            .unwrap_or_default()
            .to_string();
        let fields = [
            time,
            name(json!(e.level)),
            name(json!(e.category)),
            e.message,
            e.share_id.unwrap_or_default(),
            e.user_id.unwrap_or_default(),
            e.ip.unwrap_or_default(),
        ];
        let quoted: Vec<String> = fields
            .iter()
            .map(|f| format!("\"{}\"", f.replace('"', "\"\"")))
            .collect();
        csv.push_str(&quoted.join(","));
        csv.push_str("\r\n");
    }
    let headers = [
        (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
        (
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"bulkferry-log.csv\"",
        ),
    ];
    Ok((headers, csv).into_response())
}

#[derive(Deserialize)]
pub struct Page {
    before: Option<i64>,
}

pub async fn audit(app: S, _: Admin, Query(page): Query<Page>) -> Result<Json<Value>> {
    let entries: Vec<Change> = sqlx::query_as("SELECT * FROM audit WHERE id < ? ORDER BY id DESC LIMIT 200")
        .bind(page.before.unwrap_or(i64::MAX))
        .fetch_all(&app.db)
        .await?;
    Ok(Json(json!({ "entries": entries })))
}

#[derive(Serialize, sqlx::FromRow)]
struct Blocked {
    id: String,
    net: String,
    reason: String,
    created: i64,
}

pub async fn blocked(app: S, _: Admin) -> Result<Json<Value>> {
    let blocked: Vec<Blocked> = sqlx::query_as("SELECT * FROM blocked ORDER BY created DESC")
        .fetch_all(&app.db)
        .await?;
    Ok(Json(json!({ "blocked": blocked })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    /// One address or a network such as 203.0.113.0/24
    net: String,
    #[serde(default)]
    reason: String,
}

pub async fn block(app: S, Admin(admin): Admin, visitor: Visitor, In(block): In<Block>) -> Result<Json<Value>> {
    let net = config::network(block.net.trim())
        .ok_or_else(|| Fail::invalid("Write an address such as 203.0.113.10 or a network such as 203.0.113.0/24"))?;
    // Loopback is the health check of the container.
    if net.contains(&visitor.ip) || net.addr().is_loopback() || net.prefix_len() == 0 {
        return Err(Fail::conflict("yourself", "This would lock you out"));
    }
    let (id, reason) = (crypt::id(), web::line(&block.reason, 200));
    let done =
        sqlx::query("INSERT INTO blocked (id, net, reason, created) VALUES (?, ?, ?, ?) ON CONFLICT (net) DO NOTHING")
            .bind(&id)
            .bind(net.to_string())
            .bind(&reason)
            .bind(now_ms())
            .execute(&app.db)
            .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::conflict("exists", "This address is blocked already"));
    }
    app.reload_blocked().await?;
    app.audit(&admin, &visitor, "address.block", &net.to_string(), &reason)
        .await?;
    Ok(Json(json!({ "id": id, "net": net })))
}

pub async fn unblock(app: S, Admin(admin): Admin, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    let net: Option<String> = sqlx::query_scalar("DELETE FROM blocked WHERE id = ? RETURNING net")
        .bind(id)
        .fetch_optional(&app.db)
        .await?;
    let net = net.ok_or_else(Fail::not_found)?;
    app.reload_blocked().await?;
    app.audit(&admin, &visitor, "address.unblock", &net, "").await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    /// `null` lets the file go again
    reason: Option<String>,
}

/// Keeps a file, but nobody can download it.
pub async fn hold_back(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(id): Path<String>,
    In(hold): In<Hold>,
) -> Result<Json<Value>> {
    let reason = hold.reason.map(|r| web::line(&r, 200));
    let share: Option<String> = sqlx::query_scalar(
        "UPDATE files SET quarantine = ?1, scan = CASE WHEN ?1 IS NULL AND scan IS NOT NULL THEN 'released' ELSE scan END
         WHERE id = ?2 RETURNING share_id",
    )
        .bind(&reason)
        .bind(&id)
        .fetch_optional(&app.db)
        .await?;
    let share = Share::by_id(&app, &share.ok_or_else(Fail::not_found)?).await?;
    let action = if reason.is_some() {
        "file.hold_back"
    } else {
        "file.let_go"
    };
    if reason.is_some() {
        app.hub.cut(&share.id);
    }
    app.hub.changed(&share.id);
    crate::rooms::changed(&app, &share);
    app.audit(&admin, &visitor, action, &id, reason.as_deref().unwrap_or_default())
        .await?;
    Ok(Json(json!({ "ok": true })))
}
