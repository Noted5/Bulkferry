//! Who may look into a link, and from when on.

use crate::app::App;
use crate::db;
use crate::error::{Fail, Result};
use crate::settings::DAY;
use crate::shares::{Share, Status, smallest};
use crate::users::{Scope, User};
use crate::web;
use axum::http::{HeaderMap, StatusCode};
use bs_core::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Audience {
    #[default]
    Anyone,
    /// Everybody with an account here
    Users,
    /// Those in the table `guests`
    Some,
}

const MOST_GUESTS: usize = 200;

impl Share {
    fn is_of(&self, user: Option<&User>) -> bool {
        user.is_some_and(|user| self.check_owner(user, Scope::Read).is_ok())
    }

    /// Whether this person belongs to those the link is for
    pub async fn check_guest(&self, app: &App, user: Option<&User>) -> Result<()> {
        if self.audience == Audience::Anyone || self.is_of(user) {
            return Ok(());
        }
        let user = user.ok_or_else(|| {
            Fail::new(
                StatusCode::UNAUTHORIZED,
                "users_only",
                "This link is only for people with an account here. Sign in first",
            )
        })?;
        user.may(Scope::Read)?;
        if self.audience == Audience::Users {
            return Ok(());
        }
        let invited: i64 = sqlx::query_scalar("SELECT count(*) FROM guests WHERE share_id = ? AND user_id = ?")
            .bind(&self.id)
            .bind(&user.id)
            .fetch_one(&app.db)
            .await?;
        if invited == 0 {
            return Err(Fail::new(
                StatusCode::FORBIDDEN,
                "not_for_you",
                "This link is for other people. Ask whoever sent it to add your name",
            ));
        }
        Ok(())
    }

    fn check_open(&self, user: Option<&User>) -> Result<()> {
        match self.opens {
            Some(opens) if opens > now_ms() && !self.is_of(user) => {
                Err(Fail::new(StatusCode::FORBIDDEN, "not_open", "This link is not open yet").with("opens", opens))
            }
            _ => Ok(()),
        }
    }

    /// Everything that can stand between a visitor and the files. The owner only needs the password.
    pub async fn check_visit(&self, app: &App, user: Option<&User>, headers: &HeaderMap) -> Result<()> {
        self.check_guest(app, user).await?;
        self.check_unlocked(app, headers)?;
        self.check_open(user)
    }

    pub fn is_waiting(&self) -> bool {
        self.opens.is_some_and(|opens| opens > now_ms())
    }

    /// What a visitor sees instead of the files. `None` for a real problem
    pub fn closed_view(&self, fail: &Fail) -> Option<Value> {
        match fail.code {
            "locked" | "users_only" | "not_for_you" => Some(json!({ "status": fail.code })),
            // The clock of the visitor may be wrong, so it only counts the time that is left.
            "not_open" => Some(json!({
                "status": "closed", "opens": self.opens, "opens_in": self.opens.map(|at| at - now_ms()),
                "title": self.title, "message": self.message, "sender": self.sender, "look": self.look(),
            })),
            _ => None,
        }
    }

    pub fn is_live(&self) -> bool {
        match self.status {
            Status::Uploading => true,
            Status::Ready => self.expires.is_none_or(|end| end > now_ms()),
            _ => false,
        }
    }
}

/// `None` if the link opens at once.
pub fn opening(app: &App, user: Option<&User>, wish: Option<i64>) -> Result<Option<i64>> {
    let now = now_ms();
    let Some(opens) = wish.filter(|opens| *opens > now) else {
        return Ok(None);
    };
    // Otherwise, a late opening would be a way around the longest time that links may stay.
    let most = smallest(app.settings().max_lifetime, user.and_then(|user| user.lifetime_limit));
    if opens - now > most.unwrap_or(366 * DAY) {
        return Err(Fail::invalid("The opening time is too far away for this server"));
    }
    Ok(Some(opens))
}

/// The accounts with these names
pub async fn find_guests(app: &App, audience: Audience, names: &[String]) -> Result<Vec<String>> {
    if audience != Audience::Some {
        return Ok(Vec::new());
    }
    if names.is_empty() || names.len() > MOST_GUESTS {
        return Err(Fail::invalid(format!(
            "Name 1 to {MOST_GUESTS} people who may open this link"
        )));
    }
    let mut found = Vec::with_capacity(names.len());
    for name in names {
        let name = web::line(name, 41);
        let id: Option<String> = sqlx::query_scalar("SELECT id FROM users WHERE name = ? AND active")
            .bind(&name)
            .fetch_optional(&app.db)
            .await?;
        found.push(id.ok_or_else(|| Fail::invalid(format!("There is no account with the name {name}")))?);
    }
    Ok(found)
}

pub async fn set_guests(tx: &mut db::Tx, share: &str, guests: &[String]) -> Result<()> {
    sqlx::query("DELETE FROM guests WHERE share_id = ?")
        .bind(share)
        .execute(&mut **tx)
        .await?;
    for guest in guests {
        sqlx::query("INSERT INTO guests (share_id, user_id) VALUES (?, ?) ON CONFLICT DO NOTHING")
            .bind(share)
            .bind(guest)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

pub async fn guest_names(app: &App, share: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT u.name FROM guests g JOIN users u ON u.id = g.user_id WHERE g.share_id = ? ORDER BY u.name",
    )
    .bind(share)
    .fetch_all(&app.db)
    .await?)
}
