//! Messages to Discord, Slack, ntfy, Gotify, other programs and by email.
//! They say what happened, but never contain passwords, links, titles or names of files.

use crate::app::{App, S};
use crate::crypt;
use crate::error::{Fail, Result};
use crate::log::Category;
use crate::mail::{self, Letter};
use crate::settings::{DAY, HOUR};
use crate::users::Admin;
use crate::web::{self, In, Visitor};
use axum::Json;
use axum::extract::Path;
use bs_client::{Base, Call, Method, Reply};
use bs_core::net::is_near;
use bs_core::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::IpAddr;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(20);
const LONGEST_ANSWER: usize = 64 << 10;
const MOST_CHANNELS: i64 = 20;
/// More messages than this can wait for one channel. Whoever floods the server does not flood the disk with it.
const MOST_WAITING: i64 = 100;
/// Pauses between the tries. After the last one it goes on every hour.
pub const PAUSES: [i64; 4] = [10_000, 60_000, 5 * 60_000, 15 * 60_000];
pub const GIVE_UP_AFTER: i64 = DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Kind {
    Discord,
    Slack,
    Ntfy,
    Gotify,
    Telegram,
    Webhook,
    /// Through the mail server of this server
    Email,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Event {
    /// A link is ready.
    Link,
    /// Somebody sent files through a link for receiving.
    Received,
    /// Something is wrong with the server, or fine again.
    Health,
    /// A new version is out.
    Update,
    Test,
}

struct Message {
    event: Event,
    title: String,
    text: String,
    time: i64,
}

impl App {
    /// Queues a message for every channel that wants this kind of event. Trouble here must not stop the work.
    pub async fn tell(&self, event: Event, title: &str, text: &str) {
        let name = json!(event);
        let now = now_ms();
        let done = sqlx::query(
            "INSERT INTO messages (channel_id, event, title, text, created, next)
             SELECT c.id, ?1, ?2, ?3, ?4, ?4 FROM channels c
             WHERE EXISTS (SELECT 1 FROM json_each(c.events) WHERE value = ?1)
               AND (SELECT count(*) FROM messages WHERE channel_id = c.id) < ?5",
        )
        .bind(name.as_str())
        .bind(title)
        .bind(text)
        .bind(now)
        .bind(MOST_WAITING)
        .execute(&self.db)
        .await;
        match done {
            Ok(done) if done.rows_affected() > 0 => self.outbox.notify_one(),
            Ok(_) => {}
            Err(e) => eprintln!("Error System a message cannot be queued: {e}"),
        }
    }
}

#[derive(sqlx::FromRow)]
struct Channel {
    id: String,
    kind: Kind,
    name: String,
    url: Vec<u8>,
    token: Option<Vec<u8>>,
    near: bool,
}

#[derive(sqlx::FromRow)]
struct Waiting {
    id: i64,
    event: Event,
    title: String,
    text: String,
    created: i64,
    tries: i64,
}

/// Sends what waits, each channel on its own, so that a slow one does not hold up the others.
pub async fn run(app: &App) {
    loop {
        if let Err(e) = round(app, now_ms()).await {
            eprintln!("Error System messages cannot be sent: {e:?}");
        }
        let next: Option<i64> =
            sqlx::query_scalar("SELECT min(m.next) FROM messages m WHERE m.id = (SELECT min(id) FROM messages WHERE channel_id = m.channel_id)")
                .fetch_one(&app.db)
                .await
                .unwrap_or_default();
        let pause = next.map_or(HOUR, |next| (next - now_ms()).clamp(1000, HOUR));
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = app.outbox.notified() => {}
            () = tokio::time::sleep(Duration::from_millis(pause as u64)) => {}
        }
    }
}

async fn round(app: &App, now: i64) -> Result<()> {
    let channels: Vec<Channel> = sqlx::query_as(
        "SELECT id, kind, name, url, token, near FROM channels
         WHERE (SELECT next FROM messages WHERE channel_id = channels.id ORDER BY id LIMIT 1) <= ?",
    )
    .bind(now)
    .fetch_all(&app.db)
    .await?;
    let work = futures_util::future::join_all(channels.iter().map(|channel| empty(app, channel)));
    tokio::select! {
        // What was not sent yet waits for the next start.
        () = app.stop.cancelled() => {}
        results = work => {
            for result in results {
                result?;
            }
        }
    }
    Ok(())
}

/// Sends the messages of one channel in their order, until none is left or one has to wait.
async fn empty(app: &App, channel: &Channel) -> Result<()> {
    loop {
        let now = now_ms();
        let waiting: Option<Waiting> =
            sqlx::query_as("SELECT * FROM messages WHERE channel_id = ? ORDER BY id LIMIT 1")
                .bind(&channel.id)
                .fetch_optional(&app.db)
                .await?;
        let Some(waiting) = waiting else { return Ok(()) };
        let message = Message {
            event: waiting.event,
            title: waiting.title,
            text: waiting.text,
            time: waiting.created,
        };
        let problem = deliver(app, channel, &message).await.err();
        note(app, &channel.id, problem.as_ref().map(|p| p.why.as_str())).await?;
        if let Some(problem) = problem {
            let too_old = now - waiting.created > GIVE_UP_AFTER;
            if problem.passes && !too_old {
                let pause = PAUSES.get(waiting.tries as usize).copied().unwrap_or(HOUR);
                sqlx::query("UPDATE messages SET tries = tries + 1, next = ? WHERE id = ?")
                    .bind(now + pause.max(problem.wait))
                    .bind(waiting.id)
                    .execute(&app.db)
                    .await?;
                return Ok(());
            }
            let text = format!("A message to {} could not be sent: {}", channel.name, problem.why);
            app.log(Category::System, text).warning().await;
        }
        sqlx::query("DELETE FROM messages WHERE id = ?")
            .bind(waiting.id)
            .execute(&app.db)
            .await?;
    }
}

/// Shown next to the channel
async fn note(app: &App, channel: &str, problem: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE channels SET problem = ?1, sent = CASE WHEN ?1 IS NULL THEN ?2 ELSE sent END WHERE id = ?3")
        .bind(problem)
        .bind(now_ms())
        .bind(channel)
        .execute(&app.db)
        .await?;
    Ok(())
}

#[derive(Debug)]
pub struct Problem {
    pub why: String,
    /// Another try can help
    pub passes: bool,
    /// At least so many milliseconds until then
    pub wait: i64,
}

async fn deliver(app: &App, channel: &Channel, message: &Message) -> Result<(), Problem> {
    let stays = |why: &str| Problem {
        why: why.into(),
        passes: false,
        wait: 0,
    };
    let open = |sealed: &[u8]| {
        app.key
            .open("channel", sealed)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| stays("Its address belongs to another key. Remove it and add it again"))
    };
    let url = open(&channel.url)?;
    if channel.kind == Kind::Email {
        return mail::send(app, &url, &Letter::notice(&message.title, &message.text)).await;
    }
    let token = channel.token.as_deref().map(open).transpose()?;
    let target = Target::parse(channel.kind, &url).map_err(stays)?;
    let mut target = target;
    if channel.kind == Kind::Telegram {
        // Telegram wants the token in the address. It is part of no message about a problem.
        target.path = format!("/bot{}/sendMessage", token.as_deref().unwrap_or_default());
    }
    let body = body(channel.kind, &app.settings().name, &target, message);
    let bearer = token.as_ref().map(|token| format!("Bearer {token}"));
    let mut headers = vec![("content-type", "application/json")];
    match (&token, &bearer) {
        _ if channel.kind == Kind::Telegram => {}
        (Some(token), _) if channel.kind == Kind::Gotify => headers.push(("x-gotify-key", token)),
        (_, Some(bearer)) => headers.push(("authorization", bearer)),
        _ => {}
    }
    let call = Call {
        method: Method::POST,
        base: &target.base,
        path: &target.path,
        headers: &headers,
        body: body.to_string().into_bytes(),
        to: None,
        allowed: match (channel.near, target.base.https) {
            (false, _) => is_public,
            (true, true) => allowed_near,
            // Without encryption, the token must not leave the house.
            (true, false) => |ip| is_near(ip) && allowed_near(ip),
        },
    };
    let http = app.http().map_err(|e| stays(&e.to_string()))?;
    match http.call(call, LONGEST_ANSWER, WAIT).await {
        Ok(reply) if channel.kind == Kind::Telegram => judge_telegram(&reply),
        Ok(reply) => judge(&reply),
        Err(bs_client::Fail::Lost(_)) => Err(Problem {
            why: "It does not answer".into(),
            passes: true,
            wait: 0,
        }),
        Err(fail) => Err(stays(&fail.to_string())),
    }
}

fn judge(reply: &Reply) -> Result<(), Problem> {
    let why = match reply.status {
        200..=299 => return Ok(()),
        300..=399 => "It sends us to another address. Enter that one instead".into(),
        401 | 403 => "It does not accept the token or the address".into(),
        404 | 410 => "There is nothing at this address any more".into(),
        429 => "It wants fewer messages for a while".into(),
        status => format!("It answered with an error ({status})"),
    };
    let wait = reply
        .headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok()?.parse::<f64>().ok())
        .map_or(0, |seconds| (seconds.clamp(0.0, 3600.0) * 1000.0) as i64);
    Err(Problem {
        why,
        passes: matches!(reply.status, 408 | 429 | 500..),
        wait,
    })
}

/// Telegram says in words what is wrong, and how long to wait.
fn judge_telegram(reply: &Reply) -> Result<(), Problem> {
    let mut problem = match judge(reply) {
        Ok(()) => return Ok(()),
        Err(problem) => problem,
    };
    let answer: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
    problem.wait = problem
        .wait
        .max(answer["parameters"]["retry_after"].as_i64().unwrap_or(0).clamp(0, 3600) * 1000);
    let words = web::line(answer["description"].as_str().unwrap_or_default(), 150);
    problem.why = match reply.status {
        // A wrong token leads to an address that does not exist.
        401 | 404 => "Telegram does not know this bot. Check the token".into(),
        400 | 403 => format!("Telegram cannot write to this chat ({words}). Send the bot a message first"),
        _ => problem.why,
    };
    Err(problem)
}

/// The chat that wrote to the bot last
async fn find_chat(app: &App, base: &Base, token: &str) -> Result<String> {
    let call = Call {
        method: Method::GET,
        base,
        path: &format!("/bot{token}/getUpdates"),
        headers: &[],
        body: Vec::new(),
        to: None,
        allowed: if base.https { is_public } else { is_near },
    };
    let http = app.http().map_err(Fail::internal)?;
    let reply = http.call(call, 4 << 20, WAIT).await;
    let reply = reply.map_err(|_| Fail::conflict("not_sent", "Telegram does not answer"))?;
    judge_telegram(&reply).map_err(|problem| Fail::conflict("not_sent", problem.why))?;
    let answer: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
    let chat = answer["result"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find_map(|news| {
            ["message", "channel_post", "my_chat_member"]
                .iter()
                .find_map(|kind| news[*kind]["chat"]["id"].as_i64())
        });
    chat.map(|id| id.to_string()).ok_or_else(|| {
        Fail::conflict(
            "no_chat",
            "Nobody has written to this bot yet. Open it in Telegram, press Start or send it any message, then try again",
        )
    })
}

#[derive(Debug, PartialEq)]
struct Target {
    base: Base,
    path: String,
    /// The topic of ntfy, or the chat of Telegram
    topic: String,
}

impl Target {
    fn parse(kind: Kind, url: &str) -> Result<Self, &'static str> {
        const WRONG: &str = "Enter the whole address, starting with https://";
        let url = url.trim();
        let base = Base::parse(url).ok_or(WRONG)?;
        let rest = url.split_once("://").map_or("", |(_, rest)| rest);
        let path = rest.find('/').map_or("/", |at| &rest[at..]);
        let path = path.split('#').next().unwrap_or("/");
        if !path.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(WRONG);
        }
        let (mut path, mut topic) = (path.to_owned(), String::new());
        match kind {
            Kind::Discord if !path.starts_with("/api/") || !path.contains("/webhooks/") => {
                return Err("This is not the address of a Discord webhook. It contains /api/webhooks/");
            }
            Kind::Slack if !path.starts_with("/services/") => {
                return Err("This is not the address of a Slack webhook. It contains /services/");
            }
            Kind::Ntfy => {
                // With JSON, the topic stands in the message and not in the address.
                let (folder, name) = path.trim_end_matches('/').rsplit_once('/').unwrap_or(("", ""));
                if name.is_empty() {
                    return Err("The topic is missing. The address looks like https://ntfy.sh/your-topic");
                }
                topic = name.to_owned();
                path = format!("{folder}/");
            }
            Kind::Telegram => {
                topic = path.trim_matches('/').to_owned();
                if topic.is_empty() || !(topic.starts_with('@') || topic.parse::<i64>().is_ok()) {
                    return Err("The chat is a number such as 123456789, or the name of a channel such as @my_channel");
                }
            }
            Kind::Gotify => path = format!("{}/message", path.trim_end_matches('/').trim_end_matches("/message")),
            _ => {}
        }
        Ok(Self { base, path, topic })
    }
}

/// Discord would make links and headings out of names.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\*_~`|>[]()#@<-".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn body(kind: Kind, server: &str, target: &Target, message: &Message) -> Value {
    let Message {
        event,
        title,
        text,
        time,
    } = message;
    let serious = *event == Event::Health;
    match kind {
        Kind::Discord => json!({
            "embeds": [{ "title": plain(title), "description": plain(text), "footer": { "text": server } }],
            // Nobody can call everybody with a name.
            "allowed_mentions": { "parse": [] },
        }),
        Kind::Slack => {
            let safe = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            json!({ "text": format!("*{}*\n{}\n{}", safe(title), safe(text), safe(server)) })
        }
        Kind::Ntfy => json!({
            "topic": target.topic, "title": format!("{server}: {title}"), "message": text,
            "priority": if serious { 4 } else { 3 },
        }),
        Kind::Telegram => json!({
            "chat_id": target.topic, "text": format!("{title}\n{text}\n\n{server}"),
            "link_preview_options": { "is_disabled": true }, "disable_notification": !serious && *event == Event::Link,
        }),
        Kind::Gotify => json!({
            "title": format!("{server}: {title}"), "message": text, "priority": if serious { 8 } else { 5 },
        }),
        // Written by `mail`
        Kind::Email => Value::Null,
        Kind::Webhook => json!({ "event": event, "title": title, "text": text, "server": server, "time": time }),
    }
}

/// Addresses on the internet that belong to somebody. Everything else can lead into the network of the server.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(is_near(ip.into())
                || a == 0
                || a >= 224
                || (a, b, c) == (192, 0, 0)
                || (a == 198 && matches!(b, 18 | 19))
                || ip.is_documentation())
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            // Only this part is given out. 2001::/23 and 2002::/16 hold old ways to wrap an IPv4 address.
            s[0] & 0xe000 == 0x2000 && !(s[0] == 0x2001 && s[1] < 0x200) && s[0] != 0x2002 && s[..2] != [0x2001, 0xdb8]
        }
    }
}

/// The home network too, but never the places where cloud servers keep their secrets.
pub fn allowed_near(ip: IpAddr) -> bool {
    let link_local = match ip {
        IpAddr::V4(ip) => ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_unicast_link_local() || ip.segments()[..3] == [0xfd00, 0xec2, 0],
    };
    is_public(ip) || (is_near(ip) && !link_local)
}

#[derive(Serialize, sqlx::FromRow)]
struct Listed {
    id: String,
    kind: Kind,
    name: String,
    host: String,
    near: bool,
    events: sqlx::types::Json<Vec<Event>>,
    created: i64,
    sent: Option<i64>,
    problem: Option<String>,
    waiting: i64,
}

pub async fn list(app: S, _: Admin) -> Result<Json<Value>> {
    let channels: Vec<Listed> = sqlx::query_as(
        "SELECT id, kind, name, host, near, events, created, sent, problem,
                (SELECT count(*) FROM messages WHERE channel_id = channels.id) AS waiting
         FROM channels ORDER BY created",
    )
    .fetch_all(&app.db)
    .await?;
    Ok(Json(json!({ "channels": channels })))
}

fn check_events(events: &[Event]) -> Result<String> {
    if events.is_empty() || events.contains(&Event::Test) {
        return Err(Fail::invalid("Choose at least one kind of message"));
    }
    Ok(json!(events).to_string())
}

fn check_channel_name(name: &str) -> Result<String> {
    let name = web::line(name, 40);
    if name.is_empty() {
        return Err(Fail::invalid("Enter a name"));
    }
    Ok(name)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    kind: Kind,
    name: String,
    url: String,
    token: Option<String>,
    /// The service is in the home network
    #[serde(default)]
    near: bool,
    events: Vec<Event>,
}

pub async fn add(app: S, Admin(admin): Admin, visitor: Visitor, In(new): In<New>) -> Result<Json<Value>> {
    admin.confirmed()?;
    let name = check_channel_name(&new.name)?;
    let events = check_events(&new.events)?;
    let token = new.token.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if token
        .as_ref()
        .is_some_and(|t| t.len() > 500 || !t.bytes().all(|b| b.is_ascii_graphic()))
        || new.url.len() > 2000
    {
        return Err(Fail::invalid(
            "The token or the address is too long, or has a character that cannot be right",
        ));
    }
    if new.kind == Kind::Gotify && token.is_none() {
        return Err(Fail::invalid(
            "Gotify needs the token of an app. Create an app there first",
        ));
    }
    let mut url = new.url.trim().to_owned();
    if new.kind == Kind::Telegram {
        // Only the chat comes from the person. Without one, it is the chat that wrote to the bot last.
        let token = token
            .as_ref()
            .filter(|token| token.contains(':') && !token.contains(['/', '?', '#', '%']))
            .ok_or_else(|| Fail::invalid("Enter the token that BotFather gave you, such as 123456:ABC-DEF"))?;
        let service = app.config.telegram.trim_end_matches('/');
        let base = Base::parse(service).ok_or_else(|| Fail::invalid("The address of Telegram is wrong"))?;
        if url.is_empty() {
            url = find_chat(&app, &base, token).await?;
        }
        url = format!("{service}/{url}");
    }
    let host = if new.kind == Kind::Email {
        if app.mail().is_none() {
            return Err(Fail::conflict("no_mail", "Set up email first"));
        }
        url = mail::address(&url)?;
        url.clone()
    } else {
        let target = Target::parse(new.kind, &url).map_err(Fail::invalid)?;
        if !target.base.https && !new.near {
            return Err(Fail::invalid(
                "On the internet, the address must start with https://. For a service at home, say so below",
            ));
        }
        target.base.host
    };
    let (id, now) = (crypt::id(), now_ms());
    let done = sqlx::query(
        "INSERT INTO channels (id, kind, name, url, token, host, near, events, created)
         SELECT ?, ?, ?, ?, ?, ?, ?, ?, ? WHERE (SELECT count(*) FROM channels) < ?",
    )
    .bind(&id)
    .bind(new.kind)
    .bind(&name)
    .bind(app.key.seal("channel", url.as_bytes()))
    .bind(token.map(|token| app.key.seal("channel", token.as_bytes())))
    .bind(&host)
    .bind(new.near)
    .bind(events)
    .bind(now)
    .bind(MOST_CHANNELS)
    .execute(&app.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::conflict(
            "too_many_channels",
            "There are 20 services already. Remove one first",
        ));
    }
    app.audit(&admin, &visitor, "channel.add", &name, &host).await?;
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    name: String,
    events: Vec<Event>,
}

pub async fn change(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(id): Path<String>,
    In(change): In<Change>,
) -> Result<Json<Value>> {
    let (name, events) = (check_channel_name(&change.name)?, check_events(&change.events)?);
    let done = sqlx::query("UPDATE channels SET name = ?, events = ? WHERE id = ?")
        .bind(&name)
        .bind(&events)
        .bind(&id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Fail::not_found());
    }
    app.audit(&admin, &visitor, "channel.change", &name, &events).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn remove(app: S, Admin(admin): Admin, visitor: Visitor, Path(id): Path<String>) -> Result<Json<Value>> {
    let name: Option<String> = sqlx::query_scalar("DELETE FROM channels WHERE id = ? RETURNING name")
        .bind(&id)
        .fetch_optional(&app.db)
        .await?;
    let name = name.ok_or_else(Fail::not_found)?;
    app.audit(&admin, &visitor, "channel.remove", &name, "").await?;
    Ok(Json(json!({ "ok": true })))
}

/// Goes out at once, so that the page can say whether it worked.
pub async fn test(app: S, _: Admin, Path(id): Path<String>) -> Result<Json<Value>> {
    let channel: Option<Channel> = sqlx::query_as("SELECT id, kind, name, url, token, near FROM channels WHERE id = ?")
        .bind(&id)
        .fetch_optional(&app.db)
        .await?;
    let channel = channel.ok_or_else(Fail::not_found)?;
    let message = Message {
        event: Event::Test,
        title: "It works".into(),
        text: "Messages from this server arrive here.".into(),
        time: now_ms(),
    };
    let result = deliver(&app, &channel, &message).await;
    note(&app, &id, result.as_ref().err().map(|p| p.why.as_str())).await?;
    result.map_err(|problem| Fail::conflict("not_sent", problem.why))?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_services() {
        let parse = |kind, url| Target::parse(kind, url);
        let discord = parse(Kind::Discord, "https://discord.com/api/webhooks/1/abc?wait=true").unwrap();
        assert_eq!(
            (discord.base.host.as_str(), discord.path.as_str()),
            ("discord.com", "/api/webhooks/1/abc?wait=true")
        );
        let ntfy = parse(Kind::Ntfy, "https://ntfy.example.com/sub/my-topic/").unwrap();
        assert_eq!((ntfy.path.as_str(), ntfy.topic.as_str()), ("/sub/", "my-topic"));
        for url in [
            "http://192.168.1.10:8070",
            "http://192.168.1.10:8070/",
            "http://192.168.1.10:8070/message",
        ] {
            assert_eq!(parse(Kind::Gotify, url).unwrap().path, "/message", "{url}");
        }
        assert_eq!(parse(Kind::Webhook, "https://example.com").unwrap().path, "/");
        for (kind, bad) in [
            (Kind::Discord, "https://discord.com/channels/1/2"),
            (Kind::Slack, "https://example.slack.com/"),
            (Kind::Ntfy, "https://ntfy.sh/"),
            (Kind::Telegram, "https://api.telegram.org/me"),
            (Kind::Webhook, "example.com/hook"),
            (Kind::Webhook, "https://me@example.com/"),
            (Kind::Webhook, "https://example.com/a b"),
        ] {
            assert!(parse(kind, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_the_internet_unless_an_admin_allows_more() {
        let ip = |text: &str| -> IpAddr { text.parse().unwrap() };
        for public in ["8.8.8.8", "1.1.1.1", "2606:4700::1111", "2a00:1450::1"] {
            assert!(is_public(ip(public)) && allowed_near(ip(public)), "{public}");
        }
        for home in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.10",
            "172.17.0.1",
            "100.100.1.1",
            "::1",
            "fd12::1",
        ] {
            assert!(!is_public(ip(home)) && allowed_near(ip(home)), "{home}");
        }
        for never in [
            "169.254.169.254",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "fe80::1",
            "fd00:ec2::254",
            "ff02::1",
            // The same private address in other clothes
            "64:ff9b::a00:1",
            "2002:a00:1::",
            "2001:0:a00:1::",
        ] {
            assert!(!is_public(ip(never)) && !allowed_near(ip(never)), "{never}");
        }
    }

    #[test]
    fn names_stay_names() {
        let message = Message {
            event: Event::Link,
            title: "New link".into(),
            text: "@everyone [click](https://example.com) <b>&".into(),
            time: 1,
        };
        let target = Target::parse(Kind::Webhook, "https://example.com").unwrap();
        let discord = body(Kind::Discord, "S", &target, &message);
        assert_eq!(discord["allowed_mentions"]["parse"], json!([]));
        assert_eq!(
            discord["embeds"][0]["description"],
            "\\@everyone \\[click\\]\\(https://example.com\\) \\<b\\>&"
        );
        let slack = body(Kind::Slack, "S", &target, &message);
        assert!(slack["text"].as_str().unwrap().contains("&lt;b&gt;&amp;"));
    }
}
