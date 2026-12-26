//! Signing in with a passkey. Browsers allow it only on the public https:// address, because a passkey belongs to it.

use crate::account::{drop_unused_codes, first_recovery_codes};
use crate::app::{App, S};
use crate::crypt;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::session;
use crate::users::{User, check_name};
use crate::web::{In, Visitor};
use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::Response;
use bs_core::now_ms;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use webauthn_rs::prelude::*;

const WAITS: Duration = Duration::from_secs(300);
const MOST_WAITING: usize = 1000;

/// Questions to browsers that have no answer yet.
#[derive(Default)]
pub struct Pending(Mutex<HashMap<String, (Instant, String, Question)>>);

enum Question {
    New(PasskeyRegistration),
    SignIn(PasskeyAuthentication),
}

impl Pending {
    fn ask(&self, user: &str, question: Question) -> Result<String> {
        let mut waiting = self.0.lock().unwrap();
        waiting.retain(|_, (since, ..)| since.elapsed() < WAITS);
        if waiting.len() >= MOST_WAITING {
            return Err(Fail::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "busy",
                "Too many people are signing in. Try again in a few minutes",
            ));
        }
        let id = crypt::id();
        waiting.insert(id.clone(), (Instant::now(), user.into(), question));
        Ok(id)
    }

    /// Every question can be answered once.
    fn take(&self, id: &str) -> Result<(String, Question)> {
        let found = self
            .0
            .lock()
            .unwrap()
            .remove(id)
            .filter(|(since, ..)| since.elapsed() < WAITS);
        found
            .map(|(_, user, question)| (user, question))
            .ok_or_else(|| Fail::invalid("This took too long. Try again"))
    }
}

pub fn relying_party(app: &App, visitor: &Visitor) -> Result<Webauthn> {
    let no = || {
        Fail::conflict(
            "no_passkeys",
            "Passkeys work only on the public https:// address of this server, set in the settings",
        )
    };
    let origin = app
        .settings()
        .public_url
        .clone()
        .filter(|url| *url == visitor.origin())
        .ok_or_else(no)?;
    let url = Url::parse(&origin).map_err(|_| no())?;
    let name = url.domain().ok_or_else(no)?.to_owned();
    WebauthnBuilder::new(&name, &url)
        .and_then(|b| b.rp_name(bs_core::PRODUCT_NAME).build())
        .map_err(|_| no())
}

fn refused(e: WebauthnError) -> Fail {
    Fail::new(
        StatusCode::UNAUTHORIZED,
        "passkey_refused",
        format!("The passkey was not accepted: {e}"),
    )
}

async fn load(app: &App, user: &str) -> Result<Vec<(String, Passkey)>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT id, data FROM passkeys WHERE user_id = ?")
        .bind(user)
        .fetch_all(&app.db)
        .await?;
    rows.into_iter()
        .map(|(id, data)| Ok((id, serde_json::from_str(&data).map_err(Fail::internal)?)))
        .collect()
}

pub async fn begin_new(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    user.confirmed()?;
    let party = relying_party(&app, &visitor)?;
    let known = load(&app, &user.id)
        .await?
        .iter()
        .map(|(_, key)| key.cred_id().clone())
        .collect();
    // The browser needs a number for the account that says nothing about it.
    let number = blake3::hash(user.id.as_bytes());
    let number = Uuid::from_slice(&number.as_bytes()[..16]).expect("16 bytes");
    let (options, state) = party
        .start_passkey_registration(number, &user.name, &user.name, Some(known))
        .map_err(refused)?;
    let id = app.pending.ask(&user.id, Question::New(state))?;
    Ok(Json(json!({ "id": id, "options": options })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    id: String,
    name: String,
    credential: RegisterPublicKeyCredential,
}

pub async fn finish_new(app: S, user: User, visitor: Visitor, In(new): In<New>) -> Result<Json<Value>> {
    user.confirmed()?;
    let party = relying_party(&app, &visitor)?;
    let name = check_name(&new.name)?;
    let (Question::New(state), true) = app
        .pending
        .take(&new.id)
        .map(|(who, question)| (question, who == user.id))?
    else {
        return Err(Fail::invalid("This took too long. Try again"));
    };
    let key = party
        .finish_passkey_registration(&new.credential, &state)
        .map_err(refused)?;
    let id = crypt::id();
    sqlx::query("INSERT INTO passkeys (id, user_id, name, data, created) VALUES (?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&user.id)
        .bind(&name)
        .bind(serde_json::to_string(&key).map_err(Fail::internal)?)
        .bind(now_ms())
        .execute(&app.db)
        .await?;
    app.log(Category::Auth, "A passkey was added")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(
        json!({ "id": id, "recovery_codes": first_recovery_codes(&app, &user).await? }),
    ))
}

pub async fn remove(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    user.confirmed()?;
    let done = sqlx::query("DELETE FROM passkeys WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::not_found());
    }
    drop_unused_codes(&app, &user).await?;
    app.log(Category::Auth, "A passkey was removed")
        .warning()
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Name {
    name: String,
}

pub async fn begin_sign_in(app: S, visitor: Visitor, In(Name { name }): In<Name>) -> Result<Json<Value>> {
    let party = relying_party(&app, &visitor)?;
    app.limits.count(limit::LOGIN, &limit::who(visitor.ip))?;
    let user: Option<String> = sqlx::query_scalar("SELECT id FROM users WHERE name = ? AND active")
        .bind(name.trim())
        .fetch_optional(&app.db)
        .await?;
    let user = user.unwrap_or_default();
    let keys: Vec<Passkey> = load(&app, &user).await?.into_iter().map(|(_, key)| key).collect();
    if keys.is_empty() {
        return Err(Fail::new(
            StatusCode::NOT_FOUND,
            "no_passkey",
            "There is no passkey for this name. Sign in with the password",
        ));
    }
    let (options, state) = party.start_passkey_authentication(&keys).map_err(refused)?;
    let id = app.pending.ask(&user, Question::SignIn(state))?;
    Ok(Json(json!({ "id": id, "options": options })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    id: String,
    credential: PublicKeyCredential,
}

pub async fn finish_sign_in(app: S, visitor: Visitor, In(answer): In<Answer>) -> Result<Response> {
    let party = relying_party(&app, &visitor)?;
    let (user, Question::SignIn(state)) = app.pending.take(&answer.id)? else {
        return Err(Fail::invalid("This took too long. Try again"));
    };
    let result = match party.finish_passkey_authentication(&answer.credential, &state) {
        Ok(result) => result,
        Err(e) => {
            app.log(Category::Auth, "A passkey was refused")
                .warning()
                .user(Some(&user))
                .ip(visitor.ip)
                .await;
            return Err(refused(e));
        }
    };
    // It may have been removed, or the account deactivated, while the browser was asking.
    let keys = load(&app, &user).await?;
    let active: Option<bool> = sqlx::query_scalar("SELECT active FROM users WHERE id = ?")
        .bind(&user)
        .fetch_optional(&app.db)
        .await?;
    let (id, mut key) = keys
        .into_iter()
        .find(|(_, key)| key.cred_id() == result.cred_id())
        .filter(|_| active == Some(true))
        .ok_or_else(Fail::sign_in)?;
    key.update_credential(&result);
    sqlx::query("UPDATE passkeys SET data = ?, used = ? WHERE id = ?")
        .bind(serde_json::to_string(&key).map_err(Fail::internal)?)
        .bind(now_ms())
        .bind(id)
        .execute(&app.db)
        .await?;
    app.limits.forget(limit::LOGIN, &limit::who(visitor.ip));
    app.log(Category::Auth, "Signed in with a passkey")
        .user(Some(&user))
        .ip(visitor.ip)
        .await;
    session::start(&app, &visitor, &user).await
}
