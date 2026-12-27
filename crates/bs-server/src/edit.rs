//! Changing a link that works already: files come, go and come back. Nothing is lost at once.

use crate::app::{App, S};
use crate::crypt;
use crate::db;
use crate::error::{Fail, Result};
use crate::shares::{self, File, NewFile, Share, Status, bytes, count, details, noted};
use crate::storage::At;
use crate::users::{Scope, User};
use crate::web::{In, Visitor};
use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use bs_core::now_ms;
use serde::Deserialize;
use serde_json::{Value, json};

async fn live(app: &App, user: &User, id: &str) -> Result<Share> {
    let share = Share::by_id(app, id).await?;
    share.check_owner(user, Scope::Manage)?;
    let ready = share.status == Status::Ready && share.offer.is_none();
    if !ready || share.expires.is_some_and(|end| end <= now_ms()) {
        return Err(Fail::conflict("over", "This works only with a link that is ready"));
    }
    Ok(share)
}

/// The limits of whoever owns the link, also when an admin changes it
async fn owner(app: &App, share: &Share) -> Result<Option<User>> {
    match &share.owner {
        Some(id) => User::owner(app, id).await.map(Some),
        None => Ok(None),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Add {
    files: Vec<NewFile>,
}

/// Reserves the place for more files. They appear in the link once their upload is completed,
/// and replace files with the same name.
pub async fn add_files(
    app: S,
    user: User,
    visitor: Visitor,
    Path(id): Path<String>,
    In(add): In<Add>,
) -> Result<(StatusCode, Json<Value>)> {
    user.may(Scope::Upload)?;
    let share = live(&app, &user, &id).await?;
    share.check_readable()?;
    let (files, size) = shares::check_files(&app, &add.files)?;
    let owner = owner(&app, &share).await?;
    let kept: i64 = share
        .files(&app)
        .await?
        .iter()
        .filter(|old| !files.iter().any(|new| new.path == old.path))
        .map(|file| file.size)
        .sum();
    shares::check_size(&app, owner.as_ref(), None, kept + size)?;
    let _turn = app.reserving.lock().await;
    let places = files.iter().map(|file| (file.home.at.place.as_str(), file.size));
    shares::check_space(&app, owner.as_ref(), places).await?;
    let (token, now) = (crypt::token("bsu_"), now_ms());
    let mut tx = db::write(&app.db).await?;
    let first: i64 = sqlx::query_scalar("SELECT coalesce(max(position), 0) + 1 FROM files WHERE share_id = ?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    let mut answer = shares::insert_files(&mut tx, &id, first, &files).await?;
    sqlx::query("UPDATE shares SET size = size + ?, upload_token = ?, active = ? WHERE id = ?")
        .bind(size)
        .bind(crypt::fingerprint(&token))
        .bind(now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    if let Some(owner) = &owner {
        shares::mark_known(&app, &owner.id, &files, &mut answer).await?;
    }
    let message = format!("Adding {}, {}", count(files.len(), "file"), bytes(size));
    noted(&app, &user, &visitor, &share, "share.add_files", &message).await?;
    let url = format!("{}/s/{}", app.base(&visitor), share.slug);
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "url": url, "upload_token": token, "files": answer })),
    ))
}

async fn find(app: &App, share: &Share, file: &str) -> Result<File> {
    for list in [
        share.files(app).await?,
        share.old(app).await?,
        share.pending(app).await?,
    ] {
        if let Some(found) = list.into_iter().find(|one| one.id == file) {
            return Ok(found);
        }
    }
    Err(Fail::not_found())
}

/// What lies in the S3 storage is deleted later, when no other file needs it. `column` is `id` or `share_id`.
pub async fn leave_objects(tx: &mut db::Tx, column: &'static str, value: &str) -> Result<()> {
    let sql = format!(
        "INSERT INTO leftovers (place, folder, share_id, file_id, object)
         SELECT place, folder, share_id, id, object FROM files WHERE {column} = ? AND object IS NOT NULL"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(value)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// First the file, then its record, so that a crash cannot leave a file that nobody knows.
pub async fn delete_file(app: &App, share: &str, file: &str) -> Result<()> {
    let _turn = app.placing.lock().await;
    let at: At = sqlx::query_as("SELECT place, folder FROM files WHERE id = ?")
        .bind(file)
        .fetch_optional(&app.db)
        .await?
        .unwrap_or_default();
    let mut paths = vec![app.thumb(&at, share, file)?];
    if !at.is_cloud() {
        paths.push(app.folder(&at, share)?.join(file));
    }
    for path in paths {
        match tokio::fs::remove_file(path).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    let mut tx = db::write(&app.db).await?;
    sqlx::query("UPDATE shares SET size = size - coalesce((SELECT size FROM files WHERE id = ?1), 0) WHERE id = ?2")
        .bind(file)
        .bind(share)
        .execute(&mut *tx)
        .await?;
    leave_objects(&mut tx, "id", file).await?;
    sqlx::query("DELETE FROM files WHERE id = ?")
        .bind(file)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    app.work.notify_waiters();
    Ok(())
}

/// A file of the link becomes an old version. An old version, or an unfinished addition, is deleted for good.
pub async fn remove_file(
    app: S,
    user: User,
    visitor: Visitor,
    Path((id, file)): Path<(String, String)>,
) -> Result<Json<Value>> {
    let share = live(&app, &user, &id).await?;
    let found = find(&app, &share, &file).await?;
    let message = if found.replaced.is_some() || found.crc.is_none() {
        delete_file(&app, &id, &file).await?;
        "An old version was deleted"
    } else {
        // In one step, so that two requests at the same time cannot take away the last two files.
        let done = sqlx::query(
            "UPDATE files SET replaced = ?1 WHERE id = ?2
             AND (SELECT count(*) FROM files WHERE share_id = ?3 AND replaced IS NULL AND crc IS NOT NULL) > 1",
        )
        .bind(now_ms())
        .bind(&file)
        .bind(&id)
        .execute(&app.db)
        .await?;
        if done.rows_affected() == 0 {
            return Err(Fail::conflict(
                "last_file",
                "This is the last file. Withdraw the link instead",
            ));
        }
        app.hub.cut(&id);
        app.tidy.notify_one();
        "A file was removed"
    };
    noted(&app, &user, &visitor, &share, "share.remove_file", message).await?;
    details(&app, &visitor, &share).await.map(Json)
}

/// An old version comes back. What has its name now becomes an old version itself.
pub async fn restore_file(
    app: S,
    user: User,
    visitor: Visitor,
    Path((id, file)): Path<(String, String)>,
) -> Result<Json<Value>> {
    let share = live(&app, &user, &id).await?;
    let old = share
        .old(&app)
        .await?
        .into_iter()
        .find(|one| one.id == file)
        .ok_or_else(Fail::not_found)?;
    let now: i64 = share
        .files(&app)
        .await?
        .iter()
        .filter(|one| one.path != old.path)
        .map(|one| one.size)
        .sum();
    shares::check_size(&app, owner(&app, &share).await?.as_ref(), None, now + old.size)?;
    let mut tx = db::write(&app.db).await?;
    sqlx::query(
        "UPDATE files SET replaced = ? WHERE share_id = ? AND path = ? AND replaced IS NULL AND crc IS NOT NULL",
    )
    .bind(now_ms())
    .bind(&id)
    .bind(&old.path)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE files SET replaced = NULL WHERE id = ?")
        .bind(&file)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    noted(
        &app,
        &user,
        &visitor,
        &share,
        "share.restore_file",
        "An old version came back",
    )
    .await?;
    details(&app, &visitor, &share).await.map(Json)
}

/// Undoes a withdrawal.
pub async fn restore(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    let share = Share::by_id(&app, &id).await?;
    share.check_owner(&user, Scope::Manage)?;
    let done = sqlx::query(
        "UPDATE shares SET status = 'ready', ended = NULL, purge = NULL
         WHERE id = ?1 AND status = 'revoked' AND deleted IS NULL AND purge > ?2 AND (expires IS NULL OR expires > ?2)",
    )
    .bind(&id)
    .bind(now_ms())
    .execute(&app.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::conflict("over", "It is too late. This link cannot come back"));
    }
    app.hub.renew(&id);
    noted(
        &app,
        &user,
        &visitor,
        &share,
        "share.restore",
        "A withdrawn link came back",
    )
    .await?;
    details(&app, &visitor, &Share::by_id(&app, &id).await?).await.map(Json)
}

/// Another link with the same files. On the disk, both share them.
pub async fn copy(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<(StatusCode, Json<Value>)> {
    user.may(Scope::Upload)?;
    let share = live(&app, &user, &id).await?;
    let files = share.files(&app).await?;
    let size = files.iter().map(|file| file.size).sum();
    shares::check_size(&app, Some(&user), None, size)?;
    // As long as the original was meant to work, if that is still allowed
    let most = shares::smallest(app.settings().max_lifetime, user.lifetime_limit);
    let lifetime = shares::smallest(share.lifetime, most);
    let _turn = app.reserving.lock().await;
    let _placing = app.placing.lock().await;
    // Nothing may have moved since the list was made.
    let files = share.files(&app).await?;
    let places = files
        .iter()
        .filter(|file| file.object.is_none())
        .map(|file| (file.at.place.as_str(), file.size));
    shares::check_space(&app, Some(&user), places).await?;

    // Starts as an upload. If the server stops in the middle, it is cleaned up like one.
    let (new, slug, now) = (crypt::id(), crypt::id(), now_ms());
    let copies: Vec<(String, File)> = files.into_iter().map(|file| (crypt::id(), file)).collect();
    let mut tx = db::write(&app.db).await?;
    sqlx::query(
        "INSERT INTO shares (id, slug, owner, status, title, message, sender, password, as_zip, card, size, created, active, lifetime,
                             opens, audience, accent, accent_color, background, encrypted)
         SELECT ?1, ?2, ?3, 'uploading', title, message, sender, password, as_zip, card, ?4, ?5, ?5, ?6,
                opens, audience, accent, accent_color, background, encrypted FROM shares WHERE id = ?7",
    )
    .bind(&new)
    .bind(&slug)
    .bind(&user.id)
    .bind(size)
    .bind(now)
    .bind(lifetime)
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    for sql in [
        "INSERT INTO guests (share_id, user_id) SELECT ?1, user_id FROM guests WHERE share_id = ?2",
        "INSERT INTO sealed (share_id, data) SELECT ?1, data FROM sealed WHERE share_id = ?2",
    ] {
        sqlx::query(sql).bind(&new).bind(&id).execute(&mut *tx).await?;
    }
    for (name, file) in &copies {
        sqlx::query(
            "INSERT INTO files (id, share_id, position, path, size, modified, quarantine, thumb, origin, place, folder,
                                object, hash, goal_place, goal_folder)
             SELECT ?1, ?2, position, path, size, modified, quarantine, thumb, coalesce(origin, id), place, folder,
                    object, hash, goal_place, goal_folder
             FROM files WHERE id = ?3",
        )
        .bind(name)
        .bind(&new)
        .bind(&file.id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    if share.background.is_some() {
        crate::look::copy(&app, &id, &new)?;
    }
    // On the same disk, or they could not share their room there.
    let names = copies.iter().map(|(name, file)| {
        let thumbs = (app.thumb(&file.at, &id, &file.id)?, app.thumb(&file.at, &new, name)?);
        let mut pairs = Vec::new();
        if file.thumb {
            pairs.push(thumbs);
        }
        // In the S3 storage, both use the same object.
        if file.object.is_none() {
            pairs.push((
                app.folder(&file.at, &id)?.join(&file.id),
                app.folder(&file.at, &new)?.join(name),
            ));
        }
        Ok(pairs)
    });
    let names = names.collect::<Result<Vec<_>>>()?;
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        for (from, to) in names.into_iter().flatten() {
            if let Some(folder) = to.parent() {
                std::fs::create_dir_all(folder)?;
            }
            same_data(&from, &to)?;
        }
        Ok(())
    })
    .await
    .map_err(Fail::internal)??;

    let mut tx = db::write(&app.db).await?;
    for (name, file) in &copies {
        sqlx::query("UPDATE files SET crc = ? WHERE id = ?")
            .bind(file.crc)
            .bind(name)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE shares SET status = 'ready', ready = ?1, expires = max(?1, coalesce(opens, 0)) + lifetime WHERE id = ?2")
        .bind(now)
        .bind(&new)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    noted(&app, &user, &visitor, &share, "share.copy", "A link was copied").await?;
    let view = details(&app, &visitor, &Share::by_id(&app, &new).await?).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// A second name for the same file. Some disks cannot do that, then it is a real copy.
fn same_data(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(|_| ()))
}
