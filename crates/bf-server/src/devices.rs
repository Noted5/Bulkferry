//! Computers with Bulkferry: how they get their key, what they hear, and files that are meant for one of them.

use crate::app::{App, S};
use crate::crypt;
use crate::db;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::settings::{DAY, HOUR, Uploaders};
use crate::shares::{self, Share, Status, count, smallest};
use crate::storage::Spot;
use crate::users::{Role, User, Via};
use crate::web::{self, In, Visitor};
use axum::Json;
use axum::extract::{FromRequestParts, Path, Query};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse as _, Response};
use bf_core::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

pub const KEY: &str = "bsd_";
const CODE_WORKS_FOR: Duration = Duration::from_secs(10 * 60);
/// Shorter than what proxies allow, and long enough that an idle computer has almost nothing to do.
const LONGEST_WAIT: Duration = Duration::from_secs(50);
/// Between two questions of a computer there is always a moment.
const STILL_THERE: Duration = Duration::from_secs(10);
/// A computer that has been away for so long does not answer an offer any more.
const GONE_AFTER: Duration = Duration::from_secs(60);
/// The computer itself gives up after 2 minutes, but the time stands still while somebody plays a game there.
const OFFER_FOR: i64 = 3 * HOUR;
const MOST_OFFERS: i64 = 20;
const MOST_OFFERS_PER_SENDER: i64 = 3;
/// Files travel to a computer in pieces of this size, each with its hash.
const PIECE: i64 = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Offer {
    Waiting,
    Accepted,
    Declined,
    /// Nobody answered
    Expired,
    /// The computer has the files
    Taken,
    /// The computer could not save them
    Failed,
}

struct Here {
    waiting: usize,
    last: Instant,
    receiving: bool,
    news: watch::Sender<()>,
}

/// Which computers are there right now
pub struct Presence {
    since: Instant,
    here: Mutex<HashMap<String, Here>>,
    /// Codes that work now, with the account and the time
    codes: Mutex<HashMap<String, (String, Instant)>>,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            here: Mutex::default(),
            codes: Mutex::default(),
        }
    }
}

/// A computer that waits for news. It counts as there until this is dropped, and a moment longer.
struct Waiting<'a> {
    presence: &'a Presence,
    id: String,
    news: watch::Receiver<()>,
}

impl Presence {
    fn enter(&self, id: &str, receiving: bool) -> Waiting<'_> {
        let mut here = self.here.lock().unwrap();
        let entry = here.entry(id.to_owned()).or_insert_with(|| Here {
            waiting: 0,
            last: Instant::now(),
            receiving,
            news: watch::Sender::new(()),
        });
        entry.waiting += 1;
        entry.receiving = receiving;
        Waiting {
            presence: self,
            id: id.to_owned(),
            news: entry.news.subscribe(),
        }
    }

    fn away_for(&self, id: &str) -> Duration {
        match self.here.lock().unwrap().get(id) {
            Some(here) if here.waiting > 0 => Duration::ZERO,
            Some(here) => here.last.elapsed(),
            None => self.since.elapsed(),
        }
    }

    fn is_there(&self, id: &str) -> bool {
        let here = self.here.lock().unwrap();
        here.get(id)
            .is_some_and(|here| here.waiting > 0 || here.last.elapsed() < STILL_THERE)
    }

    fn takes_files(&self, id: &str) -> bool {
        self.is_there(id) && self.here.lock().unwrap().get(id).is_some_and(|here| here.receiving)
    }

    /// Something changed for this computer.
    pub fn tell(&self, id: &str) {
        if let Some(here) = self.here.lock().unwrap().get(id) {
            here.news.send_replace(());
        }
    }

    /// Something changed for all computers of this account.
    pub async fn tell_user(&self, app: &App, user: &str) -> Result<()> {
        let own: Vec<String> = sqlx::query_scalar("SELECT id FROM devices WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.db)
            .await?;
        own.iter().for_each(|id| self.tell(id));
        Ok(())
    }

    pub fn tell_all(&self) {
        for here in self.here.lock().unwrap().values() {
            here.news.send_replace(());
        }
    }

    pub fn clean(&self) {
        let old = |here: &Here| here.waiting == 0 && here.last.elapsed() > 2 * GONE_AFTER;
        self.here.lock().unwrap().retain(|_, here| !old(here));
        self.codes
            .lock()
            .unwrap()
            .retain(|_, (_, made)| made.elapsed() < CODE_WORKS_FOR);
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Some(here) = self.presence.here.lock().unwrap().get_mut(&self.id) {
            here.waiting -= 1;
            here.last = Instant::now();
        }
    }
}

/// A computer that shows its key
pub struct Device {
    pub user: User,
    pub id: String,
}

impl FromRequestParts<Arc<App>> for Device {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let user = User::from_request_parts(parts, app).await?;
        match &user.via {
            Via::Device(id) => Ok(Self { id: id.clone(), user }),
            _ => Err(Fail::forbidden("Only a connected computer can do that")),
        }
    }
}

pub fn unknown() -> Fail {
    Fail::new(
        StatusCode::UNAUTHORIZED,
        "bad_device",
        "This computer was removed from the server. Connect it again",
    )
}

// Connecting

/// For the website: a code that somebody types into the app.
pub async fn new_code(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    visitor.needs_https()?;
    user.session()?;
    let code = crypt::code();
    let mut codes = app.devices.codes.lock().unwrap();
    // Only the newest one of an account works.
    codes.retain(|_, (owner, _)| *owner != user.id);
    codes.insert(crypt::plain_code(&code), (user.id, Instant::now()));
    let expires = now_ms() + CODE_WORKS_FOR.as_millis() as i64;
    Ok(Json(json!({ "code": code, "expires": expires })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    code: String,
    name: String,
    os: String,
}

fn shown(name: &str) -> String {
    let name = web::line(name, 40);
    if name.is_empty() { "Computer".into() } else { name }
}

pub async fn pair(app: S, visitor: Visitor, In(pair): In<Pair>) -> Result<Json<Value>> {
    visitor.needs_https()?;
    app.limits.count(limit::PAIR, &limit::who(visitor.ip))?;
    // Taking it out and using it is one step, so it works only once.
    let found = app.devices.codes.lock().unwrap().remove(&crypt::plain_code(&pair.code));
    let user = found
        .filter(|(_, made)| made.elapsed() < CODE_WORKS_FOR)
        .map(|(user, _)| user);
    let Some(user) = user else {
        app.log(Category::Device, "A computer used a wrong code")
            .warning()
            .ip(visitor.ip)
            .await;
        return Err(Fail::new(
            StatusCode::UNAUTHORIZED,
            "wrong_code",
            "This code is wrong, was used already, or is older than 10 minutes. The website shows a new one",
        ));
    };
    let (id, token, now) = (crypt::id(), crypt::token(KEY), now_ms());
    let made = sqlx::query(
        "INSERT INTO devices (id, hash, user_id, name, os, created, used)
         SELECT ?, ?, id, ?, ?, ?, ? FROM users WHERE id = ? AND active",
    )
    .bind(&id)
    .bind(crypt::fingerprint(&token))
    .bind(shown(&pair.name))
    .bind(web::line(&pair.os, 20))
    .bind(now)
    .bind(now)
    .bind(&user)
    .execute(&app.db)
    .await?;
    if made.rows_affected() == 0 {
        return Err(unknown());
    }
    app.log(Category::Device, "A computer was connected")
        .user(Some(&user))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "id": id, "token": token })))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Hello {
    id: String,
    nonce: String,
}

/// On an address without encryption, a computer first wants to know that this is really its server.
///
/// Only who asks directly from the home network gets an answer. Otherwise a stranger could take the place of the
/// server in another network, and pass this question on to the real one through its public way.
pub async fn hello(app: S, visitor: Visitor, Query(hello): Query<Hello>, headers: HeaderMap) -> Result<Json<Value>> {
    let passed_on = headers.contains_key("x-forwarded-for") || headers.contains_key("forwarded");
    if passed_on || visitor.https || !bf_core::net::is_near(visitor.ip) {
        return Err(Fail::forbidden("This works only in the home network"));
    }
    let hash: Option<Vec<u8>> = sqlx::query_scalar("SELECT hash FROM devices WHERE id = ?")
        .bind(&hello.id)
        .fetch_optional(&app.db)
        .await?;
    let key: [u8; 32] = hash.and_then(|hash| hash.try_into().ok()).ok_or_else(unknown)?;
    if hello.nonce.len() > 100 {
        return Err(Fail::invalid("The question is too long"));
    }
    let text = format!("{}\n{}\n{}", bf_core::net::HELLO, visitor.host, hello.nonce);
    let proof = blake3::keyed_hash(&key, text.as_bytes()).to_hex();
    Ok(Json(json!({ "proof": proof.as_str() })))
}

async fn remove(app: &App, id: &str) -> Result<()> {
    let ended: Vec<String> = sqlx::query_scalar(
        "UPDATE shares SET status = 'revoked', offer = 'declined', ended = ?
         WHERE device_id = ? AND status IN ('uploading', 'ready') RETURNING id",
    )
    .bind(now_ms())
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    sqlx::query("DELETE FROM devices WHERE id = ?")
        .bind(id)
        .execute(&app.db)
        .await?;
    ended.iter().for_each(|share| app.hub.end(share));
    app.tidy.notify_one();
    app.devices.tell(id);
    Ok(())
}

/// The app disconnects itself.
pub async fn leave(app: S, device: Device, visitor: Visitor) -> Result<Json<Value>> {
    remove(&app, &device.id).await?;
    app.log(Category::Device, "A computer disconnected itself")
        .user(Some(&device.user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

/// Somebody removes one of their computers on the website.
pub async fn forget(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    user.session()?;
    let own: Option<i64> = sqlx::query_scalar("SELECT 1 FROM devices WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(&app.db)
        .await?;
    own.ok_or_else(Fail::not_found)?;
    remove(&app, &id).await?;
    app.log(Category::Device, "A computer was removed")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    user_id: String,
    owner: String,
    name: String,
    os: String,
    created: i64,
    used: i64,
}

/// The own computers, and those of others that take files right now, just as a network shows who is nearby.
pub async fn list(app: S, user: User) -> Result<Json<Value>> {
    user.session()?;
    let all: Vec<Row> = sqlx::query_as(
        "SELECT d.id, d.user_id, u.name AS owner, d.name, d.os, d.created, d.used
         FROM devices d JOIN users u ON u.id = d.user_id WHERE u.active ORDER BY d.name, d.created",
    )
    .fetch_all(&app.db)
    .await?;
    let (own, others): (Vec<Row>, Vec<Row>) = all.into_iter().partition(|row| row.user_id == user.id);
    let own: Vec<Value> = own
        .iter()
        .map(|d| {
            json!({
                "id": d.id, "name": d.name, "os": d.os, "created": d.created, "used": d.used,
                "connected": app.devices.is_there(&d.id), "receiving": app.devices.takes_files(&d.id),
            })
        })
        .collect();
    let others: Vec<Value> = others
        .iter()
        .filter(|d| app.devices.takes_files(&d.id))
        .map(|d| json!({ "id": d.id, "name": d.name, "os": d.os, "owner": d.owner }))
        .collect();
    Ok(Json(json!({ "own": own, "others": others })))
}

// News for a computer

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    /// `version` of the last answer. The next one comes when something is different, or after a while.
    seen: Option<String>,
    name: String,
    /// Whether others may send files to it
    receiving: bool,
}

pub async fn wait(app: S, device: Device, In(wait): In<Wait>) -> Result<Json<Value>> {
    let (id, now) = (&device.id, now_ms());
    sqlx::query("UPDATE devices SET name = ?1, used = ?2 WHERE id = ?3 AND (name <> ?1 OR used < ?2 - 3600000)")
        .bind(shown(&wait.name))
        .bind(now)
        .bind(id)
        .execute(&app.db)
        .await?;
    let mut here = app.devices.enter(id, wait.receiving);
    let end = tokio::time::Instant::now() + LONGEST_WAIT;
    loop {
        here.news.mark_unchanged();
        // It may have been removed, or its account changed, while it was waiting.
        let user = User::of_device(&app, id).await?.ok_or_else(unknown)?;
        let mut state = state(&app, &user, id).await?;
        let version = blake3::hash(state.to_string().as_bytes()).to_hex()[..16].to_owned();
        if wait.seen.as_ref() != Some(&version) {
            state["version"] = version.into();
            state["room"] = room(&app, &user).await?.into();
            return Ok(Json(state));
        }
        tokio::select! {
            () = app.stop.cancelled() => {
                return Err(Fail::new(StatusCode::SERVICE_UNAVAILABLE, "restarting", "The server is restarting"));
            }
            _ = here.news.changed() => {}
            () = tokio::time::sleep_until(end) => {
                return Ok(Json(json!({ "version": version, "room": room(&app, &user).await? })));
            }
        }
    }
}

/// Everything that a computer has to know, except what changes all the time.
async fn state(app: &App, user: &User, device: &str) -> Result<Value> {
    let settings = app.settings();
    let most = smallest(settings.max_lifetime, user.lifetime_limit);
    let shares: Vec<Share> = sqlx::query_as(
        "SELECT * FROM shares
         WHERE (device_id = ?1 AND offer IN ('waiting', 'accepted') AND status IN ('uploading', 'ready'))
            OR (deliver = ?1 AND fetched IS NULL AND status = 'ready' AND (expires IS NULL OR expires > ?2))
         ORDER BY created",
    )
    .bind(device)
    .bind(now_ms())
    .fetch_all(&app.db)
    .await?;
    let mut offers = Vec::with_capacity(shares.len());
    for share in shares {
        let files = share.files(app).await?;
        let scanning = files.iter().any(|file| file.scanning);
        // Nobody asks for these, so they come when they were checked, all together.
        if scanning && share.deliver.is_some() {
            continue;
        }
        let files: Vec<Value> = files
            .iter()
            .filter(|f| f.quarantine.is_none() || f.scanning)
            .map(|f| json!({ "id": f.id, "path": f.path, "size": f.size, "modified": f.modified }))
            .collect();
        if files.is_empty() {
            continue;
        }
        offers.push(json!({
            "id": share.id, "from": share.sender, "near": share.near, "files": files,
            "accepted": share.offer == Some(Offer::Accepted), "ready": share.status == Status::Ready && !scanning,
            // The computer made a link for them, so nobody has to be asked. Its title gives the folder a name.
            "expected": share.deliver.is_some(), "title": share.title,
        }));
    }
    Ok(json!({
        "server": {
            "name": settings.name, "app": bf_core::VERSION, "user": user.name,
            "public_url": settings.public_url, "lan_url": settings.lan_url,
            "uploads": settings.uploaders != Uploaders::Admin || user.role == Role::Admin,
            "anonymous": settings.anonymous,
            "encrypted": settings.public_url.as_ref().is_some_and(|base| app.encrypts(base)),
            "default_lifetime": smallest(settings.default_lifetime, most), "max_lifetime": most,
            "max_size": smallest(settings.max_share_size, user.share_limit),
        },
        "offers": offers,
        "downloads": pickups(app, user).await?,
    }))
}

/// The last times that somebody downloaded from links of this account
async fn pickups(app: &App, user: &User) -> Result<Vec<Value>> {
    #[derive(sqlx::FromRow)]
    struct Pickup {
        id: i64,
        share_id: String,
        title: String,
        first: Option<String>,
        files: i64,
        downloads: i64,
    }
    let last: Vec<Pickup> = sqlx::query_as(
        "SELECT p.id, p.share_id, s.title,
                (SELECT path FROM files WHERE share_id = s.id AND replaced IS NULL AND NOT s.encrypted ORDER BY position LIMIT 1) AS first,
                (SELECT count(*) FROM files WHERE share_id = s.id AND replaced IS NULL) AS files,
                (SELECT count(*) FROM pickups WHERE share_id = s.id AND id <= p.id) AS downloads
         FROM pickups p JOIN shares s ON s.id = p.share_id WHERE p.user_id = ? ORDER BY p.id DESC LIMIT 20",
    )
    .bind(&user.id)
    .fetch_all(&app.db)
    .await?;
    let pickups = last.into_iter().map(|p| {
        json!({
            "id": p.id, "link": p.share_id, "title": p.title, "first": p.first, "files": p.files, "times": p.downloads,
        })
    });
    Ok(pickups.collect())
}

/// How much this account can still upload
async fn room(app: &App, user: &User) -> Result<i64> {
    let (all, own): (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(size), 0), coalesce(sum(size) FILTER (WHERE owner = ?), 0) FROM shares WHERE deleted IS NULL",
    )
    .bind(&user.id)
    .fetch_one(&app.db)
    .await?;
    let limits = [
        Some(crate::storage::usual_room(app).await?),
        app.settings().storage_limit.map(|limit| limit - all),
        user.storage_limit.map(|limit| limit - own),
    ];
    Ok(limits.into_iter().flatten().min().unwrap_or(0).max(0))
}

// Files for a computer

/// Whether files can go to this computer now.
pub async fn check_target(app: &App, user: &User, device: &str) -> Result<()> {
    user.session()?;
    if !app.devices.takes_files(device) {
        return Err(Fail::conflict(
            "device_away",
            "This computer is not there right now, or does not take files",
        ));
    }
    let (all, own): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE owner = ?) FROM shares
         WHERE device_id = ? AND offer = 'waiting' AND status = 'uploading'",
    )
    .bind(&user.id)
    .bind(device)
    .fetch_one(&app.db)
    .await?;
    if all >= MOST_OFFERS || own >= MOST_OFFERS_PER_SENDER {
        return Err(Fail::conflict(
            "device_busy",
            "Too many files are waiting for an answer there already",
        ));
    }
    Ok(())
}

async fn offered(app: &App, device: &Device, id: &str) -> Result<Share> {
    let share = Share::by_id(app, id).await?;
    if share.device_id.as_ref() != Some(&device.id) && share.deliver.as_ref() != Some(&device.id) {
        return Err(Fail::not_found());
    }
    Ok(share)
}

fn over() -> Fail {
    Fail::new(StatusCode::GONE, "over", "These files are not offered any more")
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Accept,
    Decline,
    Expire,
    Fail,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    answer: Choice,
    /// Only these. Missing: all of them
    files: Option<Vec<String>>,
}

/// Before "accept", nobody can upload anything.
pub async fn answer(
    app: S,
    device: Device,
    visitor: Visitor,
    Path(id): Path<String>,
    In(answer): In<Answer>,
) -> Result<Json<Value>> {
    let share = offered(&app, &device, &id).await?;
    if share.deliver.is_some() {
        // Nobody wants them on this computer. On the website they stay as long as others.
        if !matches!(answer.answer, Choice::Accept) {
            fetched(&app, &device, &share, false).await?;
        }
        return Ok(Json(json!({ "ok": true })));
    }
    let (offer, words) = match answer.answer {
        Choice::Accept => (Offer::Accepted, "A computer accepted files"),
        Choice::Decline => (Offer::Declined, "A computer declined files"),
        Choice::Expire => (Offer::Expired, "Nobody answered on the computer"),
        Choice::Fail => (Offer::Failed, "A computer could not save files"),
    };
    let mut tx = db::write(&app.db).await?;
    if offer == Offer::Accepted {
        // The answer to a first try can get lost.
        if share.offer == Some(Offer::Accepted) {
            return Ok(Json(json!({ "ok": true })));
        }
        let done = sqlx::query(
            "UPDATE shares SET offer = 'accepted', active = ? WHERE id = ? AND offer = 'waiting' AND status = 'uploading'",
        )
        .bind(now_ms())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Err(over());
        }
        if let Some(files) = &answer.files {
            let wanted = serde_json::to_string(files).expect("plain names");
            sqlx::query("DELETE FROM files WHERE share_id = ? AND id NOT IN (SELECT value FROM json_each(?))")
                .bind(&id)
                .bind(wanted)
                .execute(&mut *tx)
                .await?;
            let left: i64 = sqlx::query_scalar("SELECT count(*) FROM files WHERE share_id = ?")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await?;
            if left == 0 {
                return Err(Fail::invalid("Choose at least one of the offered files"));
            }
            sqlx::query(
                "UPDATE shares SET size = (SELECT sum(size) FROM files WHERE share_id = shares.id) WHERE id = ?",
            )
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
    } else {
        sqlx::query(
            "UPDATE shares SET offer = ?, status = 'revoked', ended = ? WHERE id = ? AND status IN ('uploading', 'ready')",
        )
        .bind(offer)
        .bind(now_ms())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        app.hub.end(&id);
        app.tidy.notify_one();
    }
    app.hub.changed(&id);
    app.devices.tell(&device.id);
    app.log(Category::Device, words)
        .share(&id)
        .user(Some(&device.user.id))
        .ip(visitor.ip)
        .await;
    Ok(Json(json!({ "ok": true })))
}

/// The computer does not have to load these files any more.
async fn fetched(app: &App, device: &Device, share: &Share, has_them: bool) -> Result<()> {
    // Once they are on the computer, a day is enough to change one's mind.
    let end = has_them.then(|| now_ms() + DAY);
    sqlx::query(
        "UPDATE shares SET fetched = ?1, far = 0, expires = min(coalesce(expires, ?2), coalesce(?2, expires))
         WHERE id = ?3 AND fetched IS NULL",
    )
    .bind(now_ms())
    .bind(end)
    .bind(&share.id)
    .execute(&app.db)
    .await?;
    app.hub.changed(&share.id);
    app.devices.tell(&device.id);
    Ok(())
}

/// One piece of a file. The hash lets the computer see whether it arrived intact.
pub async fn piece(app: S, device: Device, Path((id, file, n)): Path<(String, String, u32)>) -> Result<Response> {
    let share = offered(&app, &device, &id).await?;
    if share.status != Status::Ready || (share.offer != Some(Offer::Accepted) && share.deliver.is_none()) {
        return Err(over());
    }
    let file = share.file(&app, &file).await?;
    file.check_free()?;
    let start = i64::from(n) * PIECE;
    if start >= file.size {
        return Err(Fail::not_found());
    }
    let length = PIECE.min(file.size - start) as usize;
    let from = app.locate(&file.id).await?;
    let data = match from {
        Spot::Cloud(object) => {
            let cloud = app.s3().ok_or_else(over)?;
            cloud.get(&object, start as u64, length as u64).await?
        }
        Spot::Disk(path) => read(path, start as u64, length).await?,
    };
    let hash = blake3::hash(&data);
    Ok((
        [(HeaderName::from_static("part-hash"), hash.to_hex().to_string())],
        data,
    )
        .into_response())
}

async fn read(path: std::path::PathBuf, start: u64, length: usize) -> Result<Vec<u8>> {
    let work = move || {
        use std::io::{Read as _, Seek as _, SeekFrom};
        let mut file = std::fs::File::open(path)?;
        file.seek(SeekFrom::Start(start))?;
        let mut data = vec![0; length];
        file.read_exact(&mut data)?;
        Ok::<_, std::io::Error>(data)
    };
    Ok(tokio::task::spawn_blocking(work).await.map_err(Fail::internal)??)
}

/// The computer has everything, so nothing has to stay here.
pub async fn taken(app: S, device: Device, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    let share = offered(&app, &device, &id).await?;
    if share.deliver.is_some() {
        fetched(&app, &device, &share, true).await?;
        let words = format!("A computer loaded received files: {}", shares::bytes(share.size));
        app.log(Category::Device, words)
            .share(&id)
            .user(Some(&device.user.id))
            .ip(visitor.ip)
            .await;
        return Ok(Json(json!({ "ok": true })));
    }
    let done = sqlx::query(
        "UPDATE shares SET offer = 'taken', status = 'expired', ended = ? WHERE id = ? AND offer = 'accepted' AND status = 'ready'",
    )
    .bind(now_ms())
    .bind(&id)
    .execute(&app.db)
    .await?;
    if done.rows_affected() == 0 {
        return if share.offer == Some(Offer::Taken) {
            Ok(Json(json!({ "ok": true })))
        } else {
            Err(over())
        };
    }
    app.hub.changed(&id);
    app.tidy.notify_one();
    app.devices.tell(&device.id);
    app.log(
        Category::Device,
        format!("A computer received files: {}", shares::bytes(share.size)),
    )
    .share(&id)
    .user(Some(&device.user.id))
    .ip(visitor.ip)
    .await;
    Ok(Json(json!({ "ok": true })))
}

/// Offers that nobody will answer any more
pub async fn tidy(app: &App) -> Result<()> {
    app.devices.clean();
    let waiting: Vec<(String, Option<String>, i64)> = sqlx::query_as(
        "SELECT id, device_id, created FROM shares WHERE offer = 'waiting' AND status IN ('uploading', 'ready')",
    )
    .fetch_all(&app.db)
    .await?;
    let gone = |device: &Option<String>| device.as_ref().is_none_or(|id| app.devices.away_for(id) > GONE_AFTER);
    let old: Vec<String> = waiting
        .into_iter()
        .filter(|(_, device, created)| gone(device) || *created < now_ms() - OFFER_FOR)
        .map(|(id, ..)| id)
        .collect();
    for id in &old {
        sqlx::query(
            "UPDATE shares SET offer = 'expired', status = 'revoked', ended = ? WHERE id = ? AND offer = 'waiting'",
        )
        .bind(now_ms())
        .bind(id)
        .execute(&app.db)
        .await?;
        app.hub.end(id);
    }
    if !old.is_empty() {
        let words = format!("{} never answered", count(old.len(), "offer"));
        app.log(Category::Device, words).await;
    }
    Ok(())
}
