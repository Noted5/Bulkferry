//! Brings files to another disk, another folder or the S3 storage while their links go on working, and deletes what
//! is left over.

use crate::app::{App, S};
use crate::db;
use crate::error::{Fail, Result};
use crate::log::Category;
use crate::s3::{self, Trouble, part_size};
use crate::storage::{self, At, Spot};
use crate::twins::{COLUMNS, Row, Tired, link, remember};
use crate::users::Admin;
use crate::web::Visitor;
use axum::Json;
use serde_json::{Value, json};
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const BUFFER: usize = 1 << 20;

/// What the settings page shows about it
#[derive(Default)]
pub struct Moving {
    now: Option<Now>,
    pub problem: Option<String>,
}

struct Now {
    done: Arc<AtomicU64>,
    cancel: CancellationToken,
}

enum Stop {
    /// Nothing can go there right now.
    Place(String),
    /// Only this one file has a problem.
    File(String),
    Cancelled,
}

impl From<Trouble> for Stop {
    fn from(trouble: Trouble) -> Self {
        Self::Place(trouble.text)
    }
}

impl From<Fail> for Stop {
    fn from(fail: Fail) -> Self {
        Self::File(fail.message)
    }
}

/// Reads along while a file is copied.
struct Sums {
    crc: crc32fast::Hasher,
    hash: blake3::Hasher,
}

impl Sums {
    fn new() -> Self {
        Self {
            crc: crc32fast::Hasher::new(),
            hash: blake3::Hasher::new(),
        }
    }

    fn add(&mut self, data: &[u8]) {
        self.crc.update(data);
        self.hash.update(data);
    }

    /// The content must be what once arrived here. Otherwise the original stays, damaged or not.
    fn check(self, row: &Row) -> Result<Vec<u8>, Stop> {
        if i64::from(self.crc.finalize()) == row.crc {
            Ok(self.hash.finalize().as_bytes().to_vec())
        } else {
            Err(Stop::File("A file has changed on the disk, so it was not moved".into()))
        }
    }
}

struct Job {
    row: Row,
    goal: At,
    done: Arc<AtomicU64>,
    cancel: CancellationToken,
}

pub async fn run(app: &App) {
    let mut tired = Tired::default();
    loop {
        let mut news = std::pin::pin!(app.work.notified());
        news.as_mut().enable();
        if let Err(e) = round(app, &mut tired).await {
            eprintln!("ERROR system files cannot be moved: {e:?}");
        }
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = news => {}
            () = tokio::time::sleep(Duration::from_secs(60)) => {}
        }
    }
}

async fn round(app: &App, tired: &mut Tired) -> Result<()> {
    clear_leftovers(app).await?;
    let mut problem = None;
    while !app.stop.is_cancelled() {
        let Some((row, goal)) = next(app, tired).await? else {
            break;
        };
        let job = Job {
            row,
            goal,
            done: Arc::default(),
            cancel: app.stop.child_token(),
        };
        app.moving.lock().unwrap().now = Some(Now {
            done: job.done.clone(),
            cancel: job.cancel.clone(),
        });
        let result = bring(app, &job).await;
        app.moving.lock().unwrap().now = None;
        match result {
            Ok(()) => {}
            // The link is gone, or the server stops, or an admin has changed their mind.
            Err(Stop::Cancelled) => clear_leftovers(app).await?,
            Err(Stop::Place(text)) => {
                problem = Some(text);
                break;
            }
            Err(Stop::File(text)) => {
                app.log(Category::System, format!("A file cannot be moved. {text}"))
                    .error()
                    .share(&job.row.share_id)
                    .await;
                tired.add(&job.row.id);
                problem = Some(text);
            }
        }
    }
    app.moving.lock().unwrap().problem = problem;
    clear_leftovers(app).await
}

async fn next(app: &App, tired: &mut Tired) -> Result<Option<(Row, At)>> {
    #[derive(sqlx::FromRow)]
    struct Going {
        #[sqlx(flatten)]
        row: Row,
        goal_place: String,
        goal_folder: String,
    }
    let sql = format!(
        "SELECT {COLUMNS}, f.goal_place, f.goal_folder FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.goal_place IS NOT NULL AND f.crc IS NOT NULL AND s.status = 'ready' AND s.offer IS NULL
           AND f.id NOT IN (SELECT value FROM json_each(?)) ORDER BY s.created, f.position LIMIT 1"
    );
    let found: Option<Going> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(tired.list())
        .fetch_optional(&app.db)
        .await?;
    Ok(found.map(|going| {
        let goal = At {
            place: going.goal_place,
            folder: going.goal_folder,
        };
        (going.row, goal)
    }))
}

async fn write_down(app: &App, at: &At, row: &Row, object: Option<&str>) -> Result<i64> {
    let done = sqlx::query("INSERT INTO leftovers (place, folder, share_id, file_id, object) VALUES (?, ?, ?, ?, ?)")
        .bind(&at.place)
        .bind(&at.folder)
        .bind(&row.share_id)
        .bind(&row.id)
        .bind(object)
        .execute(&app.db)
        .await?;
    Ok(done.last_insert_rowid())
}

/// Copy, change the record, delete the original. In this order, there is a whole file at every moment.
async fn bring(app: &App, job: &Job) -> Result<(), Stop> {
    let Job { row, goal, .. } = job;
    let failed = |e: sqlx::Error| Stop::File(Fail::from(e).message);
    if *goal == row.at {
        sqlx::query("UPDATE files SET goal_place = NULL, goal_folder = NULL WHERE id = ?")
            .bind(&row.id)
            .execute(&app.db)
            .await
            .map_err(failed)?;
        return Ok(());
    }
    // Perhaps its content is there already.
    let sql = format!(
        "SELECT {COLUMNS} FROM files f WHERE f.place = ? AND f.id <> ? AND f.size = ? AND f.crc IS NOT NULL
           AND (coalesce(f.origin, f.id) = ? OR f.hash = ?) LIMIT 1"
    );
    let twin: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&goal.place)
        .bind(&row.id)
        .bind(row.size)
        .bind(&row.kin)
        .bind(&row.hash)
        .fetch_optional(&app.db)
        .await
        .map_err(failed)?;
    let (object, note, hash) = if goal.is_cloud() {
        let cloud = app
            .s3()
            .ok_or_else(|| Stop::Place("The S3 storage is not set up".into()))?;
        // Within the storage, a file only gets another folder in its name. That is not worth a copy.
        if let Some(object) = row.object.clone().or(twin.and_then(|twin| twin.object)) {
            (Some(object), None, None)
        } else {
            let object = cloud.object(&goal.folder, &row.id);
            let note = write_down(app, goal, row, Some(&object)).await?;
            let hash = up(app, job, &cloud, &object, note).await?;
            (Some(object), Some(note), Some(hash))
        }
    } else {
        let folder = app.folder(goal, &row.share_id).map_err(|e| Stop::Place(e.message))?;
        let to = folder.join(&row.id);
        let note = write_down(app, goal, row, None).await?;
        let hash = down(app, job, twin.as_ref(), to).await?;
        (None, Some(note), hash)
    };

    let (old, new) = (
        app.thumb(&row.at, &row.share_id, &row.id)?,
        app.thumb(goal, &row.share_id, &row.id)?,
    );
    let _turn = app.placing.lock().await;
    if row.thumb && old != new {
        if let Some(folder) = new.parent() {
            _ = tokio::fs::create_dir_all(folder).await;
        }
        _ = tokio::fs::copy(&old, &new).await;
    }
    let mut tx = db::write(&app.db).await.map_err(failed)?;
    // Somebody may have deleted the link, or stopped the move.
    let done = sqlx::query(
        "UPDATE files SET place = ?1, folder = ?2, object = ?3, goal_place = NULL, goal_folder = NULL
         WHERE id = ?4 AND place = ?5 AND folder = ?6 AND goal_place = ?1 AND goal_folder = ?2",
    )
    .bind(&goal.place)
    .bind(&goal.folder)
    .bind(&object)
    .bind(&row.id)
    .bind(&row.at.place)
    .bind(&row.at.folder)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if done.rows_affected() == 0 {
        return Err(Stop::Cancelled);
    }
    if let Some(note) = note {
        sqlx::query("DELETE FROM leftovers WHERE id = ?")
            .bind(note)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
    }
    sqlx::query("INSERT INTO leftovers (place, folder, share_id, file_id, object) VALUES (?, ?, ?, ?, ?)")
        .bind(&row.at.place)
        .bind(&row.at.folder)
        .bind(&row.share_id)
        .bind(&row.id)
        .bind(&row.object)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    tx.commit().await.map_err(failed)?;
    if row.thumb && old != new {
        _ = tokio::fs::remove_file(&old).await;
    }
    drop(_turn);
    if let Some(hash) = hash {
        remember(app, row, &hash).await?;
    }
    clear_leftovers(app).await?;
    Ok(())
}

/// From a disk to the S3 storage
async fn up(app: &App, job: &Job, cloud: &s3::S3, object: &str, note: i64) -> Result<Vec<u8>, Stop> {
    let row = &job.row;
    let Spot::Disk(from) = app.spot(&row.at, row.object.as_deref(), &row.share_id, &row.id)? else {
        return Err(Stop::File("It is there already".into()));
    };
    let size = row.size as u64;
    let part = part_size(size);
    let read_error = |e: std::io::Error| Stop::File(format!("It cannot be read: {e}"));
    let mut open = Some((std::fs::File::open(from).map_err(read_error)?, Sums::new()));
    let upload = if size > part {
        let upload = cloud.begin(object).await?;
        sqlx::query("UPDATE leftovers SET upload = ? WHERE id = ?")
            .bind(&upload)
            .bind(note)
            .execute(&app.db)
            .await
            .map_err(|e| Stop::File(Fail::from(e).message))?;
        Some(upload)
    } else {
        None
    };
    let mut names = Vec::new();
    let mut left = size;
    loop {
        if job.cancel.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        let length = left.min(part) as usize;
        let (mut file, mut sums) = open.take().expect("it comes back below");
        let read = tokio::task::spawn_blocking(move || {
            let mut data = vec![0; length];
            file.read_exact(&mut data)?;
            sums.add(&data);
            Ok((data, file, sums))
        });
        let (data, file, sums) = read.await.map_err(|e| Stop::File(e.to_string()))?.map_err(read_error)?;
        left -= length as u64;
        match &upload {
            Some(upload) => {
                let name = tokio::select! {
                    () = job.cancel.cancelled() => return Err(Stop::Cancelled),
                    name = cloud.part(object, upload, names.len() as u64 + 1, &data) => name?,
                };
                names.push(name);
                open = Some((file, sums));
            }
            None => {
                let hash = sums.check(row)?;
                cloud.put(object, &data).await?;
                return Ok(hash);
            }
        }
        job.done.fetch_add(length as u64, Ordering::Relaxed);
        if left == 0 {
            break;
        }
    }
    let (_, sums) = open.expect("the last part gave it back");
    // Before the parts become a file
    let hash = sums.check(row)?;
    cloud
        .finish(object, upload.as_deref().unwrap_or_default(), &names)
        .await?;
    Ok(hash)
}

/// To a disk, from another one or from the S3 storage. On the same disk, the data stays and only gets another name.
async fn down(app: &App, job: &Job, twin: Option<&Row>, to: PathBuf) -> Result<Option<Vec<u8>>, Stop> {
    let row = &job.row;
    for near in [Some(row), twin].into_iter().flatten() {
        if near.at.place != job.goal.place {
            continue;
        }
        if let Ok(Spot::Disk(from)) = app.spot(&near.at, near.object.as_deref(), &near.share_id, &near.id)
            && link(from, to.clone()).await.is_ok()
        {
            return Ok(None);
        }
    }
    let disks = storage::disks(app).await?;
    let room = disks.iter().find(|disk| disk.place == job.goal.place);
    let room = room.ok_or_else(|| Stop::Place("The disk is not connected to the server".into()))?;
    if room.usable < row.size {
        return Err(Stop::Place(format!("{} has no more room", room.name)));
    }
    let write_error = |e: std::io::Error| Stop::Place(format!("The disk cannot be written to: {e}"));
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(write_error)?;
    }
    let mut file = std::fs::File::create(&to).map_err(write_error)?;
    let hash = match app.spot(&row.at, row.object.as_deref(), &row.share_id, &row.id)? {
        Spot::Disk(from) => {
            let (row, done, cancel) = (row.clone(), job.done.clone(), job.cancel.clone());
            let work = move || {
                let read_error = |e: std::io::Error| Stop::File(format!("It cannot be read: {e}"));
                let mut from = std::fs::File::open(from).map_err(read_error)?;
                let (mut sums, mut buffer) = (Sums::new(), vec![0; BUFFER]);
                loop {
                    if cancel.is_cancelled() {
                        return Err(Stop::Cancelled);
                    }
                    let length = from.read(&mut buffer).map_err(read_error)?;
                    if length == 0 {
                        break;
                    }
                    file.write_all(&buffer[..length]).map_err(write_error)?;
                    sums.add(&buffer[..length]);
                    done.fetch_add(length as u64, Ordering::Relaxed);
                }
                file.sync_all().map_err(write_error)?;
                sums.check(&row)
            };
            tokio::task::spawn_blocking(work)
                .await
                .map_err(|e| Stop::File(e.to_string()))??
        }
        Spot::Cloud(object) => {
            let cloud = app
                .s3()
                .ok_or_else(|| Stop::Place("The S3 storage is not set up".into()))?;
            let (mut sums, mut at) = (Sums::new(), 0);
            while at < row.size as u64 {
                let length = (row.size as u64 - at).min(part_size(0));
                let data = tokio::select! {
                    () = job.cancel.cancelled() => return Err(Stop::Cancelled),
                    data = cloud.get(&object, at, length) => data?,
                };
                let written = tokio::task::spawn_blocking(move || {
                    file.write_all(&data)?;
                    sums.add(&data);
                    Ok((file, sums))
                });
                (file, sums) = written
                    .await
                    .map_err(|e| Stop::File(e.to_string()))?
                    .map_err(write_error)?;
                at += length;
                job.done.fetch_add(length, Ordering::Relaxed);
            }
            file.sync_all().map_err(write_error)?;
            sums.check(row)?
        }
    };
    Ok(Some(hash))
}

#[derive(sqlx::FromRow)]
struct Leftover {
    id: i64,
    #[sqlx(flatten)]
    at: At,
    share_id: String,
    file_id: String,
    object: Option<String>,
    upload: Option<String>,
}

/// Only here is something deleted that was moved or shared. What still belongs to a file stays.
pub async fn clear_leftovers(app: &App) -> Result<()> {
    let all: Vec<Leftover> = sqlx::query_as("SELECT * FROM leftovers ORDER BY id")
        .fetch_all(&app.db)
        .await?;
    let mut away = false;
    for one in all {
        let gone = match &one.object {
            Some(object) => {
                if away || app.stop.is_cancelled() {
                    continue;
                }
                let gone = clear_cloud(app, object, one.upload.as_deref()).await?;
                away = !gone;
                gone
            }
            None => clear_disk(app, &one).await?,
        };
        if gone {
            sqlx::query("DELETE FROM leftovers WHERE id = ?")
                .bind(one.id)
                .execute(&app.db)
                .await?;
        }
    }
    Ok(())
}

/// `false`: later. Nothing new can start to use an object without files, because others take it only from a file.
async fn clear_cloud(app: &App, object: &str, upload: Option<&str>) -> Result<bool> {
    let used: i64 = sqlx::query_scalar("SELECT count(*) FROM files WHERE object = ?")
        .bind(object)
        .fetch_one(&app.db)
        .await?;
    let Some(cloud) = app.s3() else { return Ok(used > 0) };
    if let Some(upload) = upload
        && cloud.give_up(object, upload).await.is_err()
    {
        return Ok(false);
    }
    Ok(used > 0 || cloud.delete(object).await.is_ok())
}

async fn clear_disk(app: &App, one: &Leftover) -> Result<bool> {
    // The disk may come back.
    let Ok(folder) = app.folder(&one.at, &one.share_id) else {
        return Ok(false);
    };
    let _turn = app.placing.lock().await;
    let there: i64 = sqlx::query_scalar("SELECT count(*) FROM files WHERE id = ? AND place = ? AND folder = ?")
        .bind(&one.file_id)
        .bind(&one.at.place)
        .bind(&one.at.folder)
        .fetch_one(&app.db)
        .await?;
    if there > 0 {
        return Ok(true);
    }
    match tokio::fs::remove_file(folder.join(&one.file_id)).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Ok(false),
        _ => {}
    }
    // Works only if it is empty, and that is what we want.
    _ = tokio::fs::remove_dir(folder).await;
    Ok(true)
}

/// Files that neither lie nor are on their way where a new file with their name would go
async fn misplaced(app: &App) -> Result<Vec<(String, i64, At)>> {
    #[derive(sqlx::FromRow)]
    struct Lying {
        id: String,
        path: String,
        size: i64,
        #[sqlx(flatten)]
        at: At,
    }
    let files: Vec<Lying> = sqlx::query_as(
        "SELECT f.id, f.path, f.size, coalesce(f.goal_place, f.place) AS place,
                coalesce(f.goal_folder, f.folder) AS folder
         FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.crc IS NOT NULL AND s.status = 'ready' AND s.offer IS NULL",
    )
    .fetch_all(&app.db)
    .await?;
    let away = files.into_iter().filter_map(|file| {
        let home = app.home_for(&file.path);
        let wanted = home.goal.unwrap_or(home.at);
        // Within the S3 storage, folders are only names.
        let same = wanted == file.at || (wanted.is_cloud() && file.at.is_cloud());
        (!same).then_some((file.id, file.size, wanted))
    });
    Ok(away.collect())
}

/// For the page about the storage
pub async fn state(app: &App) -> Result<Value> {
    let (files, size): (i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(f.size), 0) FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.goal_place IS NOT NULL AND f.crc IS NOT NULL AND s.status = 'ready' AND s.offer IS NULL",
    )
    .fetch_one(&app.db)
    .await?;
    let elsewhere = misplaced(app).await?;
    let moving = app.moving.lock().unwrap();
    let done = moving.now.as_ref().map_or(0, |now| now.done.load(Ordering::Relaxed)) as i64;
    Ok(json!({
        "files": files, "size": (size - done).max(0), "problem": moving.problem,
        "elsewhere": { "files": elsewhere.len(), "size": elsewhere.iter().map(|(_, size, _)| size).sum::<i64>() },
    }))
}

/// Everything goes where the settings send new files.
pub async fn start(app: S, Admin(admin): Admin, visitor: Visitor) -> Result<Json<Value>> {
    let files = misplaced(&app).await?;
    let mut tx = db::write(&app.db).await?;
    for (file, _, goal) in &files {
        sqlx::query("UPDATE files SET goal_place = ?, goal_folder = ? WHERE id = ?")
            .bind(&goal.place)
            .bind(&goal.folder)
            .bind(file)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    app.moving.lock().unwrap().problem = None;
    app.work.notify_waiters();
    let words = crate::shares::count(files.len(), "file");
    app.audit(&admin, &visitor, "storage.move", "", &words).await?;
    state(&app).await.map(Json)
}

/// What has moved stays there, and everything else stays where it is.
pub async fn stop(app: S, Admin(admin): Admin, visitor: Visitor) -> Result<Json<Value>> {
    sqlx::query("UPDATE files SET goal_place = NULL, goal_folder = NULL WHERE goal_place IS NOT NULL")
        .execute(&app.db)
        .await?;
    {
        let mut moving = app.moving.lock().unwrap();
        moving.problem = None;
        if let Some(now) = &moving.now {
            now.cancel.cancel();
        }
    }
    app.audit(&admin, &visitor, "storage.move", "", "stopped").await?;
    state(&app).await.map(Json)
}
