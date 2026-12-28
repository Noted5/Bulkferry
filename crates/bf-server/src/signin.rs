//! Signing in with an account of another service: Google, Discord, or any other that speaks OpenID Connect.
//! An admin sets the service up. Signing in with a password always works too, so nobody is locked out.

use crate::app::{App, S};
use crate::channels::allowed_near;
use crate::crypt;
use crate::db;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::session;
use crate::users::{self, Admin, Anybody, Own, Role, User};
use crate::web::{self, In, Visitor};
use axum::Json;
use axum::extract::{Path, Query};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use bf_client::{Base, Call, Method};
use bf_core::net::is_near;
use bf_core::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use webauthn_rs::prelude::Url;

const WAITS: Duration = Duration::from_secs(600);
const MOST_WAITING: usize = 1000;
const PATIENCE: Duration = Duration::from_secs(15);
const COOKIE: &str = "bulkferry_signin";
pub const PROBLEM: &str = "bulkferry_problem";

/// People who are at the other service right now
#[derive(Default)]
pub struct Travellers(Mutex<HashMap<String, Traveller>>);

struct Traveller {
    since: Instant,
    provider: String,
    /// Proves at the end that whoever fetches the answer also began (PKCE)
    verifier: String,
    /// Set if somebody who is signed in connects their account
    link: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Provider {
    id: String,
    name: String,
    issuer: String,
    client_id: String,
    secret: Vec<u8>,
    signup: bool,
}

impl Provider {
    async fn load(app: &App, id: &str) -> Result<Self> {
        sqlx::query_as("SELECT id, name, issuer, client_id, secret, signup FROM providers WHERE id = ?")
            .bind(id)
            .fetch_optional(&app.db)
            .await?
            .ok_or_else(Fail::not_found)
    }
}

/// What the service says about itself
#[derive(Deserialize)]
struct Discovery {
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: String,
    #[serde(default)]
    scopes_supported: Vec<String>,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Vec<String>,
}

fn trouble(why: impl Into<String>) -> Fail {
    Fail::new(StatusCode::BAD_GATEWAY, "service_trouble", why)
}

async fn call(app: &App, method: Method, url: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Result<Value> {
    let wrong = || trouble("The service names an address that cannot be used");
    let base = Base::parse(url).ok_or_else(wrong)?;
    let parsed = Url::parse(url).map_err(|_| wrong())?;
    let path = match parsed.query() {
        Some(query) => format!("{}?{query}", parsed.path()),
        None => parsed.path().to_owned(),
    };
    let call = Call {
        method,
        base: &base,
        path: &path,
        headers,
        body,
        to: None,
        // A service of your own at home is fine. Without encryption, the secret must not leave the house.
        allowed: if base.https {
            allowed_near
        } else {
            |ip| is_near(ip) && allowed_near(ip)
        },
    };
    let http = app.http().map_err(|e| trouble(e.to_string()))?;
    let reply = http.call(call, 256 << 10, PATIENCE).await;
    let reply = reply.map_err(|e| trouble(format!("{} cannot be reached: {e}", base.name)))?;
    if !(200..300).contains(&reply.status) {
        // Services explain mistakes such as a wrong secret in one of these.
        let answer: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
        let why = answer["error_description"]
            .as_str()
            .or(answer["error"].as_str())
            .unwrap_or_default();
        let why = web::line(why, 200);
        return Err(trouble(
            format!("{} answered with an error ({}). {why}", base.name, reply.status).trim_end(),
        ));
    }
    serde_json::from_slice(&reply.body).map_err(|_| trouble(format!("{} did not answer as expected", base.name)))
}

async fn discover(app: &App, issuer: &str) -> Result<Discovery> {
    let url = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
    let answer = call(app, Method::GET, &url, &[("accept", "application/json")], Vec::new()).await?;
    serde_json::from_value(answer)
        .map_err(|_| trouble("This address does not belong to a service for signing in (OpenID Connect)"))
}

/// Where the service sends people back to. It has to be entered there, letter by letter.
fn way_back(app: &App, visitor: &Visitor, provider: &str) -> Result<String> {
    let base = public(app, visitor).ok_or_else(|| {
        Fail::conflict(
            "no_public_address",
            "This works only on the public https:// address of this server, set in the settings",
        )
    })?;
    Ok(format!("{base}/api/v1/session/with/{provider}/back"))
}

/// Services send people only to an address that they know, so it has to be the public one.
pub fn public(app: &App, visitor: &Visitor) -> Option<String> {
    app.settings().public_url.clone().filter(|url| *url == visitor.origin())
}

/// The buttons on the sign-in page
pub async fn offered(app: &App, visitor: &Visitor) -> Result<Value> {
    if public(app, visitor).is_none() {
        return Ok(json!([]));
    }
    let list: Vec<(String, String, String)> = sqlx::query_as("SELECT id, name, issuer FROM providers ORDER BY created")
        .fetch_all(&app.db)
        .await?;
    Ok(list
        .into_iter()
        .map(|(id, name, issuer)| json!({ "id": id, "name": name, "issuer": issuer }))
        .collect())
}

fn go(to: &str, cookie: Option<[(header::HeaderName, String); 1]>) -> Response {
    let place = [(header::LOCATION, to.to_owned())];
    match cookie {
        Some(cookie) => (StatusCode::SEE_OTHER, cookie, place).into_response(),
        None => (StatusCode::SEE_OTHER, place).into_response(),
    }
}

/// A browser is on its way, so a problem becomes a page and not JSON.
fn back_with(visitor: &Visitor, linking: bool, fail: &Fail) -> Response {
    let page = if linking { "/account" } else { "/" };
    // In a cookie and not in the address, so nobody can make a link that puts words into this page.
    let text = URL_SAFE_NO_PAD.encode(&fail.message);
    go(page, Some(web::set_cookie(visitor, PROBLEM, &text, 60)))
}

/// What went wrong on the way back. The page shows it once.
pub fn problem(headers: &HeaderMap) -> Option<String> {
    let text = web::cookie(headers, PROBLEM)?;
    URL_SAFE_NO_PAD
        .decode(text)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
}

#[derive(Deserialize)]
pub struct Begin {
    /// Connect the service with the account that is signed in
    #[serde(default)]
    link: bool,
}

pub async fn begin(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    Path(id): Path<String>,
    Query(Begin { link }): Query<Begin>,
) -> Response {
    let ready = async {
        app.limits.count(limit::SERVICE, &limit::who(visitor.ip))?;
        let link = match (link, &user) {
            (true, Some(user)) => {
                user.confirmed()?;
                Some(user.id.clone())
            }
            (true, None) => return Err(Fail::sign_in()),
            (false, _) => None,
        };
        let provider = Provider::load(&app, &id).await?;
        let back = way_back(&app, &visitor, &id)?;
        let service = discover(&app, &provider.issuer).await?;
        let (state, verifier) = (crypt::token(""), crypt::token(""));
        let challenge = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, verifier.as_bytes());
        let mut url =
            Url::parse(&service.authorization_endpoint).map_err(|_| trouble("The service names a wrong address"))?;
        if url.scheme() != "https"
            && !url
                .host_str()
                .is_some_and(|host| host == "localhost" || host.parse().is_ok_and(is_near))
        {
            return Err(trouble("The service names an address without https://"));
        }
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &provider.client_id)
            .append_pair("redirect_uri", &back)
            .append_pair("scope", &scopes(&provider.issuer, &service.scopes_supported))
            .append_pair("state", &state)
            .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(challenge))
            .append_pair("code_challenge_method", "S256");
        {
            let mut waiting = app.travellers.0.lock().unwrap();
            waiting.retain(|_, one| one.since.elapsed() < WAITS);
            if waiting.len() >= MOST_WAITING {
                return Err(Fail::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "busy",
                    "Too many people are signing in. Try again in a few minutes",
                ));
            }
            waiting.insert(
                state.clone(),
                Traveller {
                    since: Instant::now(),
                    provider: provider.id,
                    verifier,
                    link,
                },
            );
        }
        // Only the browser that began may end it. Otherwise a stranger could sign somebody in to a wrong account.
        let cookie = web::set_cookie(&visitor, COOKIE, &state, WAITS.as_secs() as i64);
        Ok(go(url.as_str(), Some(cookie)))
    };
    ready.await.unwrap_or_else(|fail| back_with(&visitor, link, &fail))
}

/// Only who somebody is and what they are called. Discord has names of its own for that.
fn scopes(issuer: &str, known: &[String]) -> String {
    if Base::parse(issuer).is_some_and(|base| base.name == "discord.com") {
        return "openid identify".into();
    }
    let wanted = ["openid", "profile"].into_iter();
    let wanted: Vec<&str> = wanted
        .filter(|scope| known.is_empty() || *scope == "openid" || known.iter().any(|one| one == scope))
        .collect();
    wanted.join(" ")
}

#[derive(Deserialize)]
pub struct Answer {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

pub async fn finish(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    Path(id): Path<String>,
    Query(answer): Query<Answer>,
    headers: HeaderMap,
) -> Response {
    let too_long = || Fail::invalid("This took too long, or began in another browser. Try again");
    let state = answer.state.unwrap_or_default();
    let traveller = app.travellers.0.lock().unwrap().remove(&state);
    let linking = traveller.as_ref().is_some_and(|one| one.link.is_some());
    let ready = async {
        let same = web::cookie(&headers, COOKIE).is_some_and(|cookie| crypt::same(cookie.as_bytes(), state.as_bytes()));
        let traveller = traveller
            .filter(|one| same && one.since.elapsed() < WAITS && one.provider == id)
            .ok_or_else(too_long)?;
        let provider = Provider::load(&app, &id).await?;
        if answer.error.is_some() {
            return Err(Fail::invalid(format!(
                "Signing in with {} was cancelled",
                provider.name
            )));
        }
        let back = way_back(&app, &visitor, &id)?;
        let code = answer.code.ok_or_else(too_long)?;
        let who = ask(&app, &provider, &back, &code, &traveller.verifier).await?;
        match traveller.link {
            Some(link) => connect(&app, user, &visitor, &provider, &link, &who).await,
            None => enter(&app, &visitor, &provider, &who).await,
        }
    };
    ready.await.unwrap_or_else(|fail| back_with(&visitor, linking, &fail))
}

struct Who {
    subject: String,
    name: String,
}

/// Exchanges the code for a key, and asks with it who this is. Both answers come straight from the service over an
/// encrypted connection, so nothing in between has to be checked with signatures.
async fn ask(app: &App, provider: &Provider, back: &str, code: &str, verifier: &str) -> Result<Who> {
    let service = discover(app, &provider.issuer).await?;
    let secret = app
        .key
        .open("provider", &provider.secret)
        .and_then(|bytes| String::from_utf8(bytes).ok());
    let secret = secret.ok_or_else(|| trouble("The secret belongs to another key of this server. Enter it again"))?;
    let mut form = Url::parse("http://x/").expect("fixed");
    form.query_pairs_mut()
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", back)
        .append_pair("code_verifier", verifier);
    let methods = &service.token_endpoint_auth_methods_supported;
    let mut headers = vec![
        ("accept", "application/json"),
        ("content-type", "application/x-www-form-urlencoded"),
    ];
    // Without a list, the standard says "basic".
    let basic = format!(
        "Basic {}",
        STANDARD.encode(format!("{}:{}", encoded(&provider.client_id), encoded(&secret)))
    );
    if methods.iter().any(|method| method == "client_secret_post") {
        form.query_pairs_mut()
            .append_pair("client_id", &provider.client_id)
            .append_pair("client_secret", &secret);
    } else {
        headers.push(("authorization", &basic));
    }
    let body = form.query().unwrap_or_default().as_bytes().to_vec();
    let answer = call(app, Method::POST, &service.token_endpoint, &headers, body).await?;
    let key = answer["access_token"]
        .as_str()
        .filter(|key| key.bytes().all(|b| b.is_ascii_graphic()));
    let bearer = format!("Bearer {}", key.ok_or_else(|| trouble("The service gave no key"))?);
    let headers = [("accept", "application/json"), ("authorization", bearer.as_str())];
    let who = call(app, Method::GET, &service.userinfo_endpoint, &headers, Vec::new()).await?;
    let text = |name: &str| {
        who[name]
            .as_str()
            .map(|text| web::line(text, 60))
            .filter(|text| !text.is_empty())
    };
    Ok(Who {
        subject: who["sub"]
            .as_str()
            .filter(|sub| !sub.is_empty() && sub.len() <= 255)
            .ok_or_else(|| trouble("The service did not say who this is"))?
            .to_owned(),
        name: ["preferred_username", "nickname", "name", "given_name"]
            .into_iter()
            .find_map(text)
            .unwrap_or_else(|| "Guest".into()),
    })
}

/// As in a form
fn encoded(text: &str) -> String {
    let mut url = Url::parse("http://x/").expect("fixed");
    url.query_pairs_mut().append_key_only(text);
    url.query().unwrap_or_default().to_owned()
}

async fn connect(
    app: &App,
    user: Option<User>,
    visitor: &Visitor,
    provider: &Provider,
    link: &str,
    who: &Who,
) -> Result<Response> {
    let user = user.filter(|user| user.id == link).ok_or_else(Fail::sign_in)?;
    user.session()?;
    let done = sqlx::query(
        "INSERT INTO identities (provider_id, subject, user_id, name, created) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (provider_id, subject) DO UPDATE SET name = excluded.name WHERE user_id = excluded.user_id",
    )
    .bind(&provider.id)
    .bind(&who.subject)
    .bind(&user.id)
    .bind(&who.name)
    .bind(now_ms())
    .execute(&app.db)
    .await?;
    if done.rows_affected() == 0 {
        let message = format!("This {} account belongs to somebody else on this server", provider.name);
        return Err(Fail::conflict("taken", message));
    }
    app.log(
        Category::Auth,
        format!("{} was connected with an account", provider.name),
    )
    .user(Some(&user.id))
    .ip(visitor.ip)
    .await;
    Ok(go("/account", None))
}

async fn enter(app: &App, visitor: &Visitor, provider: &Provider, who: &Who) -> Result<Response> {
    let known: Option<(String, bool)> = sqlx::query_as(
        "SELECT u.id, u.active FROM identities i JOIN users u ON u.id = i.user_id WHERE i.provider_id = ? AND i.subject = ?",
    )
    .bind(&provider.id)
    .bind(&who.subject)
    .fetch_optional(&app.db)
    .await?;
    let user = match known {
        Some((user, true)) => user,
        Some((_, false)) => return Err(Fail::forbidden("This account is deactivated. Ask an admin")),
        None if provider.signup => new_account(app, provider, who).await?,
        None => {
            app.log(
                Category::Auth,
                format!("Somebody unknown tried to sign in with {}", provider.name),
            )
            .warning()
            .ip(visitor.ip)
            .await;
            return Err(Fail::forbidden(format!(
                "No account here is connected with this {0} account. Sign in with your password first, then connect {0} under Account",
                provider.name
            )));
        }
    };
    app.log(Category::Auth, format!("Signed in with {}", provider.name))
        .user(Some(&user))
        .ip(visitor.ip)
        .await;
    let session = session::start(app, visitor, &user).await?;
    let mut response = go("/", None);
    if let Some(cookie) = session.headers().get(header::SET_COOKIE) {
        response.headers_mut().insert(header::SET_COOKIE, cookie.clone());
    }
    Ok(response)
}

/// Always a normal account, never an admin. It has no password until the person sets one.
async fn new_account(app: &App, provider: &Provider, who: &Who) -> Result<String> {
    let mut tx = db::write(&app.db).await?;
    let wished = users::check_name(&who.name.chars().take(30).collect::<String>()).unwrap_or_else(|_| "Guest".into());
    let taken: Vec<String> = sqlx::query_scalar("SELECT name FROM users").fetch_all(&mut *tx).await?;
    let taken: Vec<String> = taken.iter().map(|name| name.to_lowercase()).collect();
    let free = |name: &String| !taken.contains(&name.to_lowercase());
    let mut names = std::iter::once(wished.clone()).chain((2..).map(|n| format!("{wished} {n}")));
    let name = names.find(free).expect("numbers do not end");
    let id = users::create(&mut tx, &name, Role::User, "", Own::default()).await?;
    sqlx::query("INSERT INTO identities (provider_id, subject, user_id, name, created) VALUES (?, ?, ?, ?, ?)")
        .bind(&provider.id)
        .bind(&who.subject)
        .bind(&id)
        .bind(&who.name)
        .bind(now_ms())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    app.log(Category::Auth, format!("A new account was made with {}", provider.name))
        .user(Some(&id))
        .await;
    Ok(id)
}

/// What the account page shows: every service, and whether it is connected
pub async fn own(app: &App, user: &str) -> Result<Value> {
    let list: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT p.id, p.name, i.name FROM providers p LEFT JOIN identities i ON i.provider_id = p.id AND i.user_id = ?
         GROUP BY p.id ORDER BY p.created",
    )
    .bind(user)
    .fetch_all(&app.db)
    .await?;
    Ok(list
        .into_iter()
        .map(|(id, name, known)| json!({ "id": id, "name": name, "known_as": known }))
        .collect())
}

/// Asks for the password if necessary, before the browser leaves for the service.
pub async fn may_connect(app: S, user: User, Path(id): Path<String>) -> Result<Json<Value>> {
    user.confirmed()?;
    let provider = Provider::load(&app, &id).await?;
    Ok(Json(
        json!({ "go": format!("/api/v1/session/with/{}?link=true", provider.id) }),
    ))
}

pub async fn disconnect(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    user.confirmed()?;
    let (password, passkeys, others): (bool, i64, i64) = sqlx::query_as(
        "SELECT password <> '', (SELECT count(*) FROM passkeys WHERE user_id = ?1),
                (SELECT count(*) FROM identities WHERE user_id = ?1 AND provider_id <> ?2) FROM users WHERE id = ?1",
    )
    .bind(&user.id)
    .bind(&id)
    .fetch_one(&app.db)
    .await?;
    if !password && passkeys == 0 && others == 0 {
        return Err(Fail::conflict(
            "last_way",
            "Set a password first. Otherwise you could not sign in any more",
        ));
    }
    let done = sqlx::query("DELETE FROM identities WHERE provider_id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::not_found());
    }
    app.log(Category::Auth, "A service was disconnected from an account")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Serialize, sqlx::FromRow)]
struct Listed {
    id: String,
    name: String,
    issuer: String,
    client_id: String,
    signup: bool,
    created: i64,
    people: i64,
}

pub async fn list(app: S, _: Admin, visitor: Visitor) -> Result<Json<Value>> {
    let list: Vec<Listed> = sqlx::query_as(
        "SELECT id, name, issuer, client_id, signup, created,
                (SELECT count(*) FROM identities WHERE provider_id = providers.id) AS people FROM providers ORDER BY created",
    )
    .fetch_all(&app.db)
    .await?;
    // The address for the next one is known before it exists, because the service asks for it first.
    let next = crypt::id();
    let back = |id: &str| {
        app.settings()
            .public_url
            .as_ref()
            .map(|url| format!("{url}/api/v1/session/with/{id}/back"))
    };
    let list: Vec<Value> = list
        .into_iter()
        .map(|one| {
            let mut entry = json!(one);
            entry["back"] = back(&one.id).into();
            entry
        })
        .collect();
    Ok(Json(
        json!({ "providers": list, "next": { "id": next, "back": back(&next) }, "here": public(&app, &visitor).is_some() }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    /// From `next`, so that the address on the page is the one that counts
    id: String,
    name: String,
    issuer: String,
    client_id: String,
    secret: String,
    #[serde(default)]
    signup: bool,
}

pub async fn add(app: S, Admin(admin): Admin, visitor: Visitor, In(new): In<New>) -> Result<Json<Value>> {
    admin.confirmed()?;
    if new.id.len() != 16 || !new.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return Err(Fail::invalid("Open this page again"));
    }
    let name = users::check_name(&new.name)?;
    let (client_id, secret, issuer) = (
        new.client_id.trim(),
        new.secret.trim(),
        new.issuer.trim().trim_end_matches('/'),
    );
    let plain = |text: &str| !text.is_empty() && text.len() <= 1000 && text.bytes().all(|b| b.is_ascii_graphic());
    if !plain(client_id) || !plain(secret) || !plain(issuer) {
        return Err(Fail::invalid(
            "Enter the address, the client ID and the client secret of the service",
        ));
    }
    // Shows a wrong address at once, and not only when somebody wants to sign in.
    discover(&app, issuer).await?;
    sqlx::query(
        "INSERT INTO providers (id, name, issuer, client_id, secret, signup, created) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&new.id)
    .bind(&name)
    .bind(issuer)
    .bind(client_id)
    .bind(app.key.seal("provider", secret.as_bytes()))
    .bind(new.signup)
    .bind(now_ms())
    .execute(&app.db)
    .await?;
    app.audit(&admin, &visitor, "provider.add", &name, issuer).await?;
    Ok(Json(json!({ "id": new.id })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    name: String,
    signup: bool,
    /// Missing: as before
    secret: Option<String>,
}

pub async fn change(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(id): Path<String>,
    In(change): In<Change>,
) -> Result<Json<Value>> {
    admin.confirmed()?;
    let name = users::check_name(&change.name)?;
    let secret = change.secret.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let done = sqlx::query("UPDATE providers SET name = ?, signup = ?, secret = coalesce(?, secret) WHERE id = ?")
        .bind(&name)
        .bind(change.signup)
        .bind(secret.map(|secret| app.key.seal("provider", secret.as_bytes())))
        .bind(&id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::not_found());
    }
    let detail = if change.signup {
        "new people get an account"
    } else {
        "only for known people"
    };
    app.audit(&admin, &visitor, "provider.change", &name, detail).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn remove(app: S, Admin(admin): Admin, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    admin.confirmed()?;
    let name: Option<String> = sqlx::query_scalar("DELETE FROM providers WHERE id = ? RETURNING name")
        .bind(&id)
        .fetch_optional(&app.db)
        .await?;
    app.audit(
        &admin,
        &visitor,
        "provider.remove",
        &name.ok_or_else(Fail::not_found)?,
        "",
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_for() {
        let list = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(scopes("https://discord.com", &[]), "openid identify");
        assert_eq!(
            scopes("https://accounts.google.com", &list(&["openid", "email", "profile"])),
            "openid profile"
        );
        assert_eq!(scopes("https://id.example.com", &list(&["openid"])), "openid");
        assert_eq!(scopes("https://id.example.com", &[]), "openid profile");
        assert_eq!(encoded("a b:c&d"), "a+b%3Ac%26d");
    }
}
