//! The first setup, signing in and out.

use crate::app::{App, S};
use crate::crypt::{self, totp};
use crate::db::{self, Db};
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::settings::DAY;
use crate::signin;
use crate::users::{self, Anybody, Own, Role, User};
use crate::web::{self, In, Visitor};
use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Response};
use bf_core::now_ms;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const COOKIE: &str = "bulkferry_session";
const LASTS: i64 = 30 * DAY;

pub async fn start(app: &App, visitor: &Visitor, user: &str) -> Result<Response> {
    let (token, now) = (crypt::token(""), now_ms());
    sqlx::query("INSERT INTO sessions (hash, user_id, created, confirmed, expires, id, browser, used) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(crypt::fingerprint(&token))
        .bind(user)
        .bind(now)
        .bind(now)
        .bind(now + LASTS)
        .bind(crypt::id())
        .bind(&visitor.browser)
        .bind(now)
        .execute(&app.db)
        .await?;
    sqlx::query("UPDATE users SET seen = ? WHERE id = ?")
        .bind(now)
        .bind(user)
        .execute(&app.db)
        .await?;
    let cookie = web::set_cookie(visitor, COOKIE, &token, LASTS / 1000);
    Ok((cookie, Json(json!({ "ok": true }))).into_response())
}

pub async fn state(app: S, Anybody(user): Anybody, visitor: Visitor, headers: HeaderMap) -> Result<Response> {
    let settings = app.settings();
    let admin = user.as_ref().is_some_and(|user| user.role == Role::Admin);
    let update = admin && crate::updates::newer(&app).await?.is_some();
    let passkeys = crate::passkeys::relying_party(&app, &visitor).is_ok();
    let problem = signin::problem(&headers);
    let has_password = match &user {
        Some(user) => {
            sqlx::query_scalar("SELECT password <> '' FROM users WHERE id = ?")
                .bind(&user.id)
                .fetch_one(&app.db)
                .await?
        }
        None => true,
    };
    let clear = problem
        .is_some()
        .then(|| web::set_cookie(&visitor, signin::PROBLEM, "", 0));
    let state = Json(json!({
        "setup_needed": app.setup_code.lock().unwrap().is_some(),
        "user": user.map(|user| json!({ "id": user.id, "name": user.name, "role": user.role, "limits": {
            "storage_limit": user.storage_limit, "share_limit": user.share_limit, "lifetime_limit": user.lifetime_limit
        }})),
        "https": visitor.https,
        "warning": visitor.warning(),
        "passkeys": passkeys,
        "mail": app.mail().is_some(),
        "version": bf_core::VERSION,
        "name": settings.name,
        "accent": settings.accent,
        "logo": crate::pages::logo_version(&app),
        "backgrounds": crate::pages::backgrounds(&app),
        "accent_color": settings.accent_color,
        "background": settings.change(),
        "shuffle": settings.shuffle,
        "slideshow": settings.slideshow.max(5),
        "theme": settings.theme,
        "side": settings.side,
        "note": if settings.show_note { settings.note.as_str() } else { "" },
        "services": signin::offered(&app, &visitor).await?,
        "problem": problem,
        "has_password": has_password,
        "imprint": !settings.imprint.is_empty(),
        "privacy": !settings.privacy.is_empty(),
        "version_days": settings.version_days,
        "uploaders": settings.uploaders,
        "anonymous": settings.anonymous,
        "encrypted": app.encrypts(&app.base(&visitor)),
        "default_lifetime": settings.default_lifetime,
        "max_lifetime": settings.max_lifetime,
        "max_share_size": settings.max_share_size,
        // Something for the admin to look at
        "news": if admin { app.health.lock().unwrap().problems.len() + usize::from(update) } else { 0 },
    }));
    Ok(match clear {
        Some(cookie) => (cookie, state).into_response(),
        None => state.into_response(),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    code: String,
    name: String,
    password: String,
}

pub async fn setup(app: S, visitor: Visitor, In(setup): In<Setup>) -> Result<Response> {
    visitor.needs_https()?;
    app.limits.count(limit::SETUP, &limit::who(visitor.ip))?;
    let expected = app.setup_code.lock().unwrap().clone();
    let expected =
        expected.ok_or_else(|| Fail::conflict("set_up", "This server is set up already. Sign in instead"))?;
    if !crypt::same(
        crypt::plain_code(&setup.code).as_bytes(),
        crypt::plain_code(&expected).as_bytes(),
    ) {
        app.log(Category::Auth, "Wrong setup code")
            .warning()
            .ip(visitor.ip)
            .await;
        return Err(Fail::new(
            StatusCode::UNAUTHORIZED,
            "wrong_code",
            "This is not the setup code. It is in the log of the container, and a new one comes with every start",
        ));
    }
    let name = users::check_name(&setup.name)?;
    users::check_new_password(&setup.password)?;
    let password = crypt::hash_password(&setup.password).await;
    let mut tx = db::write(&app.db).await?;
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE role = 'admin'")
        .fetch_one(&mut *tx)
        .await?;
    if admins > 0 {
        return Err(Fail::conflict(
            "set_up",
            "This server is set up already. Sign in instead",
        ));
    }
    let id = users::create(&mut tx, &name, Role::Admin, &password, Own::default()).await?;
    tx.commit().await?;
    *app.setup_code.lock().unwrap() = None;
    app.log(Category::Auth, "The server was set up")
        .user(Some(&id))
        .ip(visitor.ip)
        .await;
    start(&app, &visitor, &id).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    name: String,
    password: String,
    /// From an authenticator app, or a recovery code
    code: Option<String>,
}

pub async fn login(app: S, visitor: Visitor, In(login): In<Login>) -> Result<Response> {
    visitor.needs_https()?;
    // The database compares names its own way, so it gets them as they were typed. For counting, "Sam" and "sam" are one.
    let typed = web::line(&login.name, 41);
    let (who, name) = (limit::who(visitor.ip), typed.to_lowercase());
    app.limits.count(limit::LOGIN, &who)?;
    app.limits.count(limit::LOGIN_NAME, &name)?;
    let found: Option<(String, String, Option<Vec<u8>>, i64)> = sqlx::query_as(
        "SELECT id, password, totp, (SELECT count(*) FROM passkeys WHERE user_id = users.id AND used IS NOT NULL) FROM users WHERE name = ? AND active",
    )
    .bind(&typed)
    .fetch_optional(&app.db)
    .await?;
    if !crypt::check_password(&login.password, found.as_ref().map(|user| user.1.as_str())).await {
        app.log(Category::Auth, "Signing in failed")
            .warning()
            .user(found.as_ref().map(|user| user.0.as_str()))
            .ip(visitor.ip)
            .await;
        return Err(Fail::new(
            StatusCode::UNAUTHORIZED,
            "wrong_login",
            "The name or the password is wrong",
        ));
    }
    let (id, _, authenticator, passkeys) = found.expect("only a known name passes the check");
    // A passkey protects the password only once it has worked. One that never did would lock its owner out.
    if authenticator.is_some() || passkeys > 0 {
        let Some(code) = login.code.filter(|code| !code.trim().is_empty()) else {
            return Err(Fail::new(
                StatusCode::UNAUTHORIZED,
                "second_step",
                "This account is protected by a second step",
            )
            .with("authenticator", authenticator.is_some())
            .with("passkey", passkeys > 0));
        };
        if !second_step(&app, &id, authenticator.as_deref(), &code).await? {
            app.log(Category::Auth, "Wrong code in the second step")
                .warning()
                .user(Some(&id))
                .ip(visitor.ip)
                .await;
            return Err(Fail::new(
                StatusCode::UNAUTHORIZED,
                "wrong_code",
                "This code is wrong or was used already",
            ));
        }
    }
    app.limits.forget(limit::LOGIN, &who);
    app.limits.forget(limit::LOGIN_NAME, &name);
    app.log(Category::Auth, "Signed in")
        .user(Some(&id))
        .ip(visitor.ip)
        .await;
    start(&app, &visitor, &id).await
}

async fn second_step(app: &App, user: &str, authenticator: Option<&[u8]>, code: &str) -> Result<bool> {
    if let Some(sealed) = authenticator {
        let secret = app
            .key
            .open("totp", sealed)
            .ok_or_else(|| Fail::internal("an authenticator secret belongs to another key"))?;
        let last: i64 = sqlx::query_scalar("SELECT totp_step FROM users WHERE id = ?")
            .bind(user)
            .fetch_one(&app.db)
            .await?;
        if let Some(step) = totp::check(&secret, code, now_ms(), last) {
            // Two requests with the same code at the same time: only one changes the row.
            let used = sqlx::query("UPDATE users SET totp_step = ?1 WHERE id = ?2 AND totp_step < ?1")
                .bind(step)
                .bind(user)
                .execute(&app.db)
                .await?;
            return Ok(used.rows_affected() == 1);
        }
    }
    let used = sqlx::query("DELETE FROM recovery_codes WHERE hash = ? AND user_id = ?")
        .bind(crypt::fingerprint(&crypt::plain_code(code)))
        .bind(user)
        .execute(&app.db)
        .await?
        .rows_affected()
        == 1;
    if used {
        app.log(Category::Auth, "A recovery code was used")
            .warning()
            .user(Some(user))
            .await;
    }
    Ok(used)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirm {
    password: String,
}

/// Before a sensitive change.
pub async fn confirm(app: S, user: User, visitor: Visitor, In(confirm): In<Confirm>) -> Result<Json<Value>> {
    visitor.needs_https()?;
    let session = user.session()?;
    check_own_password(&app, &user, &visitor, &confirm.password).await?;
    sqlx::query("UPDATE sessions SET confirmed = ? WHERE hash = ?")
        .bind(now_ms())
        .bind(session)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn check_own_password(app: &App, user: &User, visitor: &Visitor, password: &str) -> Result<()> {
    let who = limit::who(visitor.ip);
    app.limits.count(limit::LOGIN, &who)?;
    // Signing in to another account from the same address starts the count above again.
    app.limits.count(limit::LOGIN_NAME, &user.id)?;
    let hash: String = sqlx::query_scalar("SELECT password FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_one(&app.db)
        .await?;
    if !crypt::check_password(password, Some(&hash)).await {
        app.log(Category::Auth, "Wrong password before a sensitive change")
            .warning()
            .user(Some(&user.id))
            .ip(visitor.ip)
            .await;
        return Err(Fail::new(
            StatusCode::UNAUTHORIZED,
            "wrong_login",
            "The password is wrong",
        ));
    }
    app.limits.forget(limit::LOGIN, &who);
    app.limits.forget(limit::LOGIN_NAME, &user.id);
    Ok(())
}

pub async fn logout(app: S, user: User, visitor: Visitor) -> Result<Response> {
    sqlx::query("DELETE FROM sessions WHERE hash = ?")
        .bind(user.session()?)
        .execute(&app.db)
        .await?;
    Ok((web::set_cookie(&visitor, COOKIE, "", 0), Json(json!({ "ok": true }))).into_response())
}

const RESET_CODE_FOR: Duration = Duration::from_secs(15 * 60);

/// Whoever can read the log of the container owns the server, as with the first setup. The website never says
/// whether there is such an account.
pub async fn forgot(app: S, visitor: Visitor) -> Result<Json<Value>> {
    app.limits.count(limit::FORGOT, &limit::who(visitor.ip))?;
    let names: Vec<String> =
        sqlx::query_scalar("SELECT name FROM users WHERE role = 'admin' AND active ORDER BY created")
            .fetch_all(&app.db)
            .await?;
    let mut waiting = app.reset_code.lock().unwrap();
    // Somebody else who asks must not make the code of an admin worthless.
    let code = match waiting.take() {
        Some((code, since)) if since.elapsed() < RESET_CODE_FOR => {
            *waiting = Some((code.clone(), since));
            code
        }
        _ => {
            let code = crypt::code();
            *waiting = Some((code.clone(), Instant::now()));
            code
        }
    };
    println!(
        "\n  Somebody cannot sign in. The code for a new admin password is:  {code}\n  It works for 15 minutes. Admins: {}\n",
        names.join(", ")
    );
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WithCode {
    code: String,
    name: String,
    password: String,
}

pub async fn with_code(app: S, visitor: Visitor, In(wish): In<WithCode>) -> Result<Response> {
    visitor.needs_https()?;
    app.limits.count(limit::SETUP, &limit::who(visitor.ip))?;
    let expected = app.reset_code.lock().unwrap().clone();
    let expected = expected
        .filter(|(_, since)| since.elapsed() < RESET_CODE_FOR)
        .map(|(code, _)| code);
    if !expected.is_some_and(|code| {
        crypt::same(
            crypt::plain_code(&wish.code).as_bytes(),
            crypt::plain_code(&code).as_bytes(),
        )
    }) {
        app.log(Category::Auth, "Wrong code for a new admin password")
            .warning()
            .ip(visitor.ip)
            .await;
        return Err(Fail::new(
            StatusCode::UNAUTHORIZED,
            "wrong_code",
            "This is not the code, or it is too old. The newest one is at the end of the log of the container",
        ));
    }
    users::check_new_password(&wish.password)?;
    let user: Option<String> = sqlx::query_scalar("SELECT id FROM users WHERE name = ? AND role = 'admin' AND active")
        .bind(wish.name.trim())
        .fetch_optional(&app.db)
        .await?;
    let user = user.ok_or_else(|| {
        Fail::invalid("There is no admin with this name. The names stand next to the code in the log")
    })?;
    renew(&app.db, &user, &crypt::hash_password(&wish.password).await).await?;
    *app.reset_code.lock().unwrap() = None;
    app.log(Category::Auth, "An admin got a new password with the code from the log")
        .warning()
        .user(Some(&user))
        .ip(visitor.ip)
        .await;
    start(&app, &visitor, &user).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WithLink {
    token: String,
    password: String,
}

/// With a link that an admin made for somebody
pub async fn with_link(app: S, visitor: Visitor, In(wish): In<WithLink>) -> Result<Response> {
    visitor.needs_https()?;
    app.limits.count(limit::INVITE, &limit::who(visitor.ip))?;
    users::check_new_password(&wish.password)?;
    let password = crypt::hash_password(&wish.password).await;
    let user: Option<String> = sqlx::query_scalar(
        "DELETE FROM resets WHERE hash = ? AND expires > ? AND user_id IN (SELECT id FROM users WHERE active) RETURNING user_id",
    )
    .bind(crypt::fingerprint(&wish.token))
    .bind(now_ms())
    .fetch_optional(&app.db)
    .await?;
    let user = user.ok_or_else(|| {
        Fail::new(
            StatusCode::GONE,
            "reset_gone",
            "This link was used already or is too old. Ask for a new one",
        )
    })?;
    renew(&app.db, &user, &password).await?;
    app.log(Category::Auth, "A password was set with a link from an admin")
        .user(Some(&user))
        .ip(visitor.ip)
        .await;
    start(&app, &visitor, &user).await
}

/// A new password, and nothing left of the old ways to sign in. Services such as Google stay connected.
async fn renew(db: &Db, user: &str, password: &str) -> Result<(), sqlx::Error> {
    let mut tx = db::write(db).await?;
    sqlx::query("UPDATE users SET password = ?, active = 1, totp = NULL WHERE id = ?")
        .bind(password)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    for sql in [
        "DELETE FROM passkeys WHERE user_id = ?",
        "DELETE FROM recovery_codes WHERE user_id = ?",
        "DELETE FROM sessions WHERE user_id = ?",
        "DELETE FROM resets WHERE user_id = ?",
    ] {
        sqlx::query(sql).bind(user).execute(&mut *tx).await?;
    }
    tx.commit().await
}

/// For a lost admin login, with a command inside the container. Returns the name and the new password.
pub async fn reset_admin(db: &Db, name: Option<&str>) -> Result<(String, String), String> {
    let failed = |e: sqlx::Error| e.to_string();
    let found: Option<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM users WHERE role = 'admin' AND (?1 IS NULL OR name = ?1) ORDER BY created LIMIT 1",
    )
    .bind(name)
    .fetch_optional(db)
    .await
    .map_err(failed)?;
    let (id, name) = found.ok_or("There is no such admin on this server")?;
    let password = format!("{}-{}", crypt::code(), crypt::code());
    let hash = crypt::hash_password(&password).await;
    renew(db, &id, &hash).await.map_err(failed)?;
    sqlx::query("INSERT INTO logs (time, level, category, message, user_id) VALUES (?, 'warning', 'auth', ?, ?)")
        .bind(now_ms())
        .bind("An admin login was reset with the command in the container")
        .bind(&id)
        .execute(db)
        .await
        .map_err(failed)?;
    Ok((name, password))
}
