//! Parts of files. A part goes straight to its place, and counts only once it is safe on the disk.

use crate::app::{App, S};
use crate::db;
use crate::error::{Fail, Result};
use crate::shares::{Share, Status};
use crate::storage::At;
use crate::users::{Anybody, Scope, User};
use crate::web::SILENCE;
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::Path;
use axum::http::{HeaderMap, StatusCode, header};
use bs_core::now_ms;
use futures_util::StreamExt as _;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{Seek as _, SeekFrom, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

/// Part n starts at n of these, so parts can have different sizes and still say where they belong.
pub const PART_UNIT: i64 = 1 << 20;
/// Cloudflare refuses more than 100 MB in one request.
pub const MOST_PER_PART: i64 = 90 * PART_UNIT;

#[derive(sqlx::FromRow)]
pub struct Target {
    pub share_id: String,
    pub size: i64,
    /// Finished files cannot change any more.
    pub done: bool,
    /// It has the data of another file. Writing would change both.
    pub shared: bool,
    #[sqlx(flatten)]
    pub at: At,
}

pub async fn target(app: &App, file: &str) -> Result<(Target, Share)> {
    let target: Option<Target> =
        sqlx::query_as("SELECT share_id, size, crc IS NOT NULL AS done, origin IS NOT NULL AS shared, place, folder FROM files WHERE id = ?")
            .bind(file)
            .fetch_optional(&app.db)
            .await?;
    let target = target.ok_or_else(Fail::not_found)?;
    let share = Share::by_id(app, &target.share_id).await?;
    Ok((target, share))
}

pub fn over() -> Fail {
    Fail::new(
        StatusCode::GONE,
        "over",
        "This upload is finished, was cancelled or is too old",
    )
}

fn complete_already() -> Fail {
    let message = "This file is complete already. Ask which parts are stored";
    Fail::conflict("overlaps", message)
}

#[derive(Serialize, sqlx::FromRow)]
struct Part {
    n: i64,
    size: i64,
    #[serde(skip)]
    hash: Vec<u8>,
}

/// Which parts are there. The hashes let the sender see whether the file has changed since.
pub async fn stored(
    app: S,
    Anybody(user): Anybody,
    Path(file): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (target, share) = target(&app, &file).await?;
    if share.check_uploader(user.as_ref(), &headers).is_err() {
        share.check_owner(&user.ok_or_else(Fail::sign_in)?, Scope::Read)?;
    }
    let parts: Vec<Part> = sqlx::query_as("SELECT n, size, hash FROM parts WHERE file_id = ? ORDER BY n")
        .bind(&file)
        .fetch_all(&app.db)
        .await?;
    let parts: Vec<Value> = parts
        .into_iter()
        .map(|p| json!({ "n": p.n, "size": p.size, "hash": hex(&p.hash) }))
        .collect();
    Ok(Json(
        json!({ "size": target.size, "complete": target.done, "parts": parts }),
    ))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn part(
    app: S,
    Anybody(user): Anybody,
    Path((file, n)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Value>> {
    let (share, place) = match check(&app, user.as_ref(), file, &n, &headers).await {
        Ok(checked) => checked,
        Err(fail) => return refuse(fail, body).await,
    };
    // On its own, so that a lost connection cannot leave a half-stopped writer behind.
    tokio::spawn(receive(app.0, share, place, body))
        .await
        .map_err(Fail::internal)??;
    Ok(Json(json!({ "ok": true })))
}

/// Closing a connection with unread data breaks it, and the sender would never see why. So the rest is read first,
/// but not forever.
pub async fn refuse<T>(fail: Fail, body: Body) -> Result<T> {
    let mut stream = body.into_data_stream();
    let rest = async {
        let mut read = 0;
        while let Some(Ok(chunk)) = stream.next().await {
            read += chunk.len() as i64;
            if read > MOST_PER_PART {
                break;
            }
        }
    };
    _ = tokio::time::timeout(SILENCE, rest).await;
    Err(fail)
}

/// Everything that can be checked without the content.
async fn check(app: &App, user: Option<&User>, file: String, n: &str, headers: &HeaderMap) -> Result<(String, Place)> {
    let (target, share) = target(app, &file).await?;
    share.check_uploader(user, headers)?;
    if target.done || !matches!(share.status, Status::Uploading | Status::Ready) {
        return Err(over());
    }
    share.check_accepted()?;
    if target.shared {
        return Err(complete_already());
    }
    let n: i64 = n
        .parse::<u32>()
        .map_err(|_| Fail::invalid("The number of the part is wrong"))?
        .into();
    let size = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<i64>().ok())
        .ok_or_else(|| {
            Fail::new(
                StatusCode::LENGTH_REQUIRED,
                "invalid",
                "The request has to say how long the part is",
            )
        })?;
    if size > MOST_PER_PART {
        return Err(Fail::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "part_too_large",
            "A part can have at most 90 MiB",
        )
        .with("limit", MOST_PER_PART));
    }
    let (start, end) = (n * PART_UNIT, n * PART_UNIT + size);
    if size < 1 || end > target.size || (size % PART_UNIT != 0 && end != target.size) {
        return Err(Fail::invalid(
            "The part does not fit into the file. All parts except the last are whole MiB",
        ));
    }
    let hash = headers
        .get("part-hash")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| blake3::Hash::from_hex(h).ok())
        .ok_or_else(|| Fail::invalid("The header Part-Hash with the BLAKE3 hash of the part is missing"))?;
    let path = app.folder(&target.at, &share.id)?;
    Ok((
        share.id,
        Place {
            file,
            n,
            size,
            start: start as u64,
            hash: Some(hash),
            path,
            length: target.size as u64,
        },
    ))
}

/// A file that comes in one request
pub async fn whole_file(app: Arc<App>, share: &str, file: String, size: i64, body: Body) -> Result<()> {
    let (target, _) = target(&app, &file).await?;
    let place = Place {
        file,
        n: 0,
        size,
        start: 0,
        hash: None,
        path: app.folder(&target.at, share)?,
        length: size as u64,
    };
    receive(app, share.into(), place, body).await
}

const LARGEST_THUMB: usize = 300_000;

/// A small picture of the file, made by the sender. The server never opens pictures of strangers.
pub async fn thumb(
    app: S,
    Anybody(user): Anybody,
    Path(file): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>> {
    let (target, share) = target(&app, &file).await?;
    share.check_uploader(user.as_ref(), &headers)?;
    if target.done || !matches!(share.status, Status::Uploading | Status::Ready) {
        return Err(over());
    }
    share.check_readable()?;
    if body.len() > LARGEST_THUMB || crate::pages::picture_kind(&body).is_none() {
        return Err(Fail::invalid(
            "A preview is a PNG, JPEG or WebP picture of at most 300 KB",
        ));
    }
    let _turn = app.placing.lock().await;
    // It may have got another place since then.
    let (target, _) = self::target(&app, &file).await?;
    // Nobody has reserved room for it.
    let disks = crate::storage::disks(&app).await?;
    let full = |disk: &crate::storage::Disk| disk.place == target.at.place && disk.usable < body.len() as i64;
    if disks.iter().any(full) {
        return Err(Fail::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "disk_full",
            "The disk of the server is full",
        ));
    }
    let path = app.thumb(&target.at, &share.id, &file)?;
    if let Some(folder) = path.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    tokio::fs::write(path, &body).await?;
    sqlx::query("UPDATE files SET thumb = 1 WHERE id = ?")
        .bind(&file)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

struct Place {
    file: String,
    n: i64,
    size: i64,
    start: u64,
    /// Of a file in one piece, nobody says it in advance.
    hash: Option<blake3::Hash>,
    path: PathBuf,
    length: u64,
}

/// Makes room in the database. `true` if exactly this part is there already.
async fn announce(app: &App, share: &str, place: &Place) -> Result<bool> {
    let mut tx = db::write(&app.db).await?;
    let state: Option<(bool, bool)> = sqlx::query_as(
        "SELECT f.crc IS NULL AND s.status IN ('uploading', 'ready'), f.origin IS NOT NULL
         FROM files f JOIN shares s ON s.id = f.share_id WHERE f.id = ?",
    )
    .bind(&place.file)
    .fetch_optional(&mut *tx)
    .await?;
    match state {
        Some((true, false)) => {}
        // It got the data of another file while this part was waiting.
        Some((true, true)) => return Err(complete_already()),
        _ => return Err(over()),
    }
    let near: Vec<Part> =
        sqlx::query_as("SELECT n, size, hash FROM parts WHERE file_id = ?1 AND n * ?2 < ?3 AND n * ?2 + size > ?4")
            .bind(&place.file)
            .bind(PART_UNIT)
            .bind(place.start as i64 + place.size)
            .bind(place.start as i64)
            .fetch_all(&mut *tx)
            .await?;
    let mut known = false;
    match near.as_slice() {
        [] => {}
        [same] if same.n == place.n && same.size == place.size => {
            known = place.hash.is_some_and(|hash| same.hash == hash.as_bytes());
            if !known {
                // The file has changed. The old part must not count while it is being overwritten.
                sqlx::query("DELETE FROM parts WHERE file_id = ? AND n = ?")
                    .bind(&place.file)
                    .bind(place.n)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        _ => {
            let message = "This part overlaps others. Ask which parts are stored, and send the rest";
            return Err(Fail::conflict("overlaps", message));
        }
    }
    sqlx::query("UPDATE shares SET active = ? WHERE id = ?")
        .bind(now_ms())
        .bind(share)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(known)
}

async fn receive(app: Arc<App>, share: String, place: Place, body: Body) -> Result<()> {
    let end = place.start + place.size as u64;
    let Some(turn) = app.hub.write(&share, &place.file, place.start, end).await else {
        return refuse(over(), body).await;
    };
    let known = match announce(&app, &share, &place).await {
        Ok(known) => known,
        Err(fail) => return refuse(fail, body).await,
    };

    // A few chunks of up to some hundred KB wait here, so a slow disk slows down the sender and not the memory.
    let (chunks, received) = mpsc::channel::<Bytes>(8);
    let file = place.path.join(&place.file);
    let (folder, start, length) = (place.path.clone(), place.start, place.length);
    let writer = tokio::task::spawn_blocking(move || {
        if known {
            Ok(discard(received))
        } else {
            write(&folder, &file, length, start, received)
        }
    });
    let mut stream = body.into_data_stream();
    let mut problem = None;
    loop {
        let chunk = tokio::select! {
            () = turn.part.stop.cancelled() => Err(Fail::conflict("replaced", "This part is being sent again, or the upload was cancelled")),
            () = app.stop.cancelled() => Err(Fail::new(StatusCode::SERVICE_UNAVAILABLE, "restarting", "The server is restarting. Try again in a moment")),
            // It also ends when nothing arrives for a while, see `web::guard`.
            chunk = stream.next() => match chunk {
                Some(Ok(chunk)) => Ok(Some(chunk)),
                None => Ok(None),
                Some(Err(_)) => Err(Fail::new(StatusCode::REQUEST_TIMEOUT, "cut_off", "The connection was lost. Send this part again")),
            },
        };
        match chunk {
            Ok(Some(chunk)) => {
                let length = chunk.len();
                // The writer stops early only after an error, which it returns below.
                if chunks.send(chunk).await.is_err() {
                    break;
                }
                if !known {
                    turn.wrote(length);
                }
            }
            Ok(None) => break,
            Err(fail) => {
                problem = Some(fail);
                break;
            }
        }
    }
    drop(chunks);
    // Always wait for the writer. Only then may another try write at the same place.
    let written = writer.await.map_err(Fail::internal)?;
    if let Some(problem) = problem {
        // The next try may start now. This one still reads what is on its way, or its answer would get lost.
        drop(turn);
        _ = tokio::time::timeout(Duration::from_millis(500), async {
            while let Some(Ok(_)) = stream.next().await {}
        })
        .await;
        return Err(problem);
    }
    let written = written?;
    if written.size != place.size as u64 || place.hash.is_some_and(|hash| written.hash != hash) {
        return Err(Fail::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "damaged",
            "The part arrived damaged. Send it again",
        ));
    }
    if known {
        return Ok(());
    }
    let mut tx = db::write(&app.db).await?;
    let done = sqlx::query("UPDATE shares SET active = ? WHERE id = ? AND status IN ('uploading', 'ready')")
        .bind(now_ms())
        .bind(&share)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() == 0 {
        return Err(over());
    }
    sqlx::query("INSERT INTO parts (file_id, n, size, hash, crc) VALUES (?, ?, ?, ?, ?)")
        .bind(&place.file)
        .bind(place.n)
        .bind(place.size)
        .bind(&written.hash.as_bytes()[..])
        .bind(i64::from(written.crc))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

struct Written {
    size: u64,
    hash: blake3::Hash,
    crc: u32,
}

struct Sums {
    size: u64,
    hash: blake3::Hasher,
    crc: crc32fast::Hasher,
}

impl Sums {
    fn new() -> Self {
        Self {
            size: 0,
            hash: blake3::Hasher::new(),
            crc: crc32fast::Hasher::new(),
        }
    }

    fn add(&mut self, chunk: &[u8]) {
        self.size += chunk.len() as u64;
        self.hash.update(chunk);
        self.crc.update(chunk);
    }

    fn done(self) -> Written {
        Written {
            size: self.size,
            hash: self.hash.finalize(),
            crc: self.crc.finalize(),
        }
    }
}

fn write(
    folder: &std::path::Path,
    path: &std::path::Path,
    length: u64,
    start: u64,
    mut chunks: mpsc::Receiver<Bytes>,
) -> Result<Written> {
    std::fs::create_dir_all(folder)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    if file.metadata()?.len() != length {
        file.set_len(length)?;
    }
    file.seek(SeekFrom::Start(start))?;
    let mut sums = Sums::new();
    while let Some(chunk) = chunks.blocking_recv() {
        file.write_all(&chunk)?;
        sums.add(&chunk);
    }
    // Before the database says "stored", it has to be true even if the power fails.
    file.sync_data()?;
    Ok(sums.done())
}

/// The part is there already, because only the answer got lost. Reading it to the end keeps browsers happy.
fn discard(mut chunks: mpsc::Receiver<Bytes>) -> Written {
    let mut sums = Sums::new();
    while let Some(chunk) = chunks.blocking_recv() {
        sums.add(&chunk);
    }
    sums.done()
}
