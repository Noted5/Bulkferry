//! Rooms where several people add and load files together. What somebody adds at once is a share of its own, so
//! uploads, limits, the virus scan and cleaning up work as everywhere. But it opens only through its room.
//! See `docs/decisions/0030-shared-rooms.md`.

use crate::app::{App, S};
use crate::crypt;
use crate::db;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::settings::{DAY, Uploaders};
use crate::shares::{self, File, New, Share, bytes, hash_share_password, lifetime, smallest};
use crate::users::{Anybody, Role, Scope, User};
use crate::web::{self, In, Visitor, given};
use axum::Json;
use axum::extract::{FromRequest as _, Path, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse as _, Response};
use bf_core::now_ms;
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

/// In one room, like in one link
const MOST_FILES: i64 = 20_000;
/// So long, a closed room can say that it is over.
pub const REMEMBERED_FOR: i64 = 30 * DAY;
/// Knows a browser without an account again, in every room of this server.
const COOKIE: &str = "bulkferry_guest";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Adders {
    #[default]
    Anyone,
    /// Only people with an account here
    Users,
}

#[derive(Clone, PartialEq, sqlx::FromRow)]
pub struct Room {
    pub id: String,
    pub slug: String,
    pub owner: String,
    pub title: String,
    message: String,
    password: Option<String>,
    adders: Adders,
    max_size: Option<i64>,
    created: i64,
    pub expires: Option<i64>,
    closed: Option<i64>,
}

/// Whoever adds files
pub struct Member {
    pub name: String,
    pub user: Option<String>,
    pub key: Option<Vec<u8>>,
}

/// Somebody who looks into a room
struct Guest<'a> {
    user: Option<&'a User>,
    key: Option<Vec<u8>>,
}

impl<'a> Guest<'a> {
    fn new(user: Option<&'a User>, headers: &HeaderMap) -> Self {
        let key = web::cookie(headers, COOKIE).map(crypt::fingerprint);
        Self { user, key }
    }

    fn added(&self, member_id: Option<&str>, member: Option<&[u8]>) -> bool {
        let same = |user: &User| member_id == Some(user.id.as_str());
        self.user.is_some_and(same) || (member.is_some() && member == self.key.as_deref())
    }
}

/// A file in a room, and who brought it
#[derive(sqlx::FromRow)]
pub struct Entry {
    #[sqlx(flatten)]
    pub file: File,
    pub share_id: String,
    pub brought: i64,
    sender: String,
    member_id: Option<String>,
    member: Option<Vec<u8>>,
}

/// Files that somebody is adding right now
#[derive(sqlx::FromRow)]
struct Coming {
    id: String,
    sender: String,
    size: i64,
    active: i64,
    member_id: Option<String>,
    member: Option<Vec<u8>>,
    files: i64,
    /// In finished parts
    stored: i64,
}

impl Room {
    pub async fn by_slug(app: &App, slug: &str) -> Result<Self> {
        let found: Option<Self> = sqlx::query_as("SELECT * FROM rooms WHERE slug = ?")
            .bind(slug)
            .fetch_optional(&app.db)
            .await?;
        let room = found.ok_or_else(|| {
            Fail::new(
                StatusCode::NOT_FOUND,
                "unknown_link",
                "This link does not exist. Check it for typing mistakes",
            )
        })?;
        room.check_open()?;
        Ok(room)
    }

    /// The files go a moment later. The room ends on time.
    fn check_open(&self) -> Result<()> {
        if self.closed.is_some() || self.expires.is_some_and(|end| end <= now_ms()) {
            return Err(over());
        }
        Ok(())
    }

    async fn own(app: &App, user: &User, id: &str) -> Result<Self> {
        user.may(Scope::Manage)?;
        let found: Option<Self> = sqlx::query_as("SELECT * FROM rooms WHERE id = ? AND (owner = ? OR ?)")
            .bind(id)
            .bind(&user.id)
            .bind(user.is_admin())
            .fetch_optional(&app.db)
            .await?;
        let room = found.ok_or_else(Fail::not_found)?;
        room.check_open()?;
        Ok(room)
    }

    fn is_of(&self, user: Option<&User>, scope: Scope) -> bool {
        user.is_some_and(|user| (user.is_admin() || user.id == self.owner) && user.may(scope).is_ok())
    }

    fn unlocked_by(&self, app: &App) -> Option<String> {
        // The hash is part of it, so a new password locks everybody out.
        self.password
            .as_ref()
            .map(|hash| app.key.sign("room", &format!("{} {hash}", self.id)))
    }

    fn cookie(&self) -> String {
        format!("bulkferry_{}", self.slug)
    }

    fn check_visit(&self, app: &App, user: Option<&User>, headers: &HeaderMap) -> Result<()> {
        let Some(expected) = self.unlocked_by(app).filter(|_| !self.is_of(user, Scope::Read)) else {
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

    fn check_adder(&self, user: Option<&User>) -> Result<()> {
        match user {
            Some(user) => user.may(Scope::Upload),
            None if self.adders == Adders::Anyone => Ok(()),
            None => Err(Fail::new(
                StatusCode::UNAUTHORIZED,
                "users_only",
                "Only people with an account here can add files to this room. Sign in first",
            )),
        }
    }

    pub async fn files(&self, app: &App) -> Result<Vec<Entry>> {
        let sql = format!(
            "SELECT {}, s.id AS share_id, s.ready AS brought, s.sender, s.member_id, s.member
             FROM files JOIN shares s ON s.id = files.share_id
             WHERE s.room_id = ? AND s.status = 'ready' AND files.replaced IS NULL AND files.crc IS NOT NULL
             ORDER BY s.ready DESC, s.id, files.position",
            shares::FILE
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&self.id)
            .fetch_all(&app.db)
            .await?)
    }

    async fn coming(&self, app: &App) -> Result<Vec<Coming>> {
        Ok(sqlx::query_as(
            "SELECT s.id, s.sender, s.size, s.active, s.member_id, s.member,
                    (SELECT count(*) FROM files WHERE share_id = s.id) AS files,
                    (SELECT coalesce(sum(p.size), 0) FROM parts p JOIN files f ON f.id = p.file_id WHERE f.share_id = s.id) AS stored
             FROM shares s WHERE s.room_id = ? AND s.status = 'uploading' ORDER BY s.created",
        )
        .bind(&self.id)
        .fetch_all(&app.db)
        .await?)
    }

    /// Changes whenever the list of files does. Cheap, because everybody in the room asks for it all the time.
    async fn state(&self, app: &App) -> Result<(i64, i64, i64, i64)> {
        Ok(sqlx::query_as(
            "SELECT count(*), coalesce(sum(f.rowid), 0), count(*) FILTER (WHERE f.scan = 'waiting'),
                    count(*) FILTER (WHERE f.quarantine IS NOT NULL)
             FROM files f JOIN shares s ON s.id = f.share_id
             WHERE s.room_id = ? AND s.status = 'ready' AND f.replaced IS NULL AND f.crc IS NOT NULL",
        )
        .bind(&self.id)
        .fetch_one(&app.db)
        .await?)
    }

    /// Files and bytes, also those that are on their way
    async fn filled(&self, app: &App) -> Result<(i64, i64)> {
        Ok(sqlx::query_as(
            "SELECT (SELECT count(*) FROM files f JOIN shares s ON s.id = f.share_id WHERE s.room_id = ?1 AND s.status IN ('uploading', 'ready')),
                    (SELECT coalesce(sum(size), 0) FROM shares WHERE room_id = ?1 AND status IN ('uploading', 'ready'))",
        )
        .bind(&self.id)
        .fetch_one(&app.db)
        .await?)
    }

    /// The whole room may be as large as one link.
    fn most(&self, app: &App, owner: &User) -> Option<i64> {
        smallest(
            self.max_size,
            smallest(owner.share_limit, app.settings().max_share_size),
        )
    }

    /// Only while `app.reserving` is locked, so that two people cannot take the same room.
    pub async fn check_room(&self, app: &App, owner: Option<&User>, files: usize, size: i64) -> Result<()> {
        // It may have been closed in the meantime.
        Self::by_slug(app, &self.slug).await?;
        let (there, filled) = self.filled(app).await?;
        if there + files as i64 > MOST_FILES {
            return Err(Fail::conflict(
                "room_full",
                format!("A room holds at most {MOST_FILES} files"),
            ));
        }
        let most = owner.and_then(|owner| self.most(app, owner));
        if let Some(most) = most.filter(|most| filled.saturating_add(size) > *most) {
            let left = (most - filled).max(0);
            let message = format!("This room has space for {} more", bytes(left));
            return Err(Fail::new(StatusCode::PAYLOAD_TOO_LARGE, "room_full", message).with("limit", left));
        }
        Ok(())
    }
}

/// Everybody who looks into the room of this share hears that something has changed.
pub fn changed(app: &App, share: &Share) {
    if let Some(room) = &share.room_id {
        app.hub.changed(room);
    }
}

/// A file that lies in this room, for somebody who may look into it
pub async fn open(app: &App, slug: &str, file: &str, user: Option<&User>, headers: &HeaderMap) -> Result<Share> {
    let room = Room::by_slug(app, slug).await?;
    room.check_visit(app, user, headers)?;
    let share: Option<Share> = sqlx::query_as(
        "SELECT s.* FROM shares s JOIN files f ON f.share_id = s.id WHERE f.id = ? AND s.room_id = ? AND s.status = 'ready'",
    )
    .bind(file)
    .bind(&room.id)
    .fetch_optional(&app.db)
    .await?;
    share.ok_or_else(Fail::not_found)
}

/// Everything in the room, each file under a name of its own
pub async fn open_all(app: &App, slug: &str, user: Option<&User>, headers: &HeaderMap) -> Result<(Room, Vec<Entry>)> {
    let room = Room::by_slug(app, slug).await?;
    room.check_visit(app, user, headers)?;
    let files = room.files(app).await?;
    Ok((room, named(files)))
}

/// Several people bring an `IMG_0001.jpg`. Some systems also take `a` and `A` for the same.
fn named(mut files: Vec<Entry>) -> Vec<Entry> {
    let mut taken = HashSet::new();
    for Entry { file, .. } in &mut files {
        let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
        let (start, ending) = match name.rfind('.') {
            Some(at) if at > 0 => name.split_at(at),
            _ => (name, ""),
        };
        let folder = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let path = (1..)
            .map(|n| match n {
                1 => file.path.clone(),
                n => format!("{folder}{start} ({n}){ending}"),
            })
            .find(|path| !taken.contains(&path.to_lowercase()))
            .expect("there is always another number");
        taken.insert(path.to_lowercase());
        file.path = path;
    }
    files
}

fn coming(app: &App, all: &[Coming], guest: &Guest<'_>) -> Value {
    all.iter()
        .map(|one| {
            let writing: u64 = app.hub.progress(&one.id).0.values().sum();
            json!({
                "id": one.id, "by": one.sender, "account": one.member_id.is_some(), "files": one.files, "size": one.size,
                "received": (one.stored + writing as i64).min(one.size),
                "stalled": now_ms() - one.active > shares::STALLED_AFTER && !app.hub.is_writing(&one.id),
                "mine": guest.added(one.member_id.as_deref(), one.member.as_deref()),
            })
        })
        .collect()
}

/// What everybody in the room sees
async fn view(app: &App, room: &Room, guest: &Guest<'_>) -> Result<Value> {
    let owner = owner(app, room).await?;
    let files = room.files(app).await?;
    let (_, filled) = room.filled(app).await?;
    let size: i64 = files.iter().map(|one| one.file.size).sum();
    let list: Vec<Value> = files
        .iter()
        .map(|one| {
            let file = &one.file;
            let mut entry = json!({
                "id": file.id, "path": file.path, "size": file.size, "modified": file.modified,
                "by": one.sender, "account": one.member_id.is_some(), "added": one.brought,
                "mine": guest.added(one.member_id.as_deref(), one.member.as_deref()),
            });
            if file.scanning {
                entry["scanning"] = true.into();
            }
            if file.quarantine.is_some() {
                entry["held_back"] = true.into();
            } else {
                entry["thumb"] = file.thumb.into();
                entry["view"] = crate::downloads::viewer(&file.path).map(|(viewer, _)| viewer).into();
            }
            entry
        })
        .collect();
    Ok(json!({
        "status": "open", "title": room.title, "message": room.message, "owner": owner.name, "created": room.created,
        "expires": room.expires, "size": size, "files": list,
        "left": room.most(app, &owner).map(|most| (most - filled).max(0)),
        "may_add": room.check_adder(guest.user).is_ok(),
        "own": room.is_of(guest.user, Scope::Manage),
        "adding": coming(app, &room.coming(app).await?, guest),
    }))
}

/// Without an active account, nobody answers for the room.
async fn owner(app: &App, room: &Room) -> Result<User> {
    User::owner(app, &room.owner).await.map_err(|_| over())
}

fn over() -> Fail {
    let message = "This room is closed, and its files are deleted";
    Fail::new(StatusCode::GONE, "room_over", message)
}

pub async fn show(app: S, Anybody(user): Anybody, Path(slug): Path<String>, headers: HeaderMap) -> Result<Json<Value>> {
    let room = Room::by_slug(&app, &slug).await?;
    if room.check_visit(&app, user.as_ref(), &headers).is_err() {
        return Ok(Json(json!({ "status": "locked" })));
    }
    view(&app, &room, &Guest::new(user.as_ref(), &headers)).await.map(Json)
}

/// For the card of the link in chats. Nothing if it is protected.
pub async fn card(app: &App, slug: &str) -> Result<Option<(String, String)>> {
    let room = Room::by_slug(app, slug).await?;
    if room.password.is_some() {
        return Ok(None);
    }
    Ok(Some((owner(app, &room).await?.name, room.title)))
}

/// What is in the room, as it changes. The long list comes only when it is another one, so that a large upload does
/// not send it to everybody every second.
pub async fn events(
    app: S,
    Anybody(user): Anybody,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>> {
    let room = Room::by_slug(&app, &slug).await?;
    room.check_visit(&app, user.as_ref(), &headers)?;
    let news = app.hub.watch(&room.id);
    let visit = Arc::new((user, headers));
    let stop = app.stop.clone();
    let app = app.0;
    let start = (news, None, Value::Null, false);
    let stream = futures_util::stream::unfold(start, move |(mut news, mut last, mut adding, over)| {
        let (app, slug, stop, visit) = (app.clone(), slug.clone(), stop.clone(), visit.clone());
        async move {
            let (user, headers) = &*visit;
            let guest = Guest::new(user.as_ref(), headers);
            loop {
                if over {
                    return None;
                }
                if last.is_some() {
                    let busy = adding.as_array().is_some_and(|all| !all.is_empty());
                    let next = async {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        // The slow tick notices an upload that went quiet.
                        let wait = Duration::from_millis(if busy { 700 } else { 15_000 });
                        _ = tokio::time::timeout(wait, news.changed()).await;
                    };
                    tokio::select! { () = stop.cancelled() => return None, () = next => {} }
                }
                news.mark_unchanged();
                let room = match Room::by_slug(&app, &slug).await {
                    // It may have got another password in the meantime.
                    Ok(room) => room.check_visit(&app, user.as_ref(), headers).map(|()| room),
                    Err(fail) => Err(fail),
                };
                let room = match room {
                    Ok(room) => room,
                    Err(fail) => {
                        let data = json!({ "code": fail.code, "message": fail.message }).to_string();
                        let event = SseEvent::default().event("over").data(data);
                        return Some((Ok(event), (news, last, adding, true)));
                    }
                };
                let state = room.state(&app).await.ok()?;
                let now = coming(&app, &room.coming(&app).await.ok()?, &guest);
                let event = if last.as_ref() != Some(&(room.clone(), state)) {
                    let view = view(&app, &room, &guest).await.ok()?;
                    last = Some((room, state));
                    SseEvent::default().event("room").data(view.to_string())
                } else if now != adding {
                    SseEvent::default().event("adding").data(now.to_string())
                } else {
                    continue;
                };
                adding = now;
                return Some((Ok(event), (news, last, adding, false)));
            }
        }
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlock {
    password: String,
}

pub async fn unlock(app: S, visitor: Visitor, Path(slug): Path<String>, In(unlock): In<Unlock>) -> Result<Response> {
    let room = Room::by_slug(&app, &slug).await?;
    let Some(value) = room.unlocked_by(&app) else {
        return Ok(Json(json!({ "ok": true })).into_response());
    };
    let who = format!("{} {}", limit::who(visitor.ip), room.id);
    app.limits.count(limit::SHARE, &who)?;
    app.limits.count(limit::SHARE_TOTAL, &room.id)?;
    if !crypt::check_password(&unlock.password, room.password.as_deref()).await {
        app.log(Category::Share, "Wrong password for a room")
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
    app.limits.give_back(limit::SHARE_TOTAL, &room.id);
    let cookie = web::set_cookie(&visitor, &room.cookie(), &value, 24 * 3600);
    Ok((cookie, Json(json!({ "ok": true }))).into_response())
}

/// Reserves the place for files that somebody adds.
pub async fn add(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    Path(slug): Path<String>,
    headers: HeaderMap,
    asked: axum::extract::Request,
) -> Result<Response> {
    let ready = async {
        let room = Room::by_slug(&app, &slug).await?;
        room.check_visit(&app, user.as_ref(), &headers)?;
        room.check_adder(user.as_ref())?;
        match &user {
            Some(user) => app.limits.count(limit::NEW_SHARE, &user.id)?,
            None => app.limits.count(limit::NEW_SHARE_ANYONE, &limit::who(visitor.ip))?,
        }
        let owner = owner(&app, &room).await?;
        Ok((room, owner))
    };
    // Decided before the list of files is read, which can be long.
    let (room, owner) = match ready.await {
        Ok(ready) => ready,
        Err(fail) => return crate::uploads::refuse(fail, asked.into_body()).await,
    };
    let In(new) = In::<New>::from_request(asked, &app).await?;
    let mut fresh = None;
    let member = match &user {
        // Nobody can take the name of an account.
        Some(user) => Member {
            name: user.name.clone(),
            user: Some(user.id.clone()),
            key: None,
        },
        None => {
            let name = web::line(new.sender(), 60);
            if name.is_empty() {
                return Err(Fail::invalid(
                    "Enter your name, so that the others know who the files are from",
                ));
            }
            let known = web::cookie(&headers, COOKIE).filter(|key| key.starts_with("bsg_") && key.len() > 20);
            let key = known.map(str::to_owned).unwrap_or_else(|| {
                let key = crypt::token("bsg_");
                fresh = Some(web::set_cookie(&visitor, COOKIE, &key, 400 * 24 * 3600));
                key
            });
            Member {
                name,
                user: None,
                key: Some(crypt::fingerprint(&key)),
            }
        }
    };
    let to = shares::To::Room(&room, &member);
    let answer = shares::reserve(&app, &visitor, Some(&owner), new.without_target(), to).await?;
    app.hub.changed(&room.id);
    let answer = (StatusCode::CREATED, Json(answer));
    Ok(match fresh {
        Some(cookie) => (cookie, answer).into_response(),
        None => answer.into_response(),
    })
}

/// Everybody can take back their own files, and the owner of the room any file. It is gone for good.
pub async fn remove_file(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let room = Room::by_slug(&app, &slug).await?;
    room.check_visit(&app, user.as_ref(), &headers)?;
    let guest = Guest::new(user.as_ref(), &headers);
    let own = room.is_of(user.as_ref(), Scope::Manage);
    let files = room.files(&app).await?;
    let found = files.iter().find(|one| one.file.id == id).ok_or_else(Fail::not_found)?;
    if !own && !guest.added(found.member_id.as_deref(), found.member.as_deref()) {
        return Err(Fail::forbidden(
            "Only the person who added this file, or the owner of the room, can delete it",
        ));
    }
    let share = &found.share_id;
    app.hub.cut(share);
    crate::edit::delete_file(&app, share, &id).await?;
    // The last one takes the empty share with it.
    sqlx::query(
        "UPDATE shares SET status = 'revoked', ended = ?1 WHERE id = ?2 AND status = 'ready'
         AND NOT EXISTS (SELECT 1 FROM files WHERE share_id = ?2)",
    )
    .bind(now_ms())
    .bind(share)
    .execute(&app.db)
    .await?;
    app.tidy.notify_one();
    app.hub.changed(&room.id);
    app.log(Category::Share, "A file was deleted from a room")
        .share(share)
        .user(user.as_ref().map(|user| user.id.as_str()))
        .ip(visitor.ip)
        .await;
    if let Some(user) = user.as_ref().filter(|user| own && user.id != room.owner) {
        app.audit(user, &visitor, "room.delete_file", &room.id, "").await?;
    }
    Ok(Json(json!({ "ok": true })))
}

// For the owner

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    title: Option<String>,
    message: Option<String>,
    #[serde(default, deserialize_with = "given")]
    password: Option<Option<String>>,
    adders: Option<Adders>,
    #[serde(default, deserialize_with = "given")]
    max_size: Option<Option<i64>>,
    /// Milliseconds from now. `null`: no end
    #[serde(default, deserialize_with = "given")]
    lifetime: Option<Option<i64>>,
}

impl Wish {
    fn title(&self) -> Result<Option<String>> {
        let title = self.title.as_ref().map(|title| web::line(title, 200));
        if title.as_ref().is_some_and(String::is_empty) {
            return Err(Fail::invalid("Give the room a name"));
        }
        if self.max_size.flatten().is_some_and(|size| size < 1) {
            return Err(Fail::invalid("A limit must be larger than zero"));
        }
        Ok(title)
    }
}

pub async fn create(app: S, user: User, visitor: Visitor, In(wish): In<Wish>) -> Result<(StatusCode, Json<Value>)> {
    user.may(Scope::Manage)?;
    user.may(Scope::Upload)?;
    if app.settings().uploaders == Uploaders::Admin && user.role != Role::Admin {
        return Err(Fail::forbidden("Only admins can upload to this server"));
    }
    app.limits.count(limit::NEW_SHARE, &user.id)?;
    let title = wish.title()?.ok_or_else(|| Fail::invalid("Give the room a name"))?;
    let time = lifetime(&app, Some(&user), wish.lifetime)?;
    let password = hash_share_password(wish.password.as_ref().and_then(Option::as_deref)).await?;
    let (id, slug, now) = (crypt::id(), crypt::id(), now_ms());
    sqlx::query(
        "INSERT INTO rooms (id, slug, owner, title, message, password, adders, max_size, created, expires)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&slug)
    .bind(&user.id)
    .bind(title)
    .bind(shares::message(wish.message.as_deref().unwrap_or_default()))
    .bind(password)
    .bind(wish.adders.unwrap_or_default())
    .bind(wish.max_size.flatten())
    .bind(now)
    .bind(time.map(|time| now + time))
    .execute(&app.db)
    .await?;
    app.log(Category::Share, "A shared room was made")
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    let url = format!("{}/room/{slug}", app.base(&visitor));
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "url": url }))))
}

#[derive(Deserialize)]
pub struct Whose {
    /// Admins only: the rooms of everybody
    #[serde(default)]
    all: bool,
}

#[derive(sqlx::FromRow)]
struct Listed {
    #[sqlx(flatten)]
    room: Room,
    owner_name: String,
    files: i64,
    size: i64,
    people: i64,
}

pub async fn list(app: S, user: User, visitor: Visitor, Query(whose): Query<Whose>) -> Result<Json<Value>> {
    user.may(Scope::Read)?;
    if whose.all && !user.is_admin() {
        return Err(Fail::forbidden("Only an admin can see the rooms of others"));
    }
    let rooms: Vec<Listed> = sqlx::query_as(
        "SELECT r.*, u.name AS owner_name,
                (SELECT count(*) FROM files f JOIN shares s ON s.id = f.share_id WHERE s.room_id = r.id AND s.status = 'ready') AS files,
                (SELECT coalesce(sum(size), 0) FROM shares WHERE room_id = r.id AND status IN ('uploading', 'ready')) AS size,
                (SELECT count(DISTINCT coalesce(member_id, hex(member))) FROM shares WHERE room_id = r.id AND status = 'ready') AS people
         FROM rooms r JOIN users u ON u.id = r.owner
         WHERE (?1 OR r.owner = ?2) AND r.closed IS NULL AND (r.expires IS NULL OR r.expires > ?3) ORDER BY r.created DESC",
    )
    .bind(whose.all)
    .bind(&user.id)
    .bind(now_ms())
    .fetch_all(&app.db)
    .await?;
    let base = app.base(&visitor);
    let rooms: Vec<Value> = rooms
        .iter()
        .map(|one| {
            let room = &one.room;
            json!({
                "id": room.id, "url": format!("{base}/room/{}", room.slug), "title": room.title, "message": room.message,
                "created": room.created, "expires": room.expires, "password": room.password.is_some(),
                "adders": room.adders, "max_size": room.max_size, "files": one.files, "size": one.size,
                "people": one.people, "owner": one.owner_name,
            })
        })
        .collect();
    Ok(Json(json!({ "rooms": rooms })))
}

pub async fn change(
    app: S,
    user: User,
    visitor: Visitor,
    Path(id): Path<String>,
    In(wish): In<Wish>,
) -> Result<Json<Value>> {
    let room = Room::own(&app, &user, &id).await?;
    let title = wish.title()?;
    let time = match wish.lifetime {
        Some(wish) => Some(lifetime(&app, Some(&user), Some(wish))?),
        None => None,
    };
    let password = match &wish.password {
        Some(password) => Some(hash_share_password(password.as_deref()).await?),
        None => None,
    };
    let mut tx = db::write(&app.db).await?;
    sqlx::query("UPDATE rooms SET title = coalesce(?, title), message = coalesce(?, message), adders = coalesce(?, adders) WHERE id = ?")
        .bind(title)
        .bind(wish.message.as_deref().map(shares::message))
        .bind(wish.adders)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if let Some(size) = wish.max_size {
        sqlx::query("UPDATE rooms SET max_size = ? WHERE id = ?")
            .bind(size)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(time) = time {
        sqlx::query("UPDATE rooms SET expires = ?, far = 0 WHERE id = ?")
            .bind(time.map(|time| now_ms() + time))
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(hash) = password {
        sqlx::query("UPDATE rooms SET password = ? WHERE id = ?")
            .bind(hash)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    app.hub.changed(&id);
    noted(&app, &user, &visitor, &room, "room.change", "A shared room was changed").await?;
    Ok(Json(json!({ "ok": true })))
}

async fn noted(app: &App, user: &User, visitor: &Visitor, room: &Room, action: &str, message: &str) -> Result<()> {
    app.log(Category::Share, message)
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    if room.owner != user.id {
        app.audit(user, visitor, action, &room.id, message).await?;
    }
    Ok(())
}

/// Ends the room for everybody. Its files go at once.
pub async fn close(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    let room = Room::own(&app, &user, &id).await?;
    sqlx::query("UPDATE rooms SET closed = ? WHERE id = ?")
        .bind(now_ms())
        .bind(&id)
        .execute(&app.db)
        .await?;
    empty(&app, &id, "revoked").await?;
    app.tidy.notify_one();
    noted(&app, &user, &visitor, &room, "room.close", "A shared room was closed").await?;
    Ok(Json(json!({ "ok": true })))
}

/// The room is over, so everything in it is too. Uploads and downloads stop.
async fn empty(app: &App, room: &str, status: &str) -> Result<()> {
    let shares: Vec<String> = sqlx::query_scalar(
        "UPDATE shares SET status = ?1, ended = ?2 WHERE room_id = ?3 AND status IN ('uploading', 'ready') RETURNING id",
    )
    .bind(status)
    .bind(now_ms())
    .bind(room)
    .fetch_all(&app.db)
    .await?;
    shares.iter().for_each(|share| app.hub.end(share));
    app.hub.end(room);
    Ok(())
}

/// Ends rooms on time. Part of the regular cleaning, before the files of old shares are deleted.
pub async fn tidy(app: &App, now: i64) -> Result<()> {
    let over: Vec<String> =
        sqlx::query_scalar("UPDATE rooms SET closed = ?1 WHERE closed IS NULL AND expires <= ?1 RETURNING id")
            .bind(now)
            .fetch_all(&app.db)
            .await?;
    for _ in &over {
        app.log(Category::Share, "A shared room has ended").await;
    }
    // Also those where a crash came between closing and emptying, or whose owner is gone.
    let left: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT room_id FROM shares WHERE room_id IS NOT NULL AND status IN ('uploading', 'ready')
         AND room_id NOT IN (SELECT id FROM rooms WHERE closed IS NULL)",
    )
    .fetch_all(&app.db)
    .await?;
    for id in over.iter().chain(&left) {
        empty(app, id, "expired").await?;
    }
    sqlx::query("DELETE FROM rooms WHERE closed < ?")
        .bind(now - REMEMBERED_FOR)
        .execute(&app.db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_in_the_zip_has_a_name_of_its_own() {
        let entry = |path: &str| Entry {
            file: File {
                path: path.into(),
                ..File::default()
            },
            share_id: String::new(),
            brought: 0,
            sender: String::new(),
            member_id: None,
            member: None,
        };
        let paths = [
            "a.jpg",
            "A.JPG",
            "a (2).jpg",
            "trip/a.jpg",
            "trip/a.jpg",
            ".env",
            ".env",
            "x",
            "x",
        ];
        let named = named(paths.iter().map(|path| entry(path)).collect());
        let names: Vec<&str> = named.iter().map(|one| one.file.path.as_str()).collect();
        assert_eq!(
            names,
            [
                "a.jpg",
                "A (2).JPG",
                "a (2) (2).jpg",
                "trip/a.jpg",
                "trip/a (2).jpg",
                ".env",
                ".env (2)",
                "x",
                "x (2)"
            ]
        );
    }
}
