//! Files on their way to the server. See "How an upload works" in `docs/api.md`.

use crate::http::{Body, Line, Pulse};
use crate::secret::{self, INSIDE, sealed_size};
use crate::{Fail, Server};
use bf_core::sources::Source;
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
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// Parts start at whole MiB.
const MIB: u64 = 1 << 20;
const SMALLEST: u64 = 8 * MIB;
/// Cloudflare refuses more than 100 MB in one request.
const LARGEST: u64 = 90 * MIB;
/// Short enough for proxies, long enough to be worth a request
const SECONDS: f64 = 10.0;
/// An encrypted part has to be in the memory as a whole.
const LARGEST_SEALED: u64 = 16 * MIB;
const LANES: usize = 4;
const READ: usize = 256 << 10;
/// Limited data leaves in small pieces, so the connection stays smooth.
const PIECE: usize = 64 << 10;
const LONGEST_PAUSE: Duration = Duration::from_secs(15);
const LONGEST_COMPARE: Duration = Duration::from_secs(120);
/// Both sides give up a connection after a minute without a byte.
const STILL_HERE: Duration = Duration::from_secs(15);
const CRUMB: usize = 1024;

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
    /// Only the link has the key, not even the server.
    pub encrypt: bool,
}

/// A link that waits for its files
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reserved {
    pub id: String,
    /// With the key, if there is one
    pub url: String,
    /// Encrypts the files
    #[serde(default)]
    pub secret: Option<String>,
    /// One ID for every file, in the same order
    pub files: Vec<String>,
    /// The IDs of those that may be on the server already, from another link of the same person
    #[serde(default)]
    pub known: Vec<String>,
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
    /// `true` pauses it. The server keeps what it has for a day.
    pub hold: watch::Sender<bool>,
}

/// Waits as long as the upload is paused.
async fn goes_on(monitor: &Monitor) {
    // The other end lives as long as the monitor.
    _ = monitor.hold.subscribe().wait_for(|held| !held).await;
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
            #[serde(default)]
            known: bool,
        }
        #[derive(Deserialize)]
        struct Answer {
            id: String,
            url: String,
            files: Vec<File>,
        }
        // The best way first, because all parts will take it.
        self.find().await?;
        let secret = wish.encrypt.then(secret::new_secret).transpose()?;
        let list: Vec<_> = files
            .iter()
            .zip(1_usize..)
            .map(|(file, n)| match &secret {
                None => json!({ "path": file.path, "size": file.size, "modified": file.modified }),
                Some(_) => json!({ "path": n.to_string(), "size": sealed_size(file.size) }),
            })
            .collect();
        let mut body = json!({
            "files": list, "as_zip": wish.zip, "password": wish.password, "lifetime": wish.lifetime,
            "sender": wish.sender.as_deref().unwrap_or_default(), "anonymous": wish.sender.is_none(),
        });
        if let Some(secret) = &secret {
            body["sealed"] = secret::seal_info(secret, files)?.into();
        }
        let answer: Answer = self.ask(Method::POST, "/shares", Some(body)).await?.json()?;
        if answer.files.len() != files.len() {
            return Err(Fail::Local("The server answered with another number of files".into()));
        }
        Ok(Reserved {
            id: answer.id,
            url: whole(answer.url, secret.as_ref()),
            secret,
            known: answer
                .files
                .iter()
                .filter(|file| file.known)
                .map(|file| file.id.clone())
                .collect(),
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
            total: files.iter().map(|file| size_there(file, &reserved)).sum(),
            safe: AtomicU64::new(0),
            lanes: Default::default(),
            offline: AtomicBool::new(false),
            finishing: AtomicBool::new(false),
            current: AtomicU32::new(0),
            hold: watch::Sender::new(false),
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
        let sizes = self.files.iter().map(|file| size_there(file, &self.reserved));
        let mut gaps: Gaps = (0..)
            .zip(sizes)
            .filter(|(_, size)| *size > 0)
            .map(|(index, size)| (index, 0, size))
            .collect();
        let mut safe = 0;
        if ask {
            match self.missing().await? {
                Known::All(done) => return Ok(done),
                Known::Some(stored, missing) => (safe, gaps) = (stored, missing),
            }
        }
        self.monitor.safe.store(safe, Ordering::Relaxed);
        for index in 0..self.files.len() {
            if !ask && self.is_there(index).await? {
                gaps.retain(|(file, ..)| *file != index);
                self.monitor.safe.fetch_add(self.files[index].size, Ordering::Relaxed);
            }
        }
        let plan = Arc::new(Mutex::new(Plan { gaps, part: SMALLEST }));
        let mut lanes = JoinSet::new();
        for number in 0..LANES {
            lanes.spawn(self.clone().lane(number, plan.clone()));
        }
        // Dropping the set ends the other lanes.
        while let Some(result) = lanes.join_next().await {
            result.map_err(|e| Fail::Local(format!("Bulkferry has a problem: {e}")))??;
        }
        self.monitor.finishing.store(true, Ordering::Relaxed);
        let path = format!("/shares/{}/complete", self.reserved.id);
        let answer = self.insist(Method::POST, &path, Some(json!({}))).await?;
        let details: Details = answer.json()?;
        Ok(self.done(details))
    }

    fn done(&self, details: Details) -> Done {
        Done {
            url: whole(details.url, self.reserved.secret.as_ref()),
            expires: details.expires,
        }
    }

    /// Whether the server has the same file from another link. Then nothing has to be sent.
    async fn is_there(&self, index: usize) -> Result<bool, Fail> {
        #[derive(Deserialize)]
        struct Same {
            same: bool,
            pending: bool,
        }
        let (file, id) = (&self.files[index], &self.reserved.files[index]);
        if !self.reserved.known.contains(id) {
            return Ok(false);
        }
        self.monitor.current.store(index as u32, Ordering::Relaxed);
        let whole = Part {
            file: index,
            start: 0,
            size: file.size,
        };
        let hash = self.hash(whole).await?.0;
        let (path, start) = (format!("/uploads/{id}/same"), Instant::now());
        loop {
            let answer = self.insist(Method::POST, &path, Some(json!({ "hash": hash }))).await?;
            let Same { same, pending } = answer.json()?;
            // The server still compares. Sending a large file takes longer than that, but not for ever.
            if !pending || start.elapsed() > LONGEST_COMPARE {
                return Ok(same);
            }
        }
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
            return Ok(Known::All(self.done(details)));
        }
        let mut safe = 0;
        let mut gaps = Gaps::new();
        for (index, (file, id)) in self.files.iter().zip(&self.reserved.files).enumerate() {
            let size = size_there(file, &self.reserved);
            let stored = details.files.iter().find(|stored| stored.id == *id);
            let Some(stored) = stored.filter(|stored| stored.size == size) else {
                return Err(Fail::Refused {
                    status: 410,
                    code: "over".into(),
                    message: "This upload was cancelled or is too old".into(),
                });
            };
            if stored.received == 0 {
                if size > 0 {
                    gaps.push_back((index, 0, size));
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
            if at < size {
                gaps.push_back((index, at, size));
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
            goes_on(&self.monitor).await;
            let Some(part) = plan.lock().unwrap().next() else {
                return Ok(());
            };
            self.monitor.current.store(part.file as u32, Ordering::Relaxed);
            let (mut pause, mut damaged) = (Pause::default(), 0);
            // Read again after a damaged one, because the file may have changed meanwhile.
            let mut ready = None;
            let taken = loop {
                let (hash, sealed) = match &ready {
                    Some(ready) => ready,
                    None => &*ready.insert(match &self.reserved.secret {
                        Some(_) => self.seal(part).await?,
                        None => self.hash(part).await?,
                    }),
                };
                pulse.reset();
                let start = Instant::now();
                let answer = self.put(number, &mut line, part, hash, sealed.clone()).await;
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
                    ready = None;
                } else if !fail.may_pass() {
                    return Err(fail);
                }
                if matches!(fail, Fail::Lost(_)) {
                    // A slow connection does better with small parts.
                    plan.lock().unwrap().part = SMALLEST;
                }
                self.wait(&mut pause, &fail).await;
                goes_on(&self.monitor).await;
            };
            self.monitor.offline.store(false, Ordering::Relaxed);
            if part.size >= SMALLEST {
                let fitting = part.size as f64 / taken.as_secs_f64().max(0.001) * SECONDS;
                let largest = if self.reserved.secret.is_some() {
                    LARGEST_SEALED
                } else {
                    LARGEST
                };
                plan.lock().unwrap().part = (fitting as u64 / MIB * MIB).clamp(SMALLEST, largest);
            }
        }
    }

    async fn put(
        &self,
        number: usize,
        line: &mut Option<Line>,
        part: Part,
        hash: &str,
        sealed: Option<Bytes>,
    ) -> Result<(), Fail> {
        let base = self.server.way().await?;
        line.take_if(|line| line.base != base);
        let line = line.get_or_insert_with(|| Line::new(self.server.http.clone(), base.clone()));
        let path = format!("/uploads/{}/parts/{}", self.reserved.files[part.file], part.start / MIB);
        let monitor = self.monitor.clone();
        let count = Box::new(move |bytes| monitor.lanes[number].add(bytes));
        let body = Body::Pieces(self.pieces(part, sealed), part.size, count);
        let answer = line
            .put(&path, &self.server.token, hash, body, &self.monitor.lanes[number])
            .await;
        if matches!(answer, Err(Fail::Lost(_))) {
            self.server.forget(&base);
        }
        answer.map(|_| ())
    }

    /// Reads a part in the background, as fast as the speed limit allows.
    fn pieces(&self, part: Part, sealed: Option<Bytes>) -> mpsc::Receiver<Bytes> {
        let (read, mut ready) = mpsc::channel::<Bytes>(4);
        let (pass, pieces) = mpsc::channel(1);
        let path = self.files[part.file].disk.clone();
        // An error ends the body early, and hashing it again finds out why.
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            if let Some(sealed) = sealed {
                _ = read.blocking_send(sealed);
                return Ok(());
            }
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
        let (pace, monitor) = (self.pace.clone(), self.monitor.clone());
        tokio::spawn(async move {
            while let Some(mut data) = ready.recv().await {
                while !data.is_empty() {
                    // A paused part stays where it is. A few bytes now and then keep its connection alive.
                    let most = tokio::select! {
                        biased;
                        () = goes_on(&monitor) => PIECE,
                        () = tokio::time::sleep(STILL_HERE) => CRUMB,
                    };
                    let piece = data.split_to(data.len().min(most));
                    pace(piece.len()).await;
                    if pass.send(piece).await.is_err() {
                        return;
                    }
                }
            }
        });
        pieces
    }

    /// Encrypts a part and keeps it, because a second try has to send the same bytes. It starts and ends between two
    /// pieces, because the parts of an upload are whole MiB.
    async fn seal(&self, part: Part) -> Result<(String, Option<Bytes>), Fail> {
        let file = self.files[part.file].clone();
        let key = secret::file_key(self.reserved.secret.as_deref().unwrap_or_default(), part.file + 1)?;
        let work = move || {
            let mut open = unchanged(&file)?;
            let mut out = Vec::with_capacity(part.size as usize);
            let mut index = part.start / secret::PIECE;
            open.seek(SeekFrom::Start(index * INSIDE))
                .map_err(|error| unreadable(&file, &error))?;
            let mut plain = vec![0; INSIDE as usize];
            while (out.len() as u64) < part.size {
                let length = INSIDE.min(file.size - index * INSIDE) as usize;
                open.read_exact(&mut plain[..length])
                    .map_err(|error| unreadable(&file, &error))?;
                secret::seal_piece(&key, index, &plain[..length], &mut out)?;
                index += 1;
            }
            let hash = blake3::hash(&out).to_hex().to_string();
            Ok((hash, Some(out.into())))
        };
        let result = tokio::task::spawn_blocking(work).await;
        result.unwrap_or_else(|e| Err(Fail::Local(format!("Bulkferry has a problem: {e}"))))
    }

    async fn hash(&self, part: Part) -> Result<(String, Option<Bytes>), Fail> {
        let file = self.files[part.file].clone();
        let work = move || {
            let problem = |error: std::io::Error| unreadable(&file, &error);
            let mut open = unchanged(&file)?;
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
            Ok((hash.finalize().to_hex().to_string(), None))
        };
        let result = tokio::task::spawn_blocking(work).await;
        result.unwrap_or_else(|e| Err(Fail::Local(format!("Bulkferry has a problem: {e}"))))
    }
}

/// The key stands behind the `#`, which no browser sends to a server.
fn whole(url: String, secret: Option<&String>) -> String {
    secret.map_or(url.clone(), |secret| format!("{url}#{secret}"))
}

/// How large a file is on the server
fn size_there(file: &Source, reserved: &Reserved) -> u64 {
    match reserved.secret {
        Some(_) => sealed_size(file.size),
        None => file.size,
    }
}

/// Fails if the file is not the one that was chosen any more.
fn unchanged(file: &Source) -> Result<std::fs::File, Fail> {
    let problem = |error: std::io::Error| unreadable(file, &error);
    let open = std::fs::File::open(&file.disk).map_err(problem)?;
    let info = open.metadata().map_err(problem)?;
    let time = info.modified().ok().map(bf_core::to_ms);
    if info.len() != file.size || time != file.modified {
        return Err(changed(file));
    }
    Ok(open)
}

fn unreadable(file: &Source, error: &std::io::Error) -> Fail {
    let reason = bf_core::text::reason(error);
    Fail::Local(format!("{} cannot be read ({reason})", file.path))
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
