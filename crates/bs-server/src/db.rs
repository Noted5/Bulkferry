use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous};
use std::path::Path;
use std::time::Duration;

/// Every step brings the database to the next version. Never change one that was released.
const STEPS: [&str; 11] = [
    include_str!("schema.sql"),
    include_str!("step2.sql"),
    include_str!("step3.sql"),
    include_str!("step4.sql"),
    include_str!("step5.sql"),
    include_str!("step6.sql"),
    include_str!("step7.sql"),
    include_str!("step8.sql"),
    include_str!("step9.sql"),
    include_str!("step10.sql"),
    include_str!("step11.sql"),
];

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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_older_database_is_brought_up_to_date() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("old.db");
        let old = SqliteConnectOptions::new().filename(&file).create_if_missing(true);
        let db = SqlitePool::connect_with(old).await.unwrap();
        sqlx::raw_sql(STEPS[0]).execute(&db).await.unwrap();
        sqlx::raw_sql(
            "PRAGMA user_version = 1;
             INSERT INTO shares (id, slug, status, size, created, active) VALUES ('a', 'b', 'ready', 5, 1, 1);
             INSERT INTO files (id, share_id, position, path, size) VALUES ('f', 'a', 0, 'x', 5);",
        )
        .execute(&db)
        .await
        .unwrap();
        db.close().await;
        for _ in 0..2 {
            let db = open(&file).await.unwrap();
            let kept: (i64, bool, Option<i64>, String, String) = sqlx::query_as(
                "SELECT s.size, s.card, f.replaced, f.place, f.folder FROM shares s JOIN files f ON f.share_id = s.id",
            )
            .fetch_one(&db)
            .await
            .unwrap();
            assert_eq!(kept, (5, true, None, String::new(), String::new()));
            db.close().await;
        }
    }

    #[tokio::test]
    async fn waiting_messages_survive_the_change_for_telegram() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("old.db");
        let old = SqliteConnectOptions::new().filename(&file).create_if_missing(true);
        let db = SqlitePool::connect_with(old).await.unwrap();
        for step in &STEPS[..4] {
            sqlx::raw_sql(*step).execute(&db).await.unwrap();
        }
        sqlx::raw_sql(
            "PRAGMA user_version = 4;
             INSERT INTO channels (id, kind, name, url, host, near, events, created) VALUES ('c', 'ntfy', 'n', x'01', 'h', 0, '[]', 1);
             INSERT INTO messages (channel_id, event, title, text, created, next) VALUES ('c', 'link', 't', 'x', 1, 1);",
        )
        .execute(&db)
        .await
        .unwrap();
        db.close().await;
        let db = open(&file).await.unwrap();
        let count = || {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM messages m JOIN channels c ON c.id = m.channel_id")
                .fetch_one(&db)
        };
        assert_eq!(count().await.unwrap(), 1);
        sqlx::raw_sql("DELETE FROM channels").execute(&db).await.unwrap();
        assert_eq!(count().await.unwrap(), 0);
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM messages")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(left, 0, "they still belong together");
    }
}
