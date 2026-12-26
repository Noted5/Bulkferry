//! Numbers per day, without anything about people.

use crate::app::{App, S};
use crate::error::Result;
use crate::settings::DAY;
use crate::users::Admin;
use axum::Json;
use bs_core::now_ms;
use serde::Serialize;
use serde_json::{Value, json};

/// `column` is one of the numbers in the table `days`.
pub async fn count(app: &App, column: &'static str, more: i64) -> Result<()> {
    let sql = format!(
        "INSERT INTO days (day, {column}) VALUES (?1, ?2) ON CONFLICT (day) DO UPDATE SET {column} = {column} + ?2"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(now_ms() / DAY)
        .bind(more)
        .execute(&app.db)
        .await?;
    Ok(())
}

/// What is stored now, as the number of today
pub async fn stored(app: &App) -> Result<()> {
    sqlx::query(
        "INSERT INTO days (day, stored) SELECT ?1, coalesce(sum(size), 0) FROM shares WHERE deleted IS NULL
         ON CONFLICT (day) DO UPDATE SET stored = excluded.stored WHERE stored <> excluded.stored",
    )
    .bind(now_ms() / DAY)
    .execute(&app.db)
    .await?;
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
struct Day {
    day: i64,
    uploads: i64,
    received: i64,
    downloads: i64,
    stored: i64,
}

#[derive(Serialize, sqlx::FromRow)]
struct Double {
    path: String,
    size: i64,
    copies: i64,
    links: i64,
}

pub async fn show(app: S, _: Admin) -> Result<Json<Value>> {
    stored(&app).await?;
    let today = now_ms() / DAY;
    let days: Vec<Day> = sqlx::query_as("SELECT * FROM days WHERE day > ? ORDER BY day")
        .bind(today - 365)
        .fetch_all(&app.db)
        .await?;
    // The same size and checksum is not a proof, but a good hint. Copies of a link share their place already.
    let doubles: Vec<Double> = sqlx::query_as(
        "SELECT min(f.path) AS path, f.size, count(DISTINCT coalesce(f.origin, f.id)) AS copies,
                count(DISTINCT f.share_id) AS links
         FROM files f JOIN shares s ON s.id = f.share_id
         WHERE s.status = 'ready' AND f.crc IS NOT NULL AND f.size > 0
         GROUP BY f.size, f.crc HAVING copies > 1 ORDER BY f.size * (copies - 1) DESC LIMIT 20",
    )
    .fetch_all(&app.db)
    .await?;
    Ok(Json(json!({ "today": today, "days": days, "doubles": doubles })))
}
