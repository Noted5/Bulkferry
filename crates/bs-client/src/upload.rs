//! Files on their way to the server. See "How an upload works" in `docs/api.md`.

use crate::http::{Body, Line, Pulse};
use crate::{Fail, Server};
use bs_core::sources::Source;
use hyper::Method;
use hyper::body::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::VecDeque;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// Parts start at whole MiB.
const MIB: u64 = 1 << 20;
const SMALLEST: u64 = 8 * MIB;
/// Cloudflare refuses more than 100 MB in one request.
const LARGEST: u64 = 90 * MIB;
/// Short enough for proxies, long enough to be worth a request
const SECONDS: f64 = 10.0;
const LANES: usize = 4;
const READ: usize = 256 << 10;
/// Limited data leaves in small pieces, so the connection stays smooth.
const PIECE: usize = 64 << 10;
const LONGEST_PAUSE: Duration = Duration::from_secs(15);

/// Waits until so many bytes may leave, for the speed limit.
pub type Pace = Arc<dyn Fn(usize) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// How the link should be
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wish {
    /// Visitors get one zip.
    pub zip: bool,
    pub password: Option<String>,
    /// Milliseconds after the upload. `None` for a link without an end
    pub lifetime: Option<i64>,
    /// `None` hides who sends the files.
    pub sender: Option<String>,
}

/// A link that waits for its files
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reserved {
    pub id: String,
    pub url: String,
    /// One ID for every file, in the same order
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub url: String,
    /// `None` for a link without an end
    pub expires: Option<i64>,
}

/// What an upload does right now
pub struct Monitor {
    pub total: u64,
    /// Bytes in parts that the server has stored
    safe: AtomicU64,
    lanes: [Pulse; LANES],
    /// The server does not answer. It goes on by itself.
    pub offline: AtomicBool,
    /// Everything is sent, and the server checks it.
    pub finishing: AtomicBool,
    /// The file that is being sent, by its place in the list
    pub current: AtomicU32,
}

impl Monitor {
    pub fn bytes(&self) -> u64 {
        let running: u64 = self.lanes.iter().map(|lane| lane.sent.load(Ordering::Relaxed)).sum();
        (self.safe.load(Ordering::Relaxed) + running).min(self.total)
    }
}

/// An upload that runs until it is done, impossible or cancelled
pub struct Upload {
    server: Arc<Server>,
    reserved: Reserved,
    files: Vec<Source>,
    pace: Pace,
    pub monitor: Arc<Monitor>,
}

/// What the server says about its own link
#[derive(Deserialize)]
struct Details {
    status: String,
    #[serde(default)]
    url: String,
    expires: Option<i64>,
    files: Vec<Stored>,
}

#[derive(Deserialize)]
struct Stored {
    id: String,
    size: u64,
    #[serde(default)]
    received: u64,
}

#[derive(Clone, Copy)]
struct Part {
    file: usize,
    start: u64,
    size: u64,
}

/// Files by their place in the list, each with the start and the end of what is missing
type Gaps = VecDeque<(usize, u64, u64)>;

enum Known {
    All(Done),
    /// Bytes that are stored, and what is not
    Some(u64, Gaps),
}

struct Plan {
    gaps: Gaps,
    part: u64,
}

impl Plan {
    fn next(&mut self) -> Option<Part> {
        let (file, from, to) = self.gaps.front_mut()?;
        let size = self.part.min(*to - *from);
        let part = Part {
            file: *file,
            start: *from,
            size,
        };
        *from += size;
        if from == to {
            self.gaps.pop_front();
        }
        Some(part)
    }
}

impl Server {
    /// Makes the link. It works from now on and shows the progress to visitors.
    pub async fn reserve(&self, files: &[Source], wish: &Wish) -> Result<Reserved, Fail> {
        #[derive(Deserialize)]
        struct File {
            id: String,
        }
        #[derive(Deserialize)]
        struct Answer {
            id: String,
            url: String,
            files: Vec<File>,
        }
        // The best way first, because all parts will take it.
        self.find().await?;
        let list: Vec<_> = files
            .iter()
            .map(|file| json!({ "path": file.path, "size": file.size, "modified": file.modified }))
            .collect();
        let body = json!({
            "files": list, "as_zip": wish.zip, "password": wish.password, "lifetime": wish.lifetime,
            "sender": wish.sender.as_deref().unwrap_or_default(), "anonymous": wish.sender.is_none(),
        });
        let answer: Answer = self.ask(Method::POST, "/shares", Some(body)).await?.json()?;
        if answer.files.len() != files.len() {
            return Err(Fail::Local("The server answered with another number of files".into()));
        }
        Ok(Reserved {
            id: answer.id,
            url: answer.url,
            files: answer.files.into_iter().map(|file| file.id).collect(),
        })
    }

    /// Takes a link back, or cancels its upload. The files are deleted at once.
    pub async fn withdraw(&self, share: &str) -> Result<(), Fail> {
        let path = format!("/shares/{share}?now=true");
        self.ask(Method::DELETE, &path, None).await.map(|_| ())
    }
}

impl Upload {
    pub fn new(server: Arc<Server>, reserved: Reserved, files: Vec<Source>, pace: Pace) -> Self {
        let monitor = Monitor {
            total: files.iter().map(|file| file.size).sum(),
            safe: AtomicU64::new(0),
            lanes: Default::default(),
            offline: AtomicBool::new(false),
            finishing: AtomicBool::new(false),
            current: AtomicU32::new(0),
        };
        Self {
            server,
            reserved,
            files,
            pace,
            monitor: Arc::new(monitor),
        }
    }

    /// `known`: some of it may be on the server already, from before a restart.
    pub async fn run(self, known: bool, cancel: CancellationToken) -> Result<Done, Fail> {
        let this = Arc::new(self);
        let work = async {
            let mut ask = known;
            for _ in 0..5 {
                match this.send(ask).await {
                    // Another connection was still storing something when we asked what is missing.
                    Err(fail) if matches!(fail.code(), "overlaps" | "incomplete") => ask = true,
                    result => return result,
                }
            }
            Err(Fail::Local("The server always misses something. Try again".into()))
        };
        tokio::select! {
            result = work => result,
            () = cancel.cancelled() => {
                // If this does not get through, the server gives the upload up after a day.
                _ = tokio::time::timeout(Duration::from_secs(10), this.server.withdraw(&this.reserved.id)).await;
                Err(Fail::Cancelled)
            }
        }
    }

    async fn send(self: &Arc<Self>, ask: bool) -> Result<Done, Fail> {
        self.monitor.finishing.store(false, Ordering::Relaxed);
        let whole = self.files.iter().enumerate().filter(|(_, file)| file.size > 0);
        let mut gaps: Gaps = whole.map(|(index, file)| (index, 0, file.size)).collect();
        let mut safe = 0;
        if ask {
            match self.missing().await? {
                Known::All(done) => return Ok(done),
                Known::Some(stored, missing) => (safe, gaps) = (stored, missing),
            }
        }
        self.monitor.safe.store(safe, Ordering::Relaxed);
        let plan = Arc::new(Mutex::new(Plan { gaps, part: SMALLEST }));
        let mut lanes = JoinSet::new();
        for number in 0..LANES {
            lanes.spawn(self.clone().lane(number, plan.clone()));
        }
        // Dropping the set ends the other lanes.
        while let Some(result) = lanes.join_next().await {
            result.map_err(|e| Fail::Local(format!("BulkShare has a problem: {e}")))??;
        }
        self.monitor.finishing.store(true, Ordering::Relaxed);
        let path = format!("/shares/{}/complete", self.reserved.id);
        let answer = self.insist(Method::POST, &path, Some(json!({}))).await?;
        let details: Details = answer.json()?;
        Ok(Done {
            url: details.url,
            expires: details.expires,
        })
    }

    /// Bytes that are stored and what is not, or the end if the server has everything.
    async fn missing(&self) -> Result<Known, Fail> {
        #[derive(Deserialize)]
        struct Part {
            n: u64,
            size: u64,
        }
        #[derive(Deserialize)]
        struct Parts {
            parts: Vec<Part>,
        }
        let path = format!("/shares/{}/details", self.reserved.id);
        let details: Details = self.insist(Method::GET, &path, None).await?.json()?;
        if details.status == "ready" {
            return Ok(Known::All(Done {
                url: details.url,
                expires: details.expires,
            }));
        }
        let mut safe = 0;
        let mut gaps = Gaps::new();
        for (index, (file, id)) in self.files.iter().zip(&self.reserved.files).enumerate() {
            let stored = details.files.iter().find(|stored| stored.id == *id);
            let Some(stored) = stored.filter(|stored| stored.size == file.size) else {
                return Err(Fail::Refused {
                    status: 410,
                    code: "over".into(),
                    message: "This upload was cancelled or is too old".into(),
                });
            };
            if stored.received == 0 {
                if file.size > 0 {
                    gaps.push_back((index, 0, file.size));
                }
                continue;
            }
            let path = format!("/uploads/{id}");
            let known: Parts = self.insist(Method::GET, &path, None).await?.json()?;
            let mut at = 0;
            for part in known.parts {
                if part.n * MIB > at {
                    gaps.push_back((index, at, part.n * MIB));
                }
                at = part.n * MIB + part.size;
                safe += part.size;
            }
            if at < file.size {
                gaps.push_back((index, at, file.size));
            }
        }
        Ok(Known::Some(safe, gaps))
    }

    /// Asks until there is an answer that will not change.
    async fn insist(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<crate::http::Answer, Fail> {
        let mut pause = Pause::default();
        loop {
            match self.server.ask(method.clone(), path, body.clone()).await {
                Err(fail) if fail.may_pass() || fail.code() == "still_arriving" => {
                    self.wait(&mut pause, &fail).await;
                }
                result => {
                    self.monitor.offline.store(false, Ordering::Relaxed);
                    return result;
                }
            }
        }
    }

    async fn wait(&self, pause: &mut Pause, fail: &Fail) {
        if matches!(fail, Fail::Lost(_)) {
            self.monitor.offline.store(true, Ordering::Relaxed);
        }
        pause.wait().await;
    }

    async fn lane(self: Arc<Self>, number: usize, plan: Arc<Mutex<Plan>>) -> Result<(), Fail> {
        let pulse = &self.monitor.lanes[number];
        let mut line: Option<Line> = None;
        loop {
            let Some(part) = plan.lock().unwrap().next() else {
                return Ok(());
            };
            self.monitor.current.store(part.file as u32, Ordering::Relaxed);
            let (mut pause, mut damaged) = (Pause::default(), 0);
            // Read again after a damaged one, because the file may have changed meanwhile.
            let mut hash = None;
            let taken = loop {
                let known = match &hash {
                    Some(hash) => hash,
                    None => &*hash.insert(self.hash(part).await?),
                };
                pulse.reset();
                let start = Instant::now();
                let answer = self.put(number, &mut line, part, known).await;
                let Err(fail) = answer else {
                    self.monitor.safe.fetch_add(part.size, Ordering::Relaxed);
                    pulse.reset();
                    break start.elapsed();
                };
                pulse.reset();
                if fail.code() == "damaged" {
                    damaged += 1;
                    if damaged > 2 {
                        return Err(changed(&self.files[part.file]));
                    }
                    hash = None;
                } else if !fail.may_pass() {
                    return Err(fail);
                }
                if matches!(fail, Fail::Lost(_)) {
                    // A slow connection does better with small parts.
                    plan.lock().unwrap().part = SMALLEST;
                }
                self.wait(&mut pause, &fail).await;
            };
            self.monitor.offline.store(false, Ordering::Relaxed);
            if part.size >= SMALLEST {
                let fitting = part.size as f64 / taken.as_secs_f64().max(0.001) * SECONDS;
                plan.lock().unwrap().part = (fitting as u64 / MIB * MIB).clamp(SMALLEST, LARGEST);
            }
        }
    }

    async fn put(&self, number: usize, line: &mut Option<Line>, part: Part, hash: &str) -> Result<(), Fail> {
        let base = self.server.way().await?;
        line.take_if(|line| line.base != base);
        let line = line.get_or_insert_with(|| Line::new(self.server.http.clone(), base.clone()));
        let path = format!("/uploads/{}/parts/{}", self.reserved.files[part.file], part.start / MIB);
        let monitor = self.monitor.clone();
        let count = Box::new(move |bytes| monitor.lanes[number].add(bytes));
        let body = Body::Pieces(self.pieces(part), part.size, count);
        let answer = line
            .put(&path, &self.server.token, hash, body, &self.monitor.lanes[number])
            .await;
        if matches!(answer, Err(Fail::Lost(_))) {
            self.server.forget(&base);
        }
        answer.map(|_| ())
    }

    /// Reads a part in the background, as fast as the speed limit allows.
    fn pieces(&self, part: Part) -> mpsc::Receiver<Bytes> {
        let (read, mut ready) = mpsc::channel::<Bytes>(4);
        let (pass, pieces) = mpsc::channel(1);
        let path = self.files[part.file].disk.clone();
        // An error ends the body early, and hashing it again finds out why.
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            let mut file = std::fs::File::open(path)?;
            file.seek(SeekFrom::Start(part.start))?;
            let mut left = part.size;
            while left > 0 {
                let mut data = vec![0; left.min(READ as u64) as usize];
                file.read_exact(&mut data)?;
                left -= data.len() as u64;
                if read.blocking_send(data.into()).is_err() {
                    break;
                }
            }
            Ok(())
        });
        let pace = self.pace.clone();
        tokio::spawn(async move {
            while let Some(mut data) = ready.recv().await {
                while !data.is_empty() {
                    let piece = data.split_to(data.len().min(PIECE));
                    pace(piece.len()).await;
                    if pass.send(piece).await.is_err() {
                        return;
                    }
                }
            }
        });
        pieces
    }

    /// Fails if the file is not the one that was chosen any more.
    async fn hash(&self, part: Part) -> Result<String, Fail> {
        let file = self.files[part.file].clone();
        let work = move || -> Result<String, Fail> {
            let problem = |error: std::io::Error| {
                let reason = bs_core::text::reason(&error);
                Fail::Local(format!("{} cannot be read ({reason})", file.path))
            };
            let mut open = std::fs::File::open(&file.disk).map_err(problem)?;
            let info = open.metadata().map_err(problem)?;
            let time = info.modified().ok().map(bs_core::to_ms);
            if info.len() != file.size || time != file.modified {
                return Err(changed(&file));
            }
            open.seek(SeekFrom::Start(part.start)).map_err(problem)?;
            let mut hash = blake3::Hasher::new();
            let mut buffer = vec![0; READ];
            let mut left = part.size;
            while left > 0 {
                let length = left.min(READ as u64) as usize;
                open.read_exact(&mut buffer[..length]).map_err(problem)?;
                hash.update(&buffer[..length]);
                left -= length as u64;
            }
            Ok(hash.finalize().to_hex().to_string())
        };
        let result = tokio::task::spawn_blocking(work).await;
        result.unwrap_or_else(|e| Err(Fail::Local(format!("BulkShare has a problem: {e}"))))
    }
}

fn changed(file: &Source) -> Fail {
    Fail::Local(format!(
        "{} was changed while it was being uploaded. Try again to send what is there now",
        file.path
    ))
}

/// The first try comes at once, then the breaks get longer.
#[derive(Default)]
struct Pause(Duration);

impl Pause {
    async fn wait(&mut self) {
        tokio::time::sleep(self.0).await;
        self.0 = (self.0 * 2).clamp(Duration::from_secs(1), LONGEST_PAUSE);
    }
}
