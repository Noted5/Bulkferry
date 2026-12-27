//! What people change about their own account.

use crate::app::{App, S};
use crate::crypt::{self, totp};
use crate::db;
use crate::error::{Fail, Result};
use crate::log::Category;
use crate::session;
use crate::settings::DAY;
use crate::users::{self, Scope, User};
use crate::web::{In, Visitor};
use axum::Json;
use axum::extract::Path;
use bs_core::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Every API key starts like this, so that scanners for leaked secrets can find it.
pub const KEY: &str = "bsk_";
const RECOVERY_CODES: usize = 10;

#[derive(Serialize, sqlx::FromRow)]
struct Passkey {
    id: String,
    name: String,
    created: i64,
    used: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct ApiKey {
    id: String,
    name: String,
    scopes: String,
    created: i64,
    used: Option<i64>,
    expires: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct SignIn {
    id: String,
    browser: Option<String>,
    created: i64,
    used: i64,
    here: bool,
}

pub async fn overview(app: S, user: User) -> Result<Json<Value>> {
    let session = user.session()?;
    let (authenticator, codes, used): (bool, i64, i64) = sqlx::query_as(
        "SELECT totp IS NOT NULL, (SELECT count(*) FROM recovery_codes WHERE user_id = ?1),
                coalesce((SELECT sum(size) FROM shares WHERE owner = ?1 AND deleted IS NULL), 0)
         FROM users WHERE id = ?1",
    )
    .bind(&user.id)
    .fetch_one(&app.db)
    .await?;
    let passkeys: Vec<Passkey> =
        sqlx::query_as("SELECT id, name, created, used FROM passkeys WHERE user_id = ? ORDER BY created")
            .bind(&user.id)
            .fetch_all(&app.db)
            .await?;
    let keys: Vec<ApiKey> = sqlx::query_as(
        "SELECT id, name, scopes, created, used, expires FROM api_keys WHERE user_id = ? ORDER BY created",
    )
    .bind(&user.id)
    .fetch_all(&app.db)
    .await?;
    let keys: Vec<Value> = keys
        .into_iter()
        .map(|k| {
            let scopes: Value = serde_json::from_str(&k.scopes).unwrap_or_default();
            json!({ "id": k.id, "name": k.name, "scopes": scopes, "created": k.created, "used": k.used, "expires": k.expires })
        })
        .collect();
    let sessions: Vec<SignIn> = sqlx::query_as(
        "SELECT id, browser, created, used, hash = ? AS here FROM sessions WHERE user_id = ? AND expires > ?
         ORDER BY here DESC, max(used, created) DESC LIMIT 100",
    )
    .bind(session)
    .bind(&user.id)
    .bind(now_ms())
    .fetch_all(&app.db)
    .await?;
    let sessions: Vec<Value> = sessions
        .into_iter()
        .map(|s| {
            json!({ "id": s.id, "browser": s.browser.unwrap_or_default(), "created": s.created,
                    "used": s.used.max(s.created), "here": s.here })
        })
        .collect();
    let mail: Option<String> = sqlx::query_scalar("SELECT mail FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_one(&app.db)
        .await?;
    Ok(Json(json!({
        "sessions": sessions, "mail": mail,
        "name": user.name, "role": user.role, "used": used, "storage_limit": user.storage_limit,
        "authenticator": authenticator, "recovery_codes": codes, "passkeys": passkeys, "keys": keys,
        "services": crate::signin::own(&app, &user.id).await?,
    })))
}

/// Signs out one browser, for example that of a lost phone. The one that asks uses the button for signing out.
pub async fn end_session(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    end_sessions(&app, &user, &visitor, Some(&id)).await
}

/// Every browser except the one that asks
pub async fn end_other_sessions(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    end_sessions(&app, &user, &visitor, None).await
}

async fn end_sessions(app: &App, user: &User, visitor: &Visitor, id: Option<&str>) -> Result<Json<Value>> {
    let done = sqlx::query("DELETE FROM sessions WHERE user_id = ? AND hash <> ? AND (?3 IS NULL OR id = ?3)")
        .bind(&user.id)
        .bind(user.session()?)
        .bind(id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 && id.is_some() {
        return Err(Fail::not_found());
    }
    app.log(Category::Auth, "Other browsers were signed out")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPassword {
    /// Not needed as long as there is no password
    #[serde(default)]
    old: String,
    new: String,
}

/// Signs out everywhere else.
pub async fn password(app: S, user: User, visitor: Visitor, In(change): In<NewPassword>) -> Result<Json<Value>> {
    visitor.needs_https()?;
    let session = user.session()?;
    let has_one: bool = sqlx::query_scalar("SELECT password <> '' FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_one(&app.db)
        .await?;
    if has_one {
        session::check_own_password(&app, &user, &visitor, &change.old).await?;
    } else {
        user.confirmed()?;
    }
    users::check_new_password(&change.new)?;
    let hash = crypt::hash_password(&change.new).await;
    let mut tx = db::write(&app.db).await?;
    sqlx::query("UPDATE users SET password = ? WHERE id = ?")
        .bind(hash)
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = ? AND hash <> ?")
        .bind(&user.id)
        .bind(session)
        .execute(&mut *tx)
        .await?;
    // Otherwise, an old link for a new password would still work.
    sqlx::query("DELETE FROM resets WHERE user_id = ?")
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    app.log(Category::Auth, "A password was changed")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

/// The secret is not stored before a first code proves that the app has it.
pub async fn new_authenticator(app: S, user: User) -> Result<Json<Value>> {
    user.confirmed()?;
    let secret: [u8; 20] = crypt::random();
    let text = totp::base32(&secret);
    let label: String = user
        .name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let url = format!("otpauth://totp/BulkShare:{label}?secret={text}&issuer=BulkShare");
    let sealed = app.key.seal(&format!("new totp {}", user.id), &secret);
    Ok(Json(json!({
        "secret": text,
        "qr": crate::pages::qr(&url),
        "url": url,
        "proof": base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, sealed),
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    proof: String,
    code: String,
}

pub async fn add_authenticator(app: S, user: User, visitor: Visitor, In(proof): In<Proof>) -> Result<Json<Value>> {
    user.confirmed()?;
    let secret = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, &proof.proof)
        .ok()
        .and_then(|sealed| app.key.open(&format!("new totp {}", user.id), &sealed))
        .ok_or_else(|| Fail::invalid("Start again with a new code to scan"))?;
    let step = totp::check(&secret, &proof.code, now_ms(), 0)
        .ok_or_else(|| Fail::invalid("The code does not fit. Check that the clock of your phone is right"))?;
    sqlx::query("UPDATE users SET totp = ?, totp_step = ? WHERE id = ?")
        .bind(app.key.seal("totp", &secret))
        .bind(step)
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    app.log(Category::Auth, "An authenticator app was added")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(
        json!({ "recovery_codes": first_recovery_codes(&app, &user).await? }),
    ))
}

pub async fn remove_authenticator(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    user.confirmed()?;
    sqlx::query("UPDATE users SET totp = NULL WHERE id = ?")
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    drop_unused_codes(&app, &user).await?;
    app.log(Category::Auth, "An authenticator app was removed")
        .warning()
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

/// Without a second step there is nothing to recover.
pub async fn drop_unused_codes(app: &App, user: &User) -> Result<()> {
    sqlx::query(
        "DELETE FROM recovery_codes WHERE user_id = ?1
         AND NOT EXISTS (SELECT 1 FROM passkeys WHERE user_id = ?1)
         AND NOT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND totp IS NOT NULL)",
    )
    .bind(&user.id)
    .execute(&app.db)
    .await?;
    Ok(())
}

/// Codes come with the first second step. `None` if there are some already.
pub async fn first_recovery_codes(app: &App, user: &User) -> Result<Option<Vec<String>>> {
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM recovery_codes WHERE user_id = ?")
        .bind(&user.id)
        .fetch_one(&app.db)
        .await?;
    if left > 0 {
        Ok(None)
    } else {
        write_recovery_codes(app, user).await.map(Some)
    }
}

async fn write_recovery_codes(app: &App, user: &User) -> Result<Vec<String>> {
    let codes: Vec<String> = (0..RECOVERY_CODES).map(|_| crypt::code()).collect();
    let mut tx = db::write(&app.db).await?;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = ?")
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    for code in &codes {
        sqlx::query("INSERT INTO recovery_codes (hash, user_id) VALUES (?, ?)")
            .bind(crypt::fingerprint(&crypt::plain_code(code)))
            .bind(&user.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(codes)
}

pub async fn new_recovery_codes(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    user.confirmed()?;
    let protected: bool = sqlx::query_scalar(
        "SELECT totp IS NOT NULL OR EXISTS (SELECT 1 FROM passkeys WHERE user_id = users.id) FROM users WHERE id = ?",
    )
    .bind(&user.id)
    .fetch_one(&app.db)
    .await?;
    if !protected {
        return Err(Fail::conflict(
            "no_second_step",
            "Add a passkey or an authenticator app first",
        ));
    }
    let codes = write_recovery_codes(&app, &user).await?;
    app.log(Category::Auth, "New recovery codes were made")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "recovery_codes": codes })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewKey {
    name: String,
    scopes: Vec<Scope>,
    /// Milliseconds from now. Missing: until it is removed
    lifetime: Option<i64>,
}

pub async fn new_key(app: S, user: User, visitor: Visitor, In(new): In<NewKey>) -> Result<Json<Value>> {
    user.confirmed()?;
    let name = users::check_name(&new.name)?;
    if new.scopes.is_empty() {
        return Err(Fail::invalid("Choose at least one thing that the key may do"));
    }
    if new.lifetime.is_some_and(|time| !(60_000..=3650 * DAY).contains(&time)) {
        return Err(Fail::invalid(
            "A key works for one minute to ten years, or until you remove it",
        ));
    }
    let (id, key, now) = (crypt::id(), crypt::token(KEY), now_ms());
    sqlx::query(
        "INSERT INTO api_keys (id, hash, user_id, name, scopes, created, expires) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(crypt::fingerprint(&key))
    .bind(&user.id)
    .bind(&name)
    .bind(serde_json::to_string(&new.scopes).expect("plain names"))
    .bind(now)
    .bind(new.lifetime.map(|time| now + time))
    .execute(&app.db)
    .await?;
    app.log(Category::Auth, "An API key was created")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "id": id, "name": name, "key": key })))
}

pub async fn remove_key(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    user.session()?;
    let done = sqlx::query("DELETE FROM api_keys WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::not_found());
    }
    app.log(Category::Auth, "An API key was removed")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}
