//! One connection at a time, for one request after the other. Uploads open several of them.

use crate::Fail;
use crate::address::Base;
use hyper::body::{Body as _, Bytes, Frame, Incoming, SizeHint};
use hyper::client::conn::http1::{SendRequest, handshake};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HOST, USER_AGENT};
use hyper::http::response::Parts;
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use rustls::ClientConfig;
use rustls::pki_types::{CertificateDer, ServerName};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;

/// A connection where nothing moves for this long is dead.
const SILENCE: Duration = Duration::from_secs(60);
const TLS_TIME: Duration = Duration::from_secs(10);
const LARGEST_ANSWER: usize = 64 << 20;

/// What all connections share
#[derive(Clone)]
pub struct Http(Arc<ClientConfig>);

impl Http {
    pub fn new() -> Result<Self, Fail> {
        Self::trusting(Vec::new())
    }

    /// With certificates that the system does not know, for tests.
    pub fn trusting(extra: Vec<CertificateDer<'static>>) -> Result<Self, Fail> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let problem = |e: rustls::Error| Fail::Local(format!("Secure connections do not work here ({e})"));
        let verifier = rustls_platform_verifier::Verifier::new_with_extra_roots(extra, provider.clone());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(problem)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier.map_err(problem)?))
            .with_no_client_auth();
        Ok(Self(Arc::new(config)))
    }

    async fn connect(&self, base: &Base, patience: Duration) -> Result<SendRequest<Body>, Fail> {
        let mut addresses = resolve(base, patience).await?;
        if !base.https {
            addresses.retain(|address| bf_core::net::is_near(address.ip()));
            if addresses.is_empty() {
                let message = "This address leads through the internet without encryption. Use the https:// address";
                return Err(Fail::Local(message.into()));
            }
        }
        Ok(self.open(base, addresses, patience).await?.0)
    }

    /// Also returns the certificate of the other side, if there is one.
    pub(crate) async fn open(
        &self,
        base: &Base,
        addresses: Vec<SocketAddr>,
        patience: Duration,
    ) -> Result<(SendRequest<Body>, Option<CertificateDer<'static>>), Fail> {
        let mut problem = Fail::Lost("no address".into());
        for address in addresses {
            let stream = match timeout(patience, TcpStream::connect(address)).await {
                Ok(Ok(stream)) => stream,
                Ok(Err(error)) => {
                    problem = Fail::lost(error);
                    continue;
                }
                Err(_) => {
                    problem = Fail::Lost("no answer".into());
                    continue;
                }
            };
            stream.set_nodelay(true).map_err(Fail::lost)?;
            if !base.https {
                return Ok((start(TokioIo::new(stream)).await?, None));
            }
            let name = ServerName::try_from(base.name.clone()).map_err(Fail::lost)?;
            let secure = timeout(TLS_TIME, TlsConnector::from(self.0.clone()).connect(name, stream)).await;
            return match secure.map_err(Fail::lost)? {
                Ok(stream) => {
                    let certificates = stream.get_ref().1.peer_certificates();
                    let own = certificates
                        .and_then(|chain| chain.first())
                        .map(|own| own.clone().into_owned());
                    Ok((start(TokioIo::new(stream)).await?, own))
                }
                Err(error) if is_bad_certificate(&error) => Err(Fail::Certificate(format!(
                    "The certificate of {} is not valid, so this may not be the right server",
                    base.name
                ))),
                Err(error) => Err(Fail::lost(error)),
            };
        }
        Err(problem)
    }
}

pub(crate) async fn resolve(base: &Base, patience: Duration) -> Result<Vec<SocketAddr>, Fail> {
    let found = timeout(patience, tokio::net::lookup_host((base.name.as_str(), base.port)));
    Ok(found.await.map_err(Fail::lost)?.map_err(Fail::lost)?.collect())
}

fn is_bad_certificate(error: &std::io::Error) -> bool {
    let inner = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>());
    matches!(inner, Some(rustls::Error::InvalidCertificate(_)))
}

async fn start<S>(stream: TokioIo<S>) -> Result<SendRequest<Body>, Fail>
where
    TokioIo<S>: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
{
    let (sender, connection) = handshake(stream).await.map_err(Fail::lost)?;
    // Ends together with the sender.
    tokio::spawn(connection);
    Ok(sender)
}

/// Hears how many bytes went out.
pub(crate) type Count = Box<dyn Fn(u64) + Send + Sync>;

/// How far a body got, to notice a dead connection and to show the progress
pub(crate) struct Pulse {
    pub sent: AtomicU64,
    moved: Mutex<Instant>,
}

impl Default for Pulse {
    fn default() -> Self {
        Self {
            sent: AtomicU64::new(0),
            moved: Mutex::new(Instant::now()),
        }
    }
}

impl Pulse {
    pub fn reset(&self) {
        self.sent.store(0, Ordering::Relaxed);
        *self.moved.lock().unwrap() = Instant::now();
    }

    pub fn add(&self, bytes: u64) {
        self.sent.fetch_add(bytes, Ordering::Relaxed);
        *self.moved.lock().unwrap() = Instant::now();
    }

    async fn stopped(&self) {
        loop {
            let quiet = self.moved.lock().unwrap().elapsed();
            if quiet >= SILENCE {
                return;
            }
            tokio::time::sleep(SILENCE - quiet).await;
        }
    }
}

pub(crate) enum Body {
    Empty,
    Whole(Bytes),
    /// Pieces, how many bytes are left, and where to count them
    Pieces(mpsc::Receiver<Bytes>, u64, Count),
}

impl hyper::body::Body for Body {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<std::io::Result<Frame<Bytes>>>> {
        match &mut *self {
            Self::Empty => Poll::Ready(None),
            Self::Whole(_) => match std::mem::replace(&mut *self, Self::Empty) {
                Self::Whole(bytes) => Poll::Ready(Some(Ok(Frame::data(bytes)))),
                _ => Poll::Ready(None),
            },
            Self::Pieces(_, 0, _) => Poll::Ready(None),
            Self::Pieces(pieces, left, count) => pieces.poll_recv(cx).map(|piece| {
                let Some(piece) = piece else {
                    return Some(Err(std::io::Error::other("the file ended early")));
                };
                *left = left.saturating_sub(piece.len() as u64);
                count(piece.len() as u64);
                Some(Ok(Frame::data(piece)))
            }),
        }
    }

    fn is_end_stream(&self) -> bool {
        matches!(self, Self::Empty | Self::Pieces(_, 0, _))
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(match self {
            Self::Empty => 0,
            Self::Whole(bytes) => bytes.len() as u64,
            Self::Pieces(_, left, _) => *left,
        })
    }
}

pub(crate) struct Answer {
    /// The header `Part-Hash`
    pub hash: Option<String>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, Fail> {
        serde_json::from_slice(&self.body)
            .map_err(|_| Fail::Local("The answer of the server cannot be read. Both need the same version".into()))
    }
}

/// A connection that is opened when it is needed
pub struct Line {
    http: Http,
    pub(crate) base: Base,
    /// How long opening it may take
    pub(crate) patience: Duration,
    open: Option<SendRequest<Body>>,
}

impl Line {
    pub(crate) fn new(http: Http, base: Base) -> Self {
        Self {
            http,
            base,
            patience: Duration::from_secs(8),
            open: None,
        }
    }

    /// Small questions. `wait` is how long the server may think about them.
    pub(crate) async fn ask(
        &mut self,
        method: Method,
        path: &str,
        token: Option<&str>,
        json: Option<&serde_json::Value>,
        wait: Duration,
    ) -> Result<Answer, Fail> {
        let used = self.open.is_some();
        let body = || json.map_or(Body::Empty, |json| Body::Whole(json.to_string().into()));
        let request = |body| self::request(&self.base, &method, path, token, json.is_some(), None, body);
        let first = request(body())?;
        let again = request(body())?;
        match timeout(wait, self.send(first)).await {
            Ok(Err(Fail::Lost(_))) if used => {}
            Ok(result) => return result,
            Err(_) => return self.give_up(Fail::Lost("no answer".into())),
        }
        // The server closes connections that nobody uses. A new one shows whether it is really gone.
        match timeout(wait, self.send(again)).await {
            Ok(result) => result,
            Err(_) => self.give_up(Fail::Lost("no answer".into())),
        }
    }

    /// One part of a file. It may take as long as it wants while something moves.
    pub(crate) async fn put(
        &mut self,
        path: &str,
        token: &str,
        hash: &str,
        body: Body,
        pulse: &Pulse,
    ) -> Result<Answer, Fail> {
        let request = request(&self.base, &Method::PUT, path, Some(token), false, Some(hash), body)?;
        let result = tokio::select! {
            result = self.send(request) => Some(result),
            () = pulse.stopped() => None,
        };
        result.unwrap_or_else(|| self.give_up(Fail::Lost("nothing moves any more".into())))
    }

    fn give_up<T>(&mut self, fail: Fail) -> Result<T, Fail> {
        self.open = None;
        Err(fail)
    }

    async fn send(&mut self, request: Request<Body>) -> Result<Answer, Fail> {
        let result = self.try_send(request).await;
        if matches!(result, Err(Fail::Lost(_))) {
            self.open = None;
        }
        result
    }

    async fn try_send(&mut self, request: Request<Body>) -> Result<Answer, Fail> {
        if self.open.as_ref().is_some_and(SendRequest::is_closed) {
            self.open = None;
        }
        let sender = match &mut self.open {
            Some(sender) => sender,
            empty => empty.insert(self.http.connect(&self.base, self.patience).await?),
        };
        sender.ready().await.map_err(Fail::lost)?;
        let answer = sender.send_request(request).await.map_err(Fail::lost)?;
        let (head, body) = read(answer, LARGEST_ANSWER).await?;
        if head.status.is_success() {
            let hash = head.headers.get("part-hash").and_then(|hash| hash.to_str().ok());
            return Ok(Answer {
                hash: hash.map(str::to_owned),
                body,
            });
        }
        Err(refusal(head.status.as_u16(), &body))
    }
}

pub(crate) async fn read(answer: Response<Incoming>, most: usize) -> Result<(Parts, Vec<u8>), Fail> {
    let (head, mut stream) = answer.into_parts();
    let mut body = Vec::new();
    loop {
        let next = std::future::poll_fn(|cx| Pin::new(&mut stream).poll_frame(cx));
        match timeout(SILENCE, next).await.map_err(Fail::lost)? {
            Some(frame) => {
                if let Ok(data) = frame.map_err(Fail::lost)?.into_data() {
                    body.extend_from_slice(&data);
                }
            }
            None => return Ok((head, body)),
        }
        if body.len() > most {
            return Err(Fail::Local("The answer of the server is too long".into()));
        }
    }
}

fn request(
    base: &Base,
    method: &Method,
    path: &str,
    token: Option<&str>,
    json: bool,
    hash: Option<&str>,
    body: Body,
) -> Result<Request<Body>, Fail> {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("/api/v1{path}"))
        .header(HOST, &base.host)
        .header(USER_AGENT, concat!("Bulkferry/", env!("CARGO_PKG_VERSION")));
    if let Some(token) = token {
        request = request.header(AUTHORIZATION, format!("Bearer {token}"));
    }
    if json {
        request = request.header(CONTENT_TYPE, "application/json");
    }
    if let Some(hash) = hash {
        request = request.header("part-hash", hash);
    }
    request.body(body).map_err(|e| Fail::Local(e.to_string()))
}

/// Something between here and the server can answer too, and does not speak our language.
fn refusal(status: u16, body: &[u8]) -> Fail {
    let answer: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let error = &answer["error"];
    match (error["code"].as_str(), error["message"].as_str()) {
        (Some(code), Some(message)) => Fail::Refused {
            status,
            code: code.into(),
            message: message.into(),
        },
        _ if status >= 500 => Fail::Lost(format!("status {status}")),
        _ => Fail::Refused {
            status,
            code: "unknown".into(),
            message: format!("This is not a Bulkferry Server, or something blocks the way to it (status {status})"),
        },
    }
}
