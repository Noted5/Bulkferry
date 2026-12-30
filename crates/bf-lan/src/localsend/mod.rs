//! Devices with the free LocalSend app, mostly phones. They speak their own protocol, but their files go through
//! the same question, the same checks and the same code as those of any other device.
//! See `docs/decisions/0026-localsend.md`.

mod find;
pub(crate) mod send;
mod wire;

use crate::body::{Out, SILENCE, collect, drain, store};
use crate::control::LONG;
use crate::incoming::{Incoming, random_token};
use crate::message::{Hex, MAX_FILES, Offer, Reason, SMALL, TransferId};
use crate::node::{Event, Inner};
use crate::tls::Tls;
use crate::{Error, Peer, Target};
use bf_core::devices::{DeviceId, Trust, parse_hex, to_hex};
use hyper::body::{Body as _, Incoming as Body};
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use wire::{Info, Wish, Yes};

/// The port that every LocalSend device tries first
pub const PORT: u16 = 53317;
const MAX_CONNECTIONS: usize = 64;
const MAX_INFO: usize = 64 << 10;
/// Long lists of files, with small pictures in them
const MAX_LIST: usize = 16 << 20;
/// Others may wait for their turn.
const LIST_TIME: Duration = Duration::from_secs(30);
const MAX_NEAR: usize = 256;
/// Devices that are asked for their name at the same time
const MAX_CALLS: usize = 16;
/// Nobody can keep us busy with announcements. Longer, and somebody who opens LocalSend again would not find us.
const JUST_MET: Duration = Duration::from_secs(1);

/// The part that is always there, also to send while nobody can send to this device
pub(crate) struct Shared {
    tls: Tls,
    port: AtomicU16,
    /// Files on their way to others, by the session of the other device. It can cancel them.
    sending: Mutex<HashMap<String, (DeviceId, CancellationToken)>>,
}

impl Shared {
    pub fn new(tls: Tls) -> Self {
        Self {
            tls,
            port: AtomicU16::new(0),
            sending: Mutex::default(),
        }
    }

    fn port(&self) -> u16 {
        // Without an own server, the usual number does no harm.
        match self.port.load(Ordering::Relaxed) {
            0 => PORT,
            port => port,
        }
    }
}

/// Phones can find this device and send to it until this is dropped.
pub(crate) struct Service {
    stop: CancellationToken,
    searching: watch::Sender<bool>,
}

impl Service {
    /// Without `find`, nothing goes to the whole network.
    pub fn start(node: Arc<Inner>, listener: TcpListener, find: bool, searching: bool) -> Self {
        let port = listener.local_addr().map_or(0, |address| address.port());
        node.localsend.port.store(port, Ordering::Relaxed);
        let (searching, watched) = watch::channel(searching);
        let desk = Arc::new(Desk {
            node,
            stop: CancellationToken::new(),
            searching: watched,
            uploads: Mutex::default(),
            near: Mutex::default(),
            calls: Arc::new(Semaphore::new(MAX_CALLS)),
        });
        let stop = desk.stop.clone();
        if find {
            tokio::spawn(find::run(desk.clone()));
        }
        tokio::spawn(desk.listen(listener));
        Self { stop, searching }
    }

    /// Whether somebody looks at the list of devices.
    pub fn search(&self, on: bool) {
        self.searching.send_if_modified(|now| std::mem::replace(now, on) != on);
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

struct Near {
    peer: Peer,
    met: Instant,
}

/// Files that are arriving
struct Upload {
    session: String,
    incoming: Arc<Incoming>,
    /// Only this device may send them. `None` for one that did not show who it is.
    from: Option<DeviceId>,
    back: Option<Target>,
    /// By the ID that the sender gave them: our ID, the token and the checksum
    files: HashMap<String, (u32, String, Option<[u8; 32]>)>,
    left: Mutex<HashSet<u32>>,
}

struct Desk {
    node: Arc<Inner>,
    stop: CancellationToken,
    searching: watch::Receiver<bool>,
    uploads: Mutex<HashMap<String, Arc<Upload>>>,
    near: Mutex<HashMap<DeviceId, Near>>,
    calls: Arc<Semaphore>,
}

type Answer = Response<Out>;

fn plain(status: StatusCode) -> Answer {
    let mut answer = Response::new(Out::from(""));
    *answer.status_mut() = status;
    answer
}

fn json(status: StatusCode, value: &impl serde::Serialize) -> Answer {
    let mut answer = Response::new(Out::from(serde_json::to_vec(value).unwrap_or_default()));
    *answer.status_mut() = status;
    let kind = HeaderValue::from_static("application/json");
    answer.headers_mut().insert(header::CONTENT_TYPE, kind);
    answer
}

/// LocalSend shows these words to the person there.
fn refusal(status: StatusCode, message: &str) -> Answer {
    json(status, &HashMap::from([("message", message)]))
}

/// Strangers can send long lists too, and many at once would fill the memory.
async fn list(mut body: Body) -> Option<Vec<u8>> {
    let short = body.size_hint().upper().is_some_and(|size| size <= SMALL as u64);
    let turn = if short { None } else { Some(LONG.acquire().await.ok()?) };
    let list = timeout(LIST_TIME, collect(&mut body, MAX_LIST)).await.ok().flatten();
    drop(turn);
    if list.is_none() {
        // Otherwise the phone never sees why it was refused.
        drain(&mut body).await;
    }
    list
}

fn random() -> String {
    to_hex(&random_token().0[..16])
}

impl Desk {
    async fn listen(self: Arc<Self>, listener: TcpListener) {
        let places = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        loop {
            let accepted = tokio::select! {
                () = self.stop.cancelled() => return,
                accepted = listener.accept() => accepted,
            };
            let Ok((socket, address)) = accepted else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(place) = places.clone().try_acquire_owned() else {
                continue;
            };
            let desk = self.clone();
            tokio::spawn(async move {
                let stop = desk.stop.clone();
                tokio::select! {
                    () = desk.serve(socket, address) => {}
                    () = stop.cancelled() => {}
                }
                drop(place);
            });
        }
    }

    async fn serve(self: Arc<Self>, socket: tokio::net::TcpStream, address: SocketAddr) {
        _ = socket.set_nodelay(true);
        let accepted = timeout(Duration::from_secs(10), self.node.localsend.tls.accept_web(socket)).await;
        let Ok(Ok((stream, id))) = accepted else { return };
        let address = SocketAddr::new(address.ip().to_canonical(), address.port());
        let answer = |request| {
            let desk = self.clone();
            async move { Ok::<_, std::convert::Infallible>(desk.route(request, id, address).await) }
        };
        _ = hyper::server::conn::http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(Duration::from_secs(20))
            .serve_connection(TokioIo::new(stream), hyper::service::service_fn(answer))
            .await;
    }

    async fn route(self: Arc<Self>, request: Request<Body>, id: Option<DeviceId>, from: SocketAddr) -> Answer {
        let query = request.uri().query().unwrap_or_default().to_owned();
        let path = request.uri().path().to_owned();
        let post = request.method() == Method::POST;
        match wire::name(&path) {
            "info" if request.method() == Method::GET => self.info(),
            "register" if post => self.register(request.into_body(), from).await,
            "prepare-upload" if post => self.prepare(request.into_body(), id, from).await,
            "upload" if post => self.upload(request.into_body(), &query, id).await,
            "cancel" if post => self.cancel(&query, id).await,
            _ => plain(StatusCode::NOT_FOUND),
        }
    }

    fn info(&self) -> Answer {
        json(StatusCode::OK, &Info::own(&self.node, self.node.shown_name()))
    }

    // Who is there

    async fn register(self: &Arc<Self>, mut body: Body, from: SocketAddr) -> Answer {
        let words = collect(&mut body, MAX_INFO).await.unwrap_or_default();
        let Ok(info) = serde_json::from_slice::<Info>(&words) else {
            return plain(StatusCode::BAD_REQUEST);
        };
        if let Some(id) = info.id().filter(|_| !info.is_bulkferry() && info.protocol == "https") {
            self.meet(id, (from.ip(), info.port).into());
        }
        self.info()
    }

    /// Somebody says that a device is at this address. Its own certificate has to show that this is true.
    fn meet(self: &Arc<Self>, id: DeviceId, address: SocketAddr) {
        let just = |near: &Near| near.met.elapsed() < JUST_MET && near.peer.addresses == [address];
        if id == self.node.id() || self.near.lock().unwrap().get(&id).is_some_and(just) {
            return;
        }
        // Too many at once: the others announce themselves again.
        let Ok(call) = self.calls.clone().try_acquire_owned() else {
            return;
        };
        let desk = self.clone();
        tokio::spawn(async move {
            if let Ok(peer) = send::register(&desk.node, &wire::target(id, address)).await {
                desk.met(peer);
            }
            drop(call);
        });
    }

    fn met(&self, peer: Peer) {
        let mut near = self.near.lock().unwrap();
        if near.len() >= MAX_NEAR && !near.contains_key(&peer.id) {
            return;
        }
        if *self.searching.borrow() {
            self.node.emit(Event::Near(peer.clone()));
        }
        let met = Instant::now();
        near.insert(peer.id, Near { peer, met });
    }

    /// Nobody says goodbye, so everybody in the list is asked again.
    fn look_again(self: &Arc<Self>) {
        let near: Vec<_> = self
            .near
            .lock()
            .unwrap()
            .values()
            .map(|near| near.peer.target())
            .collect();
        for target in near {
            let desk = self.clone();
            tokio::spawn(async move {
                let Ok(_call) = desk.calls.acquire().await else { return };
                for wait in [0, 2] {
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    if let Ok(peer) = send::register(&desk.node, &target).await {
                        return desk.met(peer);
                    }
                }
                let mut near = desk.near.lock().unwrap();
                // It may have come back at another address meanwhile.
                let gone = near.iter().find(|(_, near)| near.peer.addresses == target.addresses);
                if let Some(id) = gone.map(|(id, _)| *id) {
                    near.remove(&id);
                    desk.node.emit(Event::Gone(id));
                }
            });
        }
    }

    // Files for this device

    /// Answers when the person here has decided.
    async fn prepare(self: &Arc<Self>, body: Body, id: Option<DeviceId>, from: SocketAddr) -> Answer {
        let Some(list) = list(body).await else {
            return plain(StatusCode::PAYLOAD_TOO_LARGE);
        };
        let Ok(mut wish) = serde_json::from_slice::<Wish>(&list) else {
            return refusal(StatusCode::BAD_REQUEST, "The list of files cannot be read");
        };
        drop(list);
        if wish.files.is_empty() || wish.files.len() > MAX_FILES {
            return refusal(StatusCode::BAD_REQUEST, "No files, or too many");
        }
        if id.is_some() && wish.info.id() != id {
            return refusal(
                StatusCode::FORBIDDEN,
                "The fingerprint does not belong to the certificate",
            );
        }
        let address = SocketAddr::new(from.ip(), wish.info.port);
        // Older versions do not show who they are. The address is only there to count their offers.
        let someone = || DeviceId(blake3::hash(format!("LocalSend at {}", from.ip()).as_bytes()).into());
        let peer = wish
            .info
            .peer(&self.node, id.unwrap_or_else(someone), id.is_some(), address);
        if peer.standing.trust == Trust::Blocked {
            return refusal(StatusCode::FORBIDDEN, "Rejected");
        }
        if let Some(text) = wish.text().filter(|text| text.len() <= crate::message::MAX_TEXT) {
            if !self.node.may_send_text(peer.id) {
                return plain(StatusCode::TOO_MANY_REQUESTS);
            }
            let body = text.to_owned();
            self.node.emit(Event::Text { peer, body });
            return plain(StatusCode::NO_CONTENT);
        }
        // The question can stay open for minutes, and nobody here looks at the small pictures.
        wish.files.values_mut().for_each(|file| file.preview = None);
        // This function just ends when the sender hangs up, so the question is asked by another task.
        let gone = CancellationToken::new();
        let _hung_up = gone.clone().drop_guard();
        let answer = tokio::spawn(self.clone().ask(peer, wish, id, gone)).await;
        answer.unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR))
    }

    async fn ask(self: Arc<Self>, peer: Peer, wish: Wish, id: Option<DeviceId>, gone: CancellationToken) -> Answer {
        let mut list: Vec<_> = wish.files.into_iter().collect();
        list.sort_by(|(a, x), (b, y)| (&x.file_name, a).cmp(&(&y.file_name, b)));
        let transfer: TransferId = Hex(*random_token().0.first_chunk().expect("32 bytes"));
        let offer = Offer {
            transfer,
            files: list.iter().map(|(_, file)| file.file()).collect(),
        };
        let left = {
            let (gone, stop) = (gone.clone(), self.stop.clone());
            async move {
                tokio::select! {
                    () = gone.cancelled() => {}
                    () = stop.cancelled() => {}
                }
                Error::Cancelled { by_other: true }
            }
        };
        let incoming = match self.node.ask(&peer, offer, left).await {
            Ok(Ok(incoming)) => incoming,
            Ok(Err(reason)) => {
                let (status, words) = match reason {
                    Reason::Busy => (StatusCode::CONFLICT, "Too many open offers"),
                    Reason::Invalid => (StatusCode::BAD_REQUEST, "A name or size in the list is not allowed"),
                    Reason::NoSpace => (StatusCode::INTERNAL_SERVER_ERROR, "There is not enough free space"),
                    Reason::Failed => (StatusCode::INTERNAL_SERVER_ERROR, "The files cannot be saved there"),
                    Reason::Declined | Reason::Expired | Reason::Version => (StatusCode::FORBIDDEN, "Rejected"),
                };
                return refusal(status, words);
            }
            Err(_) => return refusal(StatusCode::FORBIDDEN, "Rejected"),
        };
        if gone.is_cancelled() {
            self.node.gave_up(&incoming, &Error::Cancelled { by_other: true }).await;
            return plain(StatusCode::FORBIDDEN);
        }
        self.node.emit(Event::Started {
            transfer,
            total: incoming.total,
            files: incoming.shown_files(),
            current: incoming.current.clone(),
            received: incoming.received.subscribe(),
            cancel: incoming.cancel.clone(),
            peer: peer.clone(),
        });
        let accepted: HashSet<u32> = incoming.accepted_ids().into_iter().collect();
        let files = (0..).zip(list).filter(|(number, _)| accepted.contains(number));
        let files = files.map(|(number, (id, file))| {
            let sha256 = file.sha256.as_deref().and_then(parse_hex);
            (id, (number, random(), sha256))
        });
        let upload = Arc::new(Upload {
            session: random(),
            incoming,
            from: id,
            back: id.map(|_| peer.target()),
            files: files.collect(),
            left: Mutex::new(accepted),
        });
        let yes = Yes {
            session_id: upload.session.clone(),
            files: upload
                .files
                .iter()
                .map(|(id, (_, token, _))| (id.clone(), token.clone()))
                .collect(),
        };
        self.uploads
            .lock()
            .unwrap()
            .insert(upload.session.clone(), upload.clone());
        tokio::spawn(self.watch(upload));
        json(StatusCode::OK, &yes)
    }

    fn find(&self, query: &str, id: Option<DeviceId>) -> Option<Arc<Upload>> {
        let session = wire::value(query, "sessionId")?;
        let upload = self.uploads.lock().unwrap().get(&session).cloned();
        upload.filter(|upload| upload.from == id)
    }

    async fn upload(&self, mut body: Body, query: &str, id: Option<DeviceId>) -> Answer {
        let found = self.find(query, id).and_then(|upload| {
            let (number, token, sha256) = upload.files.get(&wire::value(query, "fileId")?)?.clone();
            (wire::value(query, "token")? == token).then_some((upload, number, sha256))
        });
        let Some((upload, number, sha256)) = found else {
            drain(&mut body).await;
            return refusal(StatusCode::FORBIDDEN, "Invalid token");
        };
        let size = upload.incoming.offer.files[number as usize].size.unwrap_or(0);
        let stored = store(&upload.incoming, number, size, &mut body, sha256.as_ref()).await;
        if matches!(stored, Ok(()) | Err(StatusCode::UNPROCESSABLE_ENTITY)) {
            upload.left.lock().unwrap().remove(&number);
            self.settle(&upload);
        }
        match stored {
            Ok(()) => plain(StatusCode::OK),
            Err(status) => {
                drain(&mut body).await;
                plain(status)
            }
        }
    }

    /// Ends the upload when nothing is missing any more.
    fn settle(&self, upload: &Upload) {
        let incoming = &upload.incoming;
        let Some(failed) = incoming.result().filter(|_| upload.left.lock().unwrap().is_empty()) else {
            return;
        };
        if self.uploads.lock().unwrap().remove(&upload.session).is_some() {
            let bytes = *incoming.received.borrow();
            self.node.finished(incoming, &failed, bytes);
        }
    }

    /// Only one of several reasons at the same time counts.
    async fn give_up(&self, upload: &Upload, error: &Error) {
        if self.uploads.lock().unwrap().remove(&upload.session).is_some() {
            self.node.gave_up(&upload.incoming, error).await;
        }
    }

    /// Ends the upload if somebody cancels, the disk is full, or the phone went away.
    async fn watch(self: Arc<Self>, upload: Arc<Upload>) {
        let incoming = &upload.incoming;
        let (mut bytes, mut since) = (0, Instant::now());
        let error = loop {
            tokio::select! {
                () = incoming.cancel.cancelled() => break Error::Cancelled { by_other: false },
                () = self.stop.cancelled() => break Error::lost("this device went offline"),
                () = incoming.broke.cancelled() => break Error::Local("The disk is full".into()),
                () = tokio::time::sleep(Duration::from_secs(2)) => {
                    let now = *incoming.received.borrow();
                    if now != bytes {
                        (bytes, since) = (now, Instant::now());
                    } else if since.elapsed() > SILENCE {
                        break Error::lost("the phone stopped sending");
                    }
                }
            }
            if !self.uploads.lock().unwrap().contains_key(&upload.session) {
                return;
            }
        };
        // A phone that could not read one of its files says nothing about it. The others are fine.
        if matches!(error, Error::Lost(_)) {
            let left = std::mem::take(&mut *upload.left.lock().unwrap());
            if left.len() < upload.files.len() {
                left.iter().for_each(|file| incoming.fail(*file, "It was not sent"));
                return self.settle(&upload);
            }
        }
        self.give_up(&upload, &error).await;
        if let Some(back) = &upload.back {
            send::cancel(&self.node, back, &upload.session).await;
        }
    }

    /// The person there has cancelled, as the sender or as the receiver.
    async fn cancel(&self, query: &str, id: Option<DeviceId>) -> Answer {
        if let Some(upload) = self.find(query, id) {
            self.give_up(&upload, &Error::Cancelled { by_other: true }).await;
        } else if let Some(session) = wire::value(query, "sessionId") {
            let sending = self.node.localsend.sending.lock().unwrap();
            if let Some((_, stop)) = sending.get(&session).filter(|(to, _)| id.is_none_or(|id| id == *to)) {
                stop.cancel();
            }
        }
        plain(StatusCode::OK)
    }
}
