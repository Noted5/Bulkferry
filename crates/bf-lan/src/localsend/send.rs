//! Sending to a device with LocalSend. It has one list with a yes or no, and then one request for each file.

use super::wire::{FileInfo, Info, Wish, Yes, path};
use crate::body::{Out, SILENCE, collect};
use crate::message::MAX_TEXT;
use crate::node::{Inner, Target};
use crate::outgoing::{Job, Phase, Progress, Report, Running};
use crate::{Error, Peer};
use bf_core::devices::DeviceId;
use bf_core::sources::Source;
use bf_core::zip_stream;
use hyper::body::Incoming as Body;
use hyper::client::conn::http1::{SendRequest, handshake};
use hyper::{Request, Response, StatusCode, header};
use hyper_util::rt::TokioIo;
use std::collections::HashMap;
use std::io::{Error as IoError, ErrorKind, Read as _, Write};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;

/// Phones that sleep need a moment for this.
const HELLO: Duration = Duration::from_secs(3);
const MAX_ANSWER: usize = 16 << 20;
const TYPE: &str = "application/json";

struct Line {
    requests: SendRequest<Out>,
    id: DeviceId,
    address: SocketAddr,
}

impl Line {
    /// Nothing is said before the certificate has shown that this is the right device.
    async fn open(node: &Inner, target: &Target) -> Result<Self, Error> {
        let mut problem = Error::Unreachable("no address is known".into());
        for &address in &target.addresses {
            let work = async {
                let socket = TcpStream::connect(address).await.map_err(Error::lost)?;
                _ = socket.set_nodelay(true);
                // While the other person decides, nothing else would show that the phone has left the network.
                let alive = socket2::TcpKeepalive::new()
                    .with_time(Duration::from_secs(20))
                    .with_interval(Duration::from_secs(5));
                _ = socket2::SockRef::from(&socket).set_tcp_keepalive(&alive);
                let (stream, id) = node.localsend.tls.connect_web(socket).await?;
                if id == node.id() {
                    return Err(Error::Local("This is your own device".into()));
                }
                if target
                    .id
                    .as_ref()
                    .is_some_and(|expected| !id.to_string().starts_with(expected.as_str()))
                {
                    return Err(Error::WrongDevice);
                }
                let (requests, connection) = handshake(TokioIo::new(stream)).await.map_err(Error::lost)?;
                tokio::spawn(connection);
                Ok(Self { requests, id, address })
            };
            match timeout(Duration::from_secs(5), work).await {
                Ok(Ok(line)) => return Ok(line),
                Ok(Err(Error::Lost(why))) => problem = Error::Unreachable(why),
                Ok(Err(error)) => problem = error,
                Err(_) => problem = Error::Unreachable("no answer within 5 seconds".into()),
            }
        }
        Err(problem)
    }

    async fn post(&mut self, path: String, kind: &str, body: Out) -> Result<Response<Body>, Error> {
        let request = Request::post(path)
            .header(header::HOST, self.address.to_string())
            .header(header::CONTENT_TYPE, kind)
            .body(body)
            .map_err(|error| Error::protocol(error.to_string()))?;
        self.requests.ready().await.map_err(Error::lost)?;
        self.requests.send_request(request).await.map_err(Error::lost)
    }
}

/// Tells a device who is here, and gets the same back.
pub(crate) async fn register(node: &Arc<Inner>, target: &Target) -> Result<Peer, Error> {
    let work = async {
        let mut line = Line::open(node, target).await?;
        let own = Info::own(node, node.shown_name());
        let answer = line.post(path("register", &[]), TYPE, json(&own)).await?;
        if answer.status() != StatusCode::OK {
            return Err(Error::protocol(format!("status {}", answer.status().as_u16())));
        }
        let info: Info = read(answer).await?;
        if info.is_bulkferry() {
            return Err(Error::protocol("this is Bulkferry"));
        }
        Ok(info.peer(node, line.id, true, line.address))
    };
    timeout(HELLO + Duration::from_secs(5), work)
        .await
        .map_err(|_| Error::Unreachable("no answer".into()))?
}

/// Ends a session on the other device, whoever sends in it.
pub(crate) async fn cancel(node: &Inner, target: &Target, session: &str) {
    let work = async {
        let mut line = Line::open(node, target).await?;
        let path = path("cancel", &[("sessionId", session)]);
        line.post(path, TYPE, Out::from("")).await
    };
    _ = timeout(HELLO, work).await;
}

fn json(value: &impl serde::Serialize) -> Out {
    serde_json::to_vec(value).expect("plain data").into()
}

async fn read<T: serde::de::DeserializeOwned>(answer: Response<Body>) -> Result<T, Error> {
    let bytes = collect(&mut answer.into_body(), MAX_ANSWER).await;
    let bytes = bytes.ok_or_else(|| Error::lost("the answer was cut off"))?;
    serde_json::from_slice(&bytes).map_err(|error| Error::protocol(error.to_string()))
}

/// Asks for a yes. `None` means that nothing has to be sent any more.
async fn ask(node: &Arc<Inner>, line: &mut Line, files: Vec<FileInfo>) -> Result<Option<Yes>, Error> {
    let wish = Wish {
        info: Info::own(node, node.shown_name()),
        files: files.into_iter().map(|file| (file.id.clone(), file)).collect(),
    };
    let answer = line.post(path("prepare-upload", &[]), TYPE, json(&wish)).await?;
    let local = |text: &str| Err(Error::Local(text.into()));
    match answer.status().as_u16() {
        200 => read(answer).await.map(Some),
        204 => Ok(None),
        401 => local("This device asks for a PIN. Switch the PIN off in the settings of LocalSend there"),
        403 => Err(Error::Declined(crate::Reason::Declined)),
        409 | 429 => local("LocalSend is busy with another transfer there. Try again in a moment"),
        status => Err(Error::protocol(format!("status {status}"))),
    }
}

pub(crate) async fn text(
    node: &Arc<Inner>,
    target: &Target,
    text: String,
    progress: &watch::Sender<Progress>,
) -> Result<Peer, Error> {
    debug_assert!(text.len() <= MAX_TEXT);
    let peer = register(node, target).await?;
    progress.send_modify(|p| (p.phase, p.peer) = (Phase::Asking, Some(peer.clone())));
    let mut line = Line::open(node, &peer.target()).await?;
    let file = FileInfo {
        id: "0".into(),
        file_name: "text.txt".into(),
        size: text.len() as u64,
        file_type: "text/plain".into(),
        preview: Some(text.clone()),
        ..FileInfo::default()
    };
    // Whoever does not show it at once takes it as a file.
    if let Some(yes) = ask(node, &mut line, vec![file]).await?
        && let Some(token) = yes.files.get("0")
    {
        let path = path(
            "upload",
            &[("sessionId", &yes.session_id), ("fileId", "0"), ("token", token)],
        );
        let answer = line.post(path, "text/plain", text.into_bytes().into()).await?;
        if !answer.status().is_success() {
            return Err(Error::protocol(format!("status {}", answer.status().as_u16())));
        }
    }
    node.remember(&peer);
    Ok(peer)
}

/// The session that the other device has made for the files
struct Session {
    target: Target,
    id: String,
}

pub(crate) async fn run(job: &Job) -> (Option<Peer>, Result<Report, Error>) {
    let (mut peer, session) = (None, Mutex::new(None));
    let result = tokio::select! {
        result = go(job, &mut peer, &session) => result,
        () = job.cancel.cancelled() => Err(Error::Cancelled { by_other: false }),
    };
    let session: Option<Session> = session.into_inner().unwrap();
    if let Some(session) = session {
        job.node.localsend.sending.lock().unwrap().remove(&session.id);
        if result.is_err() {
            cancel(&job.node, &session.target, &session.id).await;
        }
    }
    (peer, result)
}

async fn go(job: &Job, found: &mut Option<Peer>, session: &Mutex<Option<Session>>) -> Result<Report, Error> {
    let node = &job.node;
    let peer = register(node, &job.target).await?;
    *found = Some(peer.clone());
    let transfer = job.transfer_id(peer.id);
    if !node.sending.lock().unwrap().insert(transfer) {
        return Err(Error::AlreadyRunning);
    }
    let _running = Running(node, transfer);
    job.progress.send_modify(|p| p.peer = Some(peer.clone()));

    let mut list = Vec::new();
    for (number, file) in job.files.offered.iter().enumerate().filter(|(_, file)| !file.dir) {
        let size = match file.size {
            Some(size) => size,
            None => zip_size(job).await?,
        };
        list.push(FileInfo::new(number, file, size));
    }
    if list.is_empty() {
        return Err(Error::Local("LocalSend cannot receive empty folders".into()));
    }
    let sizes: HashMap<String, u64> = list.iter().map(|file| (file.id.clone(), file.size)).collect();
    job.progress
        .send_modify(|p| (p.phase, p.total) = (Phase::Asking, sizes.values().sum()));

    let target = peer.target();
    let mut line = Line::open(node, &target).await?;
    let yes = ask(node, &mut line, list).await?;
    let yes = yes.ok_or(Error::Declined(crate::Reason::Declined))?;
    let started = Instant::now();
    let stopped = CancellationToken::new();
    let theirs = (peer.id, stopped.clone());
    node.localsend
        .sending
        .lock()
        .unwrap()
        .insert(yes.session_id.clone(), theirs);
    *session.lock().unwrap() = Some(Session {
        target: target.clone(),
        id: yes.session_id.clone(),
    });
    node.remember(&peer);
    let mut accepted: Vec<(usize, u64, &str)> = Vec::new();
    for (id, token) in &yes.files {
        if let (Ok(number), Some(size)) = (id.parse(), sizes.get(id)) {
            accepted.push((number, *size, token));
        }
    }
    accepted.sort_unstable();
    let total = accepted.iter().map(|(_, size, _)| size).sum();
    job.progress
        .send_modify(|p| (p.phase, p.total, p.connections) = (Phase::Sending, total, 1));

    let mut failed = Vec::new();
    let work = async {
        let mut line = Some(line);
        for &(number, size, token) in &accepted {
            job.files.current.store(number as u32, Ordering::Relaxed);
            let name = || job.files.offered[number].path.clone();
            let before = job.progress.borrow().bytes;
            let query = [
                ("sessionId", yes.session_id.as_str()),
                ("fileId", &number.to_string()),
                ("token", token),
            ];
            let path = path("upload", &query);
            let problem = Arc::<Mutex<Option<String>>>::default();
            let body = content(job, number, size, problem.clone());
            let mut open = match line.take().filter(|line| !line.requests.is_closed()) {
                Some(line) => line,
                None => Line::open(node, &target).await?,
            };
            let answer = open.post(path, "application/octet-stream", body).await;
            let own = problem.lock().unwrap().take();
            match (answer, own) {
                // The connection ends with half a file. The next one gets a new connection.
                (_, Some(why)) => failed.push((name(), why)),
                (Err(error), None) => {
                    // Somebody who cancels hangs up first and says so a moment later.
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    return Err(error);
                }
                (Ok(answer), None) => match answer.status().as_u16() {
                    200..300 => {
                        // The connection is free again once the answer was read.
                        _ = collect(&mut answer.into_body(), MAX_ANSWER).await;
                        line = Some(open);
                    }
                    403 | 409 => return Err(Error::Cancelled { by_other: true }),
                    status => failed.push((name(), format!("LocalSend could not save it (status {status})"))),
                },
            }
            // Whatever happened to this file, the bar goes on with the next one.
            job.progress.send_modify(|p| p.bytes = before + size);
        }
        Ok(())
    };
    tokio::select! {
        result = work => result?,
        () = stopped.cancelled() => return Err(Error::Cancelled { by_other: true }),
        () = silence(job) => return Err(Error::lost("nothing moves any more")),
    }
    if failed.len() == accepted.len() {
        let why = failed
            .pop()
            .map_or_else(|| "No file was accepted".into(), |(_, why)| why);
        return Err(Error::Local(why));
    }
    let lost = |path: &String| failed.iter().any(|(name, _)| name == path);
    let arrived = accepted
        .iter()
        .filter(|(number, ..)| !lost(&job.files.offered[*number].path));
    Ok(Report {
        files: accepted.len() - failed.len(),
        bytes: arrived.map(|(_, size, _)| size).sum(),
        peer,
        resumed: 0,
        failed,
        time: started.elapsed(),
    })
}

/// Ends when nothing has moved for a long time, except in a pause.
async fn silence(job: &Job) {
    let (mut bytes, mut since) = (0, Instant::now());
    while since.elapsed() < SILENCE {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let now = job.progress.borrow().bytes;
        if now != bytes || *job.held.borrow() {
            (bytes, since) = (now, Instant::now());
        }
    }
}

/// A file or the zip, exactly as long as it was announced. What goes wrong here is written down in `problem`.
fn content(job: &Job, number: usize, size: u64, problem: Arc<Mutex<Option<String>>>) -> Out {
    let files = job.files.clone();
    let body = Out::produce(Some(size), move |mut out| {
        let done = if files.zip {
            let mut exact = Exact {
                out: &mut out,
                left: size,
            };
            zip_stream::write(&files.sources, &mut exact).and_then(|()| exact.end())
        } else {
            copy(&files.sources[number], size, &mut out)
        };
        // The other side has left, which is no problem of this file.
        if let Err(error) = &done
            && error.kind() != ErrorKind::BrokenPipe
        {
            *problem.lock().unwrap() = Some(bf_core::text::reason(error));
        }
        done.and_then(|()| out.finish())
    });
    let progress = job.progress.clone();
    body.paced(job.node.clone(), job.held.clone(), move |bytes| {
        progress.send_modify(|p| p.bytes += bytes as u64);
    })
}

fn copy(source: &Source, size: u64, out: &mut impl Write) -> std::io::Result<()> {
    let file = std::fs::File::open(&source.disk)?;
    crate::outgoing::unchanged(source, &file)?;
    let copied = std::io::copy(&mut (&file).take(size), out)?;
    crate::outgoing::unchanged(source, &file)?;
    if copied == size { Ok(()) } else { Err(changed()) }
}

fn changed() -> IoError {
    IoError::other("The file changed while it was being sent")
}

/// Lets through only as much as was announced.
struct Exact<W> {
    out: W,
    left: u64,
}

impl<W: Write> Write for Exact<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.left = self.left.checked_sub(data.len() as u64).ok_or_else(changed)?;
        self.out.write_all(data)?;
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

impl<W> Exact<W> {
    fn end(self) -> std::io::Result<()> {
        if self.left == 0 { Ok(()) } else { Err(changed()) }
    }
}

/// LocalSend wants to know the size before. So the zip is made once without keeping it.
async fn zip_size(job: &Job) -> Result<u64, Error> {
    struct Count(Arc<AtomicU64>, CancellationToken);
    impl Write for Count {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            if self.1.is_cancelled() {
                return Err(ErrorKind::BrokenPipe.into());
            }
            self.0.fetch_add(data.len() as u64, Ordering::Relaxed);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let (size, files) = (Arc::<AtomicU64>::default(), job.files.clone());
    let mut count = Count(size.clone(), job.cancel.clone());
    let work = tokio::task::spawn_blocking(move || zip_stream::write(&files.sources, &mut count));
    let done = work.await.map_err(Error::lost)?;
    done.map_err(|error| Error::Local(bf_core::text::reason(&error)))?;
    Ok(size.load(Ordering::Relaxed))
}
