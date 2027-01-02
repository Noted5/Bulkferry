//! Lets ClamAV check uploads. It runs in a container of its own, which sleeps while the switch is off.
//! See `docs/decisions/0027-virus-scan.md`.

use crate::app::{App, S};
use crate::channels::Event;
use crate::error::{Fail, Result};
use crate::limit;
use crate::log::Category;
use crate::shares::{Share, count};
use crate::storage::Spot;
use crate::users::Admin;
use crate::web::{self, Visitor};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::time::timeout;

/// ClamAV cannot check more, whatever its settings say.
pub const LARGEST: i64 = 2_000_000_000;
/// Measured with the definitions of December 2026, and rounded up. See `docs/m9-results.md`.
const MEMORY: u64 = 1_500_000_000;
const CHUNK: usize = 1 << 20;
/// How long it may think about one file. Small computers check a few MB in a second.
const THINKING: Duration = Duration::from_secs(60 * 60);
const TRIES: u8 = 3;
/// A file that could not be read is left alone for a while.
const REST: Duration = Duration::from_secs(20);
/// After this time without a scanner, files go through, if the admin wants that.
const GRACE: Duration = Duration::from_secs(60);

/// What happens to new files while the scanner has a problem
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    Hold,
    LetThrough,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Nobody has set up a scanner, or its container is gone.
    Missing,
    #[default]
    Off,
    /// The definitions are on their way.
    Loading,
    Starting,
    Ready,
    Error,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    state: State,
    problem: Option<String>,
    /// When the definitions were made
    definitions: Option<i64>,
    version: Option<String>,
}

#[derive(Default)]
pub struct Scanner {
    report: Mutex<Report>,
    /// Something to check, or another setting
    pub wake: Notify,
    busy: Mutex<HashSet<String>>,
    /// Files that made trouble: how often, and when
    tired: Mutex<HashMap<String, (u8, Instant)>>,
    /// Since when it does not work, and why. Starting again is no success yet.
    down: Mutex<Option<(Instant, String)>>,
    /// Tests cannot wait as long as people.
    hurry: AtomicBool,
}

impl Scanner {
    #[doc(hidden)]
    pub fn hurry(&self) {
        self.hurry.store(true, Ordering::Relaxed);
    }

    fn pause(&self, usual: Duration) -> Duration {
        if self.hurry.load(Ordering::Relaxed) {
            usual / 100
        } else {
            usual
        }
    }

    pub fn report(&self) -> Report {
        self.report.lock().unwrap().clone()
    }

    /// Why nothing is checked, until something is checked again
    pub fn trouble(&self) -> Option<String> {
        self.down.lock().unwrap().as_ref().map(|(_, why)| why.clone())
    }

    /// Files that nobody should take right now, for a question to the database
    fn resting(&self) -> String {
        let busy = self.busy.lock().unwrap();
        let tired = self.tired.lock().unwrap();
        let tired = tired
            .iter()
            .filter(|(_, (_, since))| since.elapsed() < self.pause(REST));
        json!(busy.iter().chain(tired.map(|(id, _)| id)).collect::<Vec<_>>()).to_string()
    }
}

impl Report {
    /// Why nothing is checked, if that will not pass by itself
    fn trouble(&self) -> Option<String> {
        match self.state {
            State::Missing => Some("The container of the scanner is not there".into()),
            State::Error => Some(
                self.problem
                    .clone()
                    .unwrap_or_else(|| "The scanner does not answer".into()),
            ),
            State::Off | State::Loading | State::Starting | State::Ready => None,
        }
    }
}

// The scanner

async fn ask(address: &str, command: &str) -> std::io::Result<TcpStream> {
    let mut line = timeout(Duration::from_secs(5), TcpStream::connect(address))
        .await
        .map_err(|_| std::io::ErrorKind::TimedOut)??;
    line.write_all(format!("z{command}\0").as_bytes()).await?;
    Ok(line)
}

async fn answer(line: &mut (impl AsyncRead + Unpin), patience: Duration) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    // Somebody else could answer at this address, and never stop.
    timeout(patience, line.take(4096).read_to_end(&mut bytes))
        .await
        .map_err(|_| std::io::ErrorKind::TimedOut)??;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_owned())
}

/// `ClamAV 1.5.5/27865/Tue Dec 29 08:24:11 2026`
fn read_version(text: &str) -> Option<(String, Option<i64>)> {
    let mut parts = text.strip_prefix("ClamAV ")?.split('/');
    let version = web::line(parts.next()?, 40);
    let made = parts.nth(1).and_then(|date| {
        let words: Vec<&str> = date.split_whitespace().collect();
        let time = jiff::civil::DateTime::strptime("%a %b %d %H:%M:%S %Y", words.join(" ")).ok()?;
        Some(
            time.to_zoned(jiff::tz::TimeZone::UTC)
                .ok()?
                .timestamp()
                .as_millisecond(),
        )
    });
    Some((version, made))
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Clean,
    Virus(String),
    Large,
    /// It says something about this file that helps nobody.
    Strange(String),
}

fn read_verdict(text: &str) -> Verdict {
    let text = text.strip_prefix("stream: ").unwrap_or(text);
    if text == "OK" {
        return Verdict::Clean;
    }
    if text.contains("size limit exceeded") {
        return Verdict::Large;
    }
    match text.strip_suffix(" FOUND") {
        // It has looked at a part, and found nothing there.
        Some(name) if name.starts_with("Heuristics.Limits.Exceeded") => Verdict::Large,
        Some(name) => Verdict::Virus(web::line(name, 100)),
        None => Verdict::Strange(web::line(text, 200)),
    }
}

enum Trip {
    /// The scanner. Another file would have the same problem.
    Line(String),
    /// The file, for example because its disk is gone
    File(String),
}

async fn check(app: &App, address: &str, file: &str, size: u64) -> std::result::Result<Verdict, Trip> {
    let lost = |error: std::io::Error| Trip::Line(error.to_string());
    let unreadable = |error: String| Trip::File(error);
    let mut source = match app.locate(file).await.map_err(|fail| unreadable(fail.message))? {
        Spot::Disk(path) => {
            let file = tokio::fs::File::open(path).await;
            Source::Disk(file.map_err(|error| unreadable(error.to_string()))?)
        }
        Spot::Cloud(object) => Source::Cloud(object),
    };
    let mut line = ask(address, "INSTREAM").await.map_err(lost)?;
    let (mut from, mut to) = line.split();
    let send = async {
        let mut sent = 0;
        while sent < size {
            let length = CHUNK.min((size - sent) as usize);
            let data = match &mut source {
                Source::Disk(file) => {
                    let mut data = vec![0; length];
                    let read = file.read_exact(&mut data).await;
                    read.map_err(|error| unreadable(error.to_string()))?;
                    data
                }
                Source::Cloud(object) => {
                    let cloud = app.s3().ok_or_else(|| unreadable("The S3 storage is gone".into()))?;
                    let data = cloud.get(object, sent, length as u64).await;
                    data.map_err(|trouble| unreadable(trouble.text))?
                }
            };
            to.write_all(&(length as u32).to_be_bytes()).await.map_err(lost)?;
            to.write_all(&data).await.map_err(lost)?;
            sent += length as u64;
        }
        to.write_all(&[0; 4]).await.map_err(lost)
    };
    // It may answer and hang up in the middle, for example because the file is larger than it wants.
    let mut hear = std::pin::pin!(answer(&mut from, THINKING));
    let text = tokio::select! {
        biased;
        text = &mut hear => text,
        sent = send => match sent {
            Err(Trip::Line(_)) => timeout(Duration::from_secs(5), hear).await.unwrap_or_else(|late| Err(late.into())),
            Err(trip) => return Err(trip),
            Ok(()) => hear.await,
        },
    };
    match text.map_err(lost)? {
        text if text.is_empty() => Err(Trip::Line("The scanner broke off".into())),
        text => Ok(read_verdict(&text)),
    }
}

enum Source {
    Disk(tokio::fs::File),
    Cloud(String),
}

/// Tells the other container whether it should work, and hears how it is.
fn signal(folder: &Path, on: bool) -> std::io::Result<String> {
    let sign = folder.join("on");
    if on && !sign.exists() {
        std::fs::write(&sign, "")?;
    } else if !on && sign.exists() {
        std::fs::remove_file(&sign)?;
    }
    Ok(std::fs::read_to_string(folder.join("state")).unwrap_or_default())
}

async fn look(app: &App) -> Report {
    let on = app.settings().scan;
    let mut said = String::new();
    if let Some(folder) = &app.config.scanner_folder {
        match signal(folder, on) {
            Ok(text) => said = text,
            Err(error) => {
                return Report {
                    state: State::Error,
                    problem: Some(format!("The folder for the scanner cannot be used: {error}")),
                    ..Report::default()
                };
            }
        }
    }
    let state = |state| Report {
        state,
        ..Report::default()
    };
    let Some(address) = &app.config.scanner else {
        return state(State::Missing);
    };
    // Docker knows the name only as long as the container runs.
    let found = tokio::net::lookup_host(address).await;
    if !found.is_ok_and(|mut found| found.next().is_some()) {
        return state(State::Missing);
    }
    if !on {
        return state(State::Off);
    }
    let version = async {
        let mut line = ask(address, "VERSION").await?;
        let text = answer(&mut line, Duration::from_secs(10)).await?;
        // It hung up without a word, as while it ends or starts.
        if text.is_empty() {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        Ok(text)
    };
    match version.await.map(|text| read_version(&text)) {
        Ok(Some((version, definitions))) => Report {
            state: State::Ready,
            problem: None,
            definitions,
            version: Some(version),
        },
        Ok(None) => Report {
            state: State::Error,
            problem: Some("Something else than ClamAV answers at the address of the scanner".into()),
            ..Report::default()
        },
        Err(_) => match said.trim().split_once(' ').unwrap_or((said.trim(), "")) {
            ("loading", _) => state(State::Loading),
            // The other side has not seen the sign yet.
            ("starting" | "off", _) => state(State::Starting),
            ("error", why) => Report {
                state: State::Error,
                problem: Some(
                    match why {
                        "definitions" => "The definitions cannot be loaded. The scanner needs a way to the internet",
                        "memory" => "The scanner was stopped. The computer probably has too little memory for it",
                        _ => "The scanner does not start. The log of its container says more",
                    }
                    .into(),
                ),
                ..Report::default()
            },
            _ => state(State::Error),
        },
    }
}

// The work

pub async fn run(app: &App) {
    loop {
        let mut news = std::pin::pin!(app.scanner.wake.notified());
        news.as_mut().enable();
        let mut report = look(app).await;
        let ready = report.state == State::Ready;
        let on = app.settings().scan;
        {
            let mut down = app.scanner.down.lock().unwrap();
            if ready || !on {
                *down = None;
            } else if let Some(why) = report.trouble() {
                let since = down.as_ref().map_or_else(Instant::now, |(since, _)| *since);
                *down = Some((since, why));
            }
            // It may try again and again without success.
            report.problem = down.as_ref().map(|(_, why)| why.clone());
        }
        *app.scanner.report.lock().unwrap() = report;
        if on {
            if ready {
                // A large file must not hold up all others.
                tokio::join!(lane(app), lane(app));
            } else if let Err(e) = without(app).await {
                eprintln!("ERROR system files without a check cannot be let through: {e:?}");
            }
        }
        let pause = match (on, ready) {
            (true, true) => Duration::from_secs(30),
            (true, false) => Duration::from_secs(3),
            // Only for the settings page, which says whether there is a scanner
            (false, _) => Duration::from_secs(300),
        };
        tokio::select! {
            () = app.stop.cancelled() => return,
            () = news => {}
            () = tokio::time::sleep(app.scanner.pause(pause)) => {}
        }
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    share_id: String,
    size: i64,
}

/// Checks one file after the other until there is none left, or the scanner is gone.
async fn lane(app: &App) {
    let Some(address) = &app.config.scanner else { return };
    while !app.stop.is_cancelled() && app.settings().scan {
        let row = match next(app).await {
            Ok(Some(row)) => row,
            Ok(None) => return,
            Err(e) => return eprintln!("ERROR system files cannot be checked for viruses: {e:?}"),
        };
        let result = tokio::select! {
            () = app.stop.cancelled() => return,
            result = check(app, address, &row.id, row.size as u64) => result,
        };
        let mut gone = false;
        let done = match result {
            Ok(Verdict::Clean) => settle(app, &row, "clean", None).await,
            Ok(Verdict::Large) => settle(app, &row, "large", None).await,
            Ok(Verdict::Virus(name)) => infected(app, &row, &name).await,
            Ok(Verdict::Strange(why)) | Err(Trip::File(why)) => stumble(app, &row, &why).await,
            // A file that makes the scanner crash must not do that for ever.
            Err(Trip::Line(why)) => {
                gone = true;
                stumble(app, &row, &why).await
            }
        };
        app.scanner.busy.lock().unwrap().remove(&row.id);
        if let Err(e) = done {
            return eprintln!("ERROR system the result of a virus check cannot be saved: {e:?}");
        }
        if gone {
            // The next round looks what is wrong.
            return app.scanner.wake.notify_one();
        }
    }
}

/// What people wait for comes first, and small files before large ones.
async fn next(app: &App) -> Result<Option<Row>> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT f.id, f.share_id, f.size FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.scan IN ('waiting', 'queued') AND f.crc IS NOT NULL AND s.deleted IS NULL
           AND f.id NOT IN (SELECT value FROM json_each(?))
         ORDER BY f.scan = 'queued', f.size LIMIT 1",
    )
    .bind(app.scanner.resting())
    .fetch_optional(&app.db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    // The other lane may have asked at the same moment.
    let mine = app.scanner.busy.lock().unwrap().insert(row.id.clone());
    if !mine {
        tokio::time::sleep(Duration::from_millis(20)).await;
        return Box::pin(next(app)).await;
    }
    Ok(Some(row))
}

/// Writes the result down for every file with this content. Which ones that are can have changed since the check began.
async fn settle(app: &App, row: &Row, scan: &str, reason: Option<&str>) -> Result<()> {
    app.scanner.tired.lock().unwrap().remove(&row.id);
    let shares: Vec<String> = sqlx::query_scalar(
        "UPDATE files SET scan = ?1, quarantine = coalesce(quarantine, ?2)
         WHERE coalesce(origin, id) = (SELECT coalesce(origin, id) FROM files WHERE id = ?3) AND crc IS NOT NULL
           AND (scan IN ('waiting', 'queued') OR (?2 IS NOT NULL AND coalesce(scan, '') <> 'released'))
         RETURNING share_id",
    )
    .bind(scan)
    .bind(reason)
    .bind(&row.id)
    .fetch_all(&app.db)
    .await?;
    if reason.is_some() {
        shares.iter().for_each(|share| app.hub.cut(share));
    }
    tell(app, shares).await
}

/// Whoever looks at these links or waits for their files hears that something has changed.
async fn tell(app: &App, mut shares: Vec<String>) -> Result<()> {
    shares.sort();
    shares.dedup();
    for id in shares {
        app.hub.changed(&id);
        let others: Option<(Option<String>, Option<String>, Option<String>)> =
            sqlx::query_as("SELECT device_id, deliver, room_id FROM shares WHERE id = ?")
                .bind(&id)
                .fetch_optional(&app.db)
                .await?;
        let (device, deliver, room) = others.unwrap_or_default();
        room.iter().for_each(|room| app.hub.changed(room));
        device
            .iter()
            .chain(&deliver)
            .for_each(|device| app.devices.tell(device));
    }
    Ok(())
}

async fn infected(app: &App, row: &Row, name: &str) -> Result<()> {
    settle(app, row, "infected", Some(&format!("A virus was found: {name}"))).await?;
    let share = Share::by_id(app, &row.share_id).await?;
    app.log(
        Category::Share,
        format!("A virus was found and the file is held back: {name}"),
    )
    .warning()
    .share(&share.id)
    .user(share.owner.as_deref())
    .await;
    // The log has all of them. For everybody else, the first one of many is news.
    if app
        .limits
        .count(limit::VIRUS, share.owner.as_deref().unwrap_or_default())
        .is_err()
    {
        return Ok(());
    }
    let owner: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT name, mail FROM users WHERE id = ? AND active")
            .bind(&share.owner)
            .fetch_optional(&app.db)
            .await?;
    let whose = owner
        .as_ref()
        .map_or_else(|| "nobody with an account".into(), |(name, _)| name.clone());
    let text = format!("{name}, in a link of {whose}. Nobody can load the file any more.");
    app.tell(Event::Health, "A virus was found", &text).await;
    if let Some((_, Some(mail))) = owner {
        crate::mail::virus(app, &share, &mail, name).await?;
    }
    Ok(())
}

/// Something went wrong with one file. After some tries, it gets the answer of the admin.
async fn stumble(app: &App, row: &Row, why: &str) -> Result<()> {
    let tries = {
        let mut tired = app.scanner.tired.lock().unwrap();
        let entry = tired.entry(row.id.clone()).or_insert((0, Instant::now()));
        *entry = (entry.0 + 1, Instant::now());
        entry.0
    };
    if tries < TRIES {
        return Ok(());
    }
    app.log(Category::System, format!("A file cannot be checked for viruses: {why}"))
        .warning()
        .share(&row.share_id)
        .await;
    let hold = app.settings().scan_trouble == Trouble::Hold;
    let reason = hold.then_some("The virus scanner could not check this file");
    settle(app, row, "failed", reason).await
}

/// There is no scanner right now. If the admin wants that, files go through and are checked later.
async fn without(app: &App) -> Result<()> {
    let since = app.scanner.down.lock().unwrap().as_ref().map(|(since, _)| *since);
    let long = since.is_some_and(|since| since.elapsed() >= app.scanner.pause(GRACE));
    if !long || app.settings().scan_trouble == Trouble::Hold {
        return Ok(());
    }
    let shares: Vec<String> =
        sqlx::query_scalar("UPDATE files SET scan = 'queued' WHERE scan = 'waiting' RETURNING share_id")
            .fetch_all(&app.db)
            .await?;
    if !shares.is_empty() {
        let text = format!(
            "The virus scanner does not work, so {} went through without a check. It comes later",
            count(shares.len(), "file")
        );
        app.log(Category::System, text).warning().await;
    }
    tell(app, shares).await
}

/// The switch or what happens in trouble was changed.
pub async fn switched(app: &App) -> Result<()> {
    if !app.settings().scan {
        // Nobody will check them any more.
        let shares: Vec<String> =
            sqlx::query_scalar("UPDATE files SET scan = NULL WHERE scan IN ('waiting', 'queued') RETURNING share_id")
                .fetch_all(&app.db)
                .await?;
        tell(app, shares).await?;
    }
    app.scanner.wake.notify_one();
    Ok(())
}

/// What a new file gets when its upload is finished
pub fn first(app: &App, share: &Share, size: i64) -> Option<&'static str> {
    // Nobody here can read an encrypted file, and an empty one has nothing in it.
    if !app.settings().scan || share.encrypted || size == 0 {
        None
    } else if size > LARGEST {
        Some("large")
    } else {
        Some("waiting")
    }
}

/// Memory of this computer in bytes: what is free, and all of it
fn memory() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let read = |name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        line.split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
            .map(|kilobytes| kilobytes * 1024)
    };
    Some((read("MemAvailable:")?, read("MemTotal:")?))
}

pub async fn show(app: S, _: Admin) -> Result<Json<Value>> {
    // The page asks again and again, so it sees at once what has changed.
    app.scanner.wake.notify_one();
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT scan, count(*) FROM files WHERE scan IN ('waiting', 'queued', 'infected') GROUP BY scan",
    )
    .fetch_all(&app.db)
    .await?;
    let number = |name: &str| {
        counts
            .iter()
            .find(|(scan, _)| scan == name)
            .map_or(0, |(_, count)| *count)
    };
    let old: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM files f JOIN shares s ON s.id = f.share_id
         WHERE f.scan IS NULL AND f.crc IS NOT NULL AND f.size > 0 AND s.status = 'ready' AND NOT s.encrypted",
    )
    .fetch_one(&app.db)
    .await?;
    let memory = memory().map(|(free, total)| json!({ "free": free, "total": total }));
    let mut view = json!(app.scanner.report());
    view["sleeps"] = app.config.scanner_folder.is_some().into();
    view["waiting"] = number("waiting").into();
    view["queued"] = number("queued").into();
    view["infected"] = number("infected").into();
    view["unchecked"] = old.into();
    view["needs"] = MEMORY.into();
    view["memory"] = memory.into();
    view["largest"] = LARGEST.into();
    Ok(Json(view))
}

/// Checks what was there before, while it stays available.
pub async fn check_old(app: S, Admin(admin): Admin, visitor: Visitor) -> Result<Json<Value>> {
    if !app.settings().scan {
        return Err(Fail::conflict("off", "Switch the virus scan on first"));
    }
    let done = sqlx::query(
        "UPDATE files SET scan = CASE WHEN size > ? THEN 'large' ELSE 'queued' END
         WHERE scan IS NULL AND crc IS NOT NULL AND size > 0
           AND share_id IN (SELECT id FROM shares WHERE status = 'ready' AND NOT encrypted)",
    )
    .bind(LARGEST)
    .execute(&app.db)
    .await?;
    let files = count(done.rows_affected() as usize, "file");
    app.audit(&admin, &visitor, "scan.old_files", "", &files).await?;
    app.scanner.wake.notify_one();
    Ok(Json(json!({ "files": done.rows_affected() })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_of_the_scanner() {
        assert_eq!(read_verdict("stream: OK"), Verdict::Clean);
        let name = "Eicar-Test-Signature";
        assert_eq!(
            read_verdict(&format!("stream: {name} FOUND")),
            Verdict::Virus(name.into())
        );
        assert_eq!(read_verdict("INSTREAM size limit exceeded. ERROR"), Verdict::Large);
        let part = "stream: Heuristics.Limits.Exceeded.MaxFileSize FOUND";
        assert_eq!(read_verdict(part), Verdict::Large);
        for strange in [
            "",
            "stream: Can't allocate memory ERROR",
            "HTTP/1.1 400 Bad Request",
            "NOK",
        ] {
            assert!(matches!(read_verdict(strange), Verdict::Strange(_)), "{strange}");
        }
        let (version, made) = read_version("ClamAV 1.5.5/27865/Tue Dec  1 08:24:11 2026").unwrap();
        assert_eq!((version.as_str(), made), ("1.5.5", Some(1_796_113_451_000)));
        assert_eq!(read_version("ClamAV 1.5.5"), Some(("1.5.5".into(), None)));
        assert_eq!(read_version("SSH-2.0"), None);
    }

    #[test]
    fn the_server_waits_longer_than_the_scanner_may_take() {
        let compose = include_str!("../../../docker/compose.yml");
        let limit = compose.split("MaxScanTime ").nth(1).unwrap().split('"').next().unwrap();
        let limit = Duration::from_millis(limit.parse().unwrap());
        assert_eq!(limit, Duration::from_secs(50 * 60));
        // Sending the file takes a while too.
        assert!(limit + Duration::from_secs(10 * 60) <= THINKING);
    }

    #[test]
    fn the_sign_for_the_other_container() {
        let folder = tempfile::tempdir().unwrap();
        let sign = folder.path().join("on");
        for on in [true, true, false, false] {
            assert_eq!(signal(folder.path(), on).unwrap(), "");
            assert_eq!(sign.exists(), on);
        }
        std::fs::write(folder.path().join("state"), "loading\n").unwrap();
        assert_eq!(signal(folder.path(), true).unwrap(), "loading\n");
        assert!(signal(&folder.path().join("nowhere"), true).is_err());
    }
}
