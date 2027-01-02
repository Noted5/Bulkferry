//! Ends shares on time and removes their files. It works from the database alone,
//! so a crash at any point only delays it until the next start.

use crate::app::App;
use crate::error::Result;
use crate::log::Category;
use crate::settings::DAY;
use crate::shares::{Status, count};
use crate::storage::At;
use bf_core::now_ms;
use std::path::PathBuf;
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(20);
const UNFINISHED_FOR: i64 = DAY;
/// So long an old link can say that it is over.
const REMEMBERED_FOR: i64 = 30 * DAY;
const AUDIT_FOR: i64 = 365 * DAY;

pub async fn run(app: &App) {
    if let Err(e) = lost_files(app).await {
        app.log(Category::System, format!("The files cannot be checked: {e:?}"))
            .error()
            .await;
    }
    loop {
        if let Err(e) = round(app).await {
            app.log(Category::System, format!("Cleaning up failed: {e:?}"))
                .error()
                .await;
        }
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = app.tidy.notified() => {}
            () = tokio::time::sleep(EVERY) => {}
        }
    }
}

pub async fn round(app: &App) -> Result<()> {
    let now = now_ms();
    crate::rooms::tidy(app, now).await?;
    let expired: Vec<String> = sqlx::query_scalar(
        "UPDATE shares SET status = 'expired', ended = ?1 WHERE status = 'ready' AND expires <= ?1 RETURNING id",
    )
    .bind(now)
    .fetch_all(&app.db)
    .await?;
    for id in &expired {
        app.hub.changed(id);
        app.log(Category::Share, "Link expired").share(id).await;
    }
    let candidates: Vec<String> = sqlx::query_scalar("SELECT id FROM shares WHERE status = 'uploading' AND active < ?")
        .bind(now - UNFINISHED_FOR)
        .fetch_all(&app.db)
        .await?;
    for id in candidates.iter().filter(|id| !app.hub.is_writing(id)) {
        sqlx::query("UPDATE shares SET status = 'failed', ended = ? WHERE id = ? AND status = 'uploading'")
            .bind(now)
            .bind(id)
            .execute(&app.db)
            .await?;
        app.hub.end(id);
        app.log(
            Category::Upload,
            "An unfinished upload was given up after a day of silence",
        )
        .share(id)
        .warning()
        .await;
    }

    let over: Vec<(String, Status)> =
        sqlx::query_as("SELECT id, status FROM shares WHERE deleted IS NULL AND status NOT IN ('uploading', 'ready') AND (purge IS NULL OR purge <= ?)",
    )
    .bind(now)
            .fetch_all(&app.db)
            .await?;
    for (id, status) in over {
        if status != Status::Expired && app.hub.is_writing(&id) {
            app.hub.end(&id);
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let turn = app.placing.lock().await;
        if !delete_folders(app, &id).await? {
            continue;
        }
        crate::look::remove(app, &id)?;
        // Files first, then the record. The other way round, a crash could leave files that nobody knows.
        let mut tx = crate::db::write(&app.db).await?;
        crate::edit::leave_objects(&mut tx, "share_id", &id).await?;
        sqlx::query("DELETE FROM files WHERE share_id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE shares SET deleted = ?, title = '', message = '', sender = '', password = NULL, upload_token = NULL, background = NULL WHERE id = ?",
        )
        .bind(now_ms())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM sealed WHERE share_id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        // Who got the link is nobody's business any more. The rows still count for the limit of the day.
        sqlx::query("UPDATE mails SET recipient = '', letter = NULL, next = NULL WHERE share_id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        drop(turn);
        app.work.notify_waiters();
        app.log(Category::Share, "The files were deleted").share(&id).await;
    }

    crate::devices::tidy(app).await?;
    crate::mail::warn(app).await?;
    let settings = app.settings();
    old_files(app, now, now - i64::from(settings.version_days) * DAY).await?;
    crate::stats::stored(app).await?;
    for (sql, before) in [
        ("DELETE FROM shares WHERE deleted < ?", now - REMEMBERED_FOR),
        ("DELETE FROM sessions WHERE expires < ?", now),
        ("DELETE FROM invites WHERE expires < ?", now),
        ("DELETE FROM resets WHERE expires < ?", now),
        ("DELETE FROM pickups WHERE time < ?", now - 7 * DAY),
        (
            "DELETE FROM logs WHERE time < ?",
            now - i64::from(settings.log_days) * DAY,
        ),
        ("DELETE FROM audit WHERE time < ?", now - AUDIT_FOR),
    ] {
        sqlx::query(sql).bind(before).execute(&app.db).await?;
    }
    app.limits.clean();
    app.hub.clean();
    Ok(())
}

/// `false` if something is left. Then the record stays too, and the next round tries again.
async fn delete_folders(app: &App, share: &str) -> Result<bool> {
    let mut done = true;
    for at in app.folders_of(share).await? {
        // The health page says that a disk is missing. Its files are deleted when it is back.
        let Ok(folder) = app.folder(&at, share) else {
            done = false;
            continue;
        };
        match tokio::fs::remove_dir_all(folder).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                app.log(Category::System, format!("Files of an old link cannot be deleted: {e}"))
                    .error()
                    .share(share)
                    .await;
                done = false;
            }
            _ => {}
        }
    }
    Ok(done)
}

/// Old versions, and additions to a link that were never finished
async fn old_files(app: &App, now: i64, versions_before: i64) -> Result<()> {
    let files: Vec<(String, String)> = sqlx::query_as(
        "SELECT f.id, f.share_id FROM files f JOIN shares s ON s.id = f.share_id
         WHERE s.status = 'ready' AND (f.replaced <= ?1 OR (f.crc IS NULL AND s.active < ?2))",
    )
    .bind(versions_before)
    .bind(now - UNFINISHED_FOR)
    .fetch_all(&app.db)
    .await?;
    for (file, share) in files.iter().filter(|(_, share)| !app.hub.is_writing(share)) {
        // One that cannot go now, for example because its disk is away, must not stop everything else.
        let draft = match crate::edit::delete_file(app, share, file).await {
            Ok(()) => app.log(Category::Share, "An old version was deleted"),
            Err(e) if e.code == "folder_missing" => continue,
            Err(_) => app
                .log(Category::System, "An old version cannot be deleted. It is tried again")
                .error(),
        };
        draft.share(share).await;
    }
    Ok(())
}

/// After restoring a backup, links may point to files that are gone.
async fn lost_files(app: &App) -> Result<()> {
    let files: Vec<(String, String, i64, String, String)> = sqlx::query_as(
        "SELECT s.id, f.id, f.size, f.place, f.folder FROM files f JOIN shares s ON s.id = f.share_id WHERE s.status = 'ready' AND f.crc IS NOT NULL AND f.object IS NULL ORDER BY s.id",
    )
    .fetch_all(&app.db)
    .await?;
    let files: Vec<(String, Option<PathBuf>, i64)> = files
        .into_iter()
        .map(|(share, file, size, place, folder)| {
            let path = app
                .folder(&At { place, folder }, &share)
                .ok()
                .map(|path| path.join(file));
            (share, path, size)
        })
        .collect();
    let mut lost: Vec<String> = tokio::task::spawn_blocking(move || {
        let there = |path: &Option<PathBuf>, size: i64| {
            let found = path.as_ref().and_then(|path| std::fs::metadata(path).ok());
            found.is_some_and(|file| file.len() == size as u64)
        };
        files
            .into_iter()
            .filter(|(_, path, size)| !there(path, *size))
            .map(|(share, ..)| share)
            .collect()
    })
    .await
    .map_err(crate::error::Fail::internal)?;
    lost.dedup();
    if lost.is_empty() {
        return Ok(());
    }
    // An unplugged disk looks the same as deleted files, so nothing is thrown away here.
    let message = format!(
        "{} without files on the disk. Is the folder for uploads the right one?",
        count(lost.len(), "link")
    );
    app.log(Category::System, message).error().await;
    Ok(())
}
