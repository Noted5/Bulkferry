//! Accounts, what they may do, and how an admin manages them.

use crate::app::{App, S};
use crate::crypt;
use crate::db;
use crate::devices;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::session;
use crate::settings::DAY;
use crate::web::{self, In, Visitor, given};
use axum::Json;
use axum::extract::{FromRequestParts, Path};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::response::Response;
use bf_core::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

const COLUMNS: &str = "u.id, u.name, u.role, u.storage_limit, u.share_limit, u.lifetime_limit";
const CONFIRMED_FOR: i64 = 10 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Role {
    Admin,
    User,
}

/// What an API key may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Upload,
    /// See the own shares
    Read,
    /// Change and withdraw the own shares
    Manage,
}

#[derive(Clone, Debug)]
pub enum Via {
    Session {
        hash: Vec<u8>,
        confirmed: i64,
    },
    Key(Vec<Scope>),
    /// One of the computers of this account
    Device(String),
}

#[derive(Clone, Debug)]
pub struct User {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub storage_limit: Option<i64>,
    pub share_limit: Option<i64>,
    pub lifetime_limit: Option<i64>,
    pub via: Via,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    name: String,
    role: Role,
    storage_limit: Option<i64>,
    share_limit: Option<i64>,
    lifetime_limit: Option<i64>,
    confirmed: i64,
    scopes: String,
}

/// A session, and when it was used last
#[derive(sqlx::FromRow)]
struct Seen {
    #[sqlx(flatten)]
    row: Row,
    used: i64,
}

impl User {
    /// Admin rights only count in the WebUI, never for an API key.
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin && matches!(self.via, Via::Session { .. })
    }

    pub fn may(&self, scope: Scope) -> Result<()> {
        match &self.via {
            Via::Key(scopes) if !scopes.contains(&scope) => {
                Err(Fail::forbidden("This API key is not allowed to do that"))
            }
            _ => Ok(()),
        }
    }

    /// For everything about the account itself, which no API key can touch.
    pub fn session(&self) -> Result<&[u8]> {
        match &self.via {
            Via::Session { hash, .. } => Ok(hash),
            Via::Key(_) | Via::Device(_) => Err(Fail::forbidden(
                "Sign in on the website for that. An API key is not enough",
            )),
        }
    }

    /// Sensitive changes ask for the password again, in case somebody sits at an open browser.
    pub fn confirmed(&self) -> Result<()> {
        self.session()?;
        match self.via {
            Via::Session { confirmed, .. } if now_ms() - confirmed < CONFIRMED_FOR => Ok(()),
            _ => Err(Fail::new(
                StatusCode::FORBIDDEN,
                "confirm",
                "Enter your password again first",
            )),
        }
    }

    /// The owner of something, without any rights to act
    pub async fn owner(app: &App, id: &str) -> Result<Self> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT id, name, role, storage_limit, share_limit, lifetime_limit, 0 AS confirmed, '' AS scopes
             FROM users WHERE id = ? AND active",
        )
        .bind(id)
        .fetch_optional(&app.db)
        .await?;
        Ok(row.ok_or_else(Fail::not_found)?.with(Via::Key(Vec::new())))
    }

    /// The account that a connected computer belongs to
    pub async fn of_device(app: &App, device: &str) -> Result<Option<Self>> {
        let sql = format!(
            "SELECT {COLUMNS}, 0 AS confirmed, '' AS scopes FROM devices d JOIN users u ON u.id = d.user_id
             WHERE d.id = ? AND u.active"
        );
        let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(device)
            .fetch_optional(&app.db)
            .await?;
        Ok(row.map(|row| row.with(Via::Device(device.to_owned()))))
    }

    async fn find(app: &App, parts: &Parts) -> Result<Option<Self>> {
        let now = now_ms();
        if let Some(key) = web::bearer(&parts.headers).filter(|token| token.starts_with(devices::KEY)) {
            let id: Option<String> = sqlx::query_scalar("SELECT id FROM devices WHERE hash = ?")
                .bind(crypt::fingerprint(key))
                .fetch_optional(&app.db)
                .await?;
            let id = id.ok_or_else(devices::unknown)?;
            return Self::of_device(app, &id).await?.ok_or_else(devices::unknown).map(Some);
        }
        if let Some(key) = web::bearer(&parts.headers).filter(|token| token.starts_with(crate::account::KEY)) {
            let hash = crypt::fingerprint(key);
            let sql = format!(
                "SELECT {COLUMNS}, 0 AS confirmed, k.scopes FROM api_keys k JOIN users u ON u.id = k.user_id
                 WHERE k.hash = ? AND u.active AND (k.expires IS NULL OR k.expires > ?)"
            );
            let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .bind(&hash)
                .bind(now)
                .fetch_optional(&app.db)
                .await?;
            let row = row.ok_or_else(|| {
                Fail::new(
                    StatusCode::UNAUTHORIZED,
                    "bad_key",
                    "This API key is unknown, expired or was removed",
                )
            })?;
            // Once an hour is enough to see whether a key is still in use.
            sqlx::query("UPDATE api_keys SET used = ?1 WHERE hash = ?2 AND (used IS NULL OR used < ?1 - 3600000)")
                .bind(now)
                .bind(&hash)
                .execute(&app.db)
                .await?;
            let scopes = serde_json::from_str(&row.scopes).map_err(Fail::internal)?;
            return Ok(Some(row.with(Via::Key(scopes))));
        }
        let Some(token) = web::cookie(&parts.headers, session::COOKIE) else {
            return Ok(None);
        };
        let hash = crypt::fingerprint(token);
        let sql = format!(
            "SELECT {COLUMNS}, s.confirmed, '' AS scopes, s.used FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.hash = ? AND u.active AND s.expires > ?"
        );
        let row: Option<Seen> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&hash)
            .bind(now)
            .fetch_optional(&app.db)
            .await?;
        let Some(Seen { row, used }) = row else {
            return Ok(None);
        };
        // Every quarter of an hour is enough to know when somebody was here.
        if used < now - 15 * 60_000 {
            let visitor = parts.extensions.get::<Visitor>();
            sqlx::query("UPDATE sessions SET used = ?, browser = coalesce(browser, ?) WHERE hash = ?")
                .bind(now)
                .bind(visitor.map(|visitor| &visitor.browser))
                .bind(&hash)
                .execute(&app.db)
                .await?;
            sqlx::query("UPDATE users SET seen = ? WHERE id = ?")
                .bind(now)
                .bind(&row.id)
                .execute(&app.db)
                .await?;
        }
        // A cookie comes along by itself, also when another page sends the request. The guard compared the origin,
        // so here it only has to be there.
        if web::changes_something(&parts.method) && !parts.headers.contains_key(header::ORIGIN) {
            return Err(Fail::forbidden("The browser did not say which page sent this request"));
        }
        let confirmed = row.confirmed;
        Ok(Some(row.with(Via::Session { hash, confirmed })))
    }
}

impl Row {
    fn with(self, via: Via) -> User {
        let Self {
            id,
            name,
            role,
            storage_limit,
            share_limit,
            lifetime_limit,
            ..
        } = self;
        User {
            id,
            name,
            role,
            storage_limit,
            share_limit,
            lifetime_limit,
            via,
        }
    }
}

impl FromRequestParts<Arc<App>> for User {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        Self::find(app, parts).await?.ok_or_else(Fail::sign_in)
    }
}

/// Somebody, perhaps signed in.
pub struct Anybody(pub Option<User>);

impl FromRequestParts<Arc<App>> for Anybody {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        User::find(app, parts).await.map(Self)
    }
}

pub struct Admin(pub User);

impl FromRequestParts<Arc<App>> for Admin {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let user = User::from_request_parts(parts, app).await?;
        if !user.is_admin() {
            return Err(Fail::forbidden("Only an admin can do that"));
        }
        Ok(Self(user))
    }
}

pub fn check_name(name: &str) -> Result<String> {
    let clean = web::line(name, 41);
    if clean.is_empty() || clean.chars().count() > 40 {
        return Err(Fail::invalid("A name needs 1 to 40 characters"));
    }
    Ok(clean)
}

pub fn check_new_password(password: &str) -> Result<()> {
    match password.chars().count() {
        ..10 => Err(Fail::invalid(
            "The password needs at least 10 characters. Three or four random words work well",
        )),
        201.. => Err(Fail::invalid("The password can have at most 200 characters")),
        _ => Ok(()),
    }
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct Own {
    pub storage_limit: Option<i64>,
    pub share_limit: Option<i64>,
    pub lifetime_limit: Option<i64>,
}

impl Own {
    fn check(&self) -> Result<()> {
        if [self.storage_limit, self.share_limit, self.lifetime_limit]
            .iter()
            .flatten()
            .any(|limit| *limit < 1)
        {
            return Err(Fail::invalid("A limit must be larger than zero"));
        }
        Ok(())
    }
}

/// `Conflict` if the name is taken.
pub async fn create(tx: &mut db::Tx, name: &str, role: Role, password_hash: &str, own: Own) -> Result<String> {
    let id = crypt::id();
    let done = sqlx::query(
        "INSERT INTO users (id, name, role, password, storage_limit, share_limit, lifetime_limit, created)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (name) DO NOTHING",
    )
    .bind(&id)
    .bind(name)
    .bind(role)
    .bind(password_hash)
    .bind(own.storage_limit)
    .bind(own.share_limit)
    .bind(own.lifetime_limit)
    .bind(now_ms())
    .execute(&mut **tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::conflict("name_taken", "This name is taken. Choose another one"));
    }
    Ok(id)
}

#[derive(Serialize, sqlx::FromRow)]
struct Listed {
    id: String,
    name: String,
    role: Role,
    active: bool,
    storage_limit: Option<i64>,
    share_limit: Option<i64>,
    lifetime_limit: Option<i64>,
    created: i64,
    used: i64,
    shares: i64,
    authenticator: bool,
    passkeys: i64,
    password: bool,
    services: i64,
    computers: i64,
    /// Where this person is signed in on the website
    sessions: i64,
    seen: Option<i64>,
}

pub async fn list(app: S, _: Admin) -> Result<Json<Value>> {
    let users: Vec<Listed> = sqlx::query_as(
        "SELECT u.id, u.name, u.role, u.active, u.storage_limit, u.share_limit, u.lifetime_limit, u.created,
                coalesce((SELECT sum(size) FROM shares WHERE owner = u.id AND deleted IS NULL), 0) AS used,
                (SELECT count(*) FROM shares WHERE owner = u.id AND deleted IS NULL) AS shares,
                u.totp IS NOT NULL AS authenticator,
                (SELECT count(*) FROM passkeys WHERE user_id = u.id) AS passkeys, u.password <> '' AS password,
                (SELECT count(*) FROM identities WHERE user_id = u.id) AS services,
                (SELECT count(*) FROM devices WHERE user_id = u.id) AS computers,
                (SELECT count(*) FROM sessions WHERE user_id = u.id AND expires > ?) AS sessions, u.seen
         FROM users u ORDER BY u.name",
    )
    .bind(now_ms())
    .fetch_all(&app.db)
    .await?;
    Ok(Json(json!({ "users": users })))
}

#[derive(sqlx::FromRow)]
struct Before {
    name: String,
    role: Role,
    active: bool,
    #[sqlx(flatten)]
    limits: Own,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    name: Option<String>,
    role: Option<Role>,
    active: Option<bool>,
    #[serde(default, deserialize_with = "given")]
    storage_limit: Option<Option<i64>>,
    #[serde(default, deserialize_with = "given")]
    share_limit: Option<Option<i64>>,
    #[serde(default, deserialize_with = "given")]
    lifetime_limit: Option<Option<i64>>,
}

/// Locks everybody out if it is gone, so it cannot go.
async fn keep_an_admin(tx: &mut db::Tx) -> Result<()> {
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE role = 'admin' AND active")
        .fetch_one(&mut **tx)
        .await?;
    if admins == 0 {
        return Err(Fail::conflict(
            "last_admin",
            "This is the last admin. Make somebody else an admin first",
        ));
    }
    Ok(())
}

pub async fn change(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(id): Path<String>,
    In(change): In<Change>,
) -> Result<Json<Value>> {
    admin.confirmed()?;
    let mut tx = db::write(&app.db).await?;
    let before: Option<Before> =
        sqlx::query_as("SELECT name, role, active, storage_limit, share_limit, lifetime_limit FROM users WHERE id = ?")
            .bind(&id)
            .fetch_optional(&mut *tx)
            .await?;
    let Before {
        name,
        role,
        active,
        limits,
    } = before.ok_or_else(Fail::not_found)?;
    let own = Own {
        storage_limit: change.storage_limit.unwrap_or(limits.storage_limit),
        share_limit: change.share_limit.unwrap_or(limits.share_limit),
        lifetime_limit: change.lifetime_limit.unwrap_or(limits.lifetime_limit),
    };
    own.check()?;
    let new_name = change.name.as_deref().map(check_name).transpose()?;
    let new_name = new_name.unwrap_or_else(|| name.clone());
    let taken: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE name = ? AND id <> ?")
        .bind(&new_name)
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    if taken > 0 {
        return Err(Fail::conflict("name_taken", "This name is taken. Choose another one"));
    }
    let (new_role, new_active) = (change.role.unwrap_or(role), change.active.unwrap_or(active));
    sqlx::query(
        "UPDATE users SET name = ?, role = ?, active = ?, storage_limit = ?, share_limit = ?, lifetime_limit = ? WHERE id = ?",
    )
    .bind(&new_name)
    .bind(new_role)
    .bind(new_active)
    .bind(own.storage_limit)
    .bind(own.share_limit)
    .bind(own.lifetime_limit)
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    keep_an_admin(&mut tx).await?;
    if !new_active {
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    app.devices.tell_all();
    let mut changes = Vec::new();
    if name != new_name {
        changes.push(format!("name: {new_name}"));
    }
    if role != new_role {
        changes.push(format!("role: {new_role:?}"));
    }
    if active != new_active {
        changes.push(if new_active {
            "active again".into()
        } else {
            "deactivated".into()
        });
    }
    if limits != own {
        changes.push("limits".into());
    }
    app.audit(&admin, &visitor, "user.change", &name, &changes.join(", "))
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// The shares of the account go too.
pub async fn remove(app: S, Admin(admin): Admin, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    admin.confirmed()?;
    if id == admin.id {
        return Err(Fail::conflict(
            "yourself",
            "You cannot remove your own account. Another admin can",
        ));
    }
    let mut tx = db::write(&app.db).await?;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = ?")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?;
    let name = name.ok_or_else(Fail::not_found)?;
    let shares: Vec<String> = sqlx::query_scalar(
        "UPDATE shares SET status = 'revoked', ended = ? WHERE owner = ? AND status IN ('uploading', 'ready') RETURNING id",
    )
    .bind(now_ms())
    .bind(&id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    keep_an_admin(&mut tx).await?;
    tx.commit().await?;
    shares.iter().for_each(|share| app.hub.end(share));
    app.tidy.notify_one();
    app.devices.tell_all();
    app.audit(
        &admin,
        &visitor,
        "user.remove",
        &name,
        &format!("{} shares withdrawn", shares.len()),
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    name: String,
    password: String,
    #[serde(default = "user")]
    role: Role,
    #[serde(default)]
    limits: Own,
}

/// An account without an invitation, for example for somebody who sits next to the admin
pub async fn add(app: S, Admin(admin): Admin, visitor: Visitor, In(new): In<New>) -> Result<Json<Value>> {
    visitor.needs_https()?;
    admin.confirmed()?;
    new.limits.check()?;
    let name = check_name(&new.name)?;
    check_new_password(&new.password)?;
    let password = crypt::hash_password(&new.password).await;
    let mut tx = db::write(&app.db).await?;
    let id = create(&mut tx, &name, new.role, &password, new.limits).await?;
    tx.commit().await?;
    app.audit(&admin, &visitor, "user.add", &name, &format!("{:?}", new.role))
        .await?;
    Ok(Json(json!({ "id": id })))
}

/// Ends every session of somebody, for example after they lost a laptop. Computers with the app stay connected.
pub async fn sign_out(app: S, Admin(admin): Admin, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    admin.confirmed()?;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = ?")
        .bind(&id)
        .fetch_optional(&app.db)
        .await?;
    let name = name.ok_or_else(Fail::not_found)?;
    let done = sqlx::query("DELETE FROM sessions WHERE user_id = ?")
        .bind(&id)
        .execute(&app.db)
        .await?;
    let ended = format!(
        "{} ended",
        crate::shares::count(done.rows_affected() as usize, "session")
    );
    app.audit(&admin, &visitor, "user.sign_out", &name, &ended).await?;
    Ok(Json(json!({ "ok": true })))
}

/// For somebody who has lost the password, the passkey or the phone. The admin never learns the new password.
/// Until the link is used, the old ways to sign in go on working.
pub async fn reset(app: S, Admin(admin): Admin, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    admin.confirmed()?;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = ? AND active")
        .bind(&id)
        .fetch_optional(&app.db)
        .await?;
    let name = name.ok_or_else(Fail::not_found)?;
    let (token, expires) = (crypt::token("bsr_"), now_ms() + DAY);
    let mut tx = db::write(&app.db).await?;
    sqlx::query("DELETE FROM resets WHERE user_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO resets (hash, user_id, expires) VALUES (?, ?, ?)")
        .bind(crypt::fingerprint(&token))
        .bind(&id)
        .bind(expires)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    app.audit(&admin, &visitor, "user.reset", &name, "").await?;
    let url = format!("{}/reset#{token}", app.base(&visitor));
    Ok(Json(json!({ "url": url, "expires": expires })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    #[serde(default = "user")]
    role: Role,
    #[serde(default)]
    limits: Own,
    /// Milliseconds until the link stops working
    #[serde(default = "week")]
    lifetime: i64,
}

fn user() -> Role {
    Role::User
}

fn week() -> i64 {
    7 * DAY
}

pub async fn invite(app: S, Admin(admin): Admin, visitor: Visitor, In(invite): In<Invite>) -> Result<Json<Value>> {
    admin.confirmed()?;
    invite.limits.check()?;
    if !(60_000..=30 * DAY).contains(&invite.lifetime) {
        return Err(Fail::invalid("An invitation works for one minute to 30 days"));
    }
    let (id, token, now) = (crypt::id(), crypt::token("bsi_"), now_ms());
    sqlx::query(
        "INSERT INTO invites (id, hash, role, storage_limit, share_limit, lifetime_limit, created, expires) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(crypt::fingerprint(&token))
    .bind(invite.role)
    .bind(invite.limits.storage_limit)
    .bind(invite.limits.share_limit)
    .bind(invite.limits.lifetime_limit)
    .bind(now)
    .bind(now + invite.lifetime)
    .execute(&app.db)
    .await?;
    app.audit(&admin, &visitor, "invite.create", &id, &format!("{:?}", invite.role))
        .await?;
    // After the # it is not sent to any server or proxy when the page is opened.
    let url = format!("{}/invite#{token}", app.base(&visitor));
    Ok(Json(
        json!({ "id": id, "url": url, "token": token, "expires": now + invite.lifetime }),
    ))
}

#[derive(Serialize, sqlx::FromRow)]
struct OpenInvite {
    id: String,
    role: Role,
    created: i64,
    expires: i64,
}

pub async fn invites(app: S, _: Admin) -> Result<Json<Value>> {
    let open: Vec<OpenInvite> =
        sqlx::query_as("SELECT id, role, created, expires FROM invites WHERE expires > ? ORDER BY created")
            .bind(now_ms())
            .fetch_all(&app.db)
            .await?;
    Ok(Json(json!({ "invites": open })))
}

pub async fn withdraw_invite(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let done = sqlx::query("DELETE FROM invites WHERE id = ?")
        .bind(&id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::not_found());
    }
    app.audit(&admin, &visitor, "invite.withdraw", &id, "").await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accept {
    token: String,
    name: String,
    password: String,
}

#[derive(sqlx::FromRow)]
struct Invited {
    role: Role,
    #[sqlx(flatten)]
    limits: Own,
}

pub async fn accept(app: S, visitor: Visitor, In(accept): In<Accept>) -> Result<Response> {
    visitor.needs_https()?;
    app.limits.count(limit::INVITE, &limit::who(visitor.ip))?;
    let name = check_name(&accept.name)?;
    check_new_password(&accept.password)?;
    let password = crypt::hash_password(&accept.password).await;
    let mut tx = db::write(&app.db).await?;
    // Taking it out and using it is one step, so it works only once. A taken name puts it back.
    let invite: Option<Invited> = sqlx::query_as(
        "DELETE FROM invites WHERE hash = ? AND expires > ? RETURNING role, storage_limit, share_limit, lifetime_limit",
    )
    .bind(crypt::fingerprint(&accept.token))
    .bind(now_ms())
    .fetch_optional(&mut *tx)
    .await?;
    let Invited { role, limits } = invite.ok_or_else(|| {
        Fail::new(
            StatusCode::GONE,
            "invite_gone",
            "This invitation was used already or is too old. Ask for a new one",
        )
    })?;
    let id = create(&mut tx, &name, role, &password, limits).await?;
    tx.commit().await?;
    app.log(Category::Auth, "Somebody accepted an invitation")
        .user(Some(&id))
        .ip(visitor.ip)
        .await;
    session::start(&app, &visitor, &id).await
}
