//! Shares: reserve, show, change, withdraw.

use crate::app::{App, S};
use crate::channels::Event;
use crate::crypt;
use crate::db;
use crate::devices::{self, Offer};
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::rooms::{Member, Room};
use crate::settings::{self, Accent, DAY, LONGEST, Uploaders};
use crate::storage::{self, At, Home};
use crate::uploads::PART_UNIT;
use crate::users::{Anybody, Role, Scope, User};
use crate::visit::{self, Audience};
use crate::web::{self, In, Visitor, given};
use axum::Json;
use axum::extract::{FromRequestParts, Path, Query};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse as _, Response};
use bf_core::filename::SafePath;
use bf_core::now_ms;
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

const MOST_FILES: usize = 20_000;
/// An upload without a sign of life for this long is shown as interrupted.
pub const STALLED_AFTER: i64 = 60_000;
const SHORTEST: i64 = 60_000;
/// Longer lists come with the first and the last event only.
const FILES_IN_EVENTS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Status {
    Uploading,
    Ready,
    Expired,
    Revoked,
    Failed,
}

#[derive(Clone, sqlx::FromRow)]
pub struct Share {
    pub id: String,
    pub slug: String,
    pub owner: Option<String>,
    pub status: Status,
    pub title: String,
    pub message: String,
    pub sender: String,
    pub password: Option<String>,
    pub as_zip: bool,
    pub size: i64,
    pub upload_token: Option<Vec<u8>>,
    pub created: i64,
    pub active: i64,
    pub lifetime: Option<i64>,
    pub ready: Option<i64>,
    pub expires: Option<i64>,
    pub downloads: i64,
    pub request_id: Option<String>,
    pub card: bool,
    pub purge: Option<i64>,
    pub device_id: Option<String>,
    /// Set if this is no link, but goes to one computer
    pub offer: Option<Offer>,
    pub near: bool,
    /// Visitors see the files from then on.
    pub opens: Option<i64>,
    pub audience: Audience,
    pub accent: Option<Accent>,
    pub accent_color: Option<String>,
    /// Changes with the picture
    pub background: Option<i64>,
    /// It goes on to this computer by itself.
    pub deliver: Option<String>,
    /// Only the link has the key.
    pub encrypted: bool,
    /// It is no link, but what somebody added to this room.
    pub room_id: Option<String>,
}

/// The columns of a file. Until the scanner has looked at it, nobody gets it.
pub const FILE: &str = "files.id, files.path, files.size, files.modified, files.crc, files.downloads, files.scan,
    coalesce(files.scan = 'waiting', 0) AS scanning,
    CASE WHEN files.scan = 'waiting' THEN 'It is being checked for viruses' ELSE files.quarantine END AS quarantine,
    files.thumb, files.replaced, files.place, files.folder, files.object,
    CASE WHEN files.crc IS NOT NULL THEN files.size
         ELSE coalesce((SELECT sum(size) FROM parts WHERE file_id = files.id), 0) END AS stored";

#[derive(Clone, Default, sqlx::FromRow)]
pub struct File {
    pub id: String,
    pub path: String,
    pub size: i64,
    pub modified: Option<i64>,
    pub crc: Option<i64>,
    pub downloads: i64,
    /// Why nobody gets it
    pub quarantine: Option<String>,
    /// It waits for the virus scanner, which is one of the reasons above.
    pub scanning: bool,
    /// What the scanner said
    pub scan: Option<String>,
    pub thumb: bool,
    pub replaced: Option<i64>,
    /// In finished parts
    pub stored: i64,
    #[sqlx(flatten)]
    pub at: At,
    /// Its name in the S3 storage
    pub object: Option<String>,
}

#[derive(Clone, Copy)]
enum Which {
    Current,
    Pending,
    Old,
}

impl Share {
    pub async fn by_id(app: &App, id: &str) -> Result<Self> {
        let share = sqlx::query_as("SELECT * FROM shares WHERE id = ?")
            .bind(id)
            .fetch_optional(&app.db)
            .await?;
        share.ok_or_else(Fail::not_found)
    }

    /// For visitors. A link that is over says so, but nothing about what was in it. What lies in a room is no link:
    /// there is only one way in, and it asks for the password of the room.
    pub async fn by_slug(app: &App, slug: &str) -> Result<Self> {
        let share: Option<Self> =
            sqlx::query_as("SELECT * FROM shares WHERE slug = ? AND offer IS NULL AND room_id IS NULL")
                .bind(slug)
                .fetch_optional(&app.db)
                .await?;
        let share = share.ok_or_else(|| {
            Fail::new(
                StatusCode::NOT_FOUND,
                "unknown_link",
                "This link does not exist. Check it for typing mistakes",
            )
        })?;
        let gone = |code, message| Err(Fail::new(StatusCode::GONE, code, message));
        match share.status {
            Status::Expired => gone("expired", "This link has expired"),
            // The clean-up comes a moment later. The link ends on time.
            Status::Ready if share.expires.is_some_and(|end| end <= now_ms()) => {
                gone("expired", "This link has expired")
            }
            Status::Revoked => gone("revoked", "This link was withdrawn"),
            Status::Failed => gone("failed", "The upload was never finished"),
            Status::Uploading | Status::Ready => Ok(share),
        }
    }

    /// The files of the link as they are now, without old versions and without additions that are still on their way
    pub async fn files(&self, app: &App) -> Result<Vec<File>> {
        self.find(app, None, Which::Current).await
    }

    pub async fn file(&self, app: &App, id: &str) -> Result<File> {
        self.find(app, Some(id), Which::Current)
            .await?
            .pop()
            .ok_or_else(Fail::not_found)
    }

    /// Being added to a link that works already
    pub async fn pending(&self, app: &App) -> Result<Vec<File>> {
        self.find(app, None, Which::Pending).await
    }

    /// Replaced or removed, newest first
    pub async fn old(&self, app: &App) -> Result<Vec<File>> {
        let mut old = self.find(app, None, Which::Old).await?;
        old.sort_by_key(|file| std::cmp::Reverse(file.replaced));
        Ok(old)
    }

    async fn find(&self, app: &App, id: Option<&str>, which: Which) -> Result<Vec<File>> {
        let which = match which {
            // During the first upload, everything belongs to the link.
            Which::Current if self.status == Status::Uploading => "replaced IS NULL",
            Which::Current => "replaced IS NULL AND crc IS NOT NULL",
            Which::Pending => "replaced IS NULL AND crc IS NULL",
            Which::Old => "replaced IS NOT NULL",
        };
        let sql = format!(
            "SELECT {FILE} FROM files WHERE share_id = ?1 AND (?2 IS NULL OR id = ?2) AND {which} ORDER BY position"
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&self.id)
            .bind(id)
            .fetch_all(&app.db)
            .await?)
    }

    fn unlocked_by(&self, app: &App) -> Option<String> {
        // The hash is part of it, so a new password locks everybody out.
        self.password
            .as_ref()
            .map(|hash| app.key.sign("share", &format!("{} {hash}", self.id)))
    }

    pub fn check_unlocked(&self, app: &App, headers: &HeaderMap) -> Result<()> {
        let Some(expected) = self.unlocked_by(app) else {
            return Ok(());
        };
        match web::cookie(headers, &cookie_name(&self.slug)) {
            Some(cookie) if crypt::same(cookie.as_bytes(), expected.as_bytes()) => Ok(()),
            _ => Err(Fail::new(
                StatusCode::UNAUTHORIZED,
                "locked",
                "This link needs a password",
            )),
        }
    }

    /// The owner, an admin, or whoever holds the token of this upload.
    pub fn check_uploader(&self, user: Option<&User>, headers: &HeaderMap) -> Result<()> {
        if let (Some(token), Some(expected)) = (web::bearer(headers), &self.upload_token)
            && crypt::same(&crypt::fingerprint(token), expected)
        {
            return Ok(());
        }
        self.check_owner(user.ok_or_else(Fail::sign_in)?, Scope::Upload)
    }

    /// Files in a room have no password, time or look of their own.
    pub fn check_link(&self) -> Result<()> {
        if self.room_id.is_some() {
            return Err(Fail::conflict(
                "in_room",
                "These files belong to a shared room. Change them there",
            ));
        }
        Ok(())
    }

    /// Nothing is sent to a computer before somebody there says yes.
    pub fn check_accepted(&self) -> Result<()> {
        match self.offer {
            None | Some(Offer::Accepted) => Ok(()),
            _ => Err(Fail::conflict("not_accepted", "Nobody has accepted these files yet")),
        }
    }

    /// Others learn nothing, not even that the share exists.
    pub fn check_owner(&self, user: &User, scope: Scope) -> Result<()> {
        if user.is_admin() || self.owner.as_ref() == Some(&user.id) {
            user.may(scope)
        } else {
            Err(Fail::not_found())
        }
    }
}

fn cookie_name(slug: &str) -> String {
    format!("bulkferry_{slug}")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    files: Vec<NewFile>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    sender: String,
    #[serde(default)]
    anonymous: bool,
    #[serde(default)]
    as_zip: bool,
    #[serde(default = "yes")]
    card: bool,
    password: Option<String>,
    #[serde(default, deserialize_with = "given")]
    lifetime: Option<Option<i64>>,
    /// Send the files to this computer instead of making a link
    device: Option<String>,
    /// Missing or in the past: at once
    opens: Option<i64>,
    #[serde(default)]
    audience: Audience,
    /// The names of those who may open it, with the audience `some`
    #[serde(default)]
    guests: Vec<String>,
    /// Names, title and message, encrypted like the files. Then the files are called 1, 2, 3 and so on.
    sealed: Option<String>,
}

impl New {
    pub fn sender(&self) -> &str {
        &self.sender
    }

    pub fn without_target(self) -> Self {
        Self { device: None, ..self }
    }
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewFile {
    path: String,
    size: i64,
    modified: Option<i64>,
}

pub fn smallest(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    a.into_iter().chain(b).min()
}

/// `None` as a wish means "as usual", `Some(None)` "without an end".
pub fn lifetime(app: &App, user: Option<&User>, wish: Option<Option<i64>>) -> Result<Option<i64>> {
    let settings = app.settings();
    let most = smallest(settings.max_lifetime, user.and_then(|u| u.lifetime_limit));
    let wish = match wish {
        None => return Ok(smallest(settings.default_lifetime, most)),
        Some(wish) => wish,
    };
    if wish.is_some_and(|time| time < SHORTEST) {
        return Err(Fail::invalid("A link has to work for at least one minute"));
    }
    if wish.is_some_and(|time| time > LONGEST) {
        return Err(Fail::invalid(
            "A link can work for at most 100 years, or without an end",
        ));
    }
    match most {
        Some(most) if wish.is_none_or(|time| time > most) => Err(Fail::invalid(format!(
            "On this server, a link can work for at most {}",
            duration(most)
        ))
        .with("max_lifetime", most)),
        _ => Ok(wish),
    }
}

fn duration(ms: i64) -> String {
    let (count, unit) = match ms / 60_000 {
        minutes if minutes >= 2880 => (minutes / 1440, "days"),
        minutes if minutes >= 120 => (minutes / 60, "hours"),
        minutes => (minutes, "minutes"),
    };
    format!("{count} {unit}")
}

pub async fn hash_share_password(password: Option<&str>) -> Result<Option<String>> {
    match password {
        None | Some("") => Ok(None),
        Some(password) if password.chars().count() > 200 => {
            Err(Fail::invalid("The password can have at most 200 characters"))
        }
        Some(password) => Ok(Some(crypt::hash_password(password).await)),
    }
}

/// Somebody who may upload here. Decided before the list of files is read, which can be long.
pub struct Uploader(pub Option<User>);

impl FromRequestParts<Arc<App>> for Uploader {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let Anybody(user) = Anybody::from_request_parts(parts, app).await?;
        let visitor = Visitor::from_request_parts(parts, app).await?;
        match (&user, app.settings().uploaders) {
            (None, Uploaders::Anyone) => app.limits.count(limit::NEW_SHARE_ANYONE, &limit::who(visitor.ip))?,
            (None, _) => return Err(Fail::sign_in()),
            (Some(user), Uploaders::Admin) if user.role != Role::Admin => {
                return Err(Fail::forbidden("Only admins can upload to this server"));
            }
            (Some(user), _) => {
                user.may(Scope::Upload)?;
                app.limits.count(limit::NEW_SHARE, &user.id)?;
            }
        }
        Ok(Self(user))
    }
}

/// Files that somebody wants to send, with safe names
pub struct Wanted {
    pub id: String,
    pub path: String,
    pub size: i64,
    pub modified: Option<i64>,
    pub home: Home,
}

pub fn check_files(app: &App, files: &[NewFile]) -> Result<(Vec<Wanted>, i64)> {
    if files.is_empty() || files.len() > MOST_FILES {
        return Err(Fail::invalid(format!(
            "A link holds 1 to {MOST_FILES} files. Pack more of them into a zip file"
        )));
    }
    let settings = app.settings();
    let mut paths = HashSet::new();
    let mut total: i64 = 0;
    let mut wanted = Vec::with_capacity(files.len());
    for file in files {
        let shown = web::line(&file.path, 200);
        let path = SafePath::parse(&file.path).map_err(|e| Fail::invalid(format!("{shown}: {e}")))?;
        if !settings.allows_type(path.file_name()) {
            return Err(Fail::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "type_not_allowed",
                format!("This server does not accept files like {shown}"),
            ));
        }
        let path = path.parts().join("/");
        total = Some(file.size)
            .filter(|s| *s >= 0)
            .and_then(|s| total.checked_add(s))
            .ok_or_else(|| Fail::invalid("A file size is wrong"))?;
        if !paths.insert(path.clone()) {
            return Err(Fail::invalid(format!("{shown} is there twice")));
        }
        wanted.push(Wanted {
            home: app.home_for(&path),
            id: crypt::id(),
            path,
            size: file.size,
            modified: file.modified,
        });
    }
    Ok((wanted, total))
}

fn too_large(code: &'static str, message: String, limit: i64) -> Fail {
    Fail::new(StatusCode::PAYLOAD_TOO_LARGE, code, message).with("limit", limit)
}

/// `size` of the whole link, `more` for this upload.
pub fn check_size(app: &App, owner: Option<&User>, more: Option<i64>, size: i64) -> Result<()> {
    let own = smallest(owner.and_then(|u| u.share_limit), more);
    match smallest(app.settings().max_share_size, own) {
        Some(limit) if size > limit => Err(too_large(
            "too_large",
            format!("This is too large. One link can hold {}", bytes(limit)),
            limit,
        )),
        _ => Ok(()),
    }
}

/// How large the link is with these files in it. They take the place of others with the same name.
pub async fn size_with(app: &App, share: &Share, new: impl Iterator<Item = (&str, i64)>) -> Result<i64> {
    let new: HashMap<&str, i64> = new.collect();
    let files = share.files(app).await?;
    let kept = files.iter().filter(|old| !new.contains_key(old.path.as_str()));
    Ok(kept.map(|file| file.size).chain(new.values().copied()).sum())
}

/// Only while `app.reserving` is locked, so that the free space is given away only once.
pub async fn check_space(app: &App, owner: Option<&User>, files: impl Iterator<Item = (&str, i64)>) -> Result<()> {
    let mut wanted: HashMap<&str, i64> = HashMap::new();
    for (place, size) in files {
        *wanted.entry(place).or_default() += size;
    }
    let size: i64 = wanted.values().sum();
    let id = owner.map(|u| u.id.as_str());
    let (all, own): (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(size), 0), coalesce(sum(size) FILTER (WHERE owner = ?), 0) FROM shares WHERE deleted IS NULL",
    )
    .bind(id)
    .fetch_one(&app.db)
    .await?;
    if let Some(limit) = owner.and_then(|u| u.storage_limit)
        && own.saturating_add(size) > limit
    {
        let message = format!("The storage is full: {} of {} are used", bytes(own), bytes(limit));
        return Err(too_large("storage_full", message, limit));
    }
    if let Some(limit) = app.settings().storage_limit
        && all.saturating_add(size) > limit
    {
        let message = "The storage of this server is full. Older links have to end first";
        return Err(too_large("storage_full", message.into(), limit));
    }
    let disks = storage::disks(app).await?;
    for disk in &disks {
        // Several folders on one disk share its room.
        let same = |place: &str| disks.iter().any(|one| one.place == place && one.is_with(disk));
        let size: i64 = wanted
            .iter()
            .filter(|(place, _)| same(place))
            .map(|(_, size)| size)
            .sum();
        if size > disk.usable && size > 0 {
            let message = format!("An upload was refused, because {} is almost full", disk.name);
            app.log(Category::Upload, message).warning().user(id).await;
            let room = disk.usable.max(0);
            let message = format!("The server has room for {} more", bytes(room));
            return Err(Fail::new(StatusCode::INSUFFICIENT_STORAGE, "disk_full", message).with("limit", room));
        }
    }
    Ok(())
}

/// Returns what the sender needs to upload them.
pub async fn insert_files(tx: &mut db::Tx, share: &str, first: i64, files: &[Wanted]) -> Result<Vec<Value>> {
    let mut answer = Vec::with_capacity(files.len());
    for (file, position) in files.iter().zip(first..) {
        sqlx::query("INSERT INTO files (id, share_id, position, path, size, modified, place, folder, goal_place, goal_folder) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&file.id)
            .bind(share)
            .bind(position)
            .bind(&file.path)
            .bind(file.size)
            .bind(file.modified)
            .bind(&file.home.at.place)
            .bind(&file.home.at.folder)
            .bind(file.home.goal.as_ref().map(|goal| &goal.place))
            .bind(file.home.goal.as_ref().map(|goal| &goal.folder))
            .execute(&mut **tx)
            .await?;
        answer.push(json!({ "id": file.id, "path": file.path, "size": file.size }));
    }
    Ok(answer)
}

/// Tells the sender where it is worth to compare before sending.
pub async fn mark_known(app: &App, owner: &str, files: &[Wanted], answer: &mut [Value]) -> Result<()> {
    let known = crate::twins::known(app, owner, files.iter().map(|file| file.size)).await?;
    for (file, entry) in files.iter().zip(answer) {
        if known.contains(&file.size) {
            entry["known"] = true.into();
        }
    }
    if !known.is_empty() {
        // The comparing starts now, so the answer is ready sooner.
        app.work.notify_waiters();
    }
    Ok(())
}

pub async fn create(
    app: S,
    Uploader(user): Uploader,
    visitor: Visitor,
    In(new): In<New>,
) -> Result<(StatusCode, Json<Value>)> {
    if let Some(device) = &new.device {
        devices::check_target(&app, user.as_ref().ok_or_else(Fail::sign_in)?, device).await?;
    }
    let device = new.device.clone();
    let answer = reserve(&app, &visitor, user.as_ref(), new, To::Link).await?;
    if let Some(device) = &device {
        app.devices.tell(device);
    }
    Ok((StatusCode::CREATED, Json(answer)))
}

/// Where new files go. With a request or a room, somebody else sends them to its owner.
pub enum To<'a> {
    /// Or to a computer
    Link,
    Request(&'a crate::requests::Request),
    Room(&'a Room, &'a Member),
}

/// Who may upload was decided before.
pub async fn reserve(app: &App, visitor: &Visitor, owner: Option<&User>, new: New, to: To<'_>) -> Result<Value> {
    let (request, room) = match &to {
        To::Link => (None, None),
        To::Request(request) => (Some(*request), None),
        To::Room(room, member) => (None, Some((*room, *member))),
    };
    let named = web::line(&new.sender, 60);
    let sender = match owner {
        _ if room.is_some() => room.map(|(_, member)| member.name.clone()).unwrap_or_default(),
        // Somebody decides by this name whether to accept, so nobody can choose another one.
        Some(user) if new.device.is_some() => user.name.clone(),
        _ if new.anonymous => "Anonymous".into(),
        _ if !named.is_empty() => named,
        Some(user) if request.is_none() => user.name.clone(),
        _ => "Anonymous".into(),
    };
    if sender == "Anonymous" && room.is_none() && !app.settings().anonymous {
        let message = "This server does not allow anonymous uploads. Add your name";
        return Err(Fail::forbidden(message));
    }
    if let Some(sealed) = &new.sealed {
        if new.device.is_some() || request.is_some() || room.is_some() {
            return Err(Fail::invalid("Only a link can be encrypted"));
        }
        let paths: Vec<&str> = new.files.iter().map(|file| file.path.as_str()).collect();
        let base = app.base(visitor);
        crate::sealed::check(app, &base, sealed, &[&new.title, &new.message], &paths)?;
    }
    let (mut files, size) = check_files(app, &new.files)?;
    if new.device.is_some() {
        // They are gone again as soon as the computer has them.
        files.iter_mut().for_each(|file| file.home.goal = None);
    }
    check_size(app, owner, request.and_then(|r| r.max_size), size)?;
    let is_link = request.is_none() && room.is_none() && new.device.is_none();
    let audience = if is_link { new.audience } else { Audience::Anyone };
    if audience != Audience::Anyone && owner.is_none() {
        return Err(Fail::sign_in());
    }
    let guests = visit::find_guests(app, audience, &new.guests).await?;
    let opens = visit::opening(app, owner, new.opens.filter(|_| is_link))?;
    let (title, lifetime, password) = match request {
        Some(request) => (request.title.clone(), request.keep, None),
        // They end together with the room.
        None if room.is_some() => (String::new(), None, None),
        // Long enough for a computer that loses its connection
        None if new.device.is_some() => (String::new(), Some(DAY), None),
        None => {
            let password = hash_share_password(new.password.as_deref()).await?;
            (
                web::line(&new.title, 200),
                lifetime(app, owner, new.lifetime)?,
                password,
            )
        }
    };

    let _turn = app.reserving.lock().await;
    check_space(
        app,
        owner,
        files.iter().map(|file| (file.home.at.place.as_str(), file.size)),
    )
    .await?;
    if let Some(request) = request {
        request.check_open(app).await?;
    }
    if let Some((room, _)) = room {
        room.check_room(app, owner, files.len(), size).await?;
    }
    let owner = owner.map(|u| u.id.as_str());
    let (id, slug, token, now) = (crypt::id(), crypt::id(), crypt::token("bsu_"), now_ms());
    let mut tx = db::write(&app.db).await?;
    sqlx::query(
        "INSERT INTO shares (id, slug, owner, status, title, message, sender, password, as_zip, card, size, upload_token,
                             created, active, lifetime, request_id, device_id, offer, near, opens, audience, deliver, encrypted,
                             room_id, member_id, member)
         VALUES (?, ?, ?, 'uploading', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&slug)
    .bind(owner)
    .bind(title)
    .bind(message(&new.message))
    .bind(sender)
    .bind(password)
    .bind(new.as_zip && request.is_none() && room.is_none())
    .bind(new.card && request.is_none() && room.is_none())
    .bind(size)
    .bind(crypt::fingerprint(&token))
    .bind(now)
    .bind(now)
    .bind(lifetime)
    .bind(request.map(|r| &r.id))
    .bind(&new.device)
    .bind(new.device.as_ref().map(|_| Offer::Waiting))
    .bind(bf_core::net::is_near(visitor.ip))
    .bind(opens)
    .bind(audience)
    .bind(request.and_then(|r| r.device_id.as_ref()))
    .bind(new.sealed.is_some())
    .bind(room.map(|(room, _)| &room.id))
    .bind(room.and_then(|(_, member)| member.user.as_ref()))
    .bind(room.and_then(|(_, member)| member.key.as_ref()))
    .execute(&mut *tx)
    .await?;
    visit::set_guests(&mut tx, &id, &guests).await?;
    let mut answer = insert_files(&mut tx, &id, 0, &files).await?;
    if let Some(sealed) = &new.sealed {
        crate::sealed::keep(&mut tx, &id, sealed).await?;
    }
    tx.commit().await?;
    // Encrypted again, the same file looks different every time.
    if let Some(owner) = owner
        && is_link
        && new.sealed.is_none()
    {
        mark_known(app, owner, &files, &mut answer).await?;
    }
    let what = if request.is_some() {
        "Somebody is sending files"
    } else if room.is_some() {
        "Somebody is adding files to a room"
    } else if new.device.is_some() {
        "Files were offered to a computer"
    } else {
        "Upload started"
    };
    app.log(
        Category::Upload,
        format!("{what}: {}, {}", count(files.len(), "file"), bytes(size)),
    )
    .share(&id)
    .user(owner)
    .ip(visitor.ip)
    .await;
    let mut body = json!({
        "id": id, "upload_token": token, "lifetime": lifetime,
        "part_unit": PART_UNIT, "max_part_size": crate::uploads::MOST_PER_PART, "files": answer,
    });
    // Strangers get no link to what they sent. It belongs to the owner of the request.
    if is_link {
        body["slug"] = slug.clone().into();
        body["url"] = format!("{}/s/{slug}", app.base(visitor)).into();
    }
    Ok(body)
}

/// Several lines are fine here.
pub fn message(text: &str) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(2000)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn bytes(size: i64) -> String {
    let mut value = size as f64;
    for unit in ["bytes", "KB", "MB", "GB"] {
        if value < 1000.0 {
            return if unit == "bytes" {
                format!("{size} bytes")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1000.0;
    }
    format!("{value:.1} TB")
}

pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// What visitors see, without the files. `received` and `speed` matter only during the upload.
fn outline(app: &App, share: &Share, size: i64, received: i64, speed: u64) -> Value {
    let mut view = json!({
        "status": share.status,
        "title": share.title,
        "message": share.message,
        "sender": share.sender,
        "as_zip": share.as_zip,
        "encrypted": share.encrypted,
        "size": size,
        "created": share.created,
        "ready": share.ready,
        "expires": share.expires,
        "opens": share.opens.filter(|_| share.is_waiting()),
        "look": share.look(),
    });
    if share.status == Status::Uploading {
        if now_ms() - share.active > STALLED_AFTER && !app.hub.is_writing(&share.id) {
            view["status"] = "stalled".into();
        }
        view["received"] = received.into();
        view["speed"] = speed.into();
        // Without a speed there is no honest answer.
        view["seconds_left"] = if speed > 0 {
            (((size - received) as u64).div_ceil(speed)).into()
        } else {
            Value::Null
        };
    }
    view
}

/// How far an upload is. With thousands of files, listing all of them every second would keep the server busy.
async fn progress(app: &App, share: &Share) -> Result<Value> {
    let stored: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum(p.size), 0) FROM files f JOIN parts p ON p.file_id = f.id WHERE f.share_id = ?",
    )
    .bind(&share.id)
    .fetch_one(&app.db)
    .await?;
    let (writing, speed) = app.hub.progress(&share.id);
    let received = stored + writing.values().sum::<u64>() as i64;
    Ok(outline(app, share, share.size, received.min(share.size), speed))
}

/// What visitors see.
pub async fn public(app: &App, share: &Share) -> Result<Value> {
    let files = share.files(app).await?;
    let (writing, speed) = app.hub.progress(&share.id);
    let stored = |file: &File| (file.stored + writing.get(&file.id).copied().unwrap_or(0) as i64).min(file.size);
    let received: i64 = files.iter().map(stored).sum();
    let size: i64 = files.iter().map(|file| file.size).sum();
    let mut view = outline(app, share, size, received, speed);
    if files.iter().any(|file| file.scanning) {
        view["scanning"] = true.into();
    }
    if share.status == Status::Ready && !share.encrypted {
        view["zip_size"] = crate::downloads::zip_size(app, share, &files).into();
    }
    view["files"] = files
        .iter()
        .map(|file| {
            let mut entry = json!({ "id": file.id, "path": file.path, "size": file.size, "modified": file.modified });
            if share.status == Status::Uploading {
                entry["received"] = stored(file).into();
            }
            if file.scanning {
                entry["scanning"] = true.into();
            }
            if file.quarantine.is_some() {
                entry["held_back"] = true.into();
            } else if !share.as_zip {
                entry["thumb"] = file.thumb.into();
                entry["view"] = crate::downloads::viewer(&file.path).map(|(viewer, _)| viewer).into();
            }
            entry
        })
        .collect();
    Ok(view)
}

pub async fn show(app: S, Anybody(user): Anybody, Path(slug): Path<String>, headers: HeaderMap) -> Result<Json<Value>> {
    let share = Share::by_slug(&app, &slug).await?;
    match share.check_visit(&app, user.as_ref(), &headers).await {
        Ok(()) => public(&app, &share).await.map(Json),
        Err(fail) => share.closed_view(&fail).map(Json).ok_or(fail),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlock {
    password: String,
}

pub async fn unlock(app: S, visitor: Visitor, Path(slug): Path<String>, In(unlock): In<Unlock>) -> Result<Response> {
    let share = Share::by_slug(&app, &slug).await?;
    let Some(value) = share.unlocked_by(&app) else {
        return Ok(Json(json!({ "ok": true })).into_response());
    };
    let who = format!("{} {}", limit::who(visitor.ip), share.id);
    app.limits.count(limit::SHARE, &who)?;
    app.limits.count(limit::SHARE_TOTAL, &share.id)?;
    if !crypt::check_password(&unlock.password, share.password.as_deref()).await {
        app.log(Category::Share, "Wrong password for a link")
            .warning()
            .share(&share.id)
            .ip(visitor.ip)
            .await;
        return Err(Fail::new(
            StatusCode::UNAUTHORIZED,
            "wrong_password",
            "The password is wrong",
        ));
    }
    app.limits.forget(limit::SHARE, &who);
    app.limits.give_back(limit::SHARE_TOTAL, &share.id);
    let cookie = web::set_cookie(&visitor, &cookie_name(&slug), &value, 24 * 3600);
    Ok((cookie, Json(json!({ "ok": true }))).into_response())
}

/// Live progress. Ends when the share is ready or gone.
pub async fn events(
    app: S,
    Anybody(user): Anybody,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>> {
    let share = Share::by_slug(&app, &slug).await?;
    share.check_visit(&app, user.as_ref(), &headers).await?;
    let changed = app.hub.watch(&share.id);
    let visit = Arc::new((user, headers));
    let stop = app.stop.clone();
    let app = app.0;
    let start = (changed, Value::Null, false, false);
    let stream = futures_util::stream::unfold(start, move |(mut changed, mut last, mut over, mut many)| {
        let (app, slug, stop, visit) = (app.clone(), slug.clone(), stop.clone(), visit.clone());
        async move {
            let (user, headers) = &*visit;
            loop {
                if over {
                    return None;
                }
                if !last.is_null() {
                    // At most one message a second. The slow tick notices an upload that went quiet.
                    let next = async {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        _ = tokio::time::timeout(Duration::from_secs(10), changed.changed()).await;
                    };
                    tokio::select! { () = stop.cancelled() => return None, () = next => {} }
                }
                changed.mark_unchanged();
                let share = match Share::by_slug(&app, &slug).await {
                    // The owner may have locked it in the meantime.
                    Ok(share) => share.check_visit(&app, user.as_ref(), headers).await.map(|()| share),
                    Err(fail) => Err(fail),
                };
                let (name, view) = match share {
                    Ok(share) => {
                        let ready = share.status == Status::Ready;
                        let view = if many && !ready {
                            progress(&app, &share).await.ok()?
                        } else {
                            public(&app, &share).await.ok()?
                        };
                        // The files still have to go past the virus scanner.
                        over = ready && view["scanning"].is_null();
                        if let Some(files) = view["files"].as_array() {
                            many = files.len() > FILES_IN_EVENTS;
                        }
                        ("share", view)
                    }
                    Err(fail) => {
                        over = true;
                        ("over", json!({ "code": fail.code, "message": fail.message }))
                    }
                };
                if view != last {
                    let event = SseEvent::default().event(name).data(view.to_string());
                    last = view;
                    return Some((Ok(event), (changed, last, over, many)));
                }
            }
        }
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20))))
}

/// What the owner sees.
pub async fn details(app: &App, visitor: &Visitor, share: &Share) -> Result<Value> {
    let mut view = public(app, share).await?;
    view["id"] = share.id.clone().into();
    view["url"] = format!("{}/s/{}", app.base(visitor), share.slug).into();
    view["password"] = share.password.is_some().into();
    view["lifetime"] = share.lifetime.into();
    view["downloads"] = share.downloads.into();
    view["card"] = share.card.into();
    view["purge"] = share.purge.into();
    view["received_files"] = share.request_id.is_some().into();
    view["in_room"] = share.room_id.is_some().into();
    view["audience"] = json!(share.audience);
    view["guests"] = visit::guest_names(app, &share.id).await?.into();
    if share.room_id.is_some() {
        view.as_object_mut().map(|view| view.remove("url"));
    }
    if let Some(offer) = share.offer {
        view["offer"] = json!(offer);
        view.as_object_mut().map(|view| view.remove("url"));
    }
    let pending = share.pending(app).await?;
    if share.status == Status::Ready && !pending.is_empty() {
        view["adding"] = pending
            .iter()
            .map(
                |f| json!({ "id": f.id, "path": f.path, "size": f.size, "modified": f.modified, "received": f.stored }),
            )
            .collect();
    }
    let keep = i64::from(app.settings().version_days) * crate::settings::DAY;
    let old = share.old(app).await?;
    view["old"] = old
        .iter()
        .map(|f| json!({ "id": f.id, "path": f.path, "size": f.size, "until": f.replaced.map(|at| at + keep) }))
        .collect();
    let files = share.files(app).await?;
    for (entry, file) in view["files"].as_array_mut().into_iter().flatten().zip(files) {
        entry["downloads"] = file.downloads.into();
        entry["held_back"] = file.quarantine.into();
        entry["scan"] = file.scan.into();
    }
    Ok(view)
}

/// Also for an upload that goes on after a break: which files, and how much of each is there.
pub async fn show_own(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let share = Share::by_id(&app, &id).await?;
    if share.check_uploader(user.as_ref(), &headers).is_err() {
        share.check_owner(user.as_ref().ok_or_else(Fail::sign_in)?, Scope::Read)?;
    }
    answer(&app, &visitor, user.as_ref(), &share).await
}

/// Whoever sent files to a request learns nothing about the link that the owner got.
async fn answer(app: &App, visitor: &Visitor, user: Option<&User>, share: &Share) -> Result<Json<Value>> {
    let mut view = details(app, visitor, share).await?;
    let of_others = share.request_id.is_some() || share.room_id.is_some();
    if of_others && user.is_none_or(|user| share.check_owner(user, Scope::Read).is_err()) {
        for secret in [
            "url",
            "downloads",
            "expires",
            "lifetime",
            "audience",
            "guests",
            "opens",
            "look",
            "card",
            "password",
            "purge",
            "old",
            "adding",
        ] {
            view.as_object_mut().map(|view| view.remove(secret));
        }
        // From now on, the link belongs to somebody else, who can change what is in it.
        if share.status != Status::Uploading {
            view["files"] = json!([]);
        }
    }
    Ok(Json(view))
}

#[derive(Deserialize)]
pub struct Search {
    #[serde(default)]
    search: String,
    /// For the next page: `created` of the last one
    before: Option<i64>,
    /// Admins only: the shares of everybody
    #[serde(default)]
    all: bool,
    /// Only what came through this link for receiving
    #[serde(default)]
    request: Option<String>,
    /// Together with `all`: only those of one person
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    sort: Sort,
}

/// All but the first are for cleaning up, so they show only what takes room now.
#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Sort {
    #[default]
    Newest,
    Largest,
    Oldest,
    /// Never downloaded, the largest first
    Unused,
}

#[derive(sqlx::FromRow)]
struct Listed {
    #[sqlx(flatten)]
    share: Share,
    owner_name: Option<String>,
    files: i64,
    first: Option<String>,
    /// In finished parts
    stored: i64,
}

/// The database knows only a to z as capital and small letters, so it gets the other ones in every likely way.
fn spellings(typed: &str) -> Vec<String> {
    let typed = typed.trim();
    let mut all = vec![typed.to_lowercase(), typed.to_uppercase(), typed.to_owned()];
    all.iter_mut().for_each(|one| one.make_ascii_lowercase());
    all.retain(|one| !one.is_empty());
    all.dedup();
    all
}

pub async fn list(app: S, user: User, visitor: Visitor, Query(search): Query<Search>) -> Result<Json<Value>> {
    user.may(Scope::Read)?;
    if search.all && !user.is_admin() {
        return Err(Fail::forbidden("Only an admin can see the links of others"));
    }
    let (only, order) = match search.sort {
        Sort::Newest => ("", "s.created DESC"),
        Sort::Largest => ("AND s.status = 'ready'", "s.size DESC, s.id"),
        Sort::Oldest => ("AND s.status = 'ready'", "s.created, s.id"),
        Sort::Unused => ("AND s.status = 'ready' AND s.downloads = 0", "s.size DESC, s.id"),
    };
    let sql = format!(
        "SELECT s.*, u.name AS owner_name, (SELECT count(*) FROM files WHERE share_id = s.id AND replaced IS NULL) AS files,
                (SELECT path FROM files WHERE share_id = s.id AND replaced IS NULL ORDER BY position LIMIT 1) AS first,
                CASE s.status WHEN 'uploading' THEN (SELECT coalesce(sum(p.size), 0) FROM parts p JOIN files f ON f.id = p.file_id WHERE f.share_id = s.id) ELSE s.size END AS stored
         FROM shares s LEFT JOIN users u ON u.id = s.owner
         WHERE (?1 OR s.owner = ?2) AND s.deleted IS NULL AND s.offer IS NULL AND s.room_id IS NULL AND (s.status <> 'revoked' OR s.purge IS NOT NULL) AND s.created < ?3
           AND (?4 = '[]' OR EXISTS (SELECT 1 FROM json_each(?4) WHERE instr(lower(s.title), value) OR instr(s.slug, value)
                OR EXISTS (SELECT 1 FROM files WHERE share_id = s.id AND instr(lower(path), value))))
           AND (?5 IS NULL OR s.request_id = ?5) AND (?6 IS NULL OR s.owner = ?6) {only}
         ORDER BY {order} LIMIT 100"
    );
    let shares: Vec<Listed> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(search.all)
        .bind(&user.id)
        .bind(search.before.unwrap_or(i64::MAX))
        .bind(json!(spellings(&search.search)).to_string())
        .bind(&search.request)
        .bind(&search.owner)
        .fetch_all(&app.db)
        .await?;
    let base = app.base(&visitor);
    let shares: Vec<Value> = shares
        .into_iter()
        .map(|Listed { share, owner_name, files, first, stored }| {
            let writing: u64 = app.hub.progress(&share.id).0.values().sum();
            json!({
                "received": (stored + writing as i64).min(share.size),
                "id": share.id, "url": format!("{base}/s/{}", share.slug), "status": share.status, "title": share.title,
                "sender": share.sender, "owner": owner_name, "files": files, "size": share.size, "encrypted": share.encrypted,
                "first": first.filter(|_| !share.encrypted),
                "password": share.password.is_some(), "purge": share.purge, "received_files": share.request_id.is_some(), "created": share.created, "expires": share.expires, "downloads": share.downloads,
                "opens": share.opens.filter(|_| share.is_waiting()), "audience": share.audience,
            })
        })
        .collect();
    Ok(Json(json!({ "shares": shares })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// Milliseconds from now, or after the upload is finished. `null`: no end
    #[serde(default, deserialize_with = "given")]
    lifetime: Option<Option<i64>>,
    #[serde(default, deserialize_with = "given")]
    password: Option<Option<String>>,
    title: Option<String>,
    message: Option<String>,
    as_zip: Option<bool>,
    card: Option<bool>,
    /// `null`, or a time in the past: open it now
    #[serde(default, deserialize_with = "given")]
    opens: Option<Option<i64>>,
    audience: Option<Audience>,
    /// Belongs to `audience`
    #[serde(default)]
    guests: Vec<String>,
    /// `null`: as everywhere on this server
    #[serde(default, deserialize_with = "given")]
    accent: Option<Option<Accent>>,
    accent_color: Option<String>,
}

pub async fn change(
    app: S,
    user: User,
    visitor: Visitor,
    Path(id): Path<String>,
    In(change): In<Change>,
) -> Result<Json<Value>> {
    let share = Share::by_id(&app, &id).await?;
    share.check_owner(&user, Scope::Manage)?;
    share.check_link()?;
    if change.title.is_some() || change.message.is_some() {
        share.check_readable()?;
    }
    let now = now_ms();
    let time = match change.lifetime {
        Some(wish) => Some(lifetime(&app, Some(&user), Some(wish))?),
        None => None,
    };
    let password = match &change.password {
        Some(password) => Some(hash_share_password(password.as_deref()).await?),
        None => None,
    };
    let opens = match change.opens {
        Some(wish) => Some(visit::opening(&app, Some(&user), wish)?),
        None => None,
    };
    let guests = match change.audience {
        Some(audience) => Some((audience, visit::find_guests(&app, audience, &change.guests).await?)),
        None => None,
    };
    let color = change.accent_color.as_deref().map(settings::color).transpose();
    let color = color.map_err(Fail::invalid)?;
    // Everything or nothing. A link that is over cannot change any more.
    let mut tx = db::write(&app.db).await?;
    let live = sqlx::query(
        "UPDATE shares SET title = coalesce(?2, title), message = coalesce(?3, message),
                as_zip = coalesce(?4, as_zip), card = coalesce(?5, card), accent_color = coalesce(?7, accent_color)
         WHERE id = ?1 AND (status = 'uploading' OR (status = 'ready' AND (expires IS NULL OR expires > ?6)))",
    )
    .bind(&id)
    .bind(change.title.as_ref().map(|title| web::line(title, 200)))
    .bind(change.message.as_ref().map(|text| message(text)))
    .bind(change.as_zip)
    .bind(change.card)
    .bind(now)
    .bind(color)
    .execute(&mut *tx)
    .await?;
    if live.rows_affected() == 0 {
        return Err(Fail::conflict("over", "This link is over, so it cannot be changed"));
    }
    if let Some(accent) = change.accent {
        sqlx::query("UPDATE shares SET accent = ? WHERE id = ?")
            .bind(accent)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some((audience, guests)) = &guests {
        sqlx::query("UPDATE shares SET audience = ? WHERE id = ?")
            .bind(audience)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        visit::set_guests(&mut tx, &id, guests).await?;
    }
    if let Some(opens) = opens {
        // It works as long as before, counted from the opening. Without that, it could end before it opens.
        sqlx::query(
            "UPDATE shares SET opens = ?1, expires = max(expires, coalesce(?1 + lifetime, expires)) WHERE id = ?2",
        )
        .bind(opens)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    }
    if let Some(time) = time {
        sqlx::query(
            "UPDATE shares SET far = 0, lifetime = ?1, expires = CASE status WHEN 'ready' THEN max(?2, coalesce(opens, 0)) + ?1 END WHERE id = ?3",
        )
        .bind(time)
        .bind(now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    }
    if let Some(hash) = password {
        sqlx::query("UPDATE shares SET password = ? WHERE id = ?")
            .bind(hash)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    app.hub.changed(&id);
    let parts = [
        (time.is_some(), "lifetime"),
        (change.password.is_some(), "password"),
        (change.title.is_some() || change.message.is_some(), "text"),
        (change.as_zip.is_some() || change.card.is_some(), "options"),
        (opens.is_some(), "opening"),
        (guests.is_some(), "people"),
        (change.accent.is_some() || change.accent_color.is_some(), "look"),
    ];
    let done: Vec<&str> = parts
        .iter()
        .filter(|(changed, _)| *changed)
        .map(|(_, name)| *name)
        .collect();
    noted(
        &app,
        &user,
        &visitor,
        &share,
        "share.change",
        &format!("Changed: {}", done.join(", ")),
    )
    .await?;
    details(&app, &visitor, &Share::by_id(&app, &id).await?).await.map(Json)
}

/// In the log, and in the audit log if it was the link of somebody else
pub async fn noted(
    app: &App,
    user: &User,
    visitor: &Visitor,
    share: &Share,
    action: &str,
    message: &str,
) -> Result<()> {
    app.log(Category::Share, message)
        .share(&share.id)
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
    if share.owner.as_ref() != Some(&user.id) {
        app.audit(user, visitor, action, &share.id, message).await?;
    }
    Ok(())
}

/// A withdrawn link can come back for this long.
pub const UNDO_FOR: i64 = crate::settings::DAY;

#[derive(Deserialize)]
pub struct Withdraw {
    /// Delete the files at once, without a way back
    #[serde(default)]
    now: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WithdrawMany {
    ids: Vec<String>,
    #[serde(default)]
    now: bool,
}

/// For cleaning up. What is gone already is no obstacle.
pub async fn withdraw_many(
    app: S,
    user: User,
    visitor: Visitor,
    headers: HeaderMap,
    In(wish): In<WithdrawMany>,
) -> Result<Json<Value>> {
    if wish.ids.len() > 100 {
        return Err(Fail::invalid("At most 100 links can go at once"));
    }
    let user = Some(user);
    let mut done = 0;
    for id in &wish.ids {
        match end(&app, user.as_ref(), &visitor, &headers, id, wish.now).await {
            Ok(_) => done += 1,
            Err(fail) if fail.status == StatusCode::NOT_FOUND => {}
            Err(fail) => return Err(fail),
        }
    }
    Ok(Json(json!({ "done": done })))
}

/// Withdraws a link, which can be undone for a day, or cancels an upload, which cannot.
pub async fn withdraw(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    Path(id): Path<String>,
    Query(how): Query<Withdraw>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let purge = end(&app, user.as_ref(), &visitor, &headers, &id, how.now).await?;
    Ok(Json(json!({ "ok": true, "purge": purge })))
}

/// Returns until when it can come back.
async fn end(
    app: &App,
    user: Option<&User>,
    visitor: &Visitor,
    headers: &HeaderMap,
    id: &str,
    at_once: bool,
) -> Result<Option<i64>> {
    let share = Share::by_id(app, id).await?;
    // The token of an upload may cancel it, but not take back a finished link.
    if share.status != Status::Uploading || share.check_uploader(user, headers).is_err() {
        share.check_owner(user.ok_or_else(Fail::sign_in)?, Scope::Manage)?;
    }
    let now = now_ms();
    let at_once = at_once || share.room_id.is_some();
    let purge = (share.status == Status::Ready && share.offer.is_none() && !at_once).then_some(now + UNDO_FOR);
    let done = sqlx::query(
        "UPDATE shares SET status = 'revoked', ended = coalesce(ended, ?1), purge = ?2 WHERE id = ?3 AND deleted IS NULL
         AND (status IN ('uploading', 'ready') OR (status = 'revoked' AND ?4))",
    )
    .bind(now)
    .bind(purge)
    .bind(id)
    .bind(at_once)
    .execute(&app.db)
    .await?;
    if done.rows_affected() == 1 {
        app.hub.end(id);
        app.tidy.notify_one();
        crate::rooms::changed(app, &share);
        if let Some(device) = &share.device_id {
            app.devices.tell(device);
        }
        let message = match share.status {
            Status::Uploading => "Upload cancelled",
            Status::Ready => "Link withdrawn",
            _ => "Withdrawn link deleted",
        };
        match user {
            Some(user) => noted(app, user, visitor, &share, "share.withdraw", message).await?,
            None => app.log(Category::Share, message).share(id).ip(visitor.ip).await,
        }
    }
    Ok(purge)
}

/// Parts of a file, from the first byte to the last, without a gap. Returns the checksum for zip files.
pub fn whole(size: i64, parts: &[(i64, i64, i64)]) -> Option<u32> {
    let mut hasher = crc32fast::Hasher::new();
    let mut end = 0;
    for (n, size, crc) in parts {
        if n * PART_UNIT != end {
            return None;
        }
        end += size;
        hasher.combine(&crc32fast::Hasher::new_with_initial_len(*crc as u32, *size as u64));
    }
    (end == size).then(|| hasher.finalize())
}

pub async fn complete(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let share = Share::by_id(&app, &id).await?;
    share.check_uploader(user.as_ref(), &headers)?;
    share.check_accepted()?;
    let files = match share.status {
        // Files were added, or the answer to the first try was lost. What somebody broke off earlier must not hold
        // up what is there now, so it only waits.
        Status::Ready => {
            let pending = share.pending(&app).await?;
            let there: Vec<File> = pending
                .iter()
                .filter(|file| file.stored == file.size)
                .cloned()
                .collect();
            if there.is_empty() {
                pending
            } else {
                // Two additions at the same time can fit one by one, but not together.
                let new = there.iter().map(|file| (file.path.as_str(), file.size));
                let whole = size_with(&app, &share, new).await?;
                check_size(&app, crate::edit::owner(&app, &share).await?.as_ref(), None, whole)?;
                there
            }
        }
        Status::Uploading => share.files(&app).await?,
        _ => {
            return Err(Fail::new(
                StatusCode::GONE,
                "over",
                "This upload was cancelled or is too old",
            ));
        }
    };
    if files.is_empty() {
        return answer(&app, &visitor, user.as_ref(), &share).await;
    }
    conclude(&app, &share, &files, &visitor).await?;
    answer(&app, &visitor, user.as_ref(), &Share::by_id(&app, &id).await?).await
}

/// Checks that everything arrived, and lets the link work.
pub async fn conclude(app: &App, share: &Share, files: &[File], visitor: &Visitor) -> Result<()> {
    if !app.hub.close(&share.id) {
        return Err(Fail::conflict(
            "still_arriving",
            "Some parts are still arriving. Finish them first",
        ));
    }
    let result = finish(app, share, files).await;
    app.hub.reopen(&share.id);
    result?;
    let size = files.iter().map(|file| file.size).sum();
    crate::stats::count(app, "uploads", 1).await?;
    crate::stats::count(app, "received", size).await?;
    app.work.notify_waiters();
    app.scanner.wake.notify_one();
    app.hub.changed(&share.id);
    crate::rooms::changed(app, share);
    if let Some(device) = share.device_id.as_ref().or(share.deliver.as_ref()) {
        app.devices.tell(device);
    }
    app.log(Category::Upload, format!("Upload finished: {}", bytes(size)))
        .share(&share.id)
        .user(share.owner.as_deref())
        .ip(visitor.ip)
        .await;
    if share.status == Status::Uploading && share.offer.is_none() {
        let owner: Option<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = ?")
            .bind(&share.owner)
            .fetch_optional(&app.db)
            .await?;
        let owner = owner.unwrap_or_else(|| "Somebody without an account".into());
        let what = format!("{}, {}", count(files.len(), "file"), bytes(size));
        if share.room_id.is_some() {
            let text = format!("{what} were added to a room of {owner}.");
            app.tell(Event::Received, "New files in a shared room", &text).await;
        } else if share.request_id.is_some() {
            app.tell(
                Event::Received,
                "New files have arrived",
                &format!("{owner} received {what}."),
            )
            .await;
        } else {
            app.tell(Event::Link, "A new link is ready", &format!("{owner} shared {what}."))
                .await;
        }
    }
    Ok(())
}

async fn finish(app: &App, share: &Share, files: &[File]) -> Result<()> {
    let rows: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT p.file_id, p.n, p.size, p.crc FROM parts p JOIN files f ON f.id = p.file_id WHERE f.share_id = ? ORDER BY p.file_id, p.n",
    )
    .bind(&share.id)
    .fetch_all(&app.db)
    .await?;
    let mut parts: HashMap<String, Vec<(i64, i64, i64)>> = HashMap::new();
    for (file, n, size, crc) in rows {
        parts.entry(file).or_default().push((n, size, crc));
    }
    let mut sums = Vec::with_capacity(files.len());
    let mut missing = Vec::new();
    for file in files {
        match whole(file.size, parts.get(&file.id).map_or(&[], Vec::as_slice)) {
            Some(crc) => sums.push(crc),
            None => missing.push(file.id.clone()),
        }
    }
    if !missing.is_empty() {
        let message = format!(
            "{} not complete yet",
            if missing.len() == 1 {
                "One file is".into()
            } else {
                format!("{} files are", missing.len())
            }
        );
        missing.truncate(100);
        return Err(Fail::conflict("incomplete", message).with("files", missing));
    }
    // Files that share their data with others are complete already.
    let shared: HashSet<String> =
        sqlx::query_scalar("SELECT id FROM files WHERE share_id = ? AND origin IS NOT NULL AND crc IS NULL")
            .bind(&share.id)
            .fetch_all(&app.db)
            .await?
            .into_iter()
            .collect();
    let expected = files
        .iter()
        .filter(|file| !shared.contains(&file.id))
        .map(|f| Ok((app.folder(&f.at, &share.id)?, f.id.clone(), f.size as u64)));
    let expected: Vec<(std::path::PathBuf, String, u64)> = expected.collect::<Result<_>>()?;
    tokio::task::spawn_blocking(move || -> Result<()> {
        for (folder, id, size) in expected {
            std::fs::create_dir_all(&folder)?;
            let path = folder.join(id);
            if size == 0 {
                std::fs::File::create(&path)?;
            }
            if std::fs::metadata(&path)?.len() != size {
                return Err(Fail::internal("a stored file has the wrong size"));
            }
        }
        Ok(())
    })
    .await
    .map_err(Fail::internal)??;
    let now = now_ms();
    let mut tx = db::write(&app.db).await?;
    for (file, crc) in files.iter().zip(sums) {
        // A new file with the same name replaces the one before, which becomes an old version.
        sqlx::query("UPDATE files SET replaced = ? WHERE share_id = ? AND path = ? AND id <> ? AND replaced IS NULL AND crc IS NOT NULL")
            .bind(now)
            .bind(&share.id)
            .bind(&file.path)
            .bind(&file.id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE files SET crc = ?, scan = ? WHERE id = ?")
            .bind(i64::from(crc))
            .bind(crate::scan::first(app, share, file.size))
            .bind(&file.id)
            .execute(&mut *tx)
            .await?;
    }
    // The time starts now, not when the upload began. Later additions do not change it.
    let done = sqlx::query(
        "UPDATE shares SET active = ?1, ready = coalesce(ready, ?1), status = 'ready',
                expires = CASE status WHEN 'uploading' THEN max(?1, coalesce(opens, 0)) + lifetime ELSE expires END
         WHERE id = ?2 AND status = ?3",
    )
    .bind(now)
    .bind(&share.id)
    .bind(share.status)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::new(StatusCode::GONE, "over", "This upload was cancelled"));
    }
    sqlx::query("DELETE FROM parts WHERE file_id IN (SELECT id FROM files WHERE share_id = ? AND crc IS NOT NULL)")
        .bind(&share.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_whole_only_without_gaps() {
        let data: Vec<u8> = (0..3 * PART_UNIT + 5).map(|i| (i % 251) as u8).collect();
        let crc =
            |range: std::ops::Range<i64>| i64::from(crc32fast::hash(&data[range.start as usize..range.end as usize]));
        let size = data.len() as i64;
        let first = (0, 2 * PART_UNIT, crc(0..2 * PART_UNIT));
        let last = (2, PART_UNIT + 5, crc(2 * PART_UNIT..size));
        assert_eq!(whole(size, &[first, last]), Some(crc32fast::hash(&data)));
        assert_eq!(whole(size, &[first]), None);
        assert_eq!(whole(size, &[last]), None);
        assert_eq!(whole(0, &[]), Some(0));
    }

    #[test]
    fn sizes_for_people() {
        assert_eq!(bytes(999), "999 bytes");
        assert_eq!(bytes(10_000_000_000), "10.0 GB");
        assert_eq!(bytes(2_500_000_000_000), "2.5 TB");
        assert_eq!(count(1, "file"), "1 file");
    }
}
