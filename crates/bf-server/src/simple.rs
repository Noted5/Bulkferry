//! One file in one request, for ShareX and small scripts. The website and the app send parts instead,
//! because those can go on after a break.

use crate::app::{App, S};
use crate::error::{Fail, Result};
use crate::shares::{self, Share, Uploader};
use crate::uploads;
use crate::web::Visitor;
use axum::Json;
use axum::extract::{FromRequestParts as _, Query, Request};
use axum::http::{StatusCode, header};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    name: String,
    /// Milliseconds. Missing: as usual on this server
    lifetime: Option<i64>,
}

/// The body is the file.
pub async fn upload(app: S, request: Request) -> Result<(StatusCode, Json<Value>)> {
    let (mut parts, body) = request.into_parts();
    let ready = async {
        let Uploader(user) = Uploader::from_request_parts(&mut parts, &app).await?;
        let visitor = Visitor::from_request_parts(&mut parts, &app).await?;
        let Query(wish) = Query::<Wish>::try_from_uri(&parts.uri)
            .map_err(|_| Fail::invalid("Add the name of the file to the address, like ?name=picture.png"))?;
        let size: i64 = parts
            .headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .ok_or_else(|| {
                let message = "The request has to say how long the file is";
                Fail::new(StatusCode::LENGTH_REQUIRED, "invalid", message)
            })?;
        let mut new = json!({ "files": [{ "path": wish.name, "size": size }] });
        if let Some(lifetime) = wish.lifetime {
            new["lifetime"] = lifetime.into();
        }
        let new = serde_json::from_value(new).map_err(Fail::internal)?;
        let answer = shares::reserve(&app, &visitor, user.as_ref(), new, shares::To::Link).await?;
        Ok((visitor, size, answer))
    };
    let (visitor, size, answer) = match ready.await {
        Ok(ready) => ready,
        Err(fail) => return uploads::refuse(fail, body).await,
    };
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let (id, file) = (text(&answer["id"]), text(&answer["files"][0]["id"]));
    let base = app.base(&visitor);
    // On its own, so that it is tidied up even if the sender goes away in the middle.
    tokio::spawn({
        let (app, id) = (app.0.clone(), id.clone());
        async move {
            let result = store(&app, &id, file, size, body, &visitor).await;
            if result.is_err() {
                give_up(&app, &id).await?;
            }
            result
        }
    })
    .await
    .map_err(Fail::internal)??;
    let answer = json!({ "id": id, "url": answer["url"], "manage": format!("{base}/links/{id}") });
    Ok((StatusCode::CREATED, Json(answer)))
}

async fn store(
    app: &Arc<App>,
    id: &str,
    file: String,
    size: i64,
    body: axum::body::Body,
    visitor: &Visitor,
) -> Result<()> {
    if size > 0 {
        uploads::whole_file(app.clone(), id, file, size, body).await?;
    }
    let share = Share::by_id(app, id).await?;
    let files = share.files(app).await?;
    shares::conclude(app, &share, &files, visitor).await
}

/// Nobody can go on with it, so nothing stays.
async fn give_up(app: &App, id: &str) -> Result<()> {
    sqlx::query("UPDATE shares SET status = 'revoked', ended = ? WHERE id = ? AND status = 'uploading'")
        .bind(bf_core::now_ms())
        .bind(id)
        .execute(&app.db)
        .await?;
    app.hub.end(id);
    app.tidy.notify_one();
    Ok(())
}
