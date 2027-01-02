//! Phones with LocalSend. The phone here is written from the description of the protocol and shares no code with
//! `src/localsend`, so a mistake there cannot hide in both.

mod common;

use bf_core::devices::{DeviceId, Trust};
use bf_core::history::Direction;
use bf_lan::{Answer, Error, Event, Listen, Target, What};
use common::*;
use hyper::body::{Bytes, Frame, Incoming, SizeHint};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

const MB: usize = 1 << 20;

/// Accepts every certificate, as the app does.
#[derive(Debug)]
struct Anybody(Arc<rustls::crypto::CryptoProvider>);

macro_rules! checks {
    () => {
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            unreachable!("nobody here speaks TLS 1.2")
        }
        fn verify_tls13_signature(
            &self,
            message: &[u8],
            certificate: &CertificateDer<'_>,
            signature: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            let algorithms = &self.0.signature_verification_algorithms;
            rustls::crypto::verify_tls13_signature(message, certificate, signature, algorithms)
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    };
}

impl rustls::client::danger::ServerCertVerifier for Anybody {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    checks!();
}

impl rustls::server::danger::ClientCertVerifier for Anybody {
    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        Ok(rustls::server::danger::ClientCertVerified::assertion())
    }
    checks!();
}

struct Whole(Option<Bytes>);

impl hyper::body::Body for Whole {
    type Data = Bytes;
    type Error = std::convert::Infallible;
    fn poll_frame(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        Poll::Ready(
            self.0
                .take()
                .filter(|bytes| !bytes.is_empty())
                .map(|bytes| Ok(Frame::data(bytes))),
        )
    }
    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.0.as_ref().map_or(0, |bytes| bytes.len() as u64))
    }
}

async fn read(body: &mut Incoming) -> Result<Vec<u8>, hyper::Error> {
    let mut all = Vec::new();
    while let Some(frame) =
        std::future::poll_fn(|context| hyper::body::Body::poll_frame(Pin::new(&mut *body), context)).await
    {
        if let Ok(data) = frame?.into_data() {
            all.extend_from_slice(&data);
        }
    }
    Ok(all)
}

/// How the person with the phone answers
#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Yes,
    /// Takes everything except this file.
    Without(&'static str),
    No,
    Pin,
    /// Takes the files and cancels after the first one.
    Regrets,
    /// The disk is full.
    Full,
}

struct Phone {
    certificate: CertificateDer<'static>,
    key: Vec<u8>,
    address: SocketAddr,
    mood: Mutex<Mood>,
    got: Mutex<BTreeMap<String, Vec<u8>>>,
    offered: Mutex<Value>,
    computer: Mutex<Value>,
    cancelled: Notify,
}

impl Phone {
    async fn new() -> Arc<Self> {
        // The real app has an RSA key.
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_RSA_SHA256).unwrap();
        let mut params = rcgen::CertificateParams::new(Vec::new()).unwrap();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "LocalSend User");
        let listener = TcpListener::bind((HERE, 0)).await.unwrap();
        let phone = Arc::new(Self {
            certificate: params.self_signed(&key).unwrap().der().clone(),
            key: key.serialize_der(),
            address: listener.local_addr().unwrap(),
            mood: Mutex::new(Mood::Yes),
            got: Mutex::default(),
            offered: Mutex::default(),
            computer: Mutex::default(),
            cancelled: Notify::new(),
        });
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_client_cert_verifier(Arc::new(Anybody(provider)))
            .with_single_cert(
                vec![phone.certificate.clone()],
                PrivatePkcs8KeyDer::from(phone.key.clone()).into(),
            )
            .unwrap();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let this = phone.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (acceptor, phone) = (acceptor.clone(), this.clone());
                tokio::spawn(async move {
                    let Ok(stream) = acceptor.accept(socket).await else {
                        return;
                    };
                    let service = hyper::service::service_fn(move |request| {
                        let phone = phone.clone();
                        async move { Ok::<_, std::convert::Infallible>(phone.answer(request).await) }
                    });
                    _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        phone
    }

    fn id(&self) -> DeviceId {
        let digest = aws_digest(&self.certificate);
        DeviceId(digest)
    }

    fn target(&self) -> Target {
        Target {
            addresses: vec![self.address],
            id: Some(self.id().to_string()),
            localsend: true,
        }
    }

    fn info(&self) -> Value {
        json!({
            "alias": "Clever Mango", "version": "2.1", "deviceModel": "iPhone", "deviceType": "mobile",
            "fingerprint": self.id().to_string().to_uppercase(), "port": self.address.port(), "protocol": "https",
            "download": false,
        })
    }

    async fn answer(&self, mut request: Request<Incoming>) -> Response<Whole> {
        let answer = |status: u16, value: Value| {
            let mut answer = Response::new(Whole(Some(value.to_string().into())));
            *answer.status_mut() = StatusCode::from_u16(status).unwrap();
            answer
        };
        let path = request.uri().to_string();
        let mood = *self.mood.lock().unwrap();
        match path.split('?').next().unwrap() {
            "/api/localsend/v2/register" => {
                let body = read(request.body_mut()).await.unwrap();
                *self.computer.lock().unwrap() = serde_json::from_slice(&body).unwrap();
                answer(200, self.info())
            }
            "/api/localsend/v2/prepare-upload" => {
                let body = read(request.body_mut()).await.unwrap();
                let wish: Value = serde_json::from_slice(&body).unwrap();
                *self.offered.lock().unwrap() = wish.clone();
                let files = wish["files"].as_object().unwrap();
                match mood {
                    Mood::No => return answer(403, json!({"message": "Rejected"})),
                    Mood::Pin => return answer(401, json!({"message": "PIN required"})),
                    _ if files.values().any(|file| file["preview"].is_string()) => return answer(204, json!("")),
                    _ => {}
                }
                let wanted = |file: &Value| !matches!(mood, Mood::Without(name) if file["fileName"] == name);
                let tokens = files
                    .iter()
                    .filter(|(_, file)| wanted(file))
                    .map(|(id, _)| (id.clone(), json!(format!("t&{id}"))));
                answer(
                    200,
                    json!({"sessionId": "a/b c", "files": tokens.collect::<serde_json::Map<_, _>>()}),
                )
            }
            "/api/localsend/v2/upload" => {
                let id = path
                    .split("fileId=")
                    .nth(1)
                    .unwrap()
                    .split('&')
                    .next()
                    .unwrap()
                    .to_owned();
                assert!(
                    path.contains("sessionId=a%2Fb%20c") && path.contains(&format!("token=t%26{id}")),
                    "{path}"
                );
                let Ok(body) = read(request.body_mut()).await else {
                    return answer(500, json!(""));
                };
                let name = self.offered.lock().unwrap()["files"][&id]["fileName"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                self.got.lock().unwrap().insert(name, body);
                match mood {
                    Mood::Full => answer(500, json!({"message": "full"})),
                    Mood::Regrets => {
                        let port = self.computer.lock().unwrap()["port"].as_u64().unwrap() as u16;
                        self.call(port, "cancel?sessionId=a%2Fb%20c", json!(""), true).await;
                        answer(200, json!(""))
                    }
                    _ => answer(200, json!("")),
                }
            }
            "/api/localsend/v2/cancel" => {
                self.cancelled.notify_one();
                answer(200, json!(""))
            }
            _ => answer(404, json!("")),
        }
    }

    async fn stream(&self, port: u16, shows: bool) -> tokio_rustls::client::TlsStream<TcpStream> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Anybody(provider)));
        let config = if shows {
            let key = PrivatePkcs8KeyDer::from(self.key.clone()).into();
            config
                .with_client_auth_cert(vec![self.certificate.clone()], key)
                .unwrap()
        } else {
            config.with_no_client_auth()
        };
        let socket = TcpStream::connect((HERE, port)).await.unwrap();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        connector.connect(ServerName::from(HERE), socket).await.unwrap()
    }

    async fn line(&self, port: u16, shows: bool) -> (hyper::client::conn::http1::SendRequest<Whole>, DeviceId) {
        let stream = self.stream(port, shows).await;
        let id = DeviceId(aws_digest(&stream.get_ref().1.peer_certificates().unwrap()[0]));
        let (send, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .unwrap();
        tokio::spawn(connection);
        (send, id)
    }

    async fn raw(&self, port: u16, path: &str, body: Vec<u8>, shows: bool) -> (u16, Value) {
        let (mut line, _) = self.line(port, shows).await;
        let request = Request::post(format!("/api/localsend/v2/{path}")).header("host", "phone");
        let mut answer = line
            .send_request(request.body(Whole(Some(body.into()))).unwrap())
            .await
            .unwrap();
        let body = read(answer.body_mut()).await.unwrap();
        (
            answer.status().as_u16(),
            serde_json::from_slice(&body).unwrap_or_default(),
        )
    }

    async fn call(&self, port: u16, path: &str, body: Value, shows: bool) -> (u16, Value) {
        self.raw(port, path, body.to_string().into_bytes(), shows).await
    }

    /// Asks without waiting for the answer.
    fn ask(self: &Arc<Self>, port: u16, list: Vec<u8>, shows: bool) -> tokio::task::JoinHandle<(u16, Value)> {
        let phone = self.clone();
        tokio::spawn(async move { phone.raw(port, "prepare-upload", list, shows).await })
    }

    /// Begins to send a list and then says nothing more. `size` is how long the list will be, if the phone tells it.
    async fn fall_asleep(&self, port: u16, size: Option<usize>) -> tokio_rustls::client::TlsStream<TcpStream> {
        let mut stream = self.stream(port, true).await;
        let (size, start) = match size {
            Some(size) => (format!("content-length: {size}"), "{"),
            None => ("transfer-encoding: chunked".into(), "1\r\n{\r\n"),
        };
        let head = format!("POST /api/localsend/v2/prepare-upload HTTP/1.1\r\nhost: phone\r\n{size}\r\n\r\n{start}");
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        stream
    }

    fn wish(&self, files: &[(&str, &[u8])]) -> Value {
        let files = files.iter().map(|(name, data)| {
            let file = json!({"id": name, "fileName": name, "size": data.len(), "fileType": "image/jpeg",
                "metadata": {"modified": "2026-01-02T03:04:05Z"}});
            ((*name).to_owned(), file)
        });
        json!({"info": self.info(), "files": files.collect::<serde_json::Map<_, _>>()})
    }
}

fn aws_digest(bytes: &[u8]) -> [u8; 32] {
    let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256;
    let hash = suite.tls13().unwrap().common.hash_provider.hash(bytes);
    hash.as_ref().try_into().unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The upload of a file that the computer has a token for
fn upload(yes: &Value, id: &str) -> String {
    let (session, token) = (yes["sessionId"].as_str().unwrap(), yes["files"][id].as_str().unwrap());
    format!(
        "upload?sessionId={session}&fileId={}&token={token}",
        id.replace(' ', "%20").replace('/', "%2F")
    )
}

async fn setup() -> (tempfile::TempDir, Device, Arc<Phone>, u16) {
    let dir = tempfile::tempdir().unwrap();
    let computer = Device::start(&dir.path().join("computer"), "Alex", 0).await;
    for _ in 0..20 {
        let port = std::net::TcpListener::bind((HERE, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        // Another test can take it at this moment.
        if computer.node.localsend(Listen::Only(HERE), port, false).await.is_ok() {
            return (dir, computer, Phone::new().await, port);
        }
    }
    panic!("no free port");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_from_a_phone_arrive() {
    let (_dir, mut computer, phone, port) = setup().await;
    let big = vec![7; 2 * MB + 5];
    let files: [(&str, &[u8]); 4] = [
        ("Trip/a b.jpg", &big),
        ("Trip/empty.txt", b""),
        ("no.jpg", b"no"),
        ("z:1.jpg", b"z"),
    ];
    let ask = {
        let (phone, wish) = (phone.clone(), phone.wish(&files));
        tokio::spawn(async move { phone.call(port, "prepare-upload", wish, true).await })
    };
    let offer = computer.offer().await;
    assert_eq!(
        (offer.peer.name.as_str(), offer.peer.os.as_str()),
        ("Clever Mango", "Phone with LocalSend")
    );
    assert_eq!(
        (offer.peer.id, offer.peer.standing.known, offer.total),
        (phone.id(), false, big.len() as u64 + 3)
    );
    let shown: Vec<_> = offer.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(shown, ["Trip/a b.jpg", "Trip/empty.txt", "no.jpg", "z_1.jpg"]);
    assert!(
        list(&computer.downloads()).is_empty(),
        "nothing is written before the answer"
    );
    let answer = Answer::Accept {
        files: Some(vec![0, 1, 3]),
        folder: None,
        replace: false,
    };
    _ = offer.answer.send(answer);
    let (status, yes) = ask.await.unwrap();
    assert_eq!((status, yes["files"].as_object().unwrap().len()), (200, 3), "{yes}");

    // Nobody else can use the session, and no other file fits in.
    let good = upload(&yes, "Trip/a b.jpg");
    let stranger = Phone::new().await;
    assert_eq!(stranger.raw(port, &good, big.clone(), true).await.0, 403);
    assert_eq!(phone.raw(port, &good, big.clone(), false).await.0, 403);
    assert_eq!(
        phone
            .raw(port, &good.replace("token=", "token=0"), big.clone(), true)
            .await
            .0,
        403
    );
    assert_eq!(phone.raw(port, &good, vec![7; 2 * MB + 6], true).await.0, 413);

    // Two at the same time
    let (one, two) = (upload(&yes, "z:1.jpg"), upload(&yes, "Trip/empty.txt"));
    let (a, b) = tokio::join!(
        phone.raw(port, &good, big.clone(), true),
        phone.raw(port, &one, b"z".into(), true)
    );
    assert_eq!((a.0, b.0), (200, 200));
    assert_eq!(phone.raw(port, &two, vec![], true).await.0, 200);
    let received = computer.received().await;
    assert_eq!(
        (received.files, received.failed.len(), received.bytes),
        (3, 0, big.len() as u64 + 1)
    );
    let folder = computer.downloads();
    assert_eq!(std::fs::read(folder.join("Trip/a b.jpg")).unwrap(), big);
    assert_eq!(std::fs::read(folder.join("z_1.jpg")).unwrap(), b"z");
    assert_eq!(list(&folder).len(), 4, "a folder and three files");
    let time = std::fs::metadata(folder.join("z_1.jpg")).unwrap().modified().unwrap();
    assert_eq!(
        bf_core::write_time(bf_core::to_ms(time)).unwrap(),
        "2026-01-02T03:04:05Z"
    );
    assert_eq!(
        phone.raw(port, &one, b"z".into(), true).await.0,
        403,
        "the session is over"
    );

    // The phone is known now, and can be trusted like any other device.
    let trusted = computer
        .node
        .devices(|devices| devices.set_trust(phone.id(), Trust::Trusted));
    assert!(trusted.unwrap());
    let (status, yes) = phone
        .call(port, "prepare-upload", phone.wish(&[("c.jpg", b"c")]), true)
        .await;
    assert_eq!(status, 200, "without a question");
    assert_eq!(phone.raw(port, &upload(&yes, "c.jpg"), b"c".into(), true).await.0, 200);
    computer.received().await;

    // Whoever does not show the certificate is somebody new, whatever they say.
    let ask = {
        let phone = phone.clone();
        tokio::spawn(async move {
            phone
                .call(port, "prepare-upload", phone.wish(&[("d.jpg", b"d")]), false)
                .await
        })
    };
    let offer = computer.offer().await;
    assert!(!offer.peer.standing.known && offer.peer.standing.name_taken && offer.peer.id != phone.id());
    yes_and_send(offer, ask, &phone, port).await;
    computer.received().await;
    assert_eq!(
        computer.node.devices(|devices| devices.iter().count()),
        1,
        "nobody can remember that one"
    );

    computer
        .node
        .devices(|devices| devices.set_trust(phone.id(), Trust::Blocked))
        .unwrap();
    assert_eq!(
        phone
            .call(port, "prepare-upload", phone.wish(&[("c.jpg", b"c")]), true)
            .await
            .0,
        403
    );
}

async fn yes_and_send(offer: bf_lan::Offered, ask: tokio::task::JoinHandle<(u16, Value)>, phone: &Phone, port: u16) {
    yes(offer);
    let (status, answer) = ask.await.unwrap();
    assert_eq!(status, 200);
    assert_eq!(
        phone.raw(port, &upload(&answer, "d.jpg"), b"d".into(), false).await.0,
        200
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_can_change_its_mind() {
    let (_dir, mut computer, phone, port) = setup().await;
    // It hangs up while the question is open.
    let ask = {
        let phone = phone.clone();
        tokio::spawn(async move {
            phone
                .call(port, "prepare-upload", phone.wish(&[("a.jpg", b"a")]), true)
                .await
        })
    };
    let offer = computer.offer().await;
    ask.abort();
    drop(ask);
    let gone = loop {
        if let Event::OfferGone { transfer } = computer.event().await {
            break transfer;
        }
    };
    assert_eq!(gone, offer.transfer);

    // It cancels in the middle.
    let start = |names: &'static [(&'static str, &'static [u8])]| {
        let phone = phone.clone();
        tokio::spawn(async move { phone.call(port, "prepare-upload", phone.wish(names), true).await })
    };
    let ask = start(&[("a.jpg", b"a"), ("b.jpg", b"b")]);
    yes(computer.offer().await);
    let answer = ask.await.unwrap().1;
    assert_eq!(
        phone.raw(port, &upload(&answer, "a.jpg"), b"a".into(), true).await.0,
        200
    );
    let session = answer["sessionId"].as_str().unwrap();
    assert_eq!(
        phone
            .call(port, &format!("cancel?sessionId={session}"), json!(""), true)
            .await
            .0,
        200
    );
    assert!(computer.failure().await.contains("cancelled"));
    let left = list(&computer.downloads());
    assert!(left.len() == 1 && left[0].starts_with("a.jpg"), "{left:?}");

    // The person here cancels, and the phone hears about it.
    let ask = start(&[("c.jpg", b"c")]);
    yes(computer.offer().await);
    let answer = ask.await.unwrap().1;
    loop {
        if let Event::Started { cancel, .. } = computer.event().await {
            cancel.cancel();
            break;
        }
    }
    tokio::time::timeout(Duration::from_secs(10), phone.cancelled.notified())
        .await
        .unwrap();
    assert_eq!(
        phone.raw(port, &upload(&answer, "c.jpg"), b"c".into(), true).await.0,
        403
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_requests_do_no_harm() {
    let (_dir, mut computer, phone, port) = setup().await;
    for name in ["../evil", "/etc/passwd", "a//b", "a/../../b", "", "."] {
        let (status, _) = phone
            .call(port, "prepare-upload", phone.wish(&[(name, b"x")]), true)
            .await;
        assert_eq!(status, 400, "{name:?}");
    }
    let mut lies = phone.wish(&[("a", b"x")]);
    lies["info"]["fingerprint"] = json!("AB".repeat(32));
    assert_eq!(phone.call(port, "prepare-upload", lies, true).await.0, 403);
    assert_eq!(phone.call(port, "prepare-upload", phone.wish(&[]), true).await.0, 400);
    assert_eq!(phone.raw(port, "prepare-upload", b"{".into(), true).await.0, 400);
    assert_eq!(phone.raw(port, "register", b"{".into(), true).await.0, 400);
    for path in [
        "upload",
        "upload?sessionId=%&fileId=&token=",
        "cancel",
        "cancel?sessionId=x",
        "nothing",
    ] {
        assert!(
            [200, 403, 404].contains(&phone.call(port, path, json!(""), true).await.0),
            "{path}"
        );
    }

    // More than anybody needs, and lists that never end. A long one still gets its turn.
    let endless = vec![b' '; 17 * MB];
    assert_eq!(phone.raw(port, "prepare-upload", endless, true).await.0, 413);
    let mut long = phone.wish(&[("long.jpg", b"good")]);
    long["files"]["long.jpg"]["preview"] = json!("x".repeat(3 * MB));
    let ask = {
        let phone = phone.clone();
        tokio::spawn(async move { phone.call(port, "prepare-upload", long, true).await })
    };
    _ = computer.offer().await.answer.send(Answer::Decline);
    assert_eq!(ask.await.unwrap().0, 403);

    // A damaged file is not kept.
    let mut wish = phone.wish(&[("a.jpg", b"good"), ("b.jpg", b"good")]);
    wish["files"]["a.jpg"]["sha256"] = json!(hex(&aws_digest(b"good")));
    wish["files"]["b.jpg"]["sha256"] = json!(hex(&aws_digest(b"good")));
    let ask = {
        let phone = phone.clone();
        tokio::spawn(async move { phone.call(port, "prepare-upload", wish, true).await })
    };
    yes(computer.offer().await);
    let answer = ask.await.unwrap().1;
    assert_eq!(
        phone.raw(port, &upload(&answer, "a.jpg"), b"good".into(), true).await.0,
        200
    );
    assert_eq!(
        phone.raw(port, &upload(&answer, "b.jpg"), b"evil".into(), true).await.0,
        422
    );
    let received = computer.received().await;
    assert_eq!((received.files, received.failed.len()), (1, 1));
    assert_eq!(list(&computer.downloads()).len(), 1);
}

async fn phones(count: usize) -> Vec<Arc<Phone>> {
    let mut all = Vec::new();
    for _ in 0..count {
        all.push(Phone::new().await);
    }
    all
}

/// Fills a list with spaces, which mean nothing there.
fn stretch(list: &Value, size: usize) -> Vec<u8> {
    let mut list = list.to_string().into_bytes();
    assert!(list.len() <= size);
    list.resize(size, b' ');
    list
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_up_to_the_limit_arrive_and_longer_ones_do_not() {
    let (_dir, mut computer, phone, port) = setup().await;
    let small = phone.wish(&[("a.jpg", b"a")]);
    let ask = phone.ask(port, stretch(&small, 16 * MB), true);
    _ = computer.offer().await.answer.send(Answer::Decline);
    assert_eq!(ask.await.unwrap().0, 403, "the person said no");
    let (status, _) = phone
        .raw(port, "prepare-upload", stretch(&small, 16 * MB + 1), true)
        .await;
    assert_eq!(status, 413);

    let many = |count: usize| {
        let files = (0..count).map(|i| {
            (
                i.to_string(),
                json!({"id": i.to_string(), "fileName": format!("{i}.jpg"), "size": 1}),
            )
        });
        json!({"info": phone.info(), "files": files.collect::<serde_json::Map<_, _>>()})
            .to_string()
            .into_bytes()
    };
    let ask = phone.ask(port, many(100_000), true);
    let offer = computer.offer().await;
    assert_eq!((offer.files.len(), offer.total), (100_000, 100_000));
    _ = offer.answer.send(Answer::Decline);
    assert_eq!(ask.await.unwrap().0, 403);
    let (status, words) = phone.raw(port, "prepare-upload", many(100_001), true).await;
    assert_eq!((status, &words["message"]), (400, &json!("No files, or too many")));

    // Saying hello needs far less.
    let hello = phone.info();
    assert_eq!(
        phone.raw(port, "register", stretch(&hello, 64 << 10), true).await.0,
        200
    );
    let (status, _) = phone.raw(port, "register", stretch(&hello, (64 << 10) + 1), true).await;
    assert_eq!(status, 400);
    assert!(list(&computer.downloads()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn phones_that_fall_asleep_do_not_block_others() {
    let (_dir, mut computer, phone, port) = setup().await;
    // Only three long lists are read at the same time. One of these phones does not say how long its list is.
    let mut asleep = Vec::new();
    for size in [Some(3 * MB), Some(16 * MB), None] {
        asleep.push(phone.fall_asleep(port, size).await);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let short = phone.wish(&[("short.jpg", b"a")]);
    let ask = phone.ask(port, short.to_string().into(), true);
    let asked = tokio::time::timeout(Duration::from_secs(5), computer.offer()).await;
    _ = asked.expect("a short list does not wait").answer.send(Answer::Decline);
    assert_eq!(ask.await.unwrap().0, 403);

    let ask = phone.ask(port, stretch(&phone.wish(&[("long.jpg", b"a")]), 3 * MB), true);
    let early = tokio::time::timeout(Duration::from_secs(1), computer.offer()).await;
    assert!(early.is_err(), "a fourth long list waits");
    drop(asleep);
    let asked = tokio::time::timeout(Duration::from_secs(10), computer.offer()).await;
    let offer = asked.expect("the place of a phone that is gone is free again");
    assert_eq!(offer.files[0].path, "long.jpg");
    _ = offer.answer.send(Answer::Decline);
    assert_eq!(ask.await.unwrap().0, 403);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_that_never_ends_is_given_up() {
    let (_dir, _computer, phone, port) = setup().await;
    let start = std::time::Instant::now();
    let mut asleep = phone.fall_asleep(port, Some(3 * MB)).await;
    let mut answer = [0; 12];
    let read = tokio::time::timeout(Duration::from_secs(45), asleep.read_exact(&mut answer)).await;
    read.expect("it keeps its place for ever").unwrap();
    assert_eq!(&answer, b"HTTP/1.1 413");
    assert!(
        start.elapsed() >= Duration::from_secs(30),
        "slow networks get their time"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn phones_cannot_flood_the_owner_with_questions() {
    let (_dir, mut computer, _, port) = setup().await;
    let all = phones(8).await;
    let list = |phone: &Phone| phone.wish(&[("a.jpg", b"a")]).to_string().into_bytes();
    let busy = |answer: (u16, Value)| (answer.0, answer.1["message"] == "Too many open offers") == (409, true);
    // Questions that nobody answers end by themselves, here after four seconds.
    let mut open = Vec::new();
    for phone in &all[..6] {
        for _ in 0..3 {
            open.push(phone.ask(port, list(phone), true));
            std::mem::forget(computer.offer().await);
        }
        assert!(busy(phone.raw(port, "prepare-upload", list(phone), true).await));
    }
    // Two more, and the screen is full for everybody.
    for _ in 0..2 {
        open.push(all[6].ask(port, list(&all[6]), true));
        std::mem::forget(computer.offer().await);
    }
    assert!(busy(all[6].raw(port, "prepare-upload", list(&all[6]), true).await));
    assert!(busy(all[7].raw(port, "prepare-upload", list(&all[7]), true).await));
    for ask in open {
        assert_eq!(ask.await.unwrap().0, 403);
    }

    // Without a certificate, the address counts. Another name is no way around it.
    let mut open = Vec::new();
    for phone in &all[..3] {
        open.push(phone.ask(port, list(phone), false));
        std::mem::forget(computer.offer().await);
    }
    assert!(busy(all[3].raw(port, "prepare-upload", list(&all[3]), false).await));
    let ask = all[3].ask(port, list(&all[3]), true);
    _ = computer.offer().await.answer.send(Answer::Decline);
    assert_eq!(ask.await.unwrap().0, 403, "whoever shows a certificate is not affected");
    for ask in open {
        ask.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn phones_cannot_flood_the_owner_with_texts() {
    let (_dir, mut computer, _, port) = setup().await;
    let all = phones(4).await;
    let text = |phone: &Phone| {
        let mut wish = phone.wish(&[("x.txt", b"buy")]);
        wish["files"]["x.txt"]["fileType"] = json!("text/plain");
        wish["files"]["x.txt"]["preview"] = json!("buy");
        wish
    };
    let send = async |phone: &Phone, shows| phone.call(port, "prepare-upload", text(phone), shows).await.0;
    for phone in &all[..2] {
        for _ in 0..10 {
            assert_eq!(send(phone, true).await, 204);
        }
        assert_eq!(send(phone, true).await, 429);
    }
    // Without a certificate, two phones at one address are one.
    for i in 0..10 {
        assert_eq!(send(&all[i % 2], false).await, 204);
    }
    assert_eq!(send(&all[2], false).await, 429);
    // That was enough for one minute, whoever asks.
    assert_eq!(send(&all[3], true).await, 429);
    let mut shown = 0;
    while let Ok(event) = computer.events.try_recv() {
        shown += usize::from(matches!(event, Event::Text { .. }));
    }
    assert_eq!(shown, 30);
}

#[tokio::test(flavor = "multi_thread")]
async fn texts_go_both_ways() {
    let (_dir, mut computer, phone, port) = setup().await;
    let mut wish = phone.wish(&[("x.txt", "grüße".as_bytes())]);
    wish["files"]["x.txt"]["fileType"] = json!("text/plain");
    wish["files"]["x.txt"]["preview"] = json!("grüße");
    assert_eq!(phone.call(port, "prepare-upload", wish, true).await.0, 204);
    let Event::Text { peer, body } = computer.event().await else {
        panic!("not a text");
    };
    assert_eq!((peer.name.as_str(), body.as_str()), ("Clever Mango", "grüße"));

    finish(computer.node.send(phone.target(), What::Text("hello".into()), vec![]))
        .await
        .unwrap();
    let offered = phone.offered.lock().unwrap().clone();
    assert_eq!(offered["files"]["0"]["preview"], "hello");
    assert_eq!(offered["files"]["0"]["fileType"], "text/plain");
    assert_eq!(offered["info"]["alias"], "Alex", "over TLS, the name is no secret");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_reach_a_phone() {
    let (dir, computer, phone, port) = setup().await;
    let from = dir.path().join("from");
    let paths = [
        write(&from, "Trip/a.jpg", 3 * MB + 1),
        write(&from, "Trip/no.txt", 10),
        write(&from, "ü.pdf", 0),
    ];
    std::fs::create_dir_all(from.join("Trip/nothing")).unwrap();
    let all = || files(&[from.join("Trip"), paths[2].clone()]);
    let send = |what| finish(computer.node.send(phone.target(), what, vec![]));

    *phone.mood.lock().unwrap() = Mood::Without("Trip/no.txt");
    let report = send(all()).await.unwrap();
    assert_eq!(
        (report.files, report.bytes, report.failed.len()),
        (2, 3 * MB as u64 + 1, 0)
    );
    {
        let got = std::mem::take(&mut *phone.got.lock().unwrap());
        assert_eq!(got.keys().collect::<Vec<_>>(), ["Trip/a.jpg", "ü.pdf"]);
        assert_eq!(got["Trip/a.jpg"], std::fs::read(&paths[0]).unwrap());
        let offered = phone.offered.lock().unwrap();
        let types: Vec<_> = offered["files"]
            .as_object()
            .unwrap()
            .values()
            .map(|file| file["fileType"].clone())
            .collect();
        assert!(
            types.contains(&json!("image/jpeg")) && types.contains(&json!("application/pdf")),
            "{types:?}"
        );
        let info = phone.computer.lock().unwrap();
        assert_eq!(
            (info["port"].as_u64(), info["deviceModel"].as_str()),
            (Some(port.into()), Some("Bulkferry"))
        );
    }
    let known = computer
        .node
        .devices(|devices| devices.get(phone.id()).cloned())
        .unwrap();
    assert!(known.localsend && known.addresses == [phone.address]);

    // A zip has to have exactly the size that was announced.
    let What::Files(sources) = all() else { unreachable!() };
    *phone.mood.lock().unwrap() = Mood::Yes;
    assert_eq!(send(What::Zip("All.zip".into(), sources)).await.unwrap().files, 1);
    let zip = std::mem::take(&mut *phone.got.lock().unwrap())
        .remove("All.zip")
        .unwrap();
    assert_eq!(phone.offered.lock().unwrap()["files"]["0"]["size"], zip.len());
    assert!(zip.starts_with(b"PK") && zip.len() > 3 * MB);

    for (mood, words) in [
        (Mood::No, "declined"),
        (Mood::Pin, "PIN"),
        (Mood::Regrets, "The other person cancelled"),
        (Mood::Full, "could not save"),
    ] {
        *phone.mood.lock().unwrap() = mood;
        let error = send(all()).await.unwrap_err().to_string();
        assert!(error.contains(words), "{error}");
    }

    // The files are only for the device that was chosen.
    let other = Target {
        id: Some(Phone::new().await.id().to_string()),
        ..phone.target()
    };
    phone.got.lock().unwrap().clear();
    let result = finish(computer.node.send(other, all(), vec![])).await;
    assert!(matches!(result, Err(Error::WrongDevice)));
    assert!(phone.got.lock().unwrap().is_empty());
    let sent = computer.node.history(|history| history.entries());
    assert!(sent.unwrap().iter().all(|entry| entry.direction == Direction::Sent));
}

#[tokio::test(flavor = "multi_thread")]
async fn pausing_and_cancelling_here() {
    let (dir, computer, phone, _) = setup().await;
    computer.node.set_speed_limit(Some(4_000_000));
    let paths = [write(dir.path(), "a.bin", 40 * MB)];
    let outgoing = computer.node.send(phone.target(), files(&paths), vec![]);
    let mut progress = outgoing.progress.clone();
    progress.wait_for(|progress| progress.bytes > 1_000_000).await.unwrap();
    outgoing.hold.send(true).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = progress.borrow().bytes;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(progress.borrow().bytes, before, "it is paused");
    outgoing.hold.send(false).unwrap();
    progress.wait_for(|progress| progress.bytes > before).await.unwrap();
    outgoing.cancel.cancel();
    assert!(matches!(
        finish(outgoing).await,
        Err(Error::Cancelled { by_other: false })
    ));
    tokio::time::timeout(Duration::from_secs(5), phone.cancelled.notified())
        .await
        .unwrap();
    assert!(phone.got.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn phones_come_and_go() {
    let (_dir, mut computer, phone, port) = setup().await;
    computer.node.search(true);
    let (status, info) = phone.call(port, "register", phone.info(), true).await;
    assert_eq!(
        (status, info["alias"].as_str(), info["deviceModel"].as_str()),
        (200, Some("Alex"), Some("Bulkferry"))
    );
    let (_, id) = phone.line(port, true).await;
    assert_eq!(info["fingerprint"].as_str().unwrap().to_lowercase(), id.to_string());
    assert_eq!(id, computer.node.id(), "the same identity as for Bulkferry");
    let Event::Near(peer) = computer.event().await else {
        panic!("not found");
    };
    assert_eq!((peer.id, peer.name.as_str()), (phone.id(), "Clever Mango"));

    // LocalSend was closed and opened again, and its list is empty. It hears from us at once.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    phone.call(port, "register", phone.info(), true).await;
    let again = tokio::time::timeout(Duration::from_secs(3), computer.events.recv()).await;
    assert!(matches!(again, Ok(Some(Event::Near(_)))), "it was ignored");

    // Somebody claims that another device is at the address of this phone.
    let mut lies = phone.info();
    lies["fingerprint"] = json!("CD".repeat(32));
    phone.call(port, "register", lies, true).await;
    let nothing = tokio::time::timeout(Duration::from_secs(2), computer.events.recv()).await;
    assert!(nothing.is_err(), "a false name got into the list");

    // Typing the address finds it too, although nobody said that it is a phone.
    let found = computer
        .node
        .look(&Target {
            addresses: vec![phone.address],
            ..Target::default()
        })
        .await;
    assert_eq!(found.unwrap().id, phone.id());

    // The port belongs to one program.
    let other = Device::start(&computer.home.join("other"), "Other", 0).await;
    let error = other
        .node
        .localsend(Listen::Only(HERE), port, false)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("LocalSend app"), "{error}");
    computer.node.localsend(Listen::Off, 0, false).await.unwrap();
    other.node.localsend(Listen::Only(HERE), port, false).await.unwrap();
    // Two devices with Bulkferry do not show up a second time.
    let twin = Target {
        addresses: vec![(HERE, port).into()],
        id: None,
        localsend: true,
    };
    assert!(computer.node.look(&twin).await.is_err());
}

/// Against the real program, on the real network of this computer. Load "LocalSend-CLI" from the releases of
/// LocalSend, and run: `LOCALSEND_CLI=<file> cargo test -p bf-lan --test localsend -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real program and the port of LocalSend"]
async fn the_real_program() {
    let program = std::env::var("LOCALSEND_CLI").expect("where is it?");
    let dir = tempfile::tempdir().unwrap();
    let mut computer = Device::start(&dir.path().join("computer"), "Tester 123", 0).await;
    computer
        .node
        .localsend(Listen::Everywhere, bf_lan::LOCALSEND_PORT, true)
        .await
        .unwrap();
    let (config, there, from) = (
        dir.path().join("config"),
        dir.path().join("there"),
        dir.path().join("from"),
    );
    std::fs::create_dir_all(&there).unwrap();
    let run = |arguments: &[&std::ffi::OsStr]| {
        let mut command = tokio::process::Command::new(&program);
        command
            .env("XDG_CONFIG_HOME", &config)
            .args(["--alias", "Robot", "--port", "53399", "--destination"]);
        command.arg(&there).args(arguments).kill_on_drop(true);
        // A console of its own, but no window
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        command
    };
    let paths = [
        write(&from, "Trip/Day 1/a.jpg", 30 * MB),
        write(&from, "Trip/b ü.txt", 20),
        write(&from, "c.bin", 0),
    ];
    let (trip, single) = (from.join("Trip"), from.join("c.bin"));

    // The name in the search is the real one, although the whole network only heard "Bulkferry".
    let send = [
        "send".as_ref(),
        "--to".as_ref(),
        "Tester 123".as_ref(),
        trip.as_os_str(),
        single.as_os_str(),
    ];
    let mut child = run(&send).spawn().unwrap();
    let offer = computer.offer().await;
    println!("offer from {} ({}): {:?}", offer.peer.name, offer.peer.os, offer.files);
    yes(offer);
    let received = computer.received().await;
    assert!(child.wait().await.unwrap().success());
    assert_eq!((received.files, received.failed.len()), (3, 0));
    let same = |folder: &std::path::Path| {
        for (path, name) in paths.iter().zip(["Trip/Day 1/a.jpg", "Trip/b ü.txt", "c.bin"]) {
            assert!(
                std::fs::read(path).unwrap() == std::fs::read(folder.join(name)).unwrap(),
                "{name}"
            );
        }
    };
    same(&computer.downloads());
    println!("received 3 files, {} bytes", received.bytes);

    let mut child = run(&send).spawn().unwrap();
    _ = computer.offer().await.answer.send(Answer::Decline);
    assert!(!child.wait().await.unwrap().success());
    let text = [
        "send".as_ref(),
        "--to".as_ref(),
        "Tester 123".as_ref(),
        "--text".as_ref(),
        "hello ü".as_ref(),
    ];
    let mut child = run(&text).spawn().unwrap();
    loop {
        if let Event::Text { body, .. } = computer.event().await {
            assert_eq!(body, "hello ü");
            break;
        }
    }
    assert!(child.wait().await.unwrap().success());
    println!("declined, and got a text");

    // It takes files without a key press only from devices that it knows.
    let id = computer.node.id().to_string().to_uppercase();
    let paired = json!({"version": 1, "devices": {id: {"alias": "Tester 123", "channels": []}}});
    std::fs::write(config.join("localsend-cli/paired-v2.json"), paired.to_string()).unwrap();
    computer.node.search(true);
    let mut child = run(&[]).spawn().unwrap();
    let robot = loop {
        if let Event::Near(peer) = computer.event().await {
            break peer;
        }
    };
    println!("found {} ({})", robot.name, robot.os);
    assert_eq!(robot.name, "Robot");
    let report = finish(
        computer
            .node
            .send(robot.target(), files(&[trip.clone(), single.clone()]), vec![]),
    )
    .await
    .unwrap();
    assert_eq!((report.files, report.failed.len()), (3, 0));
    // This program puts everything into one folder. The apps keep the folders.
    for path in &paths {
        let copy = there.join(path.file_name().unwrap());
        assert!(std::fs::read(path).unwrap() == std::fs::read(copy).unwrap());
    }
    println!("sent 3 files, {} bytes in {:?}", report.bytes, report.time);
    let What::Files(sources) = files(std::slice::from_ref(&trip)) else {
        unreachable!()
    };
    finish(
        computer
            .node
            .send(robot.target(), What::Zip("Trip.zip".into(), sources), vec![]),
    )
    .await
    .unwrap();
    assert!(there.join("Trip.zip").exists());

    computer.node.set_speed_limit(Some(5_000_000));
    let outgoing = computer
        .node
        .send(robot.target(), files(&[write(&from, "d.bin", 60 * MB)]), vec![]);
    outgoing
        .progress
        .clone()
        .wait_for(|progress| progress.bytes > 2_000_000)
        .await
        .unwrap();
    outgoing.cancel.cancel();
    assert!(finish(outgoing).await.is_err());
    computer.node.set_speed_limit(None);
    // It is free again, and only complete files are there.
    finish(
        computer
            .node
            .send(robot.target(), files(&[write(&from, "e.bin", 5)]), vec![]),
    )
    .await
    .unwrap();
    assert!(there.join("e.bin").exists() && !there.join("d.bin").exists());
    println!("cancelled in the middle, and sent again");

    child.kill().await.unwrap();
    let since = std::time::Instant::now();
    loop {
        if let Event::Gone(id) = computer.event().await {
            assert_eq!(id, robot.id);
            break;
        }
    }
    println!("gone from the list after {:?}", since.elapsed());
}
