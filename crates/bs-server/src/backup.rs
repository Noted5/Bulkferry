//! Settings, accounts, records and the key of the server in one encrypted file. Uploaded files are not in it.

use crate::app::S;
use crate::crypt::{self, Key};
use crate::db::{self, Db};
use crate::error::{Fail, Result};
use crate::users::Admin;
use crate::web::{In, Visitor};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::Json;
use axum::body::Bytes;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse as _, Response};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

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

pub async fn make(data: &Path, db: &Db, key: &Key, passphrase: &str) -> Result<Vec<u8>, String> {
    if passphrase.chars().count() < 10 {
        return Err("The passphrase needs at least 10 characters. Without it, nobody can open the backup".into());
    }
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
    let salt: [u8; SALT] = crypt::random();
    let sealed = passphrase_key(passphrase, &salt)
        .await
        .seal("backup", &[&key.0[..], &result?].concat());
    Ok([MAGIC, &salt, &sealed].concat())
}

/// Checks everything and puts it next to the data. The next start takes it over.
pub async fn prepare(data: &Path, backup: &[u8], passphrase: &str) -> Result<(), String> {
    let (salt, sealed) = backup
        .strip_prefix(MAGIC)
        .and_then(|rest| rest.split_at_checked(SALT))
        .ok_or("This is not a backup of BulkShare Server, or it comes from a newer version")?;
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
    let file = temporary.join("bulkshare.db");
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
    if ready.join("bulkshare.db").exists() {
        for old in ["bulkshare.db-wal", "bulkshare.db-shm"] {
            match std::fs::remove_file(data.join(old)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        std::fs::rename(ready.join("bulkshare.db"), data.join("bulkshare.db"))?;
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
            format!("attachment; filename=\"bulkshare-{day}.backup\""),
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
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        app.restart();
    });
    Ok(Json(
        json!({ "ok": true, "message": "The server starts again with the backup. Then sign in with the login from the backup" }),
    ))
}
