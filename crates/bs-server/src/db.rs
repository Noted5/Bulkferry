use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous};
use std::path::Path;
use std::time::Duration;

/// Every step brings the database to the next version. Never change one that was released.
const STEPS: [&str; 1] = [include_str!("schema.sql")];

pub type Db = SqlitePool;
pub type Tx = sqlx::Transaction<'static, sqlx::Sqlite>;

pub async fn open(file: &Path) -> Result<Db, String> {
    let options = SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        // A crash of the computer can lose the last moments, never damage the file.
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        // The container has no folder for temporary files.
        .pragma("temp_store", "MEMORY")
        .busy_timeout(Duration::from_secs(10));
    let db = SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .map_err(|e| format!("The database {} cannot be opened: {e}", file.display()))?;
    upgrade(&db)
        .await
        .map_err(|e| format!("The database cannot be prepared: {e}"))?;
    Ok(db)
}

async fn upgrade(db: &Db) -> Result<(), String> {
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(db)
        .await
        .map_err(|e| e.to_string())?;
    let version = usize::try_from(version).unwrap_or(usize::MAX);
    if version > STEPS.len() {
        return Err("it belongs to a newer version of BulkShare. Use that version, or restore a backup".into());
    }
    for (step, sql) in STEPS.iter().enumerate().skip(version) {
        let mut tx = write(db).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(*sql).execute(&mut *tx).await.map_err(|e| e.to_string())?;
        let next = sqlx::AssertSqlSafe(format!("PRAGMA user_version = {}", step + 1));
        sqlx::query(next).execute(&mut *tx).await.map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A transaction that will write. It takes the lock at once, so it cannot fail halfway because of another one.
pub async fn write(db: &Db) -> Result<Tx, sqlx::Error> {
    db.begin_with("BEGIN IMMEDIATE").await
}
