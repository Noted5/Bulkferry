//! What happened (log) and who changed what (audit log).
//! Never put passwords, tokens, codes, links or file names in here.

use crate::app::App;
use crate::error::Result;
use crate::users::User;
use crate::web::Visitor;
use serde::{Deserialize, Serialize};
use std::future::{Future, IntoFuture};
use std::net::IpAddr;
use std::pin::Pin;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Category {
    Auth,
    Share,
    Upload,
    Download,
    Device,
    Settings,
    System,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Entry {
    pub id: i64,
    pub time: i64,
    pub level: Level,
    pub category: Category,
    pub message: String,
    pub share_id: Option<String>,
    pub user_id: Option<String>,
    pub ip: Option<String>,
}

pub struct Draft<'a> {
    app: &'a App,
    entry: Entry,
}

impl<'a> Draft<'a> {
    pub fn new(app: &'a App, category: Category, message: String) -> Self {
        let entry = Entry {
            id: 0,
            time: bs_core::now_ms(),
            level: Level::Info,
            category,
            message,
            share_id: None,
            user_id: None,
            ip: None,
        };
        Self { app, entry }
    }

    pub fn warning(mut self) -> Self {
        self.entry.level = Level::Warning;
        self
    }

    pub fn error(mut self) -> Self {
        self.entry.level = Level::Error;
        self
    }

    pub fn share(mut self, id: &str) -> Self {
        self.entry.share_id = Some(id.into());
        self
    }

    pub fn user(mut self, id: Option<&str>) -> Self {
        self.entry.user_id = id.map(Into::into);
        self
    }

    pub fn ip(mut self, ip: IpAddr) -> Self {
        self.entry.ip = address(self.app, ip);
        self
    }

    /// A log that cannot be written must not stop the work.
    async fn write(self) {
        let Self { app, mut entry } = self;
        println!("{:?} {:?} {}", entry.level, entry.category, entry.message);
        let id = sqlx::query_scalar(
            "INSERT INTO logs (time, level, category, message, share_id, user_id, ip) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(entry.time)
        .bind(entry.level)
        .bind(entry.category)
        .bind(&entry.message)
        .bind(&entry.share_id)
        .bind(&entry.user_id)
        .bind(&entry.ip)
        .fetch_one(&app.db)
        .await;
        match id {
            Ok(id) => {
                entry.id = id;
                // Fails if nobody watches, which is normal.
                _ = app.live_log.send(entry);
            }
            Err(e) => eprintln!("Error System the log cannot be written: {e}"),
        }
    }
}

impl<'a> IntoFuture for Draft<'a> {
    type Output = ();
    type IntoFuture = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.write())
    }
}

fn address(app: &App, ip: IpAddr) -> Option<String> {
    app.settings().log_addresses.then(|| ip.to_string())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Change {
    pub id: i64,
    pub time: i64,
    pub user_id: Option<String>,
    pub user_name: String,
    pub action: String,
    pub target: String,
    pub detail: String,
    pub ip: Option<String>,
}

impl App {
    /// A change by an admin. An error stops the request, because an audit log with holes is worth little.
    pub async fn audit(&self, user: &User, visitor: &Visitor, action: &str, target: &str, detail: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO audit (time, user_id, user_name, action, target, detail, ip) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(bs_core::now_ms())
        .bind(&user.id)
        .bind(&user.name)
        .bind(action)
        .bind(target)
        .bind(detail)
        .bind(address(self, visitor.ip))
        .execute(&self.db)
        .await?;
        Ok(())
    }
}
