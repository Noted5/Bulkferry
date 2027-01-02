//! One page with several links, for example all albums of a trip. Every link keeps its own password, time and people.

use crate::app::{App, S};
use crate::crypt;
use crate::db;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::shares::{self, Share, Status};
use crate::users::{Anybody, Scope, User};
use crate::visit::Audience;
use crate::web::{self, In, Visitor};
use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use bf_core::now_ms;
use serde::Deserialize;
use serde_json::{Value, json};

const MOST_LINKS: usize = 200;

#[derive(sqlx::FromRow)]
struct Collection {
    id: String,
    slug: String,
    owner: String,
    title: String,
    message: String,
    created: i64,
}

impl Collection {
    async fn by_slug(app: &App, slug: &str) -> Result<Self> {
        let found: Option<Self> = sqlx::query_as("SELECT * FROM collections WHERE slug = ?")
            .bind(slug)
            .fetch_optional(&app.db)
            .await?;
        found.ok_or_else(|| {
            Fail::new(
                StatusCode::NOT_FOUND,
                "unknown_link",
                "This link does not exist. Check it for typing mistakes",
            )
        })
    }

    async fn own(app: &App, user: &User, id: &str) -> Result<Self> {
        let found: Option<Self> = sqlx::query_as("SELECT * FROM collections WHERE id = ? AND (owner = ? OR ?)")
            .bind(id)
            .bind(&user.id)
            .bind(user.is_admin())
            .fetch_optional(&app.db)
            .await?;
        found.ok_or_else(Fail::not_found)
    }

    /// Links that are over disappear by themselves.
    async fn links(&self, app: &App) -> Result<Vec<Share>> {
        let mut links: Vec<Share> = sqlx::query_as(
            "SELECT s.* FROM collected c JOIN shares s ON s.id = c.share_id
             WHERE c.collection_id = ? AND s.status IN ('uploading', 'ready') ORDER BY c.position",
        )
        .bind(&self.id)
        .fetch_all(&app.db)
        .await?;
        links.retain(Share::is_live);
        Ok(links)
    }

    fn url(&self, app: &App, visitor: &Visitor) -> String {
        format!("{}/c/{}", app.base(visitor), self.slug)
    }
}

/// For the card of the page in chats
pub async fn card(app: &App, slug: &str) -> Result<(String, i64)> {
    let collection = Collection::by_slug(app, slug).await?;
    let links = collection.links(app).await?.len();
    Ok((collection.title, links as i64))
}

/// What visitors see of one link. A protected one shows its title and nothing about its files.
async fn entry(app: &App, user: Option<&User>, share: &Share) -> Result<Value> {
    let mut entry = json!({ "url": format!("/s/{}", share.slug), "title": share.title });
    if share.audience != Audience::Anyone && share.check_guest(app, user).await.is_err() {
        entry["closed"] = "users_only".into();
    } else if share.password.is_some() {
        entry["closed"] = "locked".into();
    } else if share.is_waiting() {
        entry["closed"] = "not_open".into();
        entry["opens"] = share.opens.into();
    } else {
        let files = share.files(app).await?;
        entry["files"] = files.len().into();
        entry["size"] = files.iter().map(|file| file.size).sum::<i64>().into();
        entry["uploading"] = (share.status == Status::Uploading).into();
        entry["expires"] = share.expires.into();
        if share.title.is_empty() {
            entry["title"] = files
                .first()
                .and_then(|file| file.path.split('/').next())
                .unwrap_or_default()
                .into();
        }
        entry["thumb"] = files
            .iter()
            .find(|file| file.thumb && file.quarantine.is_none() && !share.as_zip)
            .map(|file| format!("/s/{}/thumb/{}", share.slug, file.id))
            .into();
    }
    Ok(entry)
}

pub async fn show(app: S, Anybody(user): Anybody, Path(slug): Path<String>) -> Result<Json<Value>> {
    let collection = Collection::by_slug(&app, &slug).await?;
    let mut links = Vec::new();
    for share in collection.links(&app).await? {
        links.push(entry(&app, user.as_ref(), &share).await?);
    }
    Ok(Json(
        json!({ "title": collection.title, "message": collection.message, "links": links }),
    ))
}

#[derive(sqlx::FromRow)]
struct Listed {
    #[sqlx(flatten)]
    collection: Collection,
    links: i64,
}

pub async fn list(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    user.may(Scope::Read)?;
    let found: Vec<Listed> = sqlx::query_as(
        "SELECT c.*, (SELECT count(*) FROM collected l JOIN shares s ON s.id = l.share_id
                      WHERE l.collection_id = c.id AND s.status IN ('uploading', 'ready')) AS links
         FROM collections c WHERE c.owner = ? ORDER BY c.created DESC",
    )
    .bind(&user.id)
    .fetch_all(&app.db)
    .await?;
    let list: Vec<Value> = found
        .iter()
        .map(|Listed { collection: c, links }| {
            json!({ "id": c.id, "url": c.url(&app, &visitor), "title": c.title, "created": c.created, "links": links })
        })
        .collect();
    Ok(Json(json!({ "collections": list })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    title: Option<String>,
    message: Option<String>,
    /// The IDs of all links, in their order
    links: Option<Vec<String>>,
}

impl Wish {
    fn title(&self) -> Result<Option<String>> {
        let title = self.title.as_ref().map(|title| web::line(title, 200));
        if title.as_ref().is_some_and(String::is_empty) {
            return Err(Fail::invalid("Give the collection a name"));
        }
        Ok(title)
    }

    /// Only links of the owner, so that nobody can show those of others.
    async fn check_links(&self, app: &App, owner: &str) -> Result<()> {
        let links = self.links.as_deref().unwrap_or_default();
        if links.len() > MOST_LINKS {
            return Err(Fail::invalid(format!("A collection holds at most {MOST_LINKS} links")));
        }
        for id in links {
            let share = Share::by_id(app, id).await?;
            if share.offer.is_some() || share.owner.as_deref() != Some(owner) {
                return Err(Fail::not_found());
            }
            share.check_readable()?;
            share.check_link()?;
        }
        Ok(())
    }
}

async fn put_links(tx: &mut db::Tx, collection: &str, links: &[String]) -> Result<()> {
    sqlx::query("DELETE FROM collected WHERE collection_id = ?")
        .bind(collection)
        .execute(&mut **tx)
        .await?;
    for (position, link) in (0i64..).zip(links) {
        sqlx::query(
            "INSERT INTO collected (collection_id, share_id, position) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(collection)
        .bind(link)
        .bind(position)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub async fn create(app: S, user: User, visitor: Visitor, In(wish): In<Wish>) -> Result<(StatusCode, Json<Value>)> {
    user.may(Scope::Manage)?;
    app.limits.count(limit::NEW_SHARE, &user.id)?;
    let title = wish
        .title()?
        .ok_or_else(|| Fail::invalid("Give the collection a name"))?;
    wish.check_links(&app, &user.id).await?;
    let (id, slug) = (crypt::id(), crypt::id());
    let mut tx = db::write(&app.db).await?;
    sqlx::query("INSERT INTO collections (id, slug, owner, title, message, created) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&slug)
        .bind(&user.id)
        .bind(title)
        .bind(shares::message(wish.message.as_deref().unwrap_or_default()))
        .bind(now_ms())
        .execute(&mut *tx)
        .await?;
    put_links(&mut tx, &id, wish.links.as_deref().unwrap_or_default()).await?;
    tx.commit().await?;
    noted(&app, &user, &visitor, "A collection was made").await;
    details(&app, &user, &visitor, &id)
        .await
        .map(|view| (StatusCode::CREATED, Json(view)))
}

async fn noted(app: &App, user: &User, visitor: &Visitor, message: &str) {
    app.log(Category::Share, message)
        .user(Some(&user.id))
        .ip(visitor.ip)
        .await;
}

async fn details(app: &App, user: &User, visitor: &Visitor, id: &str) -> Result<Value> {
    let collection = Collection::own(app, user, id).await?;
    let mut links = Vec::new();
    for share in collection.links(app).await? {
        let files = share.files(app).await?;
        links.push(json!({
            "id": share.id, "title": share.title, "first": files.first().map(|file| file.path.clone()),
            "files": files.len(), "size": share.size, "expires": share.expires,
        }));
    }
    Ok(json!({
        "id": collection.id, "url": collection.url(app, visitor), "title": collection.title,
        "message": collection.message, "created": collection.created, "links": links,
    }))
}

pub async fn show_own(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    user.may(Scope::Read)?;
    details(&app, &user, &visitor, &id).await.map(Json)
}

pub async fn change(
    app: S,
    user: User,
    visitor: Visitor,
    Path(id): Path<String>,
    In(wish): In<Wish>,
) -> Result<Json<Value>> {
    user.may(Scope::Manage)?;
    let collection = Collection::own(&app, &user, &id).await?;
    let title = wish.title()?;
    wish.check_links(&app, &collection.owner).await?;
    let mut tx = db::write(&app.db).await?;
    sqlx::query("UPDATE collections SET title = coalesce(?, title), message = coalesce(?, message) WHERE id = ?")
        .bind(title)
        .bind(wish.message.as_deref().map(shares::message))
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if let Some(links) = &wish.links {
        put_links(&mut tx, &id, links).await?;
    }
    tx.commit().await?;
    noted(&app, &user, &visitor, "A collection was changed").await;
    details(&app, &user, &visitor, &id).await.map(Json)
}

/// Only the page goes. The links in it stay.
pub async fn remove(app: S, user: User, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    user.may(Scope::Manage)?;
    Collection::own(&app, &user, &id).await?;
    sqlx::query("DELETE FROM collections WHERE id = ?")
        .bind(&id)
        .execute(&app.db)
        .await?;
    noted(&app, &user, &visitor, "A collection was deleted").await;
    Ok(Json(json!({ "ok": true })))
}
