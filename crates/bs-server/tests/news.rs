//! What the server says by itself: messages to other services, warnings about itself, new versions.

mod client;

use bs_server::{App, health};
use client::{Client, PASSWORD, config, ready, stop};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;

/// Another service. It writes down what it gets, and answers as it is told.
struct Service {
    address: SocketAddr,
    heard: Arc<Mutex<Vec<(String, Value)>>>,
    status: Arc<AtomicU16>,
    answer: Arc<Mutex<String>>,
}

impl Service {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let service = Self {
            address: listener.local_addr().unwrap(),
            heard: Arc::default(),
            status: Arc::new(AtomicU16::new(200)),
            answer: Arc::new(Mutex::new("{}".into())),
        };
        let (heard, status, answer) = (service.heard.clone(), service.status.clone(), service.answer.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut all = Vec::new();
                let (head, body) = loop {
                    if stream.read_buf(&mut all).await.unwrap_or(0) == 0 {
                        break (String::new(), Vec::new());
                    }
                    let Some(end) = all.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&all[..end]).to_lowercase();
                    let length = head.lines().find_map(|line| line.strip_prefix("content-length: "));
                    if all.len() >= end + 4 + length.map_or(0, |n| n.parse().unwrap()) {
                        break (head, all[end + 4..].to_vec());
                    }
                };
                heard
                    .lock()
                    .unwrap()
                    .push((head, serde_json::from_slice(&body).unwrap_or_default()));
                let (status, body) = (status.load(Ordering::Relaxed), answer.lock().unwrap().clone());
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        service
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    async fn wait_for(&self, count: usize) -> Vec<(String, Value)> {
        self.wait_for_those(count, |_| true).await
    }

    async fn wait_for_those(&self, count: usize, wanted: impl Fn(&Value) -> bool) -> Vec<(String, Value)> {
        for _ in 0..200 {
            let mut heard = self.heard.lock().unwrap().clone();
            heard.retain(|(_, body)| wanted(body));
            if heard.len() >= count {
                return heard;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("only {:?}", self.heard.lock().unwrap());
    }
}

async fn link(who: &Client, name: &str) -> Value {
    let body = json!({ "files": [{ "path": name, "size": 3 }], "title": "Secret plan", "password": "tell nobody" });
    let reserved = who.post("/api/v1/shares", body).await.ok();
    let up = who.token(&reserved["upload_token"]);
    up.part(reserved["files"][0]["id"].as_str().unwrap(), 0, b"abc")
        .await
        .ok();
    let id = reserved["id"].as_str().unwrap();
    who.post(&format!("/api/v1/shares/{id}/complete"), json!({})).await.ok()
}

/// The disk of the computer that runs the tests may be full, which is another story.
fn kinds(health: &Value) -> Vec<String> {
    let problems = health["problems"].as_array().unwrap();
    let kinds = problems
        .iter()
        .map(|problem| problem["kind"].as_str().unwrap().to_owned());
    kinds.filter(|kind| kind != "disk").collect()
}

async fn waiting(app: &App) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM messages")
        .fetch_one(&app.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn services_hear_what_happens_but_no_secrets() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let (chat, phone) = (Service::new().await, Service::new().await);
    let channels = "/api/v1/admin/channels";
    let hook = chat.url("/api/webhooks/1/very-secret");
    let mut wish = json!({ "kind": "discord", "name": "Chat", "url": hook, "events": ["link", "health"] });
    assert_eq!(stranger.post(channels, wish.clone()).await.status, 401);
    // An address at home needs an extra yes.
    assert_eq!(admin.post(channels, wish.clone()).await.code(), "invalid");
    wish["near"] = true.into();
    let id = admin.post(channels, wish).await.ok()["id"].as_str().unwrap().to_owned();
    let wish = json!({ "kind": "gotify", "name": "Phone", "url": phone.url(""), "token": "app-token", "near": true, "events": ["received"] });
    admin.post(channels, wish).await.ok();
    // It looks like the internet, but leads home.
    let wish = json!({ "kind": "webhook", "name": "Trick", "url": "https://localhost/x", "events": ["update"] });
    let trick = admin.post(channels, wish).await.ok()["id"].as_str().unwrap().to_owned();
    let refused = admin.post(&format!("{channels}/{trick}/test"), json!({})).await;
    assert!(
        refused.json()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not allowed")
    );

    admin.post(&format!("{channels}/{id}/test"), json!({})).await.ok();
    link(&admin, "diary.txt").await;
    let heard = chat.wait_for(2).await;
    assert!(heard[0].0.starts_with("post /api/webhooks/1/very-secret "));
    assert_eq!(heard[1].1["embeds"][0]["description"], "Alex shared 1 file, 3 bytes.");
    let all = format!("{heard:?}");
    for secret in ["diary", "Secret plan", "tell nobody", "/s/"] {
        assert!(!all.contains(secret), "{secret}");
    }

    let request = admin.post("/api/v1/requests", json!({ "title": "Photos" })).await.ok();
    let slug = request["url"].as_str().unwrap().rsplit('/').next().unwrap().to_owned();
    let body = json!({ "files": [{ "path": "a.jpg", "size": 3 }], "sender": "Kim" });
    let sent = stranger
        .post(&format!("/api/v1/requests/{slug}/shares"), body)
        .await
        .ok();
    let up = stranger.token(&sent["upload_token"]);
    up.part(sent["files"][0]["id"].as_str().unwrap(), 0, b"abc").await.ok();
    up.post(
        &format!("/api/v1/shares/{}/complete", sent["id"].as_str().unwrap()),
        json!({}),
    )
    .await
    .ok();
    let heard = phone.wait_for(1).await;
    assert!(heard[0].0.starts_with("post /message ") && heard[0].0.contains("x-gotify-key: app-token"));
    assert_eq!(heard[0].1["message"], "Alex received 1 file, 3 bytes.");
    assert_eq!(chat.heard.lock().unwrap().len(), 2, "not asked for");

    // The address is a secret too. Neither the page nor the log nor the database shows it.
    let list = admin.get(channels).await;
    assert!(!String::from_utf8_lossy(&list.body).contains("very-secret"));
    assert!(list.json()["channels"][0]["sent"].is_i64());
    let audit = admin.get("/api/v1/admin/audit").await;
    assert!(!String::from_utf8_lossy(&audit.body).contains("very-secret"));
    let change = json!({ "name": "Chat 2", "events": ["link"] });
    admin.json("PATCH", &format!("{channels}/{id}"), change).await.ok();
    admin.send("DELETE", &format!("{channels}/{id}"), b"").await.ok();
    assert_eq!(admin.get(channels).await.ok()["channels"].as_array().unwrap().len(), 2);
    let folder = root.path().join("data");
    stop(server).await;
    for file in ["bulkshare.db", "bulkshare.db-wal"] {
        let bytes = std::fs::read(folder.join(file)).unwrap_or_default();
        assert!(!bytes.windows(11).any(|w| w == b"very-secret"), "{file}");
    }
}

#[tokio::test]
async fn messages_wait_for_a_service_that_is_down() {
    let root = tempfile::tempdir().unwrap();
    let settings = config(root.path());
    let (server, _, admin) = ready(settings.clone()).await;
    let service = Service::new().await;
    let wish = json!({ "kind": "webhook", "name": "Script", "url": service.url("/in"), "token": "t0k", "near": true, "events": ["link"] });
    admin.post("/api/v1/admin/channels", wish).await.ok();
    service.status.store(503, Ordering::Relaxed);
    link(&admin, "a").await;
    link(&admin, "b").await;
    let heard = service.wait_for(1).await;
    assert!(heard[0].0.contains("authorization: bearer t0k"));
    assert_eq!(
        (&heard[0].1["event"], &heard[0].1["server"]),
        (&json!("link"), &json!("BulkShare"))
    );
    let list = admin.get("/api/v1/admin/channels").await.ok();
    assert!(list["channels"][0]["problem"].as_str().unwrap().contains("503"));
    assert_eq!(waiting(&server.app).await, 2);
    stop(server).await;

    // A restart in between, and the pause is over.
    service.status.store(204, Ordering::Relaxed);
    let server = bs_server::Server::start(settings).await.unwrap();
    sqlx::query("UPDATE messages SET next = 0")
        .execute(&server.app.db)
        .await
        .unwrap();
    server.app.outbox.notify_one();
    service.wait_for(3).await;
    for _ in 0..100 {
        if waiting(&server.app).await == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(waiting(&server.app).await, 0);

    // A clear no is final.
    service.status.store(404, Ordering::Relaxed);
    let admin = Client::new(server.address);
    let admin = admin.signed_in(
        &admin
            .post("/api/v1/session", json!({ "name": "Alex", "password": PASSWORD }))
            .await,
    );
    link(&admin, "c").await;
    service.wait_for(4).await;
    for _ in 0..100 {
        if waiting(&server.app).await == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(waiting(&server.app).await, 0);
    let log = admin.get("/api/v1/admin/logs?level=warning").await;
    assert!(String::from_utf8_lossy(&log.body).contains("A message to Script could not be sent"));
    stop(server).await;
}

/// Like Caddy: HTTPS in front of the server, with a certificate that began and ends so many days from now
struct Front {
    port: u16,
    root: Vec<u8>,
    /// The port of the server. With 0, every connection is dropped.
    to: Arc<AtomicU16>,
}

impl Front {
    async fn new(name: &str, begins: i64, ends: i64) -> Self {
        let mut wish = rcgen::CertificateParams::new(vec![name.into()]).unwrap();
        let now = time::OffsetDateTime::now_utc();
        wish.not_before = now + time::Duration::days(begins);
        wish.not_after = now + time::Duration::days(ends);
        // Apple asks for this in every certificate that was made since July 2019.
        wish.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
        let key = rcgen::KeyPair::generate().unwrap();
        let certificate = wish.self_signed(&key).unwrap();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], key.into())
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let to = Arc::new(AtomicU16::new(0));
        let target = to.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (acceptor, to) = (acceptor.clone(), target.load(Ordering::Relaxed));
                if to == 0 {
                    continue;
                }
                tokio::spawn(async move {
                    let Ok(mut outside) = acceptor.accept(stream).await else {
                        return;
                    };
                    let mut inside = TcpStream::connect(("127.0.0.1", to)).await.unwrap();
                    _ = tokio::io::copy_bidirectional(&mut outside, &mut inside).await;
                });
            }
        });
        Self {
            port,
            root: certificate.der().to_vec(),
            to,
        }
    }

    fn trusted(&self) -> bs_client::Http {
        bs_client::Http::trusting(vec![self.root.clone().into()]).unwrap()
    }
}

#[tokio::test]
async fn a_broken_way_to_the_internet_is_noticed_after_five_minutes() {
    let root = tempfile::tempdir().unwrap();
    let front = Front::new("localhost", -10, 80).await;
    let mut settings = config(root.path());
    settings.public_url = Some(format!("https://localhost:{}", front.port));
    settings.way = Some(bs_server::config::Way::Relay);
    let (server, stranger, admin) = ready(settings).await;
    assert!(server.app.http.set(front.trusted()).is_ok());
    let service = Service::new().await;
    let wish = json!({ "kind": "slack", "name": "Work", "url": service.url("/services/T/B/x"), "near": true, "events": ["health"] });
    admin.post("/api/v1/admin/channels", wish).await.ok();
    let start = bs_core::now_ms();
    let look = async |minutes: i64| {
        health::round(&server.app, start + minutes * MINUTE).await.unwrap();
        let health = admin.get("/api/v1/admin/health").await.ok();
        let news = admin.get("/api/v1/session").await.ok()["news"].as_u64().unwrap();
        assert_eq!(news as usize, health["problems"].as_array().unwrap().len());
        (
            health["reach"].as_str().unwrap().to_owned(),
            kinds(&health).len(),
            health,
        )
    };

    // It never worked, so perhaps the router is in the way. No alarm.
    assert_eq!(look(0).await.0, "unsure");
    let (reach, news, _) = look(10).await;
    assert_eq!((reach.as_str(), news), ("unsure", 0));

    front.to.store(server.address.port(), Ordering::Relaxed);
    let (reach, _, health) = look(20).await;
    assert_eq!(reach, "works");
    let left = health["certificate"].as_i64().unwrap() - start;
    assert!((79 * DAY..=80 * DAY).contains(&left));

    // Somebody else at this address is as bad as nobody.
    let other = Service::new().await;
    *other.answer.lock().unwrap() = r#"{"ok":true,"version":"0.1.0","run":"another"}"#.into();
    front.to.store(other.address.port(), Ordering::Relaxed);
    let (reach, news, _) = look(30).await;
    assert_eq!((reach.as_str(), news), ("broken", 0));
    front.to.store(0, Ordering::Relaxed);
    assert_eq!(look(34).await.1, 0);
    let (_, news, health) = look(35).await;
    assert_eq!(news, 1);
    let problems = health["problems"].as_array().unwrap();
    let reach = problems.iter().find(|problem| problem["kind"] == "reach").unwrap();
    assert_eq!(reach["since"], start + 30 * MINUTE);
    look(36).await;
    // The disk of this computer may be almost full, and then the server says that too.
    let not_the_disk = |body: &Value| !body["text"].as_str().unwrap().contains("disk");
    let heard = service.wait_for_those(1, not_the_disk).await;
    let text = heard[0].1["text"].as_str().unwrap();
    assert!(text.contains("cannot be reached") && text.contains("Oracle"), "{text}");
    assert_eq!(stranger.get("/api/v1/session").await.ok()["news"], 0);

    front.to.store(server.address.port(), Ordering::Relaxed);
    assert_eq!(look(73).await.1, 0);
    let heard = service.wait_for_those(2, not_the_disk).await;
    let text = heard[1].1["text"].as_str().unwrap();
    assert!(text.contains("again") && text.contains("43 minutes"), "{text}");
    assert_eq!(heard.len(), 2, "told only once");
    stop(server).await;
}

#[tokio::test]
async fn a_certificate_that_nobody_renews_and_duckdns() {
    let root = tempfile::tempdir().unwrap();
    // This name leads nowhere, as if the router did not let us use it. The proxy next door still answers.
    let front = Front::new("share.test", -80, 10).await;
    let mut settings = config(root.path());
    settings.public_url = Some(format!("https://share.test:{}", front.port));
    settings.proxies = vec!["127.0.0.1/32".parse().unwrap()];
    settings.status = Some(root.path().into());
    let (server, _, admin) = ready(settings).await;
    assert!(server.app.http.set(front.trusted()).is_ok());
    front.to.store(server.address.port(), Ordering::Relaxed);
    let now = bs_core::now_ms();
    let duckdns = |minutes: i64| {
        std::fs::write(
            root.path().join("duckdns"),
            format!("{}\n", (now - minutes * MINUTE) / 1000),
        )
        .unwrap()
    };
    let look = async |at: i64| -> Vec<String> {
        health::round(&server.app, at).await.unwrap();
        let health = admin.get("/api/v1/admin/health").await.ok();
        assert_eq!(health["reach"], "unsure");
        kinds(&health)
    };
    duckdns(20);
    assert!(look(now).await.is_empty());
    assert_eq!(look(now + 6 * MINUTE).await, ["certificate"]);
    duckdns(40);
    assert_eq!(look(now + 7 * MINUTE).await, ["duckdns", "certificate"]);
    duckdns(1);
    assert_eq!(look(now + 8 * MINUTE).await, ["certificate"]);
    stop(server).await;
}

#[tokio::test]
async fn a_new_version_is_told_once() {
    let root = tempfile::tempdir().unwrap();
    let github = Service::new().await;
    *github.answer.lock().unwrap() = json!({
        "tag_name": "v99.1.0", "body": "- Faster\n- Safer", "html_url": "https://example.com/release", "published_at": "2027-01-31T12:00:00Z",
    })
    .to_string();
    let mut settings = config(root.path());
    settings.releases = github.url("/repos/x/y/releases/latest");
    let (server, stranger, admin) = ready(settings).await;
    let service = Service::new().await;
    let wish =
        json!({ "kind": "ntfy", "name": "Phone", "url": service.url("/topic"), "near": true, "events": ["update"] });
    admin.post("/api/v1/admin/channels", wish).await.ok();
    let updates = "/api/v1/admin/updates";
    assert_eq!(stranger.post(updates, json!({})).await.status, 401);
    let answer = admin.post(updates, json!({})).await.ok();
    assert_eq!(
        (&answer["update"]["version"], &answer["update"]["notes"]),
        (&json!("99.1.0"), &json!("- Faster\n- Safer"))
    );
    assert!(github.heard.lock().unwrap()[0].0.contains("user-agent: bulkshare\r\n"));
    let heard = service.wait_for(1).await;
    assert!(heard[0].0.starts_with("post / "));
    assert_eq!(
        (&heard[0].1["topic"], &heard[0].1["title"]),
        (&json!("topic"), &json!("BulkShare: BulkShare 99.1.0 is out"))
    );
    assert!(admin.get("/api/v1/session").await.ok()["news"].as_u64().unwrap() >= 1);

    // Asking again at once does not bother GitHub, and nobody is told twice.
    admin.post(updates, json!({})).await.ok();
    assert_eq!(github.heard.lock().unwrap().len(), 1);
    assert_eq!(waiting(&server.app).await, 0);

    // Without a release, or with the question switched off, there is nothing to say.
    let mut wish = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    wish["update_check"] = false.into();
    admin.json("PUT", "/api/v1/admin/settings", wish).await.ok();
    assert_eq!(admin.get("/api/v1/admin/health").await.ok()["update"], Value::Null);
    stop(server).await;
}

#[tokio::test]
async fn one_file_in_one_request() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let wish = json!({ "name": "ShareX", "scopes": ["upload"] });
    let key = admin.post("/api/v1/account/keys", wish).await.ok()["key"].clone();
    let script = stranger.token(&key);
    let picture = client::noise(3 * client::MIB + 77, 1);
    // As ShareX sends it: the file is the body, the name stands in the address.
    let answer = script
        .with("Content-Type", "image/png")
        .send("POST", "/api/v1/files?name=My%20screen%20%C3%BC.png", &picture)
        .await;
    assert_eq!(answer.status, 201);
    let answer = answer.json();
    let id = answer["id"].as_str().unwrap().to_owned();
    assert!(answer["manage"].as_str().unwrap().ends_with(&format!("/links/{id}")));
    let slug = answer["url"].as_str().unwrap().rsplit('/').next().unwrap().to_owned();
    let view = stranger.get(&format!("/api/v1/shares/{slug}")).await.ok();
    assert_eq!(
        (&view["status"], &view["files"][0]["path"]),
        (&json!("ready"), &json!("My screen ü.png"))
    );
    let file = view["files"][0]["id"].as_str().unwrap();
    assert_eq!(stranger.get(&format!("/s/{slug}/file/{file}")).await.body, picture);
    // The checksum for the zip is right too.
    let zip = stranger.get(&format!("/s/{slug}/zip")).await.body;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    std::io::copy(&mut zip.by_index(0).unwrap(), &mut std::io::sink()).unwrap();

    script
        .send("POST", "/api/v1/files?name=empty.txt&lifetime=3600000", b"")
        .await
        .ok();
    for (who, path, status) in [
        (&stranger, "/api/v1/files?name=a", 401),
        (&script, "/api/v1/files", 422),
        (&script, "/api/v1/files?name=..", 422),
        (&script, "/api/v1/files?name=a&lifetime=5", 422),
    ] {
        // Large enough that the answer would get lost if nobody read the rest.
        let refused = who.send("POST", path, &picture).await;
        assert_eq!(refused.status, status, "{path}");
        assert!(refused.json()["error"]["message"].is_string());
    }

    // Somebody who goes away in the middle leaves nothing behind.
    let mut stream = script
        .open("POST", "/api/v1/files?name=half.bin", Some(picture.len()))
        .await;
    stream.write_all(&picture[..client::MIB]).await.unwrap();
    drop(stream);
    let mut left = 9;
    for _ in 0..200 {
        let sql = "SELECT count(*) FROM shares WHERE status = 'uploading' OR (status = 'revoked' AND deleted IS NULL)";
        left = sqlx::query_scalar(sql).fetch_one(&server.app.db).await.unwrap();
        let revoked: i64 = sqlx::query_scalar("SELECT count(*) FROM shares WHERE status = 'revoked'")
            .fetch_one(&server.app.db)
            .await
            .unwrap();
        if left == 0 && revoked == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(left, 0);
    assert_eq!(std::fs::read_dir(root.path().join("files")).unwrap().count(), 2);
    stop(server).await;
}

#[tokio::test]
async fn a_full_disk_is_told_once_and_again_when_it_is_fine() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(config(root.path())).await;
    let service = Service::new().await;
    let wish =
        json!({ "kind": "webhook", "name": "Script", "url": service.url("/in"), "near": true, "events": ["health"] });
    admin.post("/api/v1/admin/channels", wish).await.ok();
    let keep = async |percent: i64| {
        let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
        settings["free_percent"] = percent.into();
        admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
        health::round(&server.app, bs_core::now_ms()).await.unwrap();
    };
    // The largest part that a server can keep free. Nobody runs tests on a disk with more room than that.
    keep(90).await;
    keep(90).await;
    let health = admin.get("/api/v1/admin/health").await.ok();
    assert_eq!(health["problems"][0]["kind"], "disk");
    let heard = service.wait_for(1).await;
    assert_eq!(heard[0].1["event"], "health");
    assert!(heard[0].1["title"].as_str().unwrap().contains("full"));
    // Only a computer with some room left can show the other half.
    keep(0).await;
    if admin.get("/api/v1/admin/health").await.ok()["problems"]
        .as_array()
        .unwrap()
        .is_empty()
    {
        let heard = service.wait_for(2).await;
        assert_eq!(heard[1].1["title"], "There is enough room on the disk again");
    }
    assert!(service.heard.lock().unwrap().len() <= 2);
    stop(server).await;
}

#[tokio::test]
async fn telegram_finds_the_chat_by_itself() {
    let root = tempfile::tempdir().unwrap();
    let telegram = Service::new().await;
    let mut settings = config(root.path());
    settings.telegram = telegram.url("");
    let (server, _, admin) = ready(settings).await;
    let channels = "/api/v1/admin/channels";
    let wish = |token: &str, chat: &str| json!({ "kind": "telegram", "name": "Telegram", "url": chat, "token": token, "near": true, "events": ["link"] });
    assert_eq!(admin.post(channels, wish("", "")).await.code(), "invalid");
    assert_eq!(admin.post(channels, wish("12:abc/../x", "")).await.code(), "invalid");
    assert_eq!(admin.post(channels, wish("12:abc", "somebody")).await.code(), "invalid");
    *telegram.answer.lock().unwrap() = r#"{"ok":true,"result":[]}"#.into();
    assert_eq!(admin.post(channels, wish("12:abc", "")).await.code(), "no_chat");
    *telegram.answer.lock().unwrap() = json!({ "ok": true, "result": [
        { "update_id": 1, "message": { "chat": { "id": 5 } } }, { "update_id": 2, "message": { "chat": { "id": -100777 } } },
    ] })
    .to_string();
    let id = admin.post(channels, wish("12:abc", "")).await.ok()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    telegram.heard.lock().unwrap().clear();
    link(&admin, "a").await;
    let heard = telegram.wait_for(1).await;
    assert!(heard[0].0.starts_with("post /bot12:abc/sendmessage "));
    assert!(!heard[0].0.contains("authorization"));
    assert_eq!(heard[0].1["chat_id"], "-100777");
    assert!(heard[0].1["text"].as_str().unwrap().contains("Alex shared 1 file"));

    telegram.status.store(400, Ordering::Relaxed);
    *telegram.answer.lock().unwrap() =
        r#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#.into();
    let answer = admin.post(&format!("{channels}/{id}/test"), json!({})).await;
    let text = String::from_utf8_lossy(&answer.body).into_owned();
    assert!(text.contains("chat not found") && !text.contains("12:abc"), "{text}");
    let list = admin.get(channels).await;
    assert!(!String::from_utf8_lossy(&list.body).contains("12:abc"));
    stop(server).await;
}
