//! Email: links for people, warnings before a link ends, and messages about the server.
//! It goes through a mail server that an admin chooses. This server never receives any.

use crate::app::{App, S};
use crate::channels::{GIVE_UP_AFTER, PAUSES, Problem, allowed_near, is_public};
use crate::crypt;
use crate::error::{Fail, Result};
use crate::health::{note, set_note};
use crate::limit;
use crate::log::Category;
use crate::rooms::Room;
use crate::settings::{DAY, HOUR};
use crate::shares::{Share, Status, bytes};
use crate::users::{Admin, Scope, User};
use crate::visit::Audience;
use crate::web::{In, Visitor, line};
use axum::Json;
use axum::extract::Path;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bf_core::net::is_near;
use bf_core::now_ms;
use bf_core::text::{count, files as files_of};
use lettre::message::header::{HeaderName, HeaderValue};
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport as _, Tokio1Executor};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::time::Duration;

const NOTE: &str = "mail";
const WAIT: Duration = Duration::from_secs(20);
/// Encrypted from the first byte. All other ports begin in the open and switch.
const ENCRYPTED_PORT: u16 = 465;
const MOST_AT_ONCE: usize = 20;
/// Mail services lock accounts that send too much.
const MOST_A_DAY: i64 = 100;
const LONGEST_MESSAGE: usize = 2000;

/// The mail server and how to sign in there
#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    host: String,
    port: u16,
    /// Empty: it asks nobody to sign in.
    user: String,
    /// Encrypted with the key of the server
    password: String,
    from: String,
    /// It is in the home network.
    near: bool,
}

/// What an email says. It is written as text and as a page.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Letter {
    subject: String,
    /// Shown as the sender instead of the name of the server
    by: Option<String>,
    /// Answers go to this address.
    reply: Option<String>,
    title: String,
    text: Vec<String>,
    /// Words of a person
    quote: String,
    /// Label and address
    button: Option<(String, String)>,
    facts: Vec<(String, String)>,
    /// Written by the server and not by a person
    automatic: bool,
}

pub async fn load(app: &App) -> Result<Option<Account>> {
    note(app, NOTE).await
}

/// Only what every mail server understands. That also keeps line breaks and commands out.
pub fn address(text: &str) -> Result<String> {
    let text = text.trim();
    let right = text.len() <= 254 && text.is_ascii() && !text.contains(['"', '\\']) && text.parse::<Address>().is_ok();
    right
        .then(|| text.to_owned())
        .ok_or_else(|| Fail::invalid(format!("\"{}\" is not an email address", line(text, 60))))
}

/// In a letter that is read days later, "tomorrow" would be wrong.
fn date(ms: i64) -> String {
    let time = jiff::Timestamp::from_millisecond(ms).unwrap_or_default();
    let time = time.to_zoned(jiff::tz::TimeZone::system());
    // Whoever reads it may live in another time zone.
    time.strftime("%-d %B %Y, %H:%M %Z").to_string()
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            _ => out.push(c),
        }
    }
    out
}

impl Letter {
    /// A message about the server
    pub fn notice(title: &str, text: &str) -> Self {
        Self {
            subject: title.into(),
            title: title.into(),
            text: vec![text.into()],
            automatic: true,
            ..Self::default()
        }
    }

    fn plain(&self, server: &str) -> String {
        let mut parts = vec![self.title.clone()];
        if !self.quote.is_empty() {
            let lines: Vec<String> = self.quote.lines().map(|line| format!("> {line}")).collect();
            parts.push(lines.join("\n"));
        }
        parts.extend(self.text.iter().cloned());
        parts.extend(self.button.iter().map(|(label, url)| format!("{label}:\n{url}")));
        if !self.facts.is_empty() {
            let lines: Vec<String> = self
                .facts
                .iter()
                .map(|(name, value)| format!("{name}: {value}"))
                .collect();
            parts.push(lines.join("\n"));
        }
        parts.push(format!("-- \n{server}"));
        parts.join("\n\n")
    }

    /// Without pictures, foreign fonts or anything that tells whether it was read. Many mail programs throw away the
    /// style of `body`, so everything stands in the part inside it.
    fn page(&self, server: &str) -> String {
        let paragraph = |style: &str, text: &str| format!("<p style=\"margin:0 0 16px;{style}\">{text}</p>");
        let lines = |text: &str| escaped(text).replace('\n', "<br>");
        let mut body = format!(
            "<h1 style=\"margin:0 0 16px;font-size:22px;font-weight:500;line-height:1.3\">{}</h1>",
            escaped(&self.title)
        );
        if !self.quote.is_empty() {
            body += &paragraph(
                "padding:12px 16px;background-color:#f4f4f5;border-radius:12px",
                &lines(&self.quote),
            );
        }
        for text in &self.text {
            body += &paragraph("", &lines(text));
        }
        if let Some((label, url)) = &self.button {
            let (label, url) = (escaped(label), escaped(url));
            body += &paragraph(
                "",
                &format!(
                    "<a href=\"{url}\" style=\"display:inline-block;padding:12px 20px;background-color:#18181b;color:#ffffff;\
                     border-radius:12px;text-decoration:none\">{label}</a>"
                ),
            );
            body += &paragraph("font-size:13px;color:#63636e;word-break:break-all", &url);
        }
        for (name, value) in &self.facts {
            body += &format!(
                "<p style=\"margin:0 0 4px;font-size:14px\"><span style=\"color:#63636e\">{}:</span> {}</p>",
                escaped(name),
                escaped(value)
            );
        }
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
             content=\"width=device-width\"><title>{}</title></head><body>\
             <div style=\"max-width:520px;margin:0 auto;padding:24px 16px;color:#18181b;\
             font:16px/1.5 system-ui,-apple-system,'Segoe UI',Roboto,sans-serif\">{body}<p style=\"margin:24px 0 0;padding-top:16px;\
             border-top:1px solid #e4e4e7;font-size:13px;color:#63636e\">{}</p></div></body></html>",
            escaped(&self.subject),
            escaped(server)
        )
    }

    fn message(&self, from: &str, to: &str, server: &str) -> Option<lettre::Message> {
        let mailbox = |name: Option<String>, address: &str| Some(Mailbox::new(name, address.parse().ok()?));
        let name = match &self.by {
            Some(by) => format!("{by} via {server}"),
            None => server.to_owned(),
        };
        let from = mailbox(Some(name), from)?;
        let domain = from.email.domain().to_owned();
        let mut builder = lettre::Message::builder()
            .message_id(Some(format!("<{}@{domain}>", crypt::id())))
            .from(from)
            .to(mailbox(None, to)?)
            .subject(line(&self.subject, 200));
        if let Some(reply) = &self.reply {
            builder = builder.reply_to(mailbox(None, reply)?);
        }
        if self.automatic {
            // Otherwise, a notice of absence could answer it.
            let name = HeaderName::new_from_ascii_str("Auto-Submitted");
            builder = builder.raw_header(HeaderValue::new(name, "auto-generated".into()));
        }
        let both = MultiPart::alternative_plain_html(self.plain(server), self.page(server));
        builder.multipart(both).ok()
    }
}

fn problem(why: impl Into<String>, passes: bool) -> Problem {
    Problem {
        why: why.into(),
        passes,
        wait: 0,
    }
}

/// Sends it right now.
pub async fn send(app: &App, to: &str, letter: &Letter) -> Result<(), Problem> {
    let account = app
        .mail()
        .ok_or_else(|| problem("Email is not set up on this server", false))?;
    send_with(app, &account, to, letter).await
}

async fn send_with(app: &App, account: &Account, to: &str, letter: &Letter) -> Result<(), Problem> {
    let message = letter
        .message(&account.from, to, &app.settings().name)
        .ok_or_else(|| problem("This email cannot be written", false))?;
    let silent = || problem("The mail server does not answer", true);
    let found = tokio::net::lookup_host((account.host.as_str(), account.port));
    let found: Vec<SocketAddr> = match tokio::time::timeout(WAIT, found).await {
        Ok(Ok(found)) => found.collect(),
        _ => return Err(problem("The mail server cannot be found", true)),
    };
    let allowed = if account.near { allowed_near } else { is_public };
    // The name is looked up only once, so it cannot change its mind in between.
    let addresses: Vec<SocketAddr> = found.into_iter().filter(|a| allowed(a.ip().to_canonical())).collect();
    if addresses.is_empty() {
        let why = format!("{} leads to an address that is not allowed", account.host);
        return Err(problem(why, false));
    }
    let password = match account.user.as_str() {
        "" => String::new(),
        _ => open(app, &account.password)
            .ok_or_else(|| problem("The password belongs to another key. Enter it again", false))?,
    };
    let mut last = silent();
    for address in addresses {
        let transport = connect(account, &password, address, app.mail_root.get())?;
        let work = tokio::time::timeout(WAIT * 2, transport.send(message.clone()));
        let error = match work.await {
            Ok(Ok(_)) => return Ok(()),
            Ok(Err(error)) => error,
            Err(_) => return Err(silent()),
        };
        last = judge(&error);
        // Only without any answer, another address of the same server can help.
        if last.why != silent().why {
            break;
        }
    }
    Err(last)
}

fn connect(
    account: &Account,
    password: &str,
    address: SocketAddr,
    root: Option<&Vec<u8>>,
) -> Result<AsyncSmtpTransport<Tokio1Executor>, Problem> {
    let broken = |_| problem("Secure connections do not work here", false);
    let mut secure = TlsParameters::builder(account.host.clone());
    if let Some(root) = root {
        secure = secure.add_root_certificate(Certificate::from_der(root.clone()).map_err(broken)?);
    }
    let secure = secure.build().map_err(broken)?;
    let tls = if account.port == ENCRYPTED_PORT {
        Tls::Wrapper(secure)
    } else if account.near && is_near(address.ip().to_canonical()) {
        Tls::Opportunistic(secure)
    } else {
        Tls::Required(secure)
    };
    let own = account.from.rsplit('@').next().unwrap_or_default();
    let mut transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(address.ip().to_string())
        .port(address.port())
        .timeout(Some(WAIT))
        .hello_name(ClientId::Domain(own.into()))
        .tls(tls);
    if !account.user.is_empty() {
        transport = transport.credentials(Credentials::new(account.user.clone(), password.into()));
    }
    Ok(transport.build())
}

fn open(app: &App, sealed: &str) -> Option<String> {
    let sealed = URL_SAFE_NO_PAD.decode(sealed).ok()?;
    String::from_utf8(app.key.open("mail", &sealed)?).ok()
}

fn judge(error: &lettre::transport::smtp::Error) -> Problem {
    let all = error.to_string();
    // The last part is what the server said, without the words of the library.
    let words = line(all.split_once("): ").map_or("", |(_, words)| words), 200);
    let said = if words.is_empty() {
        String::new()
    } else {
        format!(" ({words})")
    };
    match error.status().map(|code| code.to_string()) {
        // An admin can enter the right one, and then everything goes on.
        Some(code) if ["530", "534", "535", "538"].contains(&code.as_str()) => problem(
            format!("The mail server does not accept the user name or the password{said}"),
            true,
        ),
        Some(_) if error.is_transient() => problem(format!("The mail server wants to wait{said}"), true),
        Some(_) => problem(format!("The mail server refuses this email{said}"), false),
        None if all.contains("STARTTLS") => problem("The mail server offers no encryption on this port", false),
        None if all.contains("authentication mechanism") => {
            problem("The mail server offers no way to sign in that Bulkferry knows", false)
        }
        None if all.contains("certificate") => problem(
            "The certificate of the mail server is not valid, so this may not be the right server",
            false,
        ),
        None => problem("The mail server does not answer", true),
    }
}

// What waits

#[derive(sqlx::FromRow)]
struct Waiting {
    id: i64,
    share_id: Option<String>,
    recipient: String,
    letter: Vec<u8>,
    created: i64,
    tries: i64,
}

async fn queue(
    app: &App,
    tx: &mut crate::db::Tx,
    user: Option<&str>,
    share: Option<&str>,
    to: &str,
    letter: &Letter,
) -> Result<()> {
    let data = serde_json::to_vec(letter).map_err(Fail::internal)?;
    let now = now_ms();
    sqlx::query("INSERT INTO mails (user_id, share_id, recipient, letter, created, next) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(user)
        .bind(share)
        .bind(to)
        .bind(app.key.seal("letter", &data))
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Sends one letter after the other.
pub async fn run(app: &App) {
    loop {
        let pause = tokio::select! {
            // What was not sent yet waits for the next start.
            () = app.stop.cancelled() => return,
            result = round(app) => {
                if let Err(e) = result {
                    eprintln!("Error System emails cannot be sent: {e:?}");
                }
                let next: Option<i64> = sqlx::query_scalar("SELECT min(next) FROM mails")
                    .fetch_one(&app.db)
                    .await
                    .unwrap_or_default();
                next.map_or(HOUR, |next| (next - now_ms()).clamp(1000, HOUR))
            }
        };
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = app.letters.notified() => {}
            () = tokio::time::sleep(Duration::from_millis(pause as u64)) => {}
        }
    }
}

async fn round(app: &App) -> Result<()> {
    loop {
        let waiting: Option<Waiting> = sqlx::query_as(
            "SELECT id, share_id, recipient, letter, created, tries FROM mails
             WHERE next <= ? AND letter IS NOT NULL ORDER BY id LIMIT 1",
        )
        .bind(now_ms())
        .fetch_optional(&app.db)
        .await?;
        let Some(mail) = waiting else { return Ok(()) };
        let result = deliver(app, &mail).await;
        let now = now_ms();
        let Err(trouble) = result else {
            over(app, &mail, Some(now), None).await?;
            continue;
        };
        if trouble.passes && now - mail.created <= GIVE_UP_AFTER {
            let pause = PAUSES.get(mail.tries as usize).copied().unwrap_or(HOUR);
            sqlx::query("UPDATE mails SET tries = tries + 1, next = ?, problem = ? WHERE id = ?")
                .bind(now + pause.max(trouble.wait))
                .bind(&trouble.why)
                .bind(mail.id)
                .execute(&app.db)
                .await?;
            // Whatever is wrong is most likely wrong for the others too.
            sqlx::query("UPDATE mails SET next = max(next, ?) WHERE next IS NOT NULL")
                .bind(now + pause)
                .execute(&app.db)
                .await?;
            return Ok(());
        }
        over(app, &mail, None, Some(&trouble.why)).await?;
        // The address belongs to somebody else, so it does not stand in the log.
        app.log(Category::System, format!("An email could not be sent: {}", trouble.why))
            .warning()
            .await;
    }
}

async fn deliver(app: &App, mail: &Waiting) -> Result<(), Problem> {
    if let Some(share) = &mail.share_id {
        let share = Share::by_id(app, share).await.ok();
        let works = |share: &Share| {
            matches!(share.status, Status::Uploading | Status::Ready) && share.expires.is_none_or(|end| end > now_ms())
        };
        if !share.as_ref().is_some_and(works) {
            return Err(problem("The link ended before the email was sent", false));
        }
    }
    let letter = app.key.open("letter", &mail.letter);
    let letter: Option<Letter> = letter.and_then(|data| serde_json::from_slice(&data).ok());
    let letter = letter.ok_or_else(|| problem("This email belongs to another key", false))?;
    send(app, &mail.recipient, &letter).await
}

/// The letter goes. Of one with a link, its owner still sees what became of it.
async fn over(app: &App, mail: &Waiting, sent: Option<i64>, problem: Option<&str>) -> Result<()> {
    let sql = if mail.share_id.is_some() {
        "UPDATE mails SET letter = NULL, next = NULL, sent = ?, problem = ? WHERE id = ?"
    } else {
        "DELETE FROM mails WHERE ?1 IS ?1 AND ?2 IS ?2 AND id = ?3"
    };
    sqlx::query(sql)
        .bind(sent)
        .bind(problem)
        .bind(mail.id)
        .execute(&app.db)
        .await?;
    Ok(())
}

// Links for people

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipients {
    to: Vec<String>,
    #[serde(default)]
    message: String,
}

/// One letter for each person, so nobody sees the addresses of the others.
pub async fn share(
    app: S,
    user: User,
    visitor: Visitor,
    Path(id): Path<String>,
    In(wish): In<Recipients>,
) -> Result<Json<Value>> {
    // A stolen key must not be good for sending spam.
    user.session()?;
    let share = Share::by_id(&app, &id).await?;
    share.check_owner(&user, Scope::Manage)?;
    share.check_link()?;
    let works = matches!(share.status, Status::Uploading | Status::Ready) && share.offer.is_none();
    if !works || share.expires.is_some_and(|end| end <= now_ms()) {
        return Err(Fail::conflict("over", "This link does not work any more"));
    }
    if app.mail().is_none() {
        return Err(Fail::conflict("no_mail", "Email is not set up on this server"));
    }
    // The server does not know the whole link.
    share.check_readable()?;
    let mut to: Vec<String> = Vec::new();
    for one in &wish.to {
        let one = address(one)?;
        if !to.iter().any(|other| other.eq_ignore_ascii_case(&one)) {
            to.push(one);
        }
    }
    if to.is_empty() || to.len() > MOST_AT_ONCE {
        return Err(Fail::invalid(format!("Enter 1 to {MOST_AT_ONCE} addresses")));
    }
    app.limits.count(limit::MAIL, &user.id)?;
    let letter = link_letter(&app, &user, &visitor, &share, &wish.message).await?;
    let mut tx = crate::db::write(&app.db).await?;
    let today: i64 = sqlx::query_scalar("SELECT count(*) FROM mails WHERE user_id = ? AND created > ?")
        .bind(&user.id)
        .bind(now_ms() - DAY)
        .fetch_one(&mut *tx)
        .await?;
    if today + to.len() as i64 > MOST_A_DAY {
        return Err(Fail::conflict(
            "too_many_mails",
            format!("One person can send {MOST_A_DAY} emails a day. Copy the link instead"),
        ));
    }
    for one in &to {
        queue(&app, &mut tx, Some(&user.id), Some(&share.id), one, &letter).await?;
    }
    tx.commit().await?;
    app.letters.notify_one();
    let words = format!("The link was sent by email to {}", count(to.len(), "person", "people"));
    crate::shares::noted(&app, &user, &visitor, &share, "share.mail", &words).await?;
    Ok(Json(json!({ "mails": of_share(&app, &share.id).await? })))
}

async fn link_letter(app: &App, user: &User, visitor: &Visitor, share: &Share, message: &str) -> Result<Letter> {
    let files = share.files(app).await?;
    // Files of others were received by the person who sends the link on.
    let name = match share.sender.trim() {
        sender if !sender.is_empty() && share.request_id.is_none() => sender,
        _ => &user.name,
    };
    let number = files_of(files.len());
    // Without old versions, which `share.size` counts too
    let size = files.iter().map(|file| file.size).sum();
    let what = match share.title.trim() {
        "" => number.clone(),
        title => format!("\"{title}\""),
    };
    let title = format!("{name} shares {what} with you");
    let mut facts = vec![("Files".to_owned(), format!("{number}, {}", bytes(size)))];
    if let Some(opens) = share.opens.filter(|_| share.is_waiting()) {
        facts.push(("Opens".into(), date(opens)));
    }
    if let Some(end) = share.expires {
        facts.push(("Works until".into(), date(end)));
    }
    let mut text = Vec::new();
    if share.status == Status::Uploading {
        text.push("The files are still on their way. The page shows when they are ready.".to_owned());
    }
    if share.password.is_some() {
        text.push(format!(
            "You need a password. It does not stand in this email, so ask {name} for it."
        ));
    }
    if share.audience != Audience::Anyone {
        text.push(format!(
            "Sign in with your account on {} to open it.",
            app.settings().name
        ));
    }
    let reply: Option<String> = sqlx::query_scalar("SELECT mail FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_one(&app.db)
        .await?;
    let message: String = message.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    Ok(Letter {
        subject: title.clone(),
        by: Some(name.to_owned()),
        reply,
        title,
        text,
        quote: message.trim().chars().take(LONGEST_MESSAGE).collect(),
        button: Some((
            "Open the files".into(),
            format!("{}/s/{}", app.base(visitor), share.slug),
        )),
        facts,
        automatic: false,
    })
}

/// Only for the owner. Somebody who uploads must not learn who gets the link.
pub async fn recipients(app: S, user: User, Path(id): Path<String>) -> Result<Json<Value>> {
    let share = Share::by_id(&app, &id).await?;
    share.check_owner(&user, Scope::Manage)?;
    Ok(Json(json!({ "mails": of_share(&app, &share.id).await? })))
}

/// Who got the link by email, and what became of it
async fn of_share(app: &App, share: &str) -> Result<Value> {
    #[derive(sqlx::FromRow, Serialize)]
    struct Row {
        to: String,
        time: i64,
        sent: Option<i64>,
        waiting: bool,
        problem: Option<String>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT recipient AS \"to\", created AS time, sent, next IS NOT NULL AS waiting, problem
         FROM mails WHERE share_id = ? AND recipient <> '' ORDER BY id DESC LIMIT 200",
    )
    .bind(share)
    .fetch_all(&app.db)
    .await?;
    Ok(json!(rows))
}

// Warnings before a link ends

/// One letter for each person, with everything that ends within two days.
pub async fn warn(app: &App) -> Result<()> {
    let now = now_ms();
    for sql in [
        "UPDATE shares SET far = 1 WHERE far = 0 AND status = 'ready' AND expires > ?",
        "UPDATE rooms SET far = 1 WHERE far = 0 AND closed IS NULL AND expires > ?",
    ] {
        sqlx::query(sql).bind(now + 2 * DAY).execute(&app.db).await?;
    }
    if app.mail().is_none() {
        return Ok(());
    }
    let people: Vec<(String, String)> = sqlx::query_as(
        "SELECT u.id, u.mail FROM users u WHERE u.mail IS NOT NULL AND u.active
         AND (EXISTS (SELECT 1 FROM shares WHERE owner = u.id AND far = 1 AND status = 'ready' AND expires <= ?1)
              OR EXISTS (SELECT 1 FROM rooms WHERE owner = u.id AND far = 1 AND closed IS NULL AND expires <= ?1))",
    )
    .bind(now + DAY)
    .fetch_all(&app.db)
    .await?;
    for (user, mail) in people {
        let links: Vec<Share> = sqlx::query_as(
            "SELECT * FROM shares WHERE owner = ? AND far = 1 AND status = 'ready' AND expires <= ? ORDER BY expires",
        )
        .bind(&user)
        .bind(now + 2 * DAY)
        .fetch_all(&app.db)
        .await?;
        let rooms: Vec<Room> = sqlx::query_as(
            "SELECT * FROM rooms WHERE owner = ? AND far = 1 AND closed IS NULL AND expires <= ? ORDER BY expires",
        )
        .bind(&user)
        .bind(now + 2 * DAY)
        .fetch_all(&app.db)
        .await?;
        let until = |end: Option<i64>| format!("until {}", end.map(date).unwrap_or_default());
        let mut facts = Vec::new();
        for link in &links {
            facts.push((name_of(app, link).await?, until(link.expires)));
        }
        for room in &rooms {
            facts.push((room.title.clone(), until(room.expires)));
        }
        let settings = app.settings();
        let base = settings.public_url.as_ref().or(settings.lan_url.as_ref());
        let (title, page) = match (links.as_slice(), rooms.as_slice()) {
            ([link], []) => (
                format!("Your link \"{}\" ends soon", facts[0].0),
                format!("/links/{}", link.id),
            ),
            ([], [_]) => (format!("Your room \"{}\" ends soon", facts[0].0), "/links/rooms".into()),
            ([], rooms) => (format!("{} of your rooms end soon", rooms.len()), "/links/rooms".into()),
            _ => (format!("{} of your links end soon", facts.len()), "/links".into()),
        };
        let letter = Letter {
            subject: title.clone(),
            title,
            text: vec!["After that, nobody can load the files any more, and the server deletes them. You can give them more time.".into()],
            button: base.map(|base| ("Look at it".into(), format!("{base}{page}"))),
            facts,
            automatic: true,
            ..Letter::default()
        };
        let mut tx = crate::db::write(&app.db).await?;
        queue(app, &mut tx, None, None, &mail, &letter).await?;
        for link in &links {
            sqlx::query("UPDATE shares SET far = 0 WHERE id = ?")
                .bind(&link.id)
                .execute(&mut *tx)
                .await?;
        }
        for room in &rooms {
            sqlx::query("UPDATE rooms SET far = 0 WHERE id = ?")
                .bind(&room.id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        app.letters.notify_one();
    }
    Ok(())
}

/// Tells the owner of a link that a file in it is held back.
pub async fn virus(app: &App, share: &Share, to: &str, virus: &str) -> Result<()> {
    if app.mail().is_none() {
        return Ok(());
    }
    let settings = app.settings();
    let base = settings.public_url.as_ref().or(settings.lan_url.as_ref());
    let room: Option<String> = sqlx::query_scalar("SELECT slug FROM rooms WHERE id = ?")
        .bind(&share.room_id)
        .fetch_optional(&app.db)
        .await?;
    let page = match &room {
        Some(slug) => format!("/room/{slug}"),
        None => format!("/links/{}", share.id),
    };
    let letter = Letter {
        subject: "A virus was found in one of your files".into(),
        title: "A virus was found in one of your files".into(),
        text: vec![
            "Nobody can load this file any more. The other files of the link are not affected.".into(),
            "Check the computer that it comes from. If you are sure that this is a mistake, ask an admin of the server to let the file go.".into(),
        ],
        button: base.map(|base| ("Look at the link".into(), format!("{base}{page}"))),
        facts: vec![(name_of(app, share).await?, virus.to_owned())],
        automatic: true,
        ..Letter::default()
    };
    let mut tx = crate::db::write(&app.db).await?;
    queue(app, &mut tx, None, None, to, &letter).await?;
    tx.commit().await?;
    app.letters.notify_one();
    Ok(())
}

/// The title, or the first file or folder
async fn name_of(app: &App, share: &Share) -> Result<String> {
    if !share.title.trim().is_empty() {
        return Ok(share.title.trim().to_owned());
    }
    if share.encrypted {
        return Ok("Encrypted link".into());
    }
    let files = share.files(app).await?;
    let first = files.first().and_then(|file| file.path.split('/').next());
    Ok(line(first.unwrap_or("Files"), 100))
}

// The own address

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Own {
    address: String,
    /// From the letter that came to this address
    code: Option<String>,
}

/// It can be calculated again, so nothing has to be kept until the person answers.
fn proof(app: &App, user: &User, address: &str, hour: i64) -> String {
    let sign = app.key.sign("mail address", &format!("{} {address} {hour}", user.id));
    let letters = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut code: String = sign
        .bytes()
        .take(10)
        .map(|b| char::from(letters[usize::from(b) % 32]))
        .collect();
    code.insert(5, '-');
    code
}

/// Without a code, one is sent to the address. With it, warnings go there from now on.
pub async fn set_own(app: S, user: User, visitor: Visitor, In(own): In<Own>) -> Result<Json<Value>> {
    user.session()?;
    let address = address(&own.address)?;
    app.limits.count(limit::MAIL_CODE, &user.id)?;
    let hour = now_ms() / HOUR;
    let Some(code) = own.code else {
        app.limits.count(limit::MAIL_CODE_DAY, &user.id)?;
        let letter = Letter {
            subject: "Your code".into(),
            title: format!("Your code is {}", proof(&app, &user, &address, hour)),
            text: vec![format!(
                "{} wants to use this address on {}. Enter the code there within an hour. If you do not know about \
                 this, do nothing.",
                user.name,
                app.settings().name
            )],
            automatic: true,
            ..Letter::default()
        };
        let sent = send(&app, &address, &letter).await;
        sent.map_err(|problem| Fail::conflict("not_sent", problem.why))?;
        return Ok(Json(json!({ "mail": null })));
    };
    let typed = crypt::plain_code(&code);
    let right = [hour, hour - 1].iter().any(|hour| {
        crypt::same(
            typed.as_bytes(),
            crypt::plain_code(&proof(&app, &user, &address, *hour)).as_bytes(),
        )
    });
    if !right {
        return Err(Fail::invalid("The code is wrong or too old"));
    }
    app.limits.forget(limit::MAIL_CODE, &user.id);
    save_own(&app, &user, &visitor, Some(&address)).await
}

pub async fn remove_own(app: S, user: User, visitor: Visitor) -> Result<Json<Value>> {
    user.session()?;
    save_own(&app, &user, &visitor, None).await
}

async fn save_own(app: &App, user: &User, visitor: &Visitor, address: Option<&str>) -> Result<Json<Value>> {
    sqlx::query("UPDATE users SET mail = ? WHERE id = ?")
        .bind(address)
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    let words = if address.is_some() {
        "An email address was added"
    } else {
        "The email address was removed"
    };
    app.log(Category::Auth, words).user(Some(&user.id)).ip(visitor.ip).await;
    Ok(Json(json!({ "mail": address })))
}

// Settings

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    host: String,
    port: u16,
    #[serde(default)]
    user: String,
    /// Missing: as before
    password: Option<String>,
    from: String,
    #[serde(default)]
    near: bool,
    /// Gets a test before anything is saved.
    to: String,
}

/// Never the password
pub async fn show(app: S, _: Admin) -> Result<Json<Value>> {
    let account = app.mail();
    let (waiting, problem): (i64, Option<String>) =
        sqlx::query_as("SELECT count(*), max(problem) FROM mails WHERE next IS NOT NULL")
            .fetch_one(&app.db)
            .await?;
    Ok(Json(json!({
        "mail": account.map(|a| json!({ "host": a.host, "port": a.port, "user": a.user, "from": a.from, "near": a.near })),
        "waiting": waiting, "problem": problem,
    })))
}

pub async fn set(app: S, Admin(admin): Admin, visitor: Visitor, In(new): In<New>) -> Result<Json<Value>> {
    admin.confirmed()?;
    visitor.needs_https()?;
    let host = new.host.trim().to_ascii_lowercase();
    let right = |c: char| c.is_ascii_alphanumeric() || "-._:".contains(c);
    if host.is_empty() || host.len() > 253 || !host.chars().all(right) || new.port == 0 {
        return Err(Fail::invalid(
            "Write the mail server like smtp.example.com, and the port on its own",
        ));
    }
    let (from, to, user) = (address(&new.from)?, address(&new.to)?, line(&new.user, 200));
    let old = app.mail();
    let password = new.password.filter(|password| !password.is_empty());
    let password = match (password, old) {
        _ if user.is_empty() => String::new(),
        (Some(password), _) => URL_SAFE_NO_PAD.encode(app.key.seal("mail", password.as_bytes())),
        // The old password must not go to a server that it does not belong to.
        (None, Some(old)) if (&old.host, &old.user) == (&host, &user) => old.password.clone(),
        _ => return Err(Fail::invalid("Enter the password for the mail server")),
    };
    let account = Account {
        host,
        port: new.port,
        user,
        password,
        from,
        near: new.near,
    };
    let test = Letter::notice("It works", "This server can send emails now.");
    let sent = send_with(&app, &account, &to, &test).await;
    sent.map_err(|problem| Fail::conflict("not_sent", problem.why))?;
    set_note(&app, NOTE, &account).await?;
    app.audit(&admin, &visitor, "mail.set", &account.host, "").await?;
    app.set_mail(Some(account));
    // What waited for the right password goes out now.
    sqlx::query("UPDATE mails SET next = ? WHERE next IS NOT NULL")
        .bind(now_ms())
        .execute(&app.db)
        .await?;
    app.letters.notify_one();
    show(app, Admin(admin)).await
}

pub async fn remove(app: S, Admin(admin): Admin, visitor: Visitor) -> Result<Json<Value>> {
    admin.confirmed()?;
    let used: i64 = sqlx::query_scalar("SELECT count(*) FROM channels WHERE kind = 'email'")
        .fetch_one(&app.db)
        .await?;
    if used > 0 {
        return Err(Fail::conflict(
            "in_use",
            "Messages of the server still go out by email. Remove them from the list first",
        ));
    }
    sqlx::query("DELETE FROM notes WHERE name = ?")
        .bind(NOTE)
        .execute(&app.db)
        .await?;
    app.set_mail(None);
    app.audit(&admin, &visitor, "mail.set", "", "removed").await?;
    show(app, Admin(admin)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_addresses() {
        for good in ["kim@example.com", " a.b+c@mail.example.org ", "x@xn--bcher-kva.example"] {
            assert_eq!(address(good).unwrap(), good.trim());
        }
        for bad in [
            "",
            "kim",
            "kim@",
            "@example.com",
            "a@b@c.d",
            "a b@example.com",
            "kim@example.com\r\nBcc: x@example.com",
            "Kim <kim@example.com>",
            "\"a b\"@example.com",
            "kim@example.com, sam@example.com",
            "kím@example.com",
        ] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_letter_keeps_what_people_write_as_text() {
        let letter = Letter {
            subject: "Größe\r\nBcc: x@example.com".into(),
            by: Some("Kim \"K\" <x>, y".into()),
            title: "<script>alert(1)</script>".into(),
            quote: "Hi & bye\n.\n<b>".into(),
            button: Some(("Open".into(), "https://share.example.com/s/a?b=\"c\"&d".into())),
            ..Letter::default()
        };
        let page = letter.page("A <server>");
        for raw in ["<script>", "<b>", "\"c\"", "<server>"] {
            assert!(!page.contains(raw), "{raw}");
        }
        let message = letter.message("me@example.com", "kim@example.com", "Home").unwrap();
        let all = String::from_utf8(message.formatted()).unwrap();
        let (head, _) = all.split_once("\r\n\r\n").unwrap();
        assert!(!head.lines().any(|line| line.starts_with("Bcc")), "{head}");
        assert_eq!(message.envelope().to().len(), 1);
        assert_eq!(message.envelope().from().unwrap().to_string(), "me@example.com");
    }

    #[tokio::test]
    async fn no_password_leaves_without_encryption() {
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        // A mail server that offers no encryption, or somebody in between who hides it
        let heard = tokio::spawn(async move {
            let mut stream = BufReader::new(listener.accept().await.unwrap().0);
            stream.write_all(b"220 hello\r\n").await.unwrap();
            let (mut heard, mut line) = (String::new(), String::new());
            while stream.read_line(&mut line).await.unwrap_or(0) > 0 {
                heard += &line;
                line.clear();
                _ = stream.write_all(b"250-hello\r\n250 AUTH PLAIN LOGIN\r\n").await;
            }
            heard
        });
        let account = Account {
            host: "smtp.example.com".into(),
            port: address.port(),
            user: "me".into(),
            password: String::new(),
            from: "me@example.com".into(),
            near: false,
        };
        let transport = connect(&account, "very secret", address, None).unwrap();
        let message = Letter::notice("a", "b").message("me@example.com", "kim@example.com", "S");
        let error = transport.send(message.unwrap()).await.unwrap_err();
        let trouble = judge(&error);
        assert!(trouble.why.contains("no encryption") && !trouble.passes, "{error}");
        drop(transport);
        let heard = heard.await.unwrap();
        assert!(!heard.contains("AUTH") && !heard.contains("MAIL"), "{heard}");
    }
}
