//! The links of the account that this computer belongs to.

use crate::{Fail, Server};
use hyper::Method;
use serde::Deserialize;
use serde_json::json;

/// A link, as the list on the website shows it
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MyLink {
    pub id: String,
    pub url: String,
    /// `uploading`, `ready`, `expired`, `revoked` or `failed`
    pub status: String,
    pub title: String,
    pub first: Option<String>,
    pub sender: String,
    pub files: usize,
    pub size: u64,
    pub received: u64,
    pub password: bool,
    /// Somebody else sent these files.
    pub received_files: bool,
    /// The server does not know the names, and `url` lacks the key.
    #[serde(default)]
    pub encrypted: bool,
    pub created: i64,
    pub expires: Option<i64>,
    pub downloads: u64,
    /// Until when a withdrawn link can come back
    pub purge: Option<i64>,
    /// Set as long as visitors have to wait
    #[serde(default)]
    pub opens: Option<i64>,
}

/// A link where others send files
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Inbox {
    pub id: String,
    pub url: String,
    pub title: String,
    pub expires: Option<i64>,
    /// How often somebody has sent something
    pub uploads: u64,
    /// The computer that gets the files by itself
    #[serde(default)]
    pub device: Option<String>,
}

/// Servers before 0.2 cannot send files on to a computer.
fn older(fail: Fail) -> Fail {
    match fail {
        Fail::Refused { message, .. } if message.contains("to_me") => {
            Fail::Local("This server is too old for that. Its admin has to update it first".into())
        }
        fail => fail,
    }
}

impl Server {
    /// The newest 100
    pub async fn links(&self) -> Result<Vec<MyLink>, Fail> {
        #[derive(Deserialize)]
        struct Answer {
            shares: Vec<MyLink>,
        }
        let answer: Answer = self.ask(Method::GET, "/shares", None).await?.json()?;
        Ok(answer.shares)
    }

    /// From now on, in milliseconds. `None` for no end
    pub async fn extend(&self, link: &str, lifetime: Option<i64>) -> Result<(), Fail> {
        let path = format!("/shares/{link}");
        let body = json!({ "lifetime": lifetime });
        self.ask(Method::PATCH, &path, Some(body)).await.map(|_| ())
    }

    /// It stops working, and can come back for a day.
    pub async fn take_back(&self, link: &str) -> Result<(), Fail> {
        let path = format!("/shares/{link}");
        self.ask(Method::DELETE, &path, None).await.map(|_| ())
    }

    pub async fn bring_back(&self, link: &str) -> Result<(), Fail> {
        let path = format!("/shares/{link}/restore");
        self.ask(Method::POST, &path, Some(json!({}))).await.map(|_| ())
    }

    pub async fn inboxes(&self) -> Result<Vec<Inbox>, Fail> {
        #[derive(Deserialize)]
        struct Answer {
            requests: Vec<Inbox>,
        }
        let answer: Answer = self.ask(Method::GET, "/requests", None).await?.json()?;
        Ok(answer.requests)
    }

    /// A link where others send files to this computer. Returns its ID. `lifetime`: how long it takes files
    pub async fn open_inbox(&self, title: &str, lifetime: Option<i64>) -> Result<String, Fail> {
        #[derive(Deserialize)]
        struct Answer {
            id: String,
        }
        let body = json!({ "title": title, "lifetime": lifetime, "to_me": true });
        let answer = self.ask(Method::POST, "/requests", Some(body)).await;
        let answer: Answer = answer.map_err(older)?.json()?;
        Ok(answer.id)
    }

    pub async fn close_inbox(&self, inbox: &str) -> Result<(), Fail> {
        let path = format!("/requests/{inbox}");
        self.ask(Method::DELETE, &path, None).await.map(|_| ())
    }
}
