//! The client together with the real server, and with a relay in between that breaks on purpose.

use bf_client::*;
use bf_core::sources::{Source, collect};
use bf_server::{Config, Server as Host};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

const MIB: usize = 1 << 20;

struct Home {
    host: Host,
    cookie: String,
    _folder: tempfile::TempDir,
}

impl Home {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_string_lossy().into_owned();
        let config = Config::read(|name| match name {
            "BULKFERRY_LISTEN" => Some("127.0.0.1:0".into()),
            "BULKFERRY_DATA" => Some(format!("{root}/data")),
            "BULKFERRY_FILES" => Some(format!("{root}/files")),
            _ => None,
        });
        let host = Host::start(config.unwrap()).await.unwrap();
        // The disk of this computer may be almost full, and a server keeps some of it free.
        let mut settings = (*host.app.settings()).clone();
        settings.free_percent = 0;
        assert!(host.app.save_settings(settings).await.is_ok());
        let code = host.app.setup_code.lock().unwrap().clone().unwrap();
        let body = format!(r#"{{"code":"{code}","name":"Alex","password":"correct horse battery"}}"#);
        let answer = raw(host.address, "POST", "/api/v1/setup", "", &body).await;
        let head = String::from_utf8_lossy(&answer).into_owned();
        let cookie = head.lines().find_map(|line| line.strip_prefix("set-cookie: ")).unwrap();
        let cookie = cookie.split(';').next().unwrap().to_owned();
        Self {
            host,
            cookie,
            _folder: folder,
        }
    }

    async fn ask(&self, method: &str, path: &str, body: &str) -> serde_json::Value {
        let more = format!("Cookie: {}\r\nOrigin: http://{}\r\n", self.cookie, self.host.address);
        let answer = raw(self.host.address, method, path, &more, body).await;
        let at = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        serde_json::from_slice(&answer[at..]).unwrap()
    }

    async fn code(&self) -> String {
        let answer = self.ask("POST", "/api/v1/devices/codes", "{}").await;
        answer["code"].as_str().unwrap().to_owned()
    }

    /// Connects through `address`.
    async fn connect(&self, address: &str) -> (Access, String) {
        pair(&Http::new().unwrap(), address, &self.code().await, "Desk")
            .await
            .unwrap()
    }

    async fn download(&self, url: &str, file: &str) -> Vec<u8> {
        let path = format!("/s/{}/file/{file}", url.rsplit('/').next().unwrap());
        let answer = raw(self.host.address, "GET", &path, "", "").await;
        let at = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        answer[at..].to_vec()
    }
}

async fn raw(to: SocketAddr, method: &str, path: &str, more: &str, body: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect(to).await.unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {to}\r\nConnection: close\r\nContent-Type: application/json\r\n{more}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    answer
}

/// Passes connections on, until it is told to break.
struct Relay {
    address: SocketAddr,
    /// Bytes from the client
    passed: Arc<AtomicU64>,
    broken: Arc<AtomicBool>,
    cut: std::sync::Mutex<CancellationToken>,
    shared: Arc<std::sync::Mutex<CancellationToken>>,
}

impl Relay {
    async fn new(to: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (passed, broken) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let shared = Arc::new(std::sync::Mutex::new(CancellationToken::new()));
        let (count, stop, cuts) = (passed.clone(), broken.clone(), shared.clone());
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                if stop.load(Ordering::Relaxed) {
                    continue;
                }
                let (count, cut) = (count.clone(), cuts.lock().unwrap().clone());
                tokio::spawn(async move {
                    let server = TcpStream::connect(to).await.unwrap();
                    let (mut from_client, mut to_client) = client.into_split();
                    let (mut from_server, mut to_server) = server.into_split();
                    let up = async {
                        let mut buffer = vec![0; 64 << 10];
                        while let Ok(length @ 1..) = from_client.read(&mut buffer).await {
                            count.fetch_add(length as u64, Ordering::Relaxed);
                            if to_server.write_all(&buffer[..length]).await.is_err() {
                                break;
                            }
                        }
                    };
                    let down = tokio::io::copy(&mut from_server, &mut to_client);
                    tokio::select! { () = up => {}, _ = down => {}, () = cut.cancelled() => {} }
                });
            }
        });
        Self {
            address,
            passed,
            broken,
            cut: std::sync::Mutex::default(),
            shared,
        }
    }

    fn fail(&self) {
        self.broken.store(true, Ordering::Relaxed);
        std::mem::take(&mut *self.shared.lock().unwrap()).cancel();
        self.cut.lock().unwrap().cancel();
    }

    fn work(&self) {
        self.broken.store(false, Ordering::Relaxed);
    }
}

fn noise(size: usize, seed: u8) -> Vec<u8> {
    let mut out = vec![0; size];
    blake3::Hasher::new_derive_key("test")
        .update(&[seed])
        .finalize_xof()
        .fill(&mut out);
    out
}

fn write(folder: &Path, name: &str, data: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, data).unwrap();
    path
}

fn chosen(paths: &[PathBuf]) -> Vec<Source> {
    collect(paths).files.into_iter().filter(|file| !file.dir).collect()
}

fn free() -> Pace {
    Arc::new(|_| Box::pin(async {}))
}

fn wish() -> Wish {
    Wish {
        sender: Some("Alex".into()),
        lifetime: Some(3_600_000),
        ..Wish::default()
    }
}

async fn until(what: &str, mut test: impl FnMut() -> bool) {
    let start = Instant::now();
    while !test() {
        assert!(start.elapsed() < Duration::from_secs(20), "never happened: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn files_become_a_link() {
    let home = Home::new().await;
    let address = home.host.address.to_string();
    let http = Http::new().unwrap();
    let wrong = pair(&http, &address, "aaaaa-aaaaa", "Desk").await.unwrap_err();
    assert_eq!(wrong.code(), "wrong_code");
    let nobody = pair(&http, "127.0.0.1:9", "aaaaa-aaaaa", "Desk").await.unwrap_err();
    assert!(nobody.to_string().starts_with("Nobody answers"), "{nobody}");

    let (access, token) = home.connect(&address).await;
    let server = Arc::new(Server::new(http, access, token));
    let news = server.news(&mut None, None, "Desk", true).await.unwrap();
    let about = news.server.unwrap();
    assert!(about.uploads && news.room > 0 && news.offers.unwrap().is_empty());
    assert!(server.learn(&about) && !server.learn(&about));

    let folder = tempfile::tempdir().unwrap();
    let (large, small) = (noise(21 * MIB + 7, 1), noise(10, 2));
    write(folder.path(), "Trip/large.bin", &large);
    write(folder.path(), "Trip/day 1/small.txt", &small);
    write(folder.path(), "Trip/nothing", b"");
    let files = chosen(&[folder.path().join("Trip")]);
    let reserved = server.reserve(&files, &wish()).await.unwrap();
    let ids = reserved.files.clone();
    let upload = Upload::new(server.clone(), reserved, files.clone(), free());
    let monitor = upload.monitor.clone();
    let done = upload.run(false, CancellationToken::new()).await.unwrap();
    assert_eq!(monitor.bytes(), monitor.total);
    assert!(done.expires.is_some() && done.url.contains("/s/"));
    for (file, id) in files.iter().zip(&ids) {
        let expected = std::fs::read(&file.disk).unwrap();
        assert!(home.download(&done.url, id).await == expected, "{}", file.path);
    }

    server.leave().await.unwrap();
    assert!(server.find().await.unwrap_err().is_unknown_device());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_way_and_a_restart_only_cost_time() {
    let home = Home::new().await;
    let relay = Relay::new(home.host.address).await;
    let (access, token) = home.connect(&relay.address.to_string()).await;
    let server = Arc::new(Server::new(Http::new().unwrap(), access, token));
    let folder = tempfile::tempdir().unwrap();
    let data = noise(60 * MIB, 3);
    let files = chosen(&[write(folder.path(), "large.bin", &data)]);
    let reserved = server.reserve(&files, &wish()).await.unwrap();
    // About 60 MB per second, so there is time to break something.
    let pace: Pace = Arc::new(|bytes| Box::pin(tokio::time::sleep(Duration::from_micros(bytes as u64 / 15))));

    let upload = Upload::new(server.clone(), reserved.clone(), files.clone(), pace.clone());
    let monitor = upload.monitor.clone();
    let first = tokio::spawn(upload.run(false, CancellationToken::new()));
    until("some bytes", || monitor.bytes() > 20 * MIB as u64).await;
    relay.fail();
    until("offline", || monitor.offline.load(Ordering::Relaxed)).await;
    assert!(!first.is_finished());
    tokio::time::sleep(Duration::from_millis(500)).await;
    relay.work();
    until("online again", || !monitor.offline.load(Ordering::Relaxed)).await;
    until("more bytes", || monitor.bytes() > 30 * MIB as u64).await;

    // The app ends without a word, and starts again.
    first.abort();
    _ = first.await;
    let before = relay.passed.load(Ordering::Relaxed);
    let upload = Upload::new(server.clone(), reserved.clone(), files.clone(), pace);
    let monitor = upload.monitor.clone();
    let done = upload.run(true, CancellationToken::new()).await.unwrap();
    assert_eq!(monitor.bytes(), monitor.total);
    let sent = relay.passed.load(Ordering::Relaxed) - before;
    assert!(sent < 55 * MIB as u64, "everything was sent again: {sent}");
    assert!(home.download(&done.url, &reserved.files[0]).await == data);

    // Once more: the answer was lost, but everything is there.
    let again = Upload::new(server, reserved, files, free());
    assert_eq!(again.run(true, CancellationToken::new()).await.unwrap(), done);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_there_already_is_not_sent_again() {
    let home = Home::new().await;
    let relay = Relay::new(home.host.address).await;
    let (access, token) = home.connect(&relay.address.to_string()).await;
    let server = Arc::new(Server::new(Http::new().unwrap(), access, token));
    let folder = tempfile::tempdir().unwrap();
    let data = noise(30 * MIB, 6);
    let paths = [
        write(folder.path(), "film.bin", &data),
        write(folder.path(), "other.bin", &noise(30 * MIB, 7)),
    ];
    let send = async |files: Vec<Source>| {
        let reserved = server.reserve(&files, &wish()).await.unwrap();
        let before = relay.passed.load(Ordering::Relaxed);
        let upload = Upload::new(server.clone(), reserved.clone(), files, free());
        let monitor = upload.monitor.clone();
        let done = upload.run(false, CancellationToken::new()).await.unwrap();
        assert_eq!(monitor.bytes(), monitor.total);
        (reserved, done, relay.passed.load(Ordering::Relaxed) - before)
    };
    let (_, _, sent) = send(chosen(&paths[..1])).await;
    assert!(sent > 30 * MIB as u64);
    let (reserved, done, sent) = send(chosen(&paths[..1])).await;
    assert!(sent < MIB as u64, "{sent}");
    assert!(home.download(&done.url, &reserved.files[0]).await == data);
    // Together with one that only has the same size
    let (_, _, sent) = send(chosen(&paths)).await;
    assert!((30 * MIB as u64..32 * MIB as u64).contains(&sent), "{sent}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelled_and_changed_files() {
    let home = Home::new().await;
    let (access, token) = home.connect(&home.host.address.to_string()).await;
    let server = Arc::new(Server::new(Http::new().unwrap(), access, token));
    let folder = tempfile::tempdir().unwrap();
    let path = write(folder.path(), "a.bin", &noise(30 * MIB, 4));
    let files = chosen(std::slice::from_ref(&path));
    let slow: Pace = Arc::new(|_| Box::pin(tokio::time::sleep(Duration::from_millis(15))));

    let reserved = server.reserve(&files, &wish()).await.unwrap();
    let share = reserved.id.clone();
    let upload = Upload::new(server.clone(), reserved, files.clone(), slow.clone());
    let (monitor, cancel) = (upload.monitor.clone(), CancellationToken::new());
    let running = tokio::spawn(upload.run(false, cancel.clone()));
    until("some bytes", || monitor.bytes() > 0).await;
    cancel.cancel();
    assert_eq!(running.await.unwrap().unwrap_err(), Fail::Cancelled);
    let view = home.ask("GET", &format!("/api/v1/shares/{share}/details"), "").await;
    assert_eq!(view["status"], "revoked", "the server knows about it");

    let reserved = server.reserve(&files, &wish()).await.unwrap();
    write(folder.path(), "a.bin", &noise(30 * MIB, 5));
    let upload = Upload::new(server.clone(), reserved, files, free());
    let fail = upload.run(false, CancellationToken::new()).await.unwrap_err();
    assert!(fail.to_string().starts_with("a.bin was changed"), "{fail}");
}

/// The key goes to nobody but the own server, and the way at home is the first choice.
#[tokio::test(flavor = "multi_thread")]
async fn the_right_server_at_the_right_address() {
    let (home, stranger) = (Home::new().await, Home::new().await);
    let (lan, public) = (Relay::new(home.host.address).await, Relay::new(home.host.address).await);
    let (access, token) = home.connect(&public.address.to_string()).await;
    let at = |relay: &Relay| format!("http://{}", relay.address);
    let with_lan = |lan_url: String| Access {
        lan_url: Some(lan_url),
        public_url: Some(at(&public)),
        ..access.clone()
    };
    let server = Server::new(Http::new().unwrap(), with_lan(at(&lan)), token.clone());
    server.find().await.unwrap();
    assert_eq!((server.address(), server.is_at_home()), (Some(at(&lan)), true));
    // On the road, the home address leads nowhere.
    lan.fail();
    server.find().await.unwrap();
    assert_eq!((server.address(), server.is_at_home()), (Some(at(&public)), false));
    // Back home
    lan.work();
    server.find().await.unwrap();
    assert_eq!(server.address(), Some(at(&lan)));

    // In another network, another server has the same address.
    let foreign = format!("http://{}", stranger.host.address);
    let server = Server::new(Http::new().unwrap(), with_lan(foreign), token);
    server.find().await.unwrap();
    assert_eq!(server.address(), Some(at(&public)));
}

/// Only certificates that the system or this test trusts are accepted.
#[tokio::test(flavor = "multi_thread")]
async fn encrypted_with_a_certificate() {
    let home = Home::new().await;
    let made = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (port, to) = (listener.local_addr().unwrap().port(), home.host.address);
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut client) = acceptor.accept(client).await else {
                    return;
                };
                let mut server = TcpStream::connect(to).await.unwrap();
                _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
            });
        }
    });
    let address = format!("https://localhost:{port}");
    let fail = pair(&Http::new().unwrap(), &address, "aaaaa-aaaaa", "Desk")
        .await
        .unwrap_err();
    assert!(
        fail.to_string().contains("certificate of localhost is not valid"),
        "{fail}"
    );

    let http = Http::trusting(vec![made.cert.der().clone()]).unwrap();
    let (access, token) = pair(&http, &address, &home.code().await, "Desk").await.unwrap();
    let server = Server::new(http, access, token);
    assert!(server.news(&mut None, None, "Desk", true).await.is_ok());
}
