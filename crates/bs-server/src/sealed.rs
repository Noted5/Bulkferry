//! Links whose files were encrypted before they came here. The key stands behind the `#` of the link, which browsers
//! never send. So the server can only keep and hand out what it cannot read. See decision 0021.

use crate::app::{App, S};
use crate::db;
use crate::error::{Fail, Result};
use crate::settings::TypeRule;
use crate::shares::Share;
use crate::users::Anybody;
use axum::Json;
use axum::extract::Path;
use axum::http::HeaderMap;
use serde_json::{Value, json};

/// Room for the names of 20,000 files
const LONGEST: usize = 12 << 20;

impl App {
    /// `base`: the start of the link. Browsers decrypt only on pages that came encrypted themselves.
    pub fn encrypts(&self, base: &str) -> bool {
        let settings = self.settings();
        let local = ["http://127.0.0.1", "http://localhost"];
        let safe = base.starts_with("https://")
            || local.iter().any(|own| {
                base.strip_prefix(own)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
            });
        // A rule for types of files would mean nothing if nobody can see them.
        safe && settings.encrypted && settings.type_rule == TypeRule::All
    }
}

/// Nothing readable may come along by mistake, neither as a name nor as a title.
pub fn check(app: &App, base: &str, sealed: &str, texts: &[&str], paths: &[&str]) -> Result<()> {
    if !app.encrypts(base) {
        return Err(Fail::conflict(
            "no_encryption",
            "This server does not take encrypted links here. They need its https:// address, and an admin can switch them off",
        ));
    }
    let right = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
    if sealed.is_empty() || sealed.len() > LONGEST || !sealed.bytes().all(right) {
        return Err(Fail::invalid("The encrypted list of files is wrong or too long"));
    }
    let numbers = paths.iter().zip(1_usize..).all(|(path, n)| **path == n.to_string());
    if !numbers || texts.iter().any(|text| !text.trim().is_empty()) {
        return Err(Fail::invalid(
            "With an encrypted link, names, title and message belong into the encrypted part. The files are called 1, 2, 3 and so on",
        ));
    }
    Ok(())
}

pub async fn keep(tx: &mut db::Tx, share: &str, sealed: &str) -> Result<()> {
    sqlx::query("INSERT INTO sealed (share_id, data) VALUES (?, ?)")
        .bind(share)
        .bind(sealed)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

impl Share {
    /// For everything that would need the key, or give it away
    pub fn check_readable(&self) -> Result<()> {
        if self.encrypted {
            return Err(Fail::conflict(
                "encrypted",
                "This does not work with an encrypted link, because the server has no key for it",
            ));
        }
        Ok(())
    }
}

/// The encrypted names. Visitors use the last part of the link, whoever uploads or owns it the ID.
pub async fn show(app: S, Anybody(user): Anybody, Path(id): Path<String>, headers: HeaderMap) -> Result<Json<Value>> {
    let share = match Share::by_id(&app, &id).await {
        Ok(share) => {
            share.check_uploader(user.as_ref(), &headers)?;
            share
        }
        Err(_) => {
            let share = Share::by_slug(&app, &id).await?;
            share.check_visit(&app, user.as_ref(), &headers).await?;
            share
        }
    };
    let data: Option<String> = sqlx::query_scalar("SELECT data FROM sealed WHERE share_id = ?")
        .bind(&share.id)
        .fetch_optional(&app.db)
        .await?;
    Ok(Json(json!({ "sealed": data.ok_or_else(Fail::not_found)? })))
}
