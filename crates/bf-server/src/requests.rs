//! Links where others send files to the owner. They never see what is there already.

use crate::app::{App, S};
use crate::crypt;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::settings::LONGEST;
use crate::shares::{self, New, hash_share_password};
use crate::users::{Scope, User, Via};
use crate::web::{self, In, Visitor, given};
use axum::Json;
use axum::extract::{FromRequest as _, Path};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Response};
use bf_core::now_ms;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, sqlx::FromRow)]
pub struct Request {
    pub id: String,
    slug: String,
    pub owner: String,
    pub title: String,
    message: String,
    password: Option<String>,
    pub max_size: Option<i64>,
    max_uploads: Option<i64>,
    pub keep: Option<i64>,
    created: i64,
    expires: Option<i64>,
    closed: Option<i64>,
    /// What comes goes on to this computer by itself.
    pub device_id: Option<String>,
}

/// Cancelled uploads do not count.
const USED: &str = "SELECT count(*) FROM shares WHERE request_id = ?
     AND (status IN ('uploading', 'ready', 'expired') OR (status = 'revoked' AND ready IS NOT NULL))";

impl Request {
    async fn by_slug(app: &App, slug: &str) -> Result<Self> {
        let found: Option<Self> = sqlx::query_as("SELECT * FROM requests WHERE slug = ?")
            .bind(slug)
            .fetch_optional(&app.db)
            .await?;
        let request = found.ok_or_else(|| {
            Fail::new(
                StatusCode::NOT_FOUND,
                "unknown_link",
                "This link does not exist. Check it for typing mistakes",
            )
        })?;
        request.check_open(app).await?;
        Ok(request)
    }

    async fn used(&self, app: &App) -> Result<i64> {
        Ok(sqlx::query_scalar(USED).bind(&self.id).fetch_one(&app.db).await?)
    }

    pub async fn check_open(&self, app: &App) -> Result<()> {
        let over = self.closed.is_some() || self.expires.is_some_and(|end| end <= now_ms());
        if over || self.max_uploads.is_some_and(|most| most <= 0) {
            return Err(Fail::new(
                StatusCode::GONE,
                "request_over",
                "This link takes no more files",
            ));
        }
        if let Some(most) = self.max_uploads
            && self.used(app).await? >= most
        {
            return Err(Fail::new(
                StatusCode::GONE,
                "request_full",
                "This link has received all the files it was made for",
            ));
        }
        Ok(())
    }

    fn unlocked_by(&self, app: &App) -> Option<String> {
        self.password
            .as_ref()
            .map(|hash| app.key.sign("request", &format!("{} {hash}", self.id)))
    }

    fn cookie(&self) -> String {
        format!("bulkferry_{}", self.slug)
    }

    fn check_unlocked(&self, app: &App, headers: &HeaderMap) -> Result<()> {
        let Some(expected) = self.unlocked_by(app) else {
            return Ok(());
        };
        match web::cookie(headers, &self.cookie()) {
            Some(cookie) if crypt::same(cookie.as_bytes(), expected.as_bytes()) => Ok(()),
            _ => Err(Fail::new(
                StatusCode::UNAUTHORIZED,
                "locked",
                "This link needs a password",
            )),
        }
    }
}

/// For the card of the link in chats. Nothing if it is protected.
pub async fn card(app: &App, slug: &str) -> Result<Option<(String, String)>> {
    let request = Request::by_slug(app, slug).await?;
    if request.password.is_some() {
        return Ok(None);
    }
    let owner = User::owner(app, &request.owner).await?;
    Ok(Some((owner.name, request.title)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRequest {
    title: String,
    #[serde(default)]
    message: String,
    password: Option<String>,
    max_size: Option<i64>,
    max_uploads: Option<i64>,
    /// How long the link takes files. `null`: until it is closed
    #[serde(default)]
    lifetime: Option<i64>,
    /// How long received files stay. Missing: as usual
    #[serde(default, deserialize_with = "given")]
    keep: Option<Option<i64>>,
    /// Only for a computer that asks itself: the files are for it.
    #[serde(default)]
    to_me: bool,
}

pub async fn create(
    app: S,
    user: User,
    visitor: Visitor,
    In(new): In<NewRequest>,
) -> Result<(StatusCode, Json<Value>)> {
    user.may(Scope::Manage)?;
    app.limits.count(limit::NEW_SHARE, &user.id)?;
    let title = web::line(&new.title, 200);
    if title.is_empty() {
        return Err(Fail::invalid("Say what you need, so that others know what to send"));
    }
    if [new.max_size, new.max_uploads].iter().flatten().any(|limit| *limit < 1) {
        return Err(Fail::invalid("A limit must be larger than zero"));
    }
    if new.lifetime.is_some_and(|time| !(60_000..=LONGEST).contains(&time)) {
        return Err(Fail::invalid(
            "A link works for one minute to 100 years, or until you close it",
        ));
    }
    let device = match (&user.via, new.to_me) {
        (_, false) => None,
        (Via::Device(id), true) => Some(id.clone()),
        _ => return Err(Fail::forbidden("Only a connected computer can do that")),
    };
    let keep = match &device {
        // The computer may be off for weeks. Once it has them, they go soon.
        Some(_) => shares::smallest(app.settings().max_lifetime, user.lifetime_limit),
        None => shares::lifetime(&app, Some(&user), new.keep)?,
    };
    let password = hash_share_password(new.password.as_deref()).await?;
    let (id, slug, now) = (crypt::id(), crypt::id(), now_ms());
    sqlx::query(
        "INSERT INTO requests (id, slug, owner, title, message, password, max_size, max_uploads, keep, created, expires, device_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&slug)
    .bind(&user.id)
    .bind(title)
    .bind(shares::message(&new.message))
    .bind(password)
    .bind(new.max_size)
    .bind(new.max_uploads)
    .bind(keep)
    .bind(now)
    .bind(new.lifetime.map(|time| now + time))
    .bind(&device)
    .execute(&app.db)
    .await?;
    app.log(Category::Share, "A link for receiving files was made")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "url": format!("{}/r/{slug}", app.base(&visitor)) })),
    ))
}

pub async fn list(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    user.may(Scope::Read)?;
    let requests: Vec<Request> = sqlx::query_as(
        "SELECT * FROM requests WHERE owner = ? AND closed IS NULL AND (expires IS NULL OR expires > ?) ORDER BY created DESC",
    )
    .bind(&user.id)
    .bind(now_ms())
    .fetch_all(&app.db)
    .await?;
    let mut answer = Vec::with_capacity(requests.len());
    for r in requests {
        let name: Option<String> = sqlx::query_scalar("SELECT name FROM devices WHERE id = ?")
            .bind(&r.device_id)
            .fetch_optional(&app.db)
            .await?;
        answer.push(json!({
            "id": r.id, "url": format!("{}/r/{}", app.base(&visitor), r.slug), "title": r.title, "created": r.created,
            "expires": r.expires, "password": r.password.is_some(), "max_size": r.max_size,
            "max_uploads": r.max_uploads, "uploads": r.used(&app).await?, "device": r.device_id, "device_name": name,
        }));
    }
    Ok(Json(json!({ "requests": answer })))
}

/// It takes no more files. What came already stays.
pub async fn close(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    user.may(Scope::Manage)?;
    let done = sqlx::query("UPDATE requests SET closed = ? WHERE id = ? AND (owner = ? OR ?) AND closed IS NULL")
        .bind(now_ms())
        .bind(&id)
        .bind(&user.id)
        .bind(user.is_admin())
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::not_found());
    }
    app.log(Category::Share, "A link for receiving files was closed")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn show(app: S, Path(slug): Path<String>, headers: HeaderMap) -> Result<Json<Value>> {
    let request = Request::by_slug(&app, &slug).await?;
    if request.check_unlocked(&app, &headers).is_err() {
        return Ok(Json(json!({ "status": "locked" })));
    }
    let owner = User::owner(&app, &request.owner).await?;
    let most = shares::smallest(
        request.max_size,
        shares::smallest(owner.share_limit, app.settings().max_share_size),
    );
    Ok(Json(json!({
        "status": "open", "title": request.title, "message": request.message, "owner": owner.name,
        "max_size": most, "expires": request.expires,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlock {
    password: String,
}

pub async fn unlock(app: S, visitor: Visitor, Path(slug): Path<String>, In(unlock): In<Unlock>) -> Result<Response> {
    let request = Request::by_slug(&app, &slug).await?;
    let Some(value) = request.unlocked_by(&app) else {
        return Ok(Json(json!({ "ok": true })).into_response());
    };
    let who = format!("{} {}", limit::who(visitor.ip), request.id);
    app.limits.count(limit::SHARE, &who)?;
    app.limits.count(limit::SHARE_TOTAL, &request.id)?;
    if !crypt::check_password(&unlock.password, request.password.as_deref()).await {
        app.log(Category::Share, "Wrong password for a link")
            .warning()
            .ip(visitor.ip)
            .await;
        return Err(Fail::new(
            StatusCode::UNAUTHORIZED,
            "wrong_password",
            "The password is wrong",
        ));
    }
    app.limits.forget(limit::SHARE, &who);
    app.limits.give_back(limit::SHARE_TOTAL, &request.id);
    let cookie = web::set_cookie(&visitor, &request.cookie(), &value, 24 * 3600);
    Ok((cookie, Json(json!({ "ok": true }))).into_response())
}

/// Files for the owner of the request, from anybody who has its link
pub async fn send(
    app: S,
    visitor: Visitor,
    Path(slug): Path<String>,
    headers: HeaderMap,
    asked: axum::extract::Request,
) -> Result<(StatusCode, Json<Value>)> {
    let ready = async {
        let request = Request::by_slug(&app, &slug).await?;
        request.check_unlocked(&app, &headers)?;
        app.limits.count(limit::NEW_SHARE_ANYONE, &limit::who(visitor.ip))?;
        let owner = User::owner(&app, &request.owner).await?;
        Ok((request, owner))
    };
    // Decided before the list of files is read, which can be long.
    let (request, owner) = match ready.await {
        Ok(ready) => ready,
        Err(fail) => return crate::uploads::refuse(fail, asked.into_body()).await,
    };
    let In(new) = In::<New>::from_request(asked, &app).await?;
    // Strangers cannot choose a computer.
    let new = new.without_target();
    let answer = shares::reserve(&app, &visitor, Some(&owner), new, shares::To::Request(&request)).await?;
    Ok((StatusCode::CREATED, Json(answer)))
}
