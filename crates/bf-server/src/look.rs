//! A link can have an accent and a picture of its own.

use crate::app::{App, S};
use crate::crypt;
use crate::error::{Fail, Result};
use crate::pages::{check_picture, picture};
use crate::shares::{Share, details, noted};
use crate::users::{Anybody, Scope, User};
use crate::web::Visitor;
use axum::Json;
use axum::body::Bytes;
use axum::extract::Path;
use axum::http::HeaderMap;
use axum::response::Response;
use bf_core::now_ms;
use serde_json::{Value, json};
use std::path::PathBuf;

impl Share {
    pub fn look(&self) -> Value {
        json!({
            "accent": self.accent, "accent_color": self.accent_color,
            "background": self.background.map(|version| format!("/s/{}/background?v={version}", self.slug)),
        })
    }
}

/// Not next to the files, because those can lie on a slow disk, and can be uploading still.
fn file(app: &App, share: &str) -> PathBuf {
    app.config.data.join("looks").join(share)
}

pub fn remove(app: &App, share: &str) -> std::io::Result<()> {
    match std::fs::remove_file(file(app, share)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn copy(app: &App, from: &str, to: &str) -> std::io::Result<()> {
    std::fs::copy(file(app, from), file(app, to)).map(|_| ())
}

async fn own(app: &App, user: &User, id: &str) -> Result<Share> {
    let share = Share::by_id(app, id).await?;
    share.check_owner(user, Scope::Manage)?;
    share.check_link()?;
    if !share.is_live() || share.offer.is_some() {
        return Err(Fail::conflict("over", "This link is over, so it cannot be changed"));
    }
    Ok(share)
}

pub async fn set(app: S, user: User, visitor: Visitor, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>> {
    let share = own(&app, &user, &id).await?;
    check_picture(&body)?;
    std::fs::create_dir_all(app.config.data.join("looks"))?;
    crypt::write_private(&file(&app, &id), &body)?;
    change(&app, &user, &visitor, &share, Some(now_ms())).await
}

pub async fn clear(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    let share = own(&app, &user, &id).await?;
    remove(&app, &id)?;
    change(&app, &user, &visitor, &share, None).await
}

async fn change(app: &App, user: &User, visitor: &Visitor, share: &Share, version: Option<i64>) -> Result<Json<Value>> {
    sqlx::query("UPDATE shares SET background = ? WHERE id = ?")
        .bind(version)
        .bind(&share.id)
        .execute(&app.db)
        .await?;
    app.hub.changed(&share.id);
    noted(app, user, visitor, share, "share.change", "Changed: background").await?;
    details(app, visitor, &Share::by_id(app, &share.id).await?)
        .await
        .map(Json)
}

/// Also while the link waits for its opening, but not without the password.
pub async fn show(app: S, Anybody(user): Anybody, Path(slug): Path<String>, headers: HeaderMap) -> Result<Response> {
    let share = Share::by_slug(&app, &slug).await?;
    share.check_guest(&app, user.as_ref()).await?;
    share.check_unlocked(&app, &headers)?;
    let mut answer = picture(file(&app, &share.id)).await?;
    // Not for others who use the same proxy.
    answer.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, max-age=86400"),
    );
    Ok(answer)
}
