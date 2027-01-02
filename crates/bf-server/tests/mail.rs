//! Emails: a link for people, a warning before it ends, messages about the server.

mod client;

use base64::Engine as _;
use bf_server::{Server, config::Config, tidy};
use client::{Client, config, ready, stop};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, BufReader};
use tokio::net::TcpListener;

const DAY: i64 = 24 * 60 * 60_000;

#[derive(Clone, Debug)]
struct Letter {
    to: String,
    raw: String,
    encrypted: bool,
}

impl Letter {
    /// The content, without the line breaks that only the way needs
    fn text(&self) -> String {
        let raw = self.raw.replace("=\r\n", "");
        let mut bytes = Vec::new();
        let mut rest = raw.as_bytes();
        while let Some((&first, more)) = rest.split_first() {
            let hex = more.get(..2).and_then(|two| std::str::from_utf8(two).ok());
            match hex.and_then(|two| u8::from_str_radix(two, 16).ok()) {
                Some(byte) if first == b'=' => {
                    bytes.push(byte);
                    rest = &more[2..];
                }
                _ => {
                    bytes.push(first);
                    rest = more;
                }
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    /// The code in a letter that checks an address
    fn code(&self) -> String {
        let text = self.text();
        let after = text.split("Your code is ").nth(1).unwrap();
        after[..11].to_owned()
    }
}

/// A mail server with one account. It knows no `nobody@…`.
struct Post {
    address: SocketAddr,
    root: Vec<u8>,
    letters: Arc<Mutex<Vec<Letter>>>,
    busy: Arc<AtomicBool>,
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

impl Post {
    async fn new() -> Self {
        let wish = rcgen::CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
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
        let post = Self {
            address: listener.local_addr().unwrap(),
            root: certificate.der().to_vec(),
            letters: Arc::default(),
            busy: Arc::default(),
        };
        let (letters, busy) = (post.letters.clone(), post.busy.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (letters, busy, acceptor) = (letters.clone(), busy.clone(), acceptor.clone());
                tokio::spawn(async move {
                    let mut stream: Box<dyn Stream> = Box::new(stream);
                    _ = stream.write_all(b"220 ready\r\n").await;
                    if let Some(open) = talk(stream, false, &letters, &busy).await
                        && let Ok(secure) = acceptor.accept(open).await
                    {
                        talk(Box::new(secure), true, &letters, &busy).await;
                    }
                });
            }
        });
        post
    }

    fn all(&self) -> Vec<Letter> {
        self.letters.lock().unwrap().clone()
    }

    async fn wait_for(&self, count: usize) -> Vec<Letter> {
        for _ in 0..200 {
            if self.all().len() >= count {
                return self.all();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("only {:?}", self.all());
    }

    fn wish(&self) -> Value {
        json!({ "host": "127.0.0.1", "port": self.address.port(), "user": "me", "password": "pass word", "from": "me@example.com", "near": true, "to": "kim@example.com" })
    }

    async fn set_up(&self, server: &Server, admin: &Client) {
        server.app.mail_root.set(self.root.clone()).unwrap();
        admin.json("PUT", "/api/v1/admin/mail", self.wish()).await.ok();
        self.letters.lock().unwrap().clear();
    }
}

/// Returns the stream when the other side wants to encrypt it.
async fn talk(
    stream: Box<dyn Stream>,
    encrypted: bool,
    letters: &Mutex<Vec<Letter>>,
    busy: &AtomicBool,
) -> Option<Box<dyn Stream>> {
    let mut stream = BufReader::new(stream);
    let (mut to, mut signed_in) = (String::new(), false);
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
            return None;
        }
        let word = line.split([' ', '\r']).next().unwrap().to_uppercase();
        let answer = match word.as_str() {
            "EHLO" if encrypted => "250-hello\r\n250 AUTH PLAIN",
            "EHLO" => "250-hello\r\n250 STARTTLS",
            "STARTTLS" => {
                stream.write_all(b"220 go\r\n").await.unwrap();
                return Some(stream.into_inner());
            }
            "AUTH" => {
                let secret = line.trim().rsplit(' ').next().unwrap();
                let secret = base64::engine::general_purpose::STANDARD.decode(secret).unwrap();
                signed_in = secret == b"\0me\0pass word";
                if signed_in { "235 fine" } else { "535 5.7.8 wrong login" }
            }
            _ if !signed_in => "530 sign in first",
            _ if busy.load(Ordering::Relaxed) => "451 try later",
            "MAIL" => "250 ok",
            "RCPT" if line.contains("nobody@") => "550 5.1.1 no such person",
            "RCPT" => {
                to = line.split(['<', '>']).nth(1).unwrap().to_owned();
                "250 ok"
            }
            "DATA" => {
                stream.write_all(b"354 go\r\n").await.unwrap();
                let mut data = Vec::new();
                while !data.ends_with(b"\r\n.\r\n") {
                    data.push(stream.read_u8().await.unwrap());
                }
                letters.lock().unwrap().push(Letter {
                    to: to.clone(),
                    raw: String::from_utf8(data).unwrap(),
                    encrypted,
                });
                "250 taken"
            }
            "QUIT" => "221 bye",
            _ => "250 ok",
        };
        if stream.write_all(format!("{answer}\r\n").as_bytes()).await.is_err() {
            return None;
        }
    }
}

async fn link(who: &Client, more: Value) -> Value {
    let mut body = json!({ "files": [{ "path": "Trip/a.txt", "size": 3 }] });
    body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let reserved = who.post("/api/v1/shares", body).await.ok();
    who.part(reserved["files"][0]["id"].as_str().unwrap(), 0, b"abc")
        .await
        .ok();
    let id = reserved["id"].as_str().unwrap();
    who.post(&format!("/api/v1/shares/{id}/complete"), json!({})).await.ok();
    reserved
}

fn mail_of(share: &Value) -> String {
    format!("/api/v1/shares/{}/mail", share["id"].as_str().unwrap())
}

/// Waits until nothing is on its way any more.
async fn settled(who: &Client, share: &Value) -> Vec<Value> {
    for _ in 0..200 {
        let all = who.get(&mail_of(share)).await.ok()["mails"].as_array().unwrap().clone();
        if all.iter().all(|one| one["waiting"] == false) {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("something still waits");
}

async fn start() -> (tempfile::TempDir, Config, Post, Server, Client, Client) {
    let root = tempfile::tempdir().unwrap();
    let config = config(root.path());
    let (server, stranger, admin) = ready(config.clone()).await;
    (root, config, Post::new().await, server, stranger, admin)
}

#[tokio::test]
async fn an_admin_sets_up_the_mail_server() {
    let (root, _, post, server, stranger, admin) = start().await;
    let path = "/api/v1/admin/mail";
    assert_eq!(stranger.json("PUT", path, post.wish()).await.status, 401);
    assert_eq!(admin.get("/api/v1/session").await.ok()["mail"], false);
    let refused = async |name: &str, value: Value| {
        let mut wish = post.wish();
        wish[name] = value;
        let answer = admin.json("PUT", path, wish).await.json();
        answer["error"]["message"].as_str().unwrap().to_owned()
    };
    assert!(refused("host", json!("")).await.contains("smtp.example.com"));
    assert!(refused("to", json!("kim")).await.contains("not an email address"));
    assert!(refused("near", json!(false)).await.contains("not allowed"));
    // A certificate that nobody knows
    assert!(refused("host", json!("127.0.0.1")).await.contains("certificate"));
    server.app.mail_root.set(post.root.clone()).unwrap();
    let wrong = refused("password", json!("other")).await;
    assert!(
        wrong.contains("user name or the password (5.7.8 wrong login)"),
        "{wrong}"
    );
    assert!(
        refused("to", json!("nobody@example.com"))
            .await
            .contains("no such person")
    );
    assert_eq!(
        admin.get(path).await.ok()["mail"],
        Value::Null,
        "nothing is saved before it works"
    );

    let shown = admin.json("PUT", path, post.wish()).await.ok();
    assert_eq!((&shown["mail"]["user"], &shown["waiting"]), (&json!("me"), &json!(0)));
    let first = &post.all()[0];
    assert!(first.encrypted && first.to == "kim@example.com" && first.raw.contains("Subject: It works"));
    assert!(
        first.raw.contains("From: Bulkferry <me@example.com>") && first.raw.contains("Auto-Submitted: auto-generated")
    );
    assert_eq!(admin.get("/api/v1/session").await.ok()["mail"], true);
    // Without the password, it stays as it is, but only for the same server and name.
    let mut again = post.wish();
    again.as_object_mut().unwrap().remove("password");
    admin.json("PUT", path, again.clone()).await.ok();
    again["user"] = json!("somebody");
    assert_eq!(admin.json("PUT", path, again).await.code(), "invalid");

    // The messages of the server can go this way too.
    let wish = json!({ "kind": "email", "name": "Me", "url": "me@example.com", "events": ["link"] });
    let id = admin.post("/api/v1/admin/channels", wish).await.ok()["id"].clone();
    link(&admin, json!({ "title": "Secret plan" })).await;
    let all = post.wait_for(3).await;
    let text = all[2].text();
    assert!(text.contains("Alex shared 1 file, 3 bytes.") && !text.contains("Secret plan") && !text.contains("/s/"));
    assert_eq!(admin.send("DELETE", path, b"").await.code(), "in_use");
    let channel = format!("/api/v1/admin/channels/{}", id.as_str().unwrap());
    admin.send("DELETE", &channel, b"").await.ok();
    admin.send("DELETE", path, b"").await.ok();
    assert_eq!(admin.get("/api/v1/session").await.ok()["mail"], false);
    let folder = root.path().join("data");
    stop(server).await;
    for file in ["bulkferry.db", "bulkferry.db-wal"] {
        let bytes = std::fs::read(folder.join(file)).unwrap_or_default();
        assert!(!bytes.windows(9).any(|w| w == b"pass word"), "{file}");
    }
}

#[tokio::test]
async fn a_link_goes_to_people() {
    let (_root, _, post, server, stranger, admin) = start().await;
    let share = link(
        &admin,
        json!({ "title": "Trip to Zürich", "password": "tell nobody", "lifetime": 7 * DAY }),
    )
    .await;
    let wish = json!({ "to": ["kim@example.com"] });
    assert_eq!(admin.post(&mail_of(&share), wish.clone()).await.code(), "no_mail");
    post.set_up(&server, &admin).await;
    assert_eq!(stranger.post(&mail_of(&share), wish).await.status, 401);
    let wish = json!({ "to": ["kim@example.com", "KIM@example.com", "sam@example.com", "nobody@example.com"], "message": "Look at this!\n.\nBye" });
    admin.post(&mail_of(&share), wish).await.ok();
    let all = settled(&admin, &share).await;
    let shown: Vec<_> = all
        .iter()
        .map(|one| {
            (
                one["to"].as_str().unwrap(),
                one["sent"].is_i64(),
                one["problem"].as_str(),
            )
        })
        .collect();
    assert_eq!(shown.len(), 3, "the same address gets it once");
    assert_eq!(
        (shown[1], shown[2]),
        (("sam@example.com", true, None), ("kim@example.com", true, None))
    );
    assert!(shown[0].2.unwrap().contains("no such person"));
    let letters = post.all();
    assert_eq!(letters.len(), 2);
    let text = letters[0].text();
    for part in [
        "\"Trip to Zürich\"",
        "Look at this!",
        "1 file, 3 bytes",
        "Works until: ",
        "ask Alex for it",
        share["url"].as_str().unwrap(),
    ] {
        assert!(text.contains(part), "{part} is missing in {text}");
    }
    assert!(!text.contains("tell nobody") && !text.contains("sam@example.com"));
    assert!(letters[0].raw.contains("Alex via Bulkferry") && !letters[0].raw.contains("Auto-Submitted"));

    // Old versions take room on the server, but nobody gets them.
    let added = format!("/api/v1/shares/{}", share["id"].as_str().unwrap());
    let wish = json!({ "files": [{ "path": "Trip/a.txt", "size": 5 }] });
    let newer = admin.post(&format!("{added}/files"), wish).await.ok();
    let file = newer["files"][0]["id"].as_str().unwrap();
    admin.part(file, 0, b"newer").await.ok();
    admin.post(&format!("{added}/complete"), json!({})).await.ok();
    admin
        .post(&mail_of(&share), json!({ "to": ["eve@example.com"] }))
        .await
        .ok();
    assert!(post.wait_for(3).await[2].text().contains("1 file, 5 bytes"));

    // Nobody else sees who got it, and an API key cannot send anything.
    assert_eq!(stranger.get(&mail_of(&share)).await.status, 401);
    let key = json!({ "name": "Script", "scopes": ["read", "upload", "manage"] });
    let key = admin.post("/api/v1/account/keys", key).await;
    let script = stranger.token(&key.json()["key"]);
    let wish = json!({ "to": ["kim@example.com"] });
    assert_eq!(script.post(&mail_of(&share), wish.clone()).await.status, 403);
    // Too many at once, and too many in a day
    let many = |n: usize| json!({ "to": (0..n).map(|i| format!("p{i}@example.com")).collect::<Vec<_>>() });
    assert_eq!(admin.post(&mail_of(&share), many(21)).await.code(), "invalid");
    post.busy.store(true, Ordering::Relaxed);
    for _ in 0..4 {
        admin.post(&mail_of(&share), many(20)).await.ok();
    }
    assert_eq!(admin.post(&mail_of(&share), many(20)).await.code(), "too_many_mails");
    stop(server).await;
}

#[tokio::test]
async fn letters_wait_for_a_mail_server_that_is_busy() {
    let (_root, config, post, server, _, admin) = start().await;
    post.set_up(&server, &admin).await;
    let (first, second) = (link(&admin, json!({})).await, link(&admin, json!({})).await);
    post.busy.store(true, Ordering::Relaxed);
    let wish = json!({ "to": ["kim@example.com"] });
    admin.post(&mail_of(&first), wish.clone()).await.ok();
    admin.post(&mail_of(&second), wish).await.ok();
    let mut state = Value::Null;
    for _ in 0..100 {
        state = admin.get("/api/v1/admin/mail").await.ok();
        if !state["problem"].is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(state["waiting"], 2);
    assert!(state["problem"].as_str().unwrap().contains("wants to wait"), "{state}");
    let path = format!("/api/v1/shares/{}", second["id"].as_str().unwrap());
    admin.send("DELETE", &path, b"").await.ok();
    stop(server).await;

    // After a restart they go on. The link that is gone meanwhile leads nowhere, so nobody gets it.
    post.busy.store(false, Ordering::Relaxed);
    let server = Server::start(config).await.unwrap();
    server.app.mail_root.set(post.root.clone()).unwrap();
    sqlx::query("UPDATE mails SET next = 0 WHERE next IS NOT NULL")
        .execute(&server.app.db)
        .await
        .unwrap();
    server.app.letters.notify_one();
    post.wait_for(1).await;
    for _ in 0..100 {
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM mails WHERE next IS NOT NULL OR letter IS NOT NULL")
            .fetch_one(&server.app.db)
            .await
            .unwrap();
        if left == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let problems: Vec<Option<String>> = sqlx::query_scalar("SELECT problem FROM mails ORDER BY id")
        .fetch_all(&server.app.db)
        .await
        .unwrap();
    assert_eq!(
        problems,
        [None, Some("The link ended before the email was sent".into())]
    );
    let letters = post.all();
    assert!(letters.len() == 1 && letters[0].text().contains(first["url"].as_str().unwrap()));
    stop(server).await;
}

#[tokio::test]
async fn codes_for_an_address_cannot_be_guessed_or_sent_without_end() {
    let (_root, _, post, server, stranger, admin) = start().await;
    post.set_up(&server, &admin).await;
    let invite = admin.post("/api/v1/admin/invites", json!({ "limits": {} })).await.ok();
    let accept = json!({ "token": invite["token"], "name": "Kim", "password": client::PASSWORD });
    let kim = stranger.signed_in(&stranger.post("/api/v1/invites/accept", accept).await);
    let own = "/api/v1/account/mail";
    let ask = json!({ "address": "me@example.com" });
    let with = |code: &str| json!({ "address": "me@example.com", "code": code });

    // One letter and nine guesses, and then also the right code comes too late.
    admin.post(own, ask.clone()).await.ok();
    let code = post.all()[0].code();
    assert_eq!(kim.post(own, with(&code)).await.code(), "invalid", "it belongs to Alex");
    for _ in 0..9 {
        assert_eq!(admin.post(own, with("aaaaa-aaaaa")).await.code(), "invalid");
    }
    for body in [with(&code), ask.clone()] {
        let answer = admin.post(own, body).await;
        assert_eq!((answer.status, answer.code().as_str()), (429, "too_many"));
    }
    assert_eq!(admin.get("/api/v1/account").await.ok()["mail"], Value::Null);
    assert_eq!(post.all().len(), 1);

    // Kim always enters the right code, which allows the next guesses, but not more than 20 letters a day.
    for sent in 2..22 {
        kim.post(own, ask.clone()).await.ok();
        let all = post.all();
        assert_eq!(all.len(), sent);
        kim.post(own, with(&all[sent - 1].code())).await.ok();
    }
    let answer = kim.post(own, ask).await;
    let wait: u64 = answer.header("retry-after").unwrap().parse().unwrap();
    assert!(answer.status == 429 && wait > 23 * 60 * 60, "{wait}");
    let text = answer.json()["error"]["message"].as_str().unwrap().to_owned();
    assert!(text.contains("Wait 24 hours"), "{text}");
    assert_eq!(post.all().len(), 21);

    // A code works in the hour when it was made and in the next one, as the letter says.
    let id: String = sqlx::query_scalar("SELECT id FROM users WHERE name = 'Kim'")
        .fetch_one(&server.app.db)
        .await
        .unwrap();
    let made = |hours: i64| {
        let hour = bf_core::now_ms() / (60 * 60_000) - hours;
        let sign = server
            .app
            .key
            .sign("mail address", &format!("{id} me@example.com {hour}"));
        let letter = |byte: u8| char::from(b"abcdefghijkmnpqrstuvwxyz23456789"[usize::from(byte) % 32]);
        sign.bytes().take(10).map(letter).collect::<String>()
    };
    assert_eq!(kim.post(own, with(&made(2))).await.code(), "invalid");
    kim.post(own, with(&made(1))).await.ok();
    stop(server).await;
}

#[tokio::test]
async fn people_hear_about_links_that_end() {
    let (_root, _, post, server, _, admin) = start().await;
    let own = "/api/v1/account/mail";
    let address = json!({ "address": "alex@example.com" });
    assert_eq!(admin.post(own, address.clone()).await.code(), "not_sent");
    post.set_up(&server, &admin).await;
    // Only whoever reads the letters there can use the address.
    admin.post(own, address).await.ok();
    let code = post.all()[0].code();
    let other = json!({ "address": "other@example.com", "code": code });
    assert_eq!(admin.post(own, other).await.code(), "invalid");
    assert_eq!(admin.get("/api/v1/account").await.ok()["mail"], Value::Null);
    let right = json!({ "address": "alex@example.com", "code": code.to_uppercase() });
    admin.post(own, right).await.ok();
    assert_eq!(admin.get("/api/v1/account").await.ok()["mail"], "alex@example.com");

    let long = link(&admin, json!({ "title": "Long", "lifetime": 7 * DAY })).await;
    let longer = link(&admin, json!({ "lifetime": 8 * DAY })).await;
    link(&admin, json!({ "title": "Short", "lifetime": DAY / 2 })).await;
    link(&admin, json!({ "title": "Ever", "lifetime": null })).await;
    let app = &server.app;
    tidy::round(app).await.unwrap();
    let end = async |share: &Value, hours: i64| {
        sqlx::query("UPDATE shares SET expires = ? WHERE id = ?")
            .bind(bf_core::now_ms() + hours * 60 * 60_000)
            .bind(share["id"].as_str().unwrap())
            .execute(&app.db)
            .await
            .unwrap();
    };
    // Somebody who shortens a link knows that it ends.
    let path = format!("/api/v1/shares/{}", long["id"].as_str().unwrap());
    admin.json("PATCH", &path, json!({ "lifetime": DAY / 2 })).await.ok();
    tidy::round(app).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(post.all().len(), 1, "{:?}", post.all());

    // One letter for both, although one of them has a little more time
    admin.json("PATCH", &path, json!({ "lifetime": 7 * DAY })).await.ok();
    tidy::round(app).await.unwrap();
    end(&long, 23).await;
    end(&longer, 40).await;
    tidy::round(app).await.unwrap();
    let all = post.wait_for(2).await;
    assert_eq!(all[1].to, "alex@example.com");
    let text = all[1].text();
    assert!(
        text.contains("2 of your links end soon") && text.contains("Long: until ") && text.contains("Trip: until ")
    );
    assert!(!text.contains("Short"));
    for _ in 0..3 {
        tidy::round(app).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(post.all().len(), 2, "once is enough");

    // At the end of a room, the files of everybody in it are gone.
    let wish = json!({ "title": "Trip to the sea", "lifetime": 7 * DAY });
    let room = admin.post("/api/v1/rooms", wish).await.ok();
    tidy::round(app).await.unwrap();
    sqlx::query("UPDATE rooms SET expires = ? WHERE id = ?")
        .bind(bf_core::now_ms() + DAY - 60_000)
        .bind(room["id"].as_str().unwrap())
        .execute(&app.db)
        .await
        .unwrap();
    for _ in 0..3 {
        tidy::round(app).await.unwrap();
    }
    let text = post.wait_for(3).await[2].text();
    assert!(
        text.contains("Your room \"Trip to the sea\" ends soon") && text.contains("Trip to the sea: until "),
        "{text}"
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(post.all().len(), 3, "once is enough");

    admin.send("DELETE", own, b"").await.ok();
    assert_eq!(admin.get("/api/v1/account").await.ok()["mail"], Value::Null);
    stop(server).await;
}

/// Stands in for ClamAV and finds something in every file.
async fn suspicious_scanner() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut command = Vec::new();
                while let byte @ 1.. = stream.read_u8().await? {
                    command.push(byte);
                }
                if command == b"zVERSION" {
                    return stream.write_all(b"ClamAV 1.5.5\0").await;
                }
                while let size @ 1.. = stream.read_u32().await? {
                    stream.read_exact(&mut vec![0; size as usize]).await?;
                }
                stream.write_all(b"stream: Test.Virus-1 FOUND\0").await
            });
        }
    });
    address
}

#[tokio::test]
async fn many_viruses_are_one_letter() {
    let root = tempfile::tempdir().unwrap();
    let config = Config {
        scanner: Some(suspicious_scanner().await),
        ..config(root.path())
    };
    let (server, stranger, admin) = ready(config).await;
    let post = Post::new().await;
    post.set_up(&server, &admin).await;
    server.app.scanner.hurry();
    let own = "/api/v1/account/mail";
    let mut wish = json!({ "address": "alex@example.com" });
    admin.post(own, wish.clone()).await.ok();
    wish["code"] = post.wait_for(1).await[0].code().into();
    admin.post(own, wish).await.ok();
    let channel = json!({ "kind": "email", "name": "Me", "url": "admin@example.com", "events": ["health"] });
    admin.post("/api/v1/admin/channels", channel).await.ok();
    post.letters.lock().unwrap().clear();
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].take();
    settings["scan"] = json!(true);
    admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();

    // A stranger can send as many as they want through a link for receiving.
    let request = admin.post("/api/v1/requests", json!({ "title": "Photos" })).await.ok();
    let slug = request["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let files: Vec<Value> = (0..12)
        .map(|n| json!({ "path": format!("{n}.exe"), "size": 3 }))
        .collect();
    let share = stranger
        .post(&format!("/api/v1/requests/{slug}/shares"), json!({ "files": files }))
        .await
        .ok();
    let sender = stranger.token(&share["upload_token"]);
    for file in share["files"].as_array().unwrap() {
        sender.part(file["id"].as_str().unwrap(), 0, b"bad").await.ok();
    }
    let id = share["id"].as_str().unwrap();
    sender
        .post(&format!("/api/v1/shares/{id}/complete"), json!({}))
        .await
        .ok();
    for _ in 0..200 {
        if admin.get("/api/v1/admin/scanner").await.ok()["infected"] == 12 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(admin.get("/api/v1/admin/scanner").await.ok()["infected"], 12);
    post.wait_for(2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let letters = post.all();
    let to = |who: &str| letters.iter().filter(|letter| letter.to == who).collect::<Vec<_>>();
    let (owner, channel) = (to("alex@example.com"), to("admin@example.com"));
    assert_eq!((owner.len(), channel.len()), (1, 1), "{letters:#?}");
    let words = owner[0].text();
    assert!(
        words.contains("A virus was found") && words.contains("Photos: Test.Virus-1") && !words.contains(".exe"),
        "{words}"
    );
    let logs = admin.get("/api/v1/admin/logs").await.ok()["entries"].to_string();
    assert_eq!(logs.matches("A virus was found").count(), 12, "the log has all of them");
    stop(server).await;
}
