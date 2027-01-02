//! The same file only once. Whoever sends something that they have here already does not send it again, and files with
//! the same content share their room, whoever sent them.

use crate::app::{App, S};
use crate::db;
use crate::error::{Fail, Result};
use crate::shares::Status;
use crate::storage::{At, Spot};
use crate::uploads::target;
use crate::users::Anybody;
use crate::web::In;
use axum::Json;
use axum::extract::Path;
use axum::http::HeaderMap;
use bf_core::now_ms;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// Smaller ones are sent faster than compared.
pub const SMALLEST: i64 = 1 << 20;
/// Proxies cut a question that takes much longer.
const PATIENCE: Duration = Duration::from_secs(20);
/// A file that could not be read is left alone for a while.
pub const REST: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Row {
    pub id: String,
    pub share_id: String,
    pub size: i64,
    pub crc: i64,
    pub hash: Option<Vec<u8>>,
    pub thumb: bool,
    pub object: Option<String>,
    /// Files with the same one have the same content.
    pub kin: String,
    #[sqlx(flatten)]
    pub at: At,
}

pub const COLUMNS: &str =
    "f.id, f.share_id, f.size, f.crc, f.hash, f.thumb, f.object, coalesce(f.origin, f.id) AS kin, f.place, f.folder";

/// Files that cannot be read right now, and since when
#[derive(Default)]
pub struct Tired(HashMap<String, Instant>);

impl Tired {
    pub fn add(&mut self, file: &str) {
        self.0.insert(file.to_owned(), Instant::now());
    }

    /// For a question to the database
    pub fn list(&mut self) -> String {
        self.0.retain(|_, since| since.elapsed() < REST);
        json!(self.0.keys().collect::<Vec<_>>()).to_string()
    }
}

/// Sizes of files that this person has here already. Only for those it is worth to look at the content.
/// The files of others are not part of it, because the answer would tell that somebody has them.
pub async fn known(app: &App, owner: &str, sizes: impl Iterator<Item = i64>) -> Result<HashSet<i64>> {
    let sizes: Vec<i64> = sizes.filter(|size| *size >= SMALLEST).collect();
    if sizes.is_empty() {
        return Ok(HashSet::new());
    }
    let found: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT f.size FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.size IN (SELECT value FROM json_each(?)) AND s.owner = ? AND s.status = 'ready' AND s.offer IS NULL
           AND f.crc IS NOT NULL AND f.quarantine IS NULL",
    )
    .bind(json!(sizes).to_string())
    .bind(owner)
    .fetch_all(&app.db)
    .await?;
    Ok(found.into_iter().collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Same {
    /// BLAKE3 of the whole file, in hex
    hash: String,
}

/// Instead of the parts of a file. `pending` means that the server still compares, so it is worth to ask again.
pub async fn same(
    app: S,
    Anybody(user): Anybody,
    Path(file): Path<String>,
    headers: HeaderMap,
    In(same): In<Same>,
) -> Result<Json<Value>> {
    let (target, share) = target(&app, &file).await?;
    share.check_uploader(user.as_ref(), &headers)?;
    if target.done || !matches!(share.status, Status::Uploading | Status::Ready) {
        return Err(crate::uploads::over());
    }
    let hash = blake3::Hash::from_hex(&same.hash).map_err(|_| Fail::invalid("The hash is wrong"))?;
    let no = Ok(Json(json!({ "same": false, "pending": false })));
    // A stranger who sends files to somebody must not learn what is there already.
    let Some(owner) = share.owner.as_ref().filter(|_| {
        share.request_id.is_none() && share.room_id.is_none() && share.offer.is_none() && target.size >= SMALLEST
    }) else {
        return no;
    };
    if target.shared {
        return Ok(Json(json!({ "same": true, "pending": false })));
    }
    let until = Instant::now() + PATIENCE;
    let sql = format!(
        "SELECT {COLUMNS} FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.size = ? AND s.owner = ? AND s.status = 'ready' AND s.offer IS NULL AND f.crc IS NOT NULL
           AND f.quarantine IS NULL"
    );
    loop {
        let mut news = std::pin::pin!(app.hashed.notified());
        news.as_mut().enable();
        let there: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(&*sql))
            .bind(target.size)
            .bind(owner)
            .fetch_all(&app.db)
            .await?;
        if let Some(twin) = there
            .iter()
            .find(|row| row.hash.as_deref() == Some(&hash.as_bytes()[..]))
        {
            let done = adopt(&app, &file, &share.id, &target.at, twin).await?;
            return Ok(Json(json!({ "same": done, "pending": false })));
        }
        if there.iter().all(|row| row.hash.is_some()) {
            return no;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(Json(json!({ "same": false, "pending": true })));
        }
        app.work.notify_waiters();
        tokio::select! {
            () = app.stop.cancelled() => return no,
            () = news => {}
            // The last one may have become unreadable, and then nobody would ever call.
            () = tokio::time::sleep(left.min(Duration::from_secs(5))) => {}
        }
    }
}

/// Gives a file that waits for its upload the content of another one. `false` if that does not work here.
async fn adopt(app: &App, file: &str, share: &str, now_at: &At, twin: &Row) -> Result<bool> {
    // Ends parts that are on their way, and lets no new one in. They would change the data of the other file too.
    let Some(_writing) = app.hub.write(share, file, 0, u64::MAX).await else {
        return Ok(false);
    };
    let _turn = app.placing.lock().await;
    // On another disk, it could not share the room. So the new file goes where the old one is.
    let at = At {
        place: twin.at.place.clone(),
        folder: if now_at.place == twin.at.place {
            now_at.folder.clone()
        } else {
            twin.at.folder.clone()
        },
    };
    if let Spot::Disk(from) = app.spot(&twin.at, twin.object.as_deref(), &twin.share_id, &twin.id)? {
        let to = app.folder(&at, share)?.join(file);
        if link(from, to).await.is_err() {
            return Ok(false);
        }
    }
    let (thumb, new_thumb) = (app.thumb(now_at, share, file)?, app.thumb(&at, share, file)?);
    if thumb != new_thumb {
        _ = tokio::fs::copy(&thumb, &new_thumb).await;
        _ = tokio::fs::remove_file(&thumb).await;
    }
    let mut tx = db::write(&app.db).await?;
    // Only as long as the old one exists, because an object in the S3 storage goes together with its last file.
    let done = sqlx::query(
        "UPDATE files SET place = ?1, folder = ?2, object = ?3, origin = ?4, hash = ?5, goal_place = NULL, goal_folder = NULL
         WHERE id = ?6 AND crc IS NULL AND EXISTS (SELECT 1 FROM files WHERE id = ?7 AND place = ?1 AND object IS ?3)
           AND EXISTS (SELECT 1 FROM shares WHERE id = ?8 AND status IN ('uploading', 'ready'))",
    )
    .bind(&at.place)
    .bind(&at.folder)
    .bind(&twin.object)
    .bind(&twin.kin)
    .bind(&twin.hash)
    .bind(file)
    .bind(&twin.id)
    .bind(share)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM parts WHERE file_id = ?")
        .bind(file)
        .execute(&mut *tx)
        .await?;
    // As if it had come in one part. So everything that counts parts goes on working.
    sqlx::query("INSERT INTO parts (file_id, n, size, hash, crc) VALUES (?, 0, ?, ?, ?)")
        .bind(file)
        .bind(twin.size)
        .bind(&twin.hash)
        .bind(twin.crc)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE shares SET active = ? WHERE id = ?")
        .bind(now_ms())
        .bind(share)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    app.hub.changed(share);
    Ok(true)
}

/// A second name for the same data, in one step also where something is already. Fails between two disks.
pub async fn link(from: PathBuf, to: PathBuf) -> std::io::Result<()> {
    let work = move || {
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let fresh = to.with_extension("link");
        _ = std::fs::remove_file(&fresh);
        std::fs::hard_link(from, &fresh)?;
        std::fs::rename(&fresh, to).inspect_err(|_| _ = std::fs::remove_file(&fresh))
    };
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)))
}

/// Compares files in the background, but only those that have the same size as another one.
pub async fn run(app: &App) {
    let mut tired = Tired::default();
    loop {
        // Before looking, so that nothing that comes meanwhile is missed.
        let mut news = std::pin::pin!(app.work.notified());
        news.as_mut().enable();
        while !app.stop.is_cancelled() {
            match next(app, &mut tired).await {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    eprintln!("ERROR system files cannot be compared: {e:?}");
                    break;
                }
            }
        }
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = news => {}
            () = tokio::time::sleep(Duration::from_secs(60)) => {}
        }
    }
}

async fn next(app: &App, tired: &mut Tired) -> Result<bool> {
    // Also when the other one is only announced yet. Its sender waits for the answer.
    let sql = format!(
        "SELECT {COLUMNS} FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.hash IS NULL AND f.crc IS NOT NULL AND f.object IS NULL AND f.size >= {SMALLEST}
           AND s.status = 'ready' AND s.offer IS NULL AND f.id NOT IN (SELECT value FROM json_each(?))
           AND EXISTS (SELECT 1 FROM files o JOIN shares t ON t.id = o.share_id
                       WHERE o.size = f.size AND coalesce(o.origin, o.id) <> coalesce(f.origin, f.id)
                         AND t.offer IS NULL AND t.status IN ('uploading', 'ready'))
         ORDER BY f.size LIMIT 1"
    );
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(tired.list())
        .fetch_optional(&app.db)
        .await?;
    let Some(row) = row else { return Ok(false) };
    let path = app.folder(&row.at, &row.share_id).map(|folder| folder.join(&row.id));
    let hash = match path {
        Ok(path) => hash_file(path, row.size as u64, app.stop.clone()).await.ok(),
        Err(_) => None,
    };
    if let Some(hash) = hash {
        remember(app, &row, &hash).await?;
        merge(app, row.size, &hash).await?;
    } else {
        tired.add(&row.id);
    }
    app.hashed.notify_waiters();
    Ok(true)
}

async fn hash_file(path: PathBuf, size: u64, stop: CancellationToken) -> std::io::Result<Vec<u8>> {
    let work = move || {
        let mut file = std::fs::File::open(path)?;
        let (mut hash, mut buffer, mut read) = (blake3::Hasher::new(), vec![0; 1 << 20], 0);
        loop {
            let length = file.read(&mut buffer)?;
            if length == 0 {
                break;
            }
            if stop.is_cancelled() {
                return Err(std::io::Error::other("the server stops"));
            }
            hash.update(&buffer[..length]);
            read += length as u64;
        }
        if read != size {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(hash.finalize().as_bytes().to_vec())
    };
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)))
}

pub async fn remember(app: &App, row: &Row, hash: &[u8]) -> Result<()> {
    sqlx::query("UPDATE files SET hash = ? WHERE size = ? AND coalesce(origin, id) = ? AND crc IS NOT NULL")
        .bind(hash)
        .bind(row.size)
        .bind(&row.kin)
        .execute(&app.db)
        .await?;
    Ok(())
}

/// On every disk, all files with this content become names of the same data.
async fn merge(app: &App, size: i64, hash: &[u8]) -> Result<()> {
    let _turn = app.placing.lock().await;
    let sql = format!(
        "SELECT {COLUMNS} FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.size = ? AND f.hash = ? AND f.crc IS NOT NULL AND f.object IS NULL
           AND s.status = 'ready' AND s.offer IS NULL ORDER BY s.created, f.id"
    );
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(size)
        .bind(hash)
        .fetch_all(&app.db)
        .await?;
    let mut first: HashMap<&str, &Row> = HashMap::new();
    for row in &rows {
        let Ok(path) = app.folder(&row.at, &row.share_id).map(|folder| folder.join(&row.id)) else {
            continue;
        };
        let Some(keeper) = first.get(row.at.place.as_str()) else {
            if tokio::fs::try_exists(&path).await.unwrap_or(false) {
                first.insert(&row.at.place, row);
            }
            continue;
        };
        if keeper.kin == row.kin {
            continue;
        }
        let from = app.folder(&keeper.at, &keeper.share_id)?.join(&keeper.id);
        // Some disks know no second names. Then both stay as they are, which is no harm.
        if link(from, path).await.is_ok() {
            sqlx::query("UPDATE files SET origin = ? WHERE id = ?")
                .bind(&keeper.kin)
                .bind(&row.id)
                .execute(&app.db)
                .await?;
        }
    }
    Ok(())
}
