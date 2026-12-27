//! Guests without BulkShare: one small page for one browser on the local network.
//!
//! It is only there while an [`Invitation`] exists. The address holds a random code, and the first browser that
//! uses it gets a ticket. Every other browser is turned away. Files of the guest go through the same question,
//! the same checks and the same code as files of any other device. The connection is plain HTTP, because browsers
//! would refuse a certificate that nobody has signed. See section 12 of `docs/protocol-lan.md`.

mod body;

use crate::blocks::BLOCK;
use crate::data::Header;
use crate::incoming::{Incoming, random_token};
use crate::message::{File, Hex, MAX_FILES, Offer, TransferId};
use crate::node::{Event, Inner, bind};
use crate::{Error, Peer};
use body::{Out, next};
use bs_core::devices::{DeviceId, Standing, Trust, to_hex};
use bs_core::filename::{local_name, wire_name};
use bs_core::history::{Direction, Entry};
use bs_core::sources::Source;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode, body::Incoming as Body};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

/// The next one after the port for devices, if it is free.
const PORT: u16 = bs_core::settings::DEFAULT_PORT + 1;
const MAX_CONNECTIONS: usize = 32;
const MAX_LIST: usize = 4 << 20;
/// A phone that goes to sleep stops sending.
const SILENCE: Duration = Duration::from_secs(120);

const PAGE: &str = include_str!("page.html");
const STYLE: &str = include_str!("style.css");
const SCRIPT: &str = include_str!("page.js");
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; \
                      base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// What the person here can see about the guest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuestNews {
    /// Such as `iPhone`, as soon as a browser has used the code.
    pub browser: Option<String>,
    /// Files that the guest has got.
    pub downloaded: usize,
    /// Something is on its way to the guest.
    pub busy: bool,
}

/// The page is there until this is dropped.
pub struct Invitation {
    pub address: String,
    room: Arc<Room>,
}

impl Drop for Invitation {
    fn drop(&mut self) {
        self.room.stop.cancel();
        self.room.write_history();
    }
}

enum Upload {
    None,
    Asking(CancellationToken),
    Running(Arc<Incoming>),
    Over { good: bool, words: String },
}

struct State {
    ticket: Option<String>,
    guest: Peer,
    news: GuestNews,
    got: BTreeSet<usize>,
    /// Downloads that run right now.
    running: usize,
    upload: Upload,
}

struct Room {
    node: Arc<Inner>,
    /// The only `Host` that is answered, so no other website can point a browser here.
    host: String,
    code: String,
    files: Vec<Source>,
    selected: Vec<PathBuf>,
    state: Mutex<State>,
    stop: CancellationToken,
}

fn random() -> String {
    to_hex(&random_token().0[..16])
}

/// Opens the page at this address of the computer.
pub(crate) fn invite(
    node: Arc<Inner>,
    at: IpAddr,
    files: Vec<Source>,
    selected: Vec<PathBuf>,
) -> Result<Invitation, Error> {
    let listener = bind(&[at], PORT).or_else(|_| bind(&[at], 0))?;
    let host = listener.local_addr().map_err(Error::lost)?.to_string();
    let code = random();
    let address = format!("http://{host}/{code}/");
    let guest = Peer {
        id: DeviceId(random_token().0),
        name: "Guest".into(),
        os: String::new(),
        standing: Standing {
            known: false,
            trust: Trust::Ask,
            name_taken: false,
        },
        picture: None,
        guest: true,
        server: None,
        addresses: Vec::new(),
        wake: Vec::new(),
        folder: None,
    };
    let room = Arc::new(Room {
        node,
        host,
        code,
        // An empty folder is nothing that a browser could load.
        files: files.into_iter().filter(|file| !file.dir).collect(),
        selected,
        state: Mutex::new(State {
            ticket: None,
            guest,
            news: GuestNews::default(),
            got: BTreeSet::new(),
            running: 0,
            upload: Upload::None,
        }),
        stop: CancellationToken::new(),
    });
    tokio::spawn(room.clone().listen(listener));
    Ok(Invitation { address, room })
}

/// Only for the words that the person here reads, never for a decision.
fn browser(agent: &str) -> &'static str {
    let known = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android device"),
        ("Windows", "Windows PC"),
        ("Macintosh", "Mac"),
        ("Linux", "Linux PC"),
    ];
    let found = known.iter().find(|(part, _)| agent.contains(part));
    found.map_or("browser", |(_, name)| name)
}

type Answer = Response<Out>;

fn plain(status: StatusCode) -> Answer {
    let mut answer = Response::new(Out::from(""));
    *answer.status_mut() = status;
    answer
}

/// A browser misses an answer that comes before it has sent everything, so the rest is read first. Not for long.
async fn refuse(mut body: Body, status: StatusCode) -> Answer {
    let rest = async { while let Some(Ok(_)) = next(&mut body).await {} };
    _ = timeout(Duration::from_secs(2), rest).await;
    plain(status)
}

fn typed(kind: &'static str, content: impl Into<Out>) -> Answer {
    let mut answer = Response::new(content.into());
    answer
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    answer
}

fn json(value: &impl Serialize) -> Answer {
    typed("application/json", serde_json::to_vec(value).unwrap_or_default())
}

#[derive(Deserialize)]
struct Wanted {
    name: String,
    size: u64,
    #[serde(default)]
    modified: Option<i64>,
}

#[derive(Serialize)]
struct Shown<'a> {
    name: &'a str,
    size: u64,
}

#[derive(Serialize)]
struct Welcome<'a> {
    from: String,
    files: Vec<Shown<'a>>,
}

#[derive(Serialize, Default)]
struct Status {
    state: &'static str,
    /// Accepted files, by their place in the offered list.
    files: Vec<u32>,
    words: String,
}

impl Room {
    async fn listen(self: Arc<Self>, listener: TcpListener) {
        let places = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        loop {
            let accepted = tokio::select! {
                () = self.stop.cancelled() => return,
                accepted = listener.accept() => accepted,
            };
            let Ok((stream, _)) = accepted else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(place) = places.clone().try_acquire_owned() else {
                continue;
            };
            let room = self.clone();
            tokio::spawn(async move {
                let answer = |request| {
                    let room = room.clone();
                    async move { Ok::<_, std::convert::Infallible>(room.answer(request).await) }
                };
                let service = hyper::service::service_fn(answer);
                let connection = hyper::server::conn::http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(Duration::from_secs(20))
                    .serve_connection(TokioIo::new(stream), service);
                tokio::select! {
                    _ = connection => {}
                    () = room.stop.cancelled() => {}
                }
                drop(place);
            });
        }
    }

    async fn answer(self: Arc<Self>, request: Request<Body>) -> Answer {
        let mut answer = self.route(request).await;
        let headers = answer.headers_mut();
        for (name, value) in [
            (header::CONTENT_SECURITY_POLICY, POLICY),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CACHE_CONTROL, "no-store"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        answer
    }

    async fn route(self: &Arc<Self>, request: Request<Body>) -> Answer {
        let head = |name| {
            let value = request.headers().get(name);
            value.and_then(|value| value.to_str().ok()).unwrap_or_default()
        };
        let path = request.uri().path().to_owned();
        let inside = path
            .strip_prefix('/')
            .and_then(|path| path.strip_prefix(self.code.as_str()));
        let Some(path) = inside.and_then(|path| path.strip_prefix('/')) else {
            return plain(StatusCode::NOT_FOUND);
        };
        if head(header::HOST) != self.host {
            return plain(StatusCode::NOT_FOUND);
        }
        let ticket = head(header::COOKIE)
            .split(';')
            .find_map(|part| part.trim().strip_prefix("ticket="))
            .unwrap_or_default()
            .to_owned();
        let get = request.method() == Method::GET;
        match path {
            "" if get => return typed("text/html; charset=utf-8", PAGE),
            "style.css" if get => return typed("text/css", STYLE),
            "page.js" if get => return typed("text/javascript", SCRIPT),
            "join" if request.method() == Method::POST => return self.join(&ticket, browser(head(header::USER_AGENT))),
            _ => {}
        }
        if self.state.lock().unwrap().ticket.as_deref() != Some(ticket.as_str()) {
            return plain(StatusCode::FORBIDDEN);
        }
        let number = |start| path.strip_prefix(start).and_then(|rest: &str| rest.parse::<u32>().ok());
        match *request.method() {
            Method::GET if path == "all" => self.zip(),
            Method::GET if path == "status" => json(&self.status()),
            Method::GET => match number("file/") {
                Some(index) => self.file(index as usize).await,
                None => plain(StatusCode::NOT_FOUND),
            },
            Method::POST if path == "offer" => self.offer(request.into_body()).await,
            Method::POST if path == "cancel" => self.cancel().await,
            Method::POST => match (number("skip/"), self.upload()) {
                (Some(file), Some(incoming)) => {
                    incoming.fail(file, "The browser could not read this file");
                    self.settle(&incoming);
                    plain(StatusCode::NO_CONTENT)
                }
                _ => plain(StatusCode::NOT_FOUND),
            },
            Method::PUT => match (number("file/"), self.upload()) {
                (Some(file), Some(incoming)) => self.store(incoming, file, request.into_body()).await,
                _ => refuse(request.into_body(), StatusCode::CONFLICT).await,
            },
            _ => plain(StatusCode::METHOD_NOT_ALLOWED),
        }
    }

    /// The first browser gets the ticket. A page that is loaded again brings it along.
    fn join(&self, ticket: &str, browser: &str) -> Answer {
        let mut state = self.state.lock().unwrap();
        if state.ticket.as_deref().is_some_and(|given| given != ticket) {
            return plain(StatusCode::GONE);
        }
        let files = self.files.iter().map(|file| Shown {
            name: &file.path,
            size: file.size,
        });
        let mut answer = json(&Welcome {
            from: self.node.shown_name(),
            files: files.collect(),
        });
        if state.ticket.is_none() {
            let new = random();
            let cookie = format!("ticket={new}; Path=/{}/; HttpOnly; SameSite=Strict", self.code);
            let cookie = HeaderValue::from_str(&cookie).expect("only plain characters");
            answer.headers_mut().insert(header::SET_COOKIE, cookie);
            state.ticket = Some(new);
            state.guest.os = browser.to_owned();
            state.news.browser = Some(browser.to_owned());
            self.node.emit(Event::Guest(state.news.clone()));
        }
        answer
    }

    fn status(&self) -> Status {
        match &self.state.lock().unwrap().upload {
            Upload::None => Status::default(),
            Upload::Asking(_) => Status {
                state: "asking",
                ..Status::default()
            },
            Upload::Running(incoming) => Status {
                state: "running",
                files: incoming.accepted_ids(),
                ..Status::default()
            },
            Upload::Over { good, words } => Status {
                state: if *good { "done" } else { "failed" },
                words: words.clone(),
                ..Status::default()
            },
        }
    }

    // From here to the guest

    fn started(&self) {
        self.change(|state| state.running += 1);
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state.lock().unwrap();
        change(&mut state);
        (state.news.downloaded, state.news.busy) = (state.got.len(), state.running > 0);
        self.node.emit(Event::Guest(state.news.clone()));
    }

    async fn file(self: &Arc<Self>, index: usize) -> Answer {
        let Some(file) = self.files.get(index) else {
            return plain(StatusCode::NOT_FOUND);
        };
        let disk = file.disk.clone();
        let opened = tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(disk)?;
            let size = file.metadata()?.len();
            Ok::<_, std::io::Error>((file, size))
        });
        let Ok(Ok((open, size))) = opened.await else {
            return plain(StatusCode::NOT_FOUND);
        };
        let room = self.clone();
        self.started();
        let body = Out::produce(Some(size), move |mut out| {
            let done = std::io::copy(&mut std::io::Read::take(open, size), &mut out).and_then(|_| out.finish());
            room.change(|state| {
                state.running -= 1;
                if done.is_ok() {
                    state.got.insert(index);
                }
            });
            done
        });
        self.download(body, file.path.rsplit('/').next().unwrap_or_default())
    }

    /// Everything as one zip, which is created on the way.
    fn zip(self: &Arc<Self>) -> Answer {
        let room = self.clone();
        self.started();
        let body = Out::produce(None, move |mut out| {
            let done = bs_core::zip_stream::write(&room.files, &mut out).and_then(|()| out.finish());
            room.change(|state| {
                state.running -= 1;
                if done.is_ok() {
                    state.got.extend(0..room.files.len());
                }
            });
            done
        });
        self.download(body, "BulkShare.zip")
    }

    fn download(&self, body: Out, name: &str) -> Answer {
        let mut answer = typed("application/octet-stream", body.limited(self.node.clone()));
        let name = name.bytes().fold(String::new(), |all, byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => {
                all + char::from(byte).encode_utf8(&mut [0; 4])
            }
            _ => all + &format!("%{byte:02X}"),
        });
        let value = HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{name}"));
        let value = value.expect("only plain characters");
        answer.headers_mut().insert(header::CONTENT_DISPOSITION, value);
        answer
    }

    fn write_history(&self) {
        let state = self.state.lock().unwrap();
        if state.got.is_empty() {
            return;
        }
        let files = || state.got.iter().filter_map(|index| self.files.get(*index));
        self.node.write_history(Entry {
            time: bs_core::now_ms(),
            direction: Direction::Sent,
            device: String::new(),
            device_name: state.guest.name.clone(),
            names: files()
                .take(bs_core::history::MAX_NAMES)
                .map(|file| file.path.clone())
                .collect(),
            files: files().count(),
            bytes: files().map(|file| file.size).sum(),
            sources: self.selected.clone(),
            zip: false,
            folder: None,
            link: None,
            problem: None,
        });
    }

    // From the guest to here

    fn upload(&self) -> Option<Arc<Incoming>> {
        match &self.state.lock().unwrap().upload {
            Upload::Running(incoming) => Some(incoming.clone()),
            _ => None,
        }
    }

    fn over(&self, good: bool, words: impl Into<String>) {
        self.state.lock().unwrap().upload = Upload::Over {
            good,
            words: words.into(),
        };
    }

    /// The list comes first. Nothing is written before the person here says yes.
    async fn offer(self: &Arc<Self>, mut body: Body) -> Answer {
        let mut list = Vec::new();
        while let Ok(Some(Ok(part))) = timeout(SILENCE, next(&mut body)).await {
            list.extend_from_slice(&part);
            if list.len() > MAX_LIST {
                return plain(StatusCode::PAYLOAD_TOO_LARGE);
            }
        }
        let Ok(wanted) = serde_json::from_slice::<Vec<Wanted>>(&list) else {
            return plain(StatusCode::BAD_REQUEST);
        };
        if wanted.is_empty() || wanted.len() > MAX_FILES {
            return plain(StatusCode::BAD_REQUEST);
        }
        let files = wanted.into_iter().map(|file| File {
            // A browser only knows single files, so a folder in the name can only be a trick.
            path: wire_name(local_name(&file.name.replace(['/', '\\'], "_")).as_ref()),
            size: Some(file.size),
            modified: file.modified,
            ..File::default()
        });
        let transfer: TransferId = Hex(*random_token().0.first_chunk().expect("32 bytes"));
        let offer = Offer {
            transfer,
            files: files.collect(),
        };
        let (gone, guest) = {
            let mut state = self.state.lock().unwrap();
            if matches!(state.upload, Upload::Asking(_) | Upload::Running(_)) {
                return plain(StatusCode::CONFLICT);
            }
            let gone = self.stop.child_token();
            state.upload = Upload::Asking(gone.clone());
            (gone, state.guest.clone())
        };
        tokio::spawn(self.clone().ask(guest, offer, gone));
        plain(StatusCode::ACCEPTED)
    }

    async fn ask(self: Arc<Self>, guest: Peer, offer: Offer, gone: CancellationToken) {
        let left = async move {
            gone.cancelled().await;
            Error::Cancelled { by_other: true }
        };
        let incoming = match self.node.ask(&guest, offer, left).await {
            Ok(Ok(incoming)) => incoming,
            Ok(Err(reason)) => return self.over(false, reason.text()),
            Err(error) => return self.over(false, error.to_string()),
        };
        self.node.emit(Event::Started {
            transfer: incoming.transfer(),
            peer: guest,
            total: incoming.total,
            files: incoming.shown_files(),
            current: incoming.current.clone(),
            received: incoming.received.subscribe(),
            cancel: incoming.cancel.clone(),
        });
        self.state.lock().unwrap().upload = Upload::Running(incoming.clone());
        // Empty files are complete already.
        self.settle(&incoming);
        self.watch(incoming).await;
    }

    /// Ends the upload if somebody cancels, the disk is full, or the phone went away.
    async fn watch(self: Arc<Self>, incoming: Arc<Incoming>) {
        let (mut bytes, mut since) = (0, Instant::now());
        let error = loop {
            tokio::select! {
                () = incoming.cancel.cancelled() => break Error::Cancelled { by_other: false },
                () = self.stop.cancelled() => break Error::Cancelled { by_other: true },
                () = incoming.broke.cancelled() => break Error::Local("The disk there is full".into()),
                () = tokio::time::sleep(Duration::from_secs(2)) => {
                    let now = *incoming.received.borrow();
                    if now != bytes {
                        (bytes, since) = (now, Instant::now());
                    } else if since.elapsed() > SILENCE {
                        break Error::lost("the browser stopped sending");
                    }
                }
            }
            if !self.is_running(&incoming) {
                return;
            }
        };
        self.give_up(&incoming, &error).await;
    }

    fn is_running(&self, incoming: &Arc<Incoming>) -> bool {
        self.upload().is_some_and(|running| Arc::ptr_eq(&running, incoming))
    }

    async fn give_up(&self, incoming: &Arc<Incoming>, error: &Error) {
        // Only one of several reasons at the same time counts.
        if self.is_running(incoming) {
            let words = match error {
                Error::Cancelled { by_other: false } => "The other person cancelled".into(),
                error => error.to_string(),
            };
            self.over(false, words);
            self.node.gave_up(incoming, error).await;
        }
    }

    async fn cancel(&self) -> Answer {
        if let Some(incoming) = self.upload() {
            self.give_up(&incoming, &Error::Cancelled { by_other: true }).await;
        } else if let Upload::Asking(gone) = &self.state.lock().unwrap().upload {
            gone.cancel();
        }
        plain(StatusCode::NO_CONTENT)
    }

    /// Ends the upload when nothing is missing any more.
    fn settle(&self, incoming: &Arc<Incoming>) {
        let Some(failed) = incoming.result() else { return };
        {
            let mut state = self.state.lock().unwrap();
            if !matches!(&state.upload, Upload::Running(running) if Arc::ptr_eq(running, incoming)) {
                return;
            }
            state.upload = Upload::Over {
                good: failed.is_empty(),
                words: match failed.len() {
                    0 => String::new(),
                    count => format!("{} did not arrive", bs_core::text::files(count)),
                },
            };
        }
        let bytes = *incoming.received.borrow();
        self.node.finished(incoming, &failed, bytes);
    }

    async fn store(&self, incoming: Arc<Incoming>, file: u32, mut body: Body) -> Answer {
        let Some(size) = incoming.offer.files.get(file as usize).and_then(|file| file.size) else {
            return refuse(body, StatusCode::NOT_FOUND).await;
        };
        let (mut block, mut offset, mut open) = (Vec::with_capacity(BLOCK), 0_u64, true);
        while open {
            let mut part = match timeout(SILENCE, next(&mut body)).await {
                Ok(Some(Ok(part))) => part,
                Ok(None) => {
                    open = false;
                    Default::default()
                }
                // The browser can send the same file again.
                _ => return plain(StatusCode::BAD_REQUEST),
            };
            if offset + (block.len() + part.len()) as u64 > size {
                return refuse(body, StatusCode::PAYLOAD_TOO_LARGE).await;
            }
            while !part.is_empty() || (!open && !block.is_empty()) {
                block.extend_from_slice(&part.split_to(part.len().min(BLOCK - block.len())));
                if open && block.len() < BLOCK {
                    break;
                }
                let data = std::mem::replace(&mut block, Vec::with_capacity(BLOCK));
                let header = Header {
                    file,
                    offset,
                    length: data.len() as u32,
                    hash: blake3::hash(&data).into(),
                };
                offset += data.len() as u64;
                let to = incoming.clone();
                let stored = tokio::task::spawn_blocking(move || to.store(&header, &data)).await;
                if !matches!(stored, Ok(Ok(()))) {
                    return refuse(body, StatusCode::BAD_REQUEST).await;
                }
            }
        }
        if offset != size {
            return plain(StatusCode::BAD_REQUEST);
        }
        self.settle(&incoming);
        plain(StatusCode::NO_CONTENT)
    }
}
