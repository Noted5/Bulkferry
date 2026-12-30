//! Watches the server itself: the disk, the way to it from the internet, the certificate, DuckDNS and the speed.

use crate::app::{App, S};
use crate::channels::Event;
use crate::config::Way;
use crate::error::Result;
use crate::log::Category;
use crate::settings::DAY;
use crate::shares::bytes;
use crate::storage;
use crate::users::Admin;
use axum::Json;
use bf_client::{Base, Call, Fail, Method, Reply};
use bf_core::now_ms;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use x509_cert::der::Decode as _;

const EVERY: Duration = Duration::from_secs(60);
/// The proxy and the tunnel start together with the server and need a moment.
const FIRST: Duration = Duration::from_secs(30);
const WAIT: Duration = Duration::from_secs(20);
const MINUTE: i64 = 60_000;
/// Its container asks every 5 minutes.
const DUCKDNS_SILENCE: i64 = 30 * MINUTE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Kind {
    Disk,
    /// A disk with uploads is gone.
    Folder,
    Reach,
    Certificate,
    Duckdns,
    Backup,
    /// The S3 storage does not answer.
    Cloud,
    /// Files cannot get to their new place.
    Move,
    /// The virus scanner does not work.
    Scanner,
}

impl Kind {
    /// A short trouble is nobody's business.
    fn patience(self) -> i64 {
        match self {
            Self::Reach | Self::Certificate | Self::Cloud | Self::Move | Self::Scanner => 5 * MINUTE,
            Self::Disk | Self::Folder | Self::Duckdns | Self::Backup => 0,
        }
    }

    fn over(self) -> &'static str {
        match self {
            Self::Disk => "There is enough room on the disk again",
            Self::Folder => "The disk with uploads is back",
            Self::Reach => "The server can be reached from the internet again",
            Self::Certificate => "The certificate is fine again",
            Self::Duckdns => "DuckDNS takes your address again",
            Self::Backup => "The backup of the night works again",
            Self::Cloud => "The S3 storage answers again",
            Self::Move => "Files get to their new place again",
            Self::Scanner => "The virus scanner works again",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Problem {
    kind: Kind,
    title: String,
    text: String,
    /// Likely reasons and what to do
    hints: &'static [&'static str],
    since: i64,
}

impl Problem {
    fn new(kind: Kind, title: &str, text: String, hints: &'static [&'static str]) -> Self {
        Self {
            kind,
            title: title.into(),
            text,
            hints,
            since: 0,
        }
    }
}

/// Whether the public address leads here
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// There is no public address, or nobody has looked yet.
    #[default]
    Unknown,
    Works,
    /// It never worked from in here. Many routers do not let a computer at home use their public address.
    Unsure,
    Broken,
}

#[derive(Clone, Debug, Default)]
pub struct Health {
    pub problems: Vec<Problem>,
    reach: Reach,
    checked: Option<i64>,
    /// When the certificate ends
    certificate: Option<i64>,
}

pub async fn run(app: &App) {
    let mut pause = FIRST;
    loop {
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = tokio::time::sleep(pause) => {}
        }
        pause = EVERY;
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = everything(app) => {}
        }
    }
}

async fn everything(app: &App) {
    let now = now_ms();
    for result in [round(app, now).await, crate::updates::round(app, now).await] {
        if let Err(e) = result {
            app.log(Category::System, format!("The server cannot check itself: {e:?}"))
                .error()
                .await;
        }
    }
}

/// Looks at everything once. Tests choose the time.
pub async fn round(app: &App, now: i64) -> Result<()> {
    let (mut health, found) = look(app, now).await?;
    let known: Vec<(Kind, i64, Option<i64>)> = sqlx::query_as("SELECT kind, since, told FROM problems")
        .fetch_all(&app.db)
        .await?;
    for (kind, since, told) in &known {
        if found.iter().any(|problem| problem.kind == *kind) {
            continue;
        }
        sqlx::query("DELETE FROM problems WHERE kind = ?")
            .bind(kind)
            .execute(&app.db)
            .await?;
        // Without the old address there is nothing to say about it any more.
        let better = match kind {
            Kind::Reach => health.reach == Reach::Works,
            Kind::Certificate => health.certificate.is_some(),
            Kind::Disk | Kind::Folder | Kind::Duckdns | Kind::Cloud | Kind::Move => true,
            // Somebody may have switched it off instead.
            Kind::Backup => crate::backup::is_on(app).await?,
            Kind::Scanner => app.settings().scan,
        };
        if told.is_some() && better {
            let text = format!("The problem lasted {}.", span(now - since));
            app.log(Category::System, format!("{}. {text}", kind.over())).await;
            app.tell(Event::Health, kind.over(), &text).await;
        }
    }
    for mut problem in found {
        let before = known.iter().find(|(kind, ..)| *kind == problem.kind);
        problem.since = before.map_or(now, |(_, since, _)| *since);
        if before.is_none() {
            sqlx::query("INSERT INTO problems (kind, since) VALUES (?, ?)")
                .bind(problem.kind)
                .bind(now)
                .execute(&app.db)
                .await?;
        }
        if now - problem.since < problem.kind.patience() {
            continue;
        }
        if before.is_none_or(|(.., told)| told.is_none()) {
            sqlx::query("UPDATE problems SET told = ? WHERE kind = ?")
                .bind(now)
                .bind(problem.kind)
                .execute(&app.db)
                .await?;
            app.log(Category::System, format!("{}. {}", problem.title, problem.text))
                .warning()
                .await;
            let hints: String = problem.hints.iter().map(|hint| format!("\n• {hint}")).collect();
            app.tell(Event::Health, &problem.title, &format!("{}{hints}", problem.text))
                .await;
        }
        health.problems.push(problem);
    }
    health.checked = Some(now);
    *app.health.lock().unwrap() = health;
    Ok(())
}

async fn look(app: &App, now: i64) -> Result<(Health, Vec<Problem>)> {
    let mut health = Health::default();
    let mut found = Vec::new();
    found.extend(disk(app).await?);
    found.extend(duckdns(app, now).await);
    if let Some(cloud) = app.s3()
        && let Err(trouble) = cloud.is_there().await
    {
        found.push(Problem::new(
            Kind::Cloud,
            "The S3 storage does not answer",
            format!("{}. Files there cannot be downloaded right now.", trouble.text),
            &[
                "The service has a problem, or your internet connection is down.",
                "The access key was changed or deleted. Enter the new one under Storage.",
            ],
        ));
    }
    let stuck = app.moving.lock().unwrap().problem.clone();
    if let Some(why) = stuck {
        found.push(Problem::new(
            Kind::Move,
            "Files cannot be moved",
            format!("{why}. They stay where they are, and their links work. It is tried again every minute."),
            &["The new place is full, not connected, or cannot be written to."],
        ));
    }
    if app.settings().scan
        && let Some(why) = app.scanner.trouble()
    {
        let then = match app.settings().scan_trouble {
            crate::scan::Trouble::Hold => "New files wait until it works again.",
            crate::scan::Trouble::LetThrough => "New files go through without a check. It comes later.",
        };
        found.push(Problem::new(
            Kind::Scanner,
            "The virus scanner does not work",
            format!("{why}. {then}"),
            &[
                "Its container is stopped, or was removed from the compose file.",
                "The computer has too little memory. You can switch the virus scan off under Security.",
            ],
        ));
    }
    if let Some((why, made)) = crate::backup::problem(app).await? {
        let last = made.map_or_else(
            || "There is none yet.".into(),
            |made| format!("The last one is {} old.", span(now - made)),
        );
        found.push(Problem::new(
            Kind::Backup,
            "The nightly backup failed",
            format!("{why}. {last} It is tried again every hour."),
            &["The disk for backups is not connected, full, or cannot be written to."],
        ));
    }
    if let Some(url) = &app.settings().public_url
        && let Some(base) = Base::parse(url)
    {
        // Only what worked once can break. Before that, nobody knows whether this server can see its own address.
        let worked = note::<String>(app, "reached").await?.as_ref() == Some(url);
        let mut answer = ask(app, &base, None).await;
        if answer.is_ok() {
            health.reach = Reach::Works;
            if !worked {
                set_note(app, "reached", url).await?;
            }
        } else {
            health.reach = if worked { Reach::Broken } else { Reach::Unsure };
        }
        if worked && let Err(Fail::Lost(_)) = &answer {
            found.push(unreachable(app.config.way, url));
        }
        // The proxy next door has the certificate too, also where the router stands in the way.
        if let Err(Fail::Lost(_)) = &answer {
            for proxy in app
                .config
                .proxies
                .iter()
                .filter(|net| net.prefix_len() == net.max_prefix_len())
            {
                let there = ask(app, &base, Some(proxy.addr())).await;
                if !matches!(there, Err(Fail::Lost(_))) {
                    answer = there;
                    break;
                }
            }
        }
        match answer {
            Ok(reply) => {
                if let Some((from, until)) = reply.certificate.as_deref().and_then(valid) {
                    health.certificate = Some(until);
                    found.extend(ending(from, until, now));
                }
            }
            Err(Fail::Certificate(_)) if worked => found.push(Problem::new(
                Kind::Certificate,
                "The certificate is not valid",
                format!("Visitors of {url} see a warning instead of your server."),
                CERTIFICATE_HINTS,
            )),
            Err(_) => {}
        }
    }
    Ok((health, found))
}

/// Works only if this server answers, and not another one at the same address.
async fn ask(app: &App, base: &Base, to: Option<IpAddr>) -> std::result::Result<Reply, Fail> {
    let call = Call {
        method: Method::GET,
        base,
        path: "/api/v1/health",
        headers: &[],
        body: Vec::new(),
        to,
        allowed: |_| true,
    };
    let reply = app.http()?.call(call, 64 << 10, WAIT).await?;
    let answer: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
    if reply.status == 200 && answer["run"] == app.run.as_str() {
        Ok(reply)
    } else {
        Err(Fail::Lost("somebody else answers".into()))
    }
}

fn unreachable(way: Option<Way>, url: &str) -> Problem {
    let hints: &[&str] = match way {
        Some(Way::Relay) => &[
            "The cloud server is off, or its provider took it back. Oracle does that with free servers that look idle.",
            "Its address has changed. Compare it with RELAY_IP in the file .env.",
            "The tunnel has a problem. Its log says more: docker compose -f compose.relay.yml logs tunnel",
            "The internet connection of this server is down.",
        ],
        Some(Way::Direct) => &[
            "Your address has changed, and the name still leads to the old one.",
            "Your router no longer forwards the ports 80 and 443 to this computer.",
            "The internet connection of this server is down.",
        ],
        Some(Way::Cloudflare) => &[
            "The tunnel has a problem. Its log says more: docker compose -f compose.cloudflare.yml logs tunnel",
            "The tunnel was changed or removed in the dashboard of Cloudflare.",
            "The internet connection of this server is down.",
        ],
        Some(Way::Tailscale) => &[
            "The key of this machine has expired, or Funnel was switched off in the admin console of Tailscale.",
            "Tailscale has a problem. Its log says more: docker compose -f compose.tailscale.yml logs tailscale",
            "The internet connection of this server is down.",
        ],
        None => &[
            "The proxy or the tunnel in front of this server has stopped.",
            "The name leads to another address now.",
            "The internet connection of this server is down.",
        ],
    };
    let text = format!("Links with {url} do not open. At home, the server still works.");
    Problem::new(
        Kind::Reach,
        "The server cannot be reached from the internet",
        text,
        hints,
    )
}

const CERTIFICATE_HINTS: &[&str] = &[
    "Whatever gives this server its HTTPS address renews the certificate, usually Caddy. Look at its log: docker compose logs web",
    "For a new certificate, the name must lead here, and port 80 or 443 must be open.",
];

/// Lifetimes differ a lot and get shorter every few years. Renewing usually happens with a third left.
fn ending(from: i64, until: i64, now: i64) -> Option<Problem> {
    let left = until - now;
    (left < (until - from) / 5).then(|| {
        let text = if left > 0 {
            format!("It works for {} more and should have been renewed by now.", span(left))
        } else {
            "Visitors see a warning instead of your server.".into()
        };
        let title = if left > 0 {
            "The certificate ends soon"
        } else {
            "The certificate has ended"
        };
        Problem::new(Kind::Certificate, title, text, CERTIFICATE_HINTS)
    })
}

/// From when until when a certificate counts
fn valid(der: &[u8]) -> Option<(i64, i64)> {
    let certificate = x509_cert::Certificate::from_der(der).ok()?;
    let validity = certificate.tbs_certificate().validity();
    let ms = |time: x509_cert::time::Time| i64::try_from(time.to_unix_duration().as_millis()).ok();
    Some((ms(validity.not_before)?, ms(validity.not_after)?))
}

/// All disks that hold uploads or get new ones
async fn disk(app: &App) -> Result<Vec<Problem>> {
    let used: Vec<String> = sqlx::query_scalar("SELECT DISTINCT place FROM files WHERE object IS NULL")
        .fetch_all(&app.db)
        .await?;
    let settings = app.settings();
    let target = |id: &str| settings.folders.all().any(|at| at.place == id);
    let disks = storage::disks(app).await?;
    let mut found = Vec::new();
    let missing: Vec<&String> = used
        .iter()
        .filter(|id| !disks.iter().any(|disk| disk.place == **id))
        .collect();
    if !missing.is_empty() {
        let names = missing.iter().map(|id| {
            app.place(id)
                .map_or_else(|| format!("number {id}"), |place| place.name.clone())
        });
        let text = format!(
            "Files on {} cannot be downloaded.",
            names.collect::<Vec<_>>().join(", ")
        );
        let hints = &[
            "The disk is not connected, or not mounted yet.",
            "Its line in the file .env was removed or changed. Nothing is lost, it only has to come back.",
        ];
        found.push(Problem::new(
            Kind::Folder,
            "A disk with uploads is missing",
            text,
            hints,
        ));
    }
    let known: Option<i64> = sqlx::query_scalar("SELECT since FROM problems WHERE kind = 'disk'")
        .fetch_optional(&app.db)
        .await?;
    // It ends a little later than it starts. Otherwise a disk at the edge would send messages all day.
    let part = if known.is_some() { 7 } else { 5 };
    let full = disks
        .iter()
        .filter(|disk| target(&disk.place) && disk.usable < disk.total / 100 * part);
    if let Some(disk) = full.min_by_key(|disk| disk.usable) {
        let which = if disks.len() > 1 {
            format!(" on {}", disk.name)
        } else {
            String::new()
        };
        let (title, text) = if disk.usable > 0 {
            let room = bytes(disk.usable);
            let text = format!("There is room for {room} more{which}. After that, new uploads are refused.");
            ("The disk is almost full", text)
        } else {
            let (free, total) = (bytes(disk.free), bytes(disk.total));
            (
                "The disk is full",
                format!("New uploads{which} are refused. {free} of {total} are free."),
            )
        };
        let hints = &[
            "Withdraw large links that nobody needs any more, or let links end sooner.",
            "Something else on this disk may have grown. The section Storage shows how much belongs to links.",
        ];
        found.push(Problem::new(Kind::Disk, title, text, hints));
    }
    Ok(found)
}

/// The container for DuckDNS writes down when it last succeeded, in seconds since 1970.
async fn duckdns(app: &App, now: i64) -> Option<Problem> {
    let file = app.config.status.as_ref()?.join("duckdns");
    let last: i64 = tokio::fs::read_to_string(file).await.ok()?.trim().parse().ok()?;
    (now - last * 1000 > DUCKDNS_SILENCE).then(|| {
        Problem::new(
            Kind::Duckdns,
            "DuckDNS does not take your address",
            format!(
                "The last time was {} ago. When your address at home changes, links stop working.",
                span(now - last * 1000)
            ),
            &[
                "Compare DUCKDNS_TOKEN and SHARE_DOMAIN in the file .env with the page of DuckDNS.",
                "DuckDNS itself may be down. Then it goes on by itself.",
            ],
        )
    })
}

fn span(ms: i64) -> String {
    let (n, unit) = match ms / MINUTE {
        minutes if minutes >= 2880 => (minutes / 1440, "day"),
        minutes if minutes >= 120 => (minutes / 60, "hour"),
        minutes => (minutes.max(1), "minute"),
    };
    crate::shares::count(n as usize, unit)
}

pub async fn note<T: DeserializeOwned>(app: &App, name: &str) -> Result<Option<T>> {
    let data: Option<String> = sqlx::query_scalar("SELECT data FROM notes WHERE name = ?")
        .bind(name)
        .fetch_optional(&app.db)
        .await?;
    Ok(data.and_then(|data| serde_json::from_str(&data).ok()))
}

pub async fn set_note(app: &App, name: &str, value: &impl Serialize) -> Result<()> {
    sqlx::query("INSERT INTO notes (name, data) VALUES (?, ?) ON CONFLICT (name) DO UPDATE SET data = excluded.data")
        .bind(name)
        .bind(serde_json::to_string(value).map_err(crate::error::Fail::internal)?)
        .execute(&app.db)
        .await?;
    Ok(())
}

pub async fn show(app: S, _: Admin) -> Result<Json<Value>> {
    let health = app.health.lock().unwrap().clone();
    let speed: Option<(i64, i64)> =
        sqlx::query_as("SELECT speed, day FROM days WHERE day > ? AND speed > 0 ORDER BY speed DESC LIMIT 1")
            .bind(now_ms() / DAY - 30)
            .fetch_optional(&app.db)
            .await?;
    let settings = app.settings();
    Ok(Json(json!({
        "problems": health.problems,
        "public_url": settings.public_url,
        "reach": health.reach,
        "checked": health.checked,
        "certificate": health.certificate,
        "speed": speed.map(|(speed, day)| json!({ "bytes": speed, "day": day * DAY })),
        "update": crate::updates::newer(&app).await?,
        "update_checked": crate::updates::checked(&app).await?,
    })))
}

/// Measures what visitors from the internet get, while they download. Nothing is sent just for measuring.
#[derive(Default)]
pub struct Meter {
    sent: AtomicU64,
    running: AtomicUsize,
    begun: Notify,
}

/// The start of a download only fills the memory of the systems in between, so it looks faster than it is.
const WARM_UP: Duration = Duration::from_secs(5);

/// One download to the internet
pub struct Far {
    app: Arc<App>,
    begun: Instant,
}

impl Far {
    pub fn new(app: &Arc<App>) -> Self {
        app.meter.running.fetch_add(1, Ordering::Relaxed);
        app.meter.begun.notify_one();
        Self {
            app: app.clone(),
            begun: Instant::now(),
        }
    }

    pub fn sent(&self, bytes: usize) {
        if self.begun.elapsed() >= WARM_UP {
            self.app.meter.sent.fetch_add(bytes as u64, Ordering::Relaxed);
        }
    }
}

impl Drop for Far {
    fn drop(&mut self) {
        self.app.meter.running.fetch_sub(1, Ordering::Relaxed);
    }
}

const WINDOW: usize = 10;

/// Best speed over ten seconds, from what was sent in each second of a busy time
#[derive(Default)]
struct Window(VecDeque<u64>);

impl Window {
    fn add(&mut self, bytes: u64) -> Option<u64> {
        self.0.push_back(bytes);
        if self.0.len() > WINDOW {
            self.0.pop_front();
        }
        (self.0.len() == WINDOW).then(|| self.0.iter().sum::<u64>() / WINDOW as u64)
    }
}

pub async fn measure(app: &App) {
    let meter = &app.meter;
    let mut window = Window::default();
    let mut best = (0, 0);
    let mut before = Instant::now();
    loop {
        let idle = meter.running.load(Ordering::Relaxed) == 0;
        if idle {
            window = Window::default();
        }
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = async {
                if idle {
                    meter.begun.notified().await;
                    before = Instant::now();
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            } => {}
        }
        let sent = meter.sent.swap(0, Ordering::Relaxed) as f64;
        let seconds = before.elapsed().as_secs_f64();
        before = Instant::now();
        let today = now_ms() / DAY;
        if best.0 != today {
            best = (today, 0);
        }
        // Small steps are not worth writing down.
        if let Some(speed) = window.add((sent / seconds) as u64)
            && speed > best.1 + best.1 / 20
        {
            best.1 = speed;
            let done = sqlx::query(
                "INSERT INTO days (day, speed) VALUES (?1, ?2) ON CONFLICT (day) DO UPDATE SET speed = max(speed, ?2)",
            )
            .bind(today)
            .bind(speed as i64)
            .execute(&app.db)
            .await;
            if let Err(e) = done {
                eprintln!("Error System the speed cannot be written: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_comes_from_ten_steady_seconds() {
        let mut window = Window::default();
        assert!((0..9).all(|_| window.add(10).is_none()));
        assert_eq!(window.add(10), Some(10));
        assert_eq!(window.add(110), Some(20));
    }

    #[test]
    fn a_certificate_warns_when_renewing_is_late() {
        let day = DAY;
        let state = |length: i64, left: i64| ending(0, length * day, (length - left) * day);
        assert!(state(90, 30).is_none() && state(45, 10).is_none() && state(6, 2).is_none());
        assert!(state(90, 17).unwrap().text.contains("17 days"));
        assert!(state(6, 1).unwrap().text.contains("24 hours"));
        assert_eq!(state(90, -1).unwrap().title, "The certificate has ended");
    }
}
