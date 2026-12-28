//! Settings, accounts, records and the key of the server in one encrypted file. Uploaded files are not in it.

use crate::app::{App, S};
use crate::crypt::{self, Key};
use crate::db::{self, Db};
use crate::error::{Fail, Result};
use crate::health::{note, set_note};
use crate::log::Category;
use crate::storage;
use crate::users::Admin;
use crate::web::{In, Visitor};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::Json;
use axum::body::Bytes;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse as _, Response};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bf_core::now_ms;
use jiff::civil::Time;
use jiff::{ToSpan as _, Zoned};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

// The first name of this project. It stays, so older backups can still be restored.
const MAGIC: &[u8] = b"BulkShare backup 1\n";
const SALT: usize = 16;
const KEY: usize = 32;

async fn passphrase_key(passphrase: &str, salt: &[u8]) -> Key {
    let (passphrase, salt) = (passphrase.to_owned(), salt.to_vec());
    crypt::hashing(move || {
        // Stronger than for signing in, because somebody who has the file can guess without a limit.
        let params = Params::new(64 * 1024, 3, 1, Some(KEY)).expect("valid parameters");
        let mut key = [0; KEY];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(passphrase.as_bytes(), &salt, &mut key)
            .expect("the lengths fit");
        Key(key)
    })
    .await
}

fn failed(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn check_passphrase(passphrase: &str) -> Result<(), String> {
    if passphrase.chars().count() < 10 {
        return Err("The passphrase needs at least 10 characters. Without it, nobody can open the backup".into());
    }
    Ok(())
}

pub async fn make(data: &Path, db: &Db, key: &Key, passphrase: &str) -> Result<Vec<u8>, String> {
    check_passphrase(passphrase)?;
    let salt: [u8; SALT] = crypt::random();
    seal(data, db, key, &salt, &passphrase_key(passphrase, &salt).await).await
}

async fn seal(data: &Path, db: &Db, key: &Key, salt: &[u8], lock: &Key) -> Result<Vec<u8>, String> {
    let copy = data.join(format!("backup-{}.tmp", crypt::id()));
    let result = async {
        // A clean copy, even while the server works.
        sqlx::query("VACUUM INTO ?")
            .bind(copy.to_string_lossy().into_owned())
            .execute(db)
            .await
            .map_err(failed)?;
        std::fs::read(&copy).map_err(failed)
    }
    .await;
    _ = std::fs::remove_file(&copy);
    let sealed = lock.seal("backup", &[&key.0[..], &result?].concat());
    Ok([MAGIC, salt, &sealed].concat())
}

/// Checks everything and puts it next to the data. The next start takes it over.
pub async fn prepare(data: &Path, backup: &[u8], passphrase: &str) -> Result<(), String> {
    let (salt, sealed) = backup
        .strip_prefix(MAGIC)
        .and_then(|rest| rest.split_at_checked(SALT))
        .ok_or("This is not a backup of Bulkferry Server, or it comes from a newer version")?;
    let content = passphrase_key(passphrase, salt)
        .await
        .open("backup", sealed)
        .ok_or("The passphrase is wrong, or the backup is damaged")?;
    let (key, database) = content.split_at_checked(KEY).ok_or("The backup is damaged")?;
    let temporary = data.join("restore.tmp");
    if temporary.exists() {
        std::fs::remove_dir_all(&temporary).map_err(failed)?;
    }
    std::fs::create_dir_all(&temporary).map_err(failed)?;
    let file = temporary.join("bulkferry.db");
    crypt::write_private(&file, database).map_err(failed)?;
    crypt::write_private(&temporary.join("server.key"), key).map_err(failed)?;
    let db = db::open(&file).await?;
    let state: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&db)
        .await
        .map_err(failed)?;
    if state != "ok" {
        return Err("The database in the backup is damaged".into());
    }
    // Whoever was signed in back then has to sign in again.
    sqlx::query("DELETE FROM sessions").execute(&db).await.map_err(failed)?;
    db.close().await;
    let ready = data.join("restore");
    if ready.exists() {
        std::fs::remove_dir_all(&ready).map_err(failed)?;
    }
    std::fs::rename(temporary, ready).map_err(failed)
}

/// At the start, before anything is open. Can be interrupted and repeated.
pub fn finish_restore(data: &Path) -> std::io::Result<bool> {
    let ready = data.join("restore");
    if !ready.exists() {
        return Ok(false);
    }
    if db::file(&ready)?.exists() {
        for old in ["bulkferry.db-wal", "bulkferry.db-shm"] {
            match std::fs::remove_file(data.join(old)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        std::fs::rename(ready.join("bulkferry.db"), data.join("bulkferry.db"))?;
    }
    if ready.join("server.key").exists() {
        std::fs::rename(ready.join("server.key"), data.join("server.key"))?;
    }
    std::fs::remove_dir_all(ready)?;
    Ok(true)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    passphrase: String,
}

pub async fn download(app: S, Admin(admin): Admin, visitor: Visitor, In(wish): In<Wish>) -> Result<Response> {
    admin.confirmed()?;
    visitor.needs_https()?;
    let backup = make(&app.config.data, &app.db, &app.key, &wish.passphrase)
        .await
        .map_err(Fail::invalid)?;
    app.audit(&admin, &visitor, "backup.create", "", "").await?;
    let day = jiff::Timestamp::now().strftime("%Y-%m-%d");
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".into()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"bulkferry-{day}.backup\""),
        ),
    ];
    Ok((headers, backup).into_response())
}

/// The passphrase comes in a header as base64url, because the body is the file.
pub async fn restore(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>> {
    admin.confirmed()?;
    visitor.needs_https()?;
    let passphrase = headers
        .get("backup-passphrase")
        .and_then(|value| URL_SAFE_NO_PAD.decode(value.as_bytes()).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| Fail::invalid("The header Backup-Passphrase is missing"))?;
    prepare(&app.config.data, &body, &passphrase)
        .await
        .map_err(Fail::invalid)?;
    app.audit(&admin, &visitor, "backup.restore", "", "").await?;
    let app = app.0;
    tokio::spawn(async move {
        // The answer goes out first.
        tokio::time::sleep(Duration::from_millis(500)).await;
        app.restart();
    });
    Ok(Json(
        json!({ "ok": true, "message": "The server starts again with the backup. Then sign in with the login from the backup" }),
    ))
}

const PLAN: &str = "backup";
/// On the chosen disk
const FOLDER: &str = "Bulkferry backups";
const LOOK_EVERY: Duration = Duration::from_secs(5 * 60);
const HOUR: i64 = 3_600_000;

/// A backup every night, for as long as this exists
#[derive(Serialize, Deserialize)]
struct Plan {
    place: String,
    keep: u16,
    salt: String,
    /// Opens the backups. Made from the passphrase, which is stored nowhere, and encrypted with the key of the server.
    lock: String,
    tried: i64,
    /// The last one that worked
    made: Option<i64>,
    size: i64,
    problem: Option<String>,
}

impl Plan {
    fn is_due(&self, now: &Zoned) -> bool {
        // After a problem, for example a disk that is away, it tries again every hour.
        if self.problem.is_some() {
            return self.tried + HOUR <= now.timestamp().as_millisecond();
        }
        let three = |day: &Zoned| day.with().time(Time::constant(3, 0, 0, 0)).build();
        let last_night = three(now).and_then(|night| {
            if night > *now {
                three(&now.checked_sub(1.day())?)
            } else {
                Ok(night)
            }
        });
        // Also if the server was off at three.
        last_night.is_ok_and(|night| self.tried < night.timestamp().as_millisecond())
    }
}

fn folder(app: &App, place: &str) -> Option<PathBuf> {
    app.place(place).map(|place| place.path.join(FOLDER))
}

pub async fn run(app: &App) {
    loop {
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
        if let Err(e) = round(app, &Zoned::now()).await {
            app.log(Category::System, format!("The backup cannot be made: {e:?}"))
                .error()
                .await;
        }
    }
}

/// Makes a backup if it is time for it. Tests choose the time.
pub async fn round(app: &App, now: &Zoned) -> Result<()> {
    match note::<Plan>(app, PLAN).await? {
        Some(mut plan) if plan.is_due(now) => carry_out(app, &mut plan, now).await,
        _ => Ok(()),
    }
}

/// The plan remembers how it went. The health page and the messages take it from there.
async fn carry_out(app: &App, plan: &mut Plan, now: &Zoned) -> Result<()> {
    plan.tried = now.timestamp().as_millisecond();
    match save(app, plan, now).await {
        Ok(size) => {
            (plan.made, plan.size, plan.problem) = (Some(plan.tried), size, None);
            app.log(Category::System, "The backup of this night is saved").await;
        }
        Err(problem) => plan.problem = Some(problem),
    }
    // Somebody may have switched it off or changed it in the meantime. Then this one no longer counts.
    let same = |now: Plan| (now.lock, now.place, now.keep) == (plan.lock.clone(), plan.place.clone(), plan.keep);
    if !note::<Plan>(app, PLAN).await?.is_some_and(same) {
        return Ok(());
    }
    set_note(app, PLAN, &*plan).await
}

async fn save(app: &App, plan: &Plan, now: &Zoned) -> Result<i64, String> {
    let folder = folder(app, &plan.place).ok_or("The disk for backups is not connected to the server")?;
    let decode = |text: &str| URL_SAFE_NO_PAD.decode(text).map_err(failed);
    let lock = app
        .key
        .open("backup plan", &decode(&plan.lock)?)
        .and_then(|lock| lock.try_into().ok())
        .map(Key)
        .ok_or("The passphrase belongs to another server. Enter it again")?;
    let bytes = seal(&app.config.data, &app.db, &app.key, &decode(&plan.salt)?, &lock).await?;
    let (name, keep) = (format!("bulkferry-{}.backup", now.strftime("%Y-%m-%d")), plan.keep);
    // A sleeping disk may take seconds.
    tokio::task::spawn_blocking(move || {
        storage::probe(&folder)?;
        let file = folder.join(name);
        crypt::write_private(&file, &bytes)?;
        // Read again, because a backup that cannot be opened is none.
        let whole = std::fs::read(&file)?;
        if whole
            .get(MAGIC.len() + SALT..)
            .and_then(|sealed| lock.open("backup", sealed))
            .is_none()
        {
            return Err(std::io::Error::other("the disk did not keep it as it was written"));
        }
        remove_old(&folder, keep.into())?;
        Ok(bytes.len() as i64)
    })
    .await
    .map_err(failed)?
    .map_err(|e: std::io::Error| format!("The backup cannot be written: {e}"))
}

/// Touches nothing but backups with a date in their name.
fn remove_old(folder: &Path, keep: usize) -> std::io::Result<()> {
    let is_ours = |name: &str| {
        name.strip_prefix("bulkferry-")
            .and_then(|rest| rest.strip_suffix(".backup"))
            .is_some_and(|day| day.parse::<jiff::civil::Date>().is_ok())
    };
    let mut names: Vec<String> = std::fs::read_dir(folder)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| is_ours(name))
        .collect();
    // The date is written so that the order of the letters is the order of the days.
    names.sort_unstable_by(|a, b| b.cmp(a));
    names
        .iter()
        .skip(keep)
        .try_for_each(|old| std::fs::remove_file(folder.join(old)))
}

/// Why the last try failed, and since when there is no new backup
pub async fn problem(app: &App) -> Result<Option<(String, Option<i64>)>> {
    let plan = note::<Plan>(app, PLAN).await?;
    Ok(plan.and_then(|plan| Some((plan.problem?, plan.made))))
}

pub async fn is_on(app: &App) -> Result<bool> {
    Ok(note::<Plan>(app, PLAN).await?.is_some())
}

fn show_plan(app: &App, plan: Option<&Plan>) -> Value {
    let places: Vec<Value> = app
        .config
        .places
        .iter()
        .map(|place| json!({ "place": place.id, "name": place.name }))
        .collect();
    json!({
        "places": places, "folder": FOLDER,
        "plan": plan.map(|plan| json!({
            "place": plan.place, "keep": plan.keep, "made": plan.made, "size": plan.size, "problem": plan.problem,
        })),
    })
}

pub async fn plan(app: S, _: Admin) -> Result<Json<Value>> {
    Ok(Json(show_plan(&app, note::<Plan>(&app, PLAN).await?.as_ref())))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPlan {
    place: String,
    keep: u16,
    /// Missing: as before
    passphrase: Option<String>,
}

/// Makes the first backup at once, so that a mistake shows now and not when somebody needs one.
pub async fn set_plan(app: S, Admin(admin): Admin, visitor: Visitor, In(new): In<NewPlan>) -> Result<Json<Value>> {
    admin.confirmed()?;
    if !(1..=365).contains(&new.keep) {
        return Err(Fail::invalid("Between 1 and 365 backups can stay"));
    }
    if app.place(&new.place).is_none() {
        return Err(Fail::invalid("This disk is not connected to the server"));
    }
    let before = note::<Plan>(&app, PLAN).await?;
    let (salt, lock) = match (new.passphrase, before) {
        (Some(passphrase), _) => {
            visitor.needs_https()?;
            check_passphrase(&passphrase).map_err(Fail::invalid)?;
            let salt: [u8; SALT] = crypt::random();
            let lock = app.key.seal("backup plan", &passphrase_key(&passphrase, &salt).await.0);
            (URL_SAFE_NO_PAD.encode(salt), URL_SAFE_NO_PAD.encode(lock))
        }
        (None, Some(plan)) => (plan.salt, plan.lock),
        (None, None) => return Err(Fail::invalid("Choose a passphrase first")),
    };
    let mut plan = Plan {
        place: new.place,
        keep: new.keep,
        salt,
        lock,
        tried: now_ms(),
        made: None,
        size: 0,
        problem: None,
    };
    let now = Zoned::now();
    let size = save(&app, &plan, &now).await.map_err(Fail::invalid)?;
    (plan.made, plan.size) = (Some(plan.tried), size);
    set_note(&app, PLAN, &plan).await?;
    app.audit(
        &admin,
        &visitor,
        "backup.plan",
        "",
        &format!("every night, {} stay", plan.keep),
    )
    .await?;
    Ok(Json(show_plan(&app, Some(&plan))))
}

/// The backups that exist stay.
pub async fn stop_plan(app: S, Admin(admin): Admin, visitor: Visitor) -> Result<Json<Value>> {
    admin.confirmed()?;
    sqlx::query("DELETE FROM notes WHERE name = ?")
        .bind(PLAN)
        .execute(&app.db)
        .await?;
    app.audit(&admin, &visitor, "backup.plan", "", "switched off").await?;
    Ok(Json(show_plan(&app, None)))
}
