//! Signing in with an account of another service, against a small service that speaks OpenID Connect.

mod client;

use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bs_server::Config;
use client::{Answer, Client, PASSWORD, config, ready, stop};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

const SECRET: &str = "s3cret & more";

#[derive(Default)]
struct State {
    /// Who signs in there next
    who: Value,
    /// Codes that were given out, with the challenge
    codes: HashMap<String, String>,
}

struct Service {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
}

fn pairs(text: &str) -> HashMap<String, String> {
    let plain = |text: &str| {
        let mut out = Vec::new();
        let mut bytes = text.bytes();
        while let Some(b) = bytes.next() {
            out.push(match b {
                b'+' => b' ',
                b'%' => {
                    let hex = [bytes.next().unwrap(), bytes.next().unwrap()];
                    u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap()
                }
                b => b,
            });
        }
        String::from_utf8(out).unwrap()
    };
    let pairs = text.split('&').filter_map(|pair| pair.split_once('='));
    pairs.map(|(name, value)| (plain(name), plain(value))).collect()
}

impl Service {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let state: Arc<Mutex<State>> = Arc::default();
        let inside = state.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut all = Vec::new();
                let (head, body) = loop {
                    if stream.read_buf(&mut all).await.unwrap_or(0) == 0 {
                        break (String::new(), String::new());
                    }
                    let text = String::from_utf8_lossy(&all).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head.lines().find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length: ")
                            .map(|n| n.parse::<usize>().unwrap())
                    });
                    if body.len() >= length.unwrap_or(0) {
                        break (head.to_owned(), body.to_owned());
                    }
                };
                let (status, answer) = Self::answer(address, &inside, &head, &body);
                let answer = answer.to_string();
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        Self { address, state }
    }

    fn answer(address: SocketAddr, state: &Mutex<State>, head: &str, body: &str) -> (u16, Value) {
        let path = head.split(' ').nth(1).unwrap_or_default();
        let mut state = state.lock().unwrap();
        match path {
            "/realm/.well-known/openid-configuration" => (
                200,
                json!({
                    "issuer": format!("http://{address}/realm"), "authorization_endpoint": format!("http://{address}/realm/authorize?tenant=1"),
                    "token_endpoint": format!("http://{address}/realm/token"), "userinfo_endpoint": format!("http://{address}/realm/me"),
                }),
            ),
            "/realm/token" => {
                let form = pairs(body);
                let expected = format!(
                    "authorization: basic {}",
                    base64::engine::general_purpose::STANDARD.encode("bulkshare:s3cret+%26+more")
                )
                .to_lowercase();
                let challenge = state.codes.remove(&form["code"]);
                let proof = URL_SAFE_NO_PAD.encode(digest(&SHA256, form["code_verifier"].as_bytes()));
                if !head.to_lowercase().contains(&expected) {
                    (
                        401,
                        json!({ "error": "invalid_client", "error_description": "Wrong secret" }),
                    )
                } else if challenge != Some(proof)
                    || !form["redirect_uri"].starts_with("https://share.example.com/api/v1/session/with/")
                {
                    (400, json!({ "error": "invalid_grant" }))
                } else {
                    (200, json!({ "access_token": "key-1", "token_type": "Bearer" }))
                }
            }
            "/realm/me" if head.contains("Bearer key-1") => (200, state.who.clone()),
            _ => (404, json!({})),
        }
    }

    /// What the browser does there: signs in, and comes back with a code.
    fn visit(&self, place: &str) -> String {
        let form = pairs(place.split_once('?').unwrap().1);
        assert_eq!(
            (
                form["tenant"].as_str(),
                form["scope"].as_str(),
                form["code_challenge_method"].as_str()
            ),
            ("1", "openid profile", "S256")
        );
        assert!(place.starts_with(&format!("http://{}/realm/authorize", self.address)));
        let code = format!("code-{}", self.state.lock().unwrap().codes.len());
        self.state
            .lock()
            .unwrap()
            .codes
            .insert(code.clone(), form["code_challenge"].clone());
        format!(
            "{}?code={code}&state={}",
            form["redirect_uri"].strip_prefix("https://share.example.com").unwrap(),
            form["state"]
        )
    }
}

fn outside(client: &Client) -> Client {
    client
        .with("Host", "share.example.com")
        .with("X-Forwarded-Proto", "https")
        .with("X-Forwarded-For", "203.0.113.10")
}

fn cookies(answer: &Answer) -> Vec<String> {
    let lines = answer.head.lines().filter_map(|line| line.strip_prefix("set-cookie: "));
    lines.map(|line| line.split(';').next().unwrap().to_owned()).collect()
}

/// Goes there and back. Returns the last answer.
async fn travel(who: &Client, service: &Service, id: &str, query: &str) -> Answer {
    let begin = who.get(&format!("/api/v1/session/with/{id}{query}")).await;
    assert_eq!(begin.status, 303, "{}", String::from_utf8_lossy(&begin.body));
    let back = service.visit(begin.header("location").unwrap());
    let mut browser = who.clone();
    let signin = begin.cookie();
    match browser.headers.iter_mut().find(|(name, _)| name == "Cookie") {
        Some((_, cookie)) => *cookie = format!("{cookie}; {signin}"),
        None => browser.headers.push(("Cookie".into(), signin)),
    }
    browser.get(&back).await
}

async fn problem(who: &Client, answer: &Answer) -> String {
    let cookie = cookies(answer)
        .into_iter()
        .find(|cookie| cookie.starts_with("bulkshare_problem"))
        .expect("a problem");
    let state = who.with("Cookie", &cookie).get("/api/v1/session").await;
    assert!(state.header("set-cookie").unwrap().contains("Max-Age=0"), "shown once");
    state.json()["problem"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn an_account_of_another_service() {
    let root = tempfile::tempdir().unwrap();
    let settings = Config {
        public_url: Some("https://share.example.com".into()),
        proxies: vec!["127.0.0.1/32".parse().unwrap()],
        ..config(root.path())
    };
    let (server, home, at_home) = ready(settings).await;
    let service = Service::new().await;
    let visitor = outside(&home);
    let mut alex = visitor.clone();
    let signed = visitor
        .post("/api/v1/session", json!({ "name": "Alex", "password": PASSWORD }))
        .await;
    alex.headers.push(("Cookie".into(), signed.cookie()));
    let alex_writes = alex.with("Origin", "https://share.example.com");

    let providers = "/api/v1/admin/providers";
    let next = at_home.get(providers).await.ok()["next"].clone();
    let id = next["id"].as_str().unwrap().to_owned();
    assert_eq!(
        next["back"],
        format!("https://share.example.com/api/v1/session/with/{id}/back")
    );
    let mut wish = json!({ "id": id, "name": "Home ID", "issuer": format!("http://{}/wrong", service.address), "client_id": "bulkshare", "secret": "wrong" });
    assert_eq!(home.post(providers, wish.clone()).await.status, 401);
    assert_eq!(at_home.post(providers, wish.clone()).await.code(), "service_trouble");
    wish["issuer"] = format!("http://{}/realm/", service.address).into();
    at_home.post(providers, wish).await.ok();
    let state = visitor.get("/api/v1/session").await.ok();
    assert_eq!(state["services"][0]["name"], "Home ID");
    assert_eq!(
        home.get("/api/v1/session").await.ok()["services"],
        json!([]),
        "only on the public address"
    );

    // A wrong secret says so.
    service.state.lock().unwrap().who = json!({ "sub": "77", "preferred_username": "alex@home" });
    let answer = travel(&visitor, &service, &id, "").await;
    assert!(problem(&visitor, &answer).await.contains("Wrong secret"));
    let change = json!({ "name": "Home ID", "signup": false, "secret": SECRET });
    at_home.json("PATCH", &format!("{providers}/{id}"), change).await.ok();
    let list = at_home.get(providers).await;
    assert!(!String::from_utf8_lossy(&list.body).contains("s3cret"));

    // A stranger gets no account.
    let answer = travel(&visitor, &service, &id, "").await;
    assert!(
        problem(&visitor, &answer)
            .await
            .contains("connect Home ID under Account")
    );

    // Alex connects it, and signs in with it.
    let go = alex_writes
        .post(&format!("/api/v1/account/services/{id}"), json!({}))
        .await
        .ok();
    assert_eq!(go["go"], format!("/api/v1/session/with/{id}?link=true"));
    let answer = travel(&alex, &service, &id, "?link=true").await;
    assert_eq!((answer.status, answer.header("location")), (303, Some("/account")));
    assert_eq!(
        alex.get("/api/v1/account").await.ok()["services"][0]["known_as"],
        "alex@home"
    );
    let answer = travel(&visitor, &service, &id, "").await;
    assert_eq!(answer.header("location"), Some("/"));
    let inside = visitor.with("Cookie", &answer.cookie());
    assert_eq!(inside.get("/api/v1/session").await.ok()["user"]["name"], "Alex");

    // The way back works once, and only in the browser that began.
    let begin = visitor.get(&format!("/api/v1/session/with/{id}")).await;
    let back = service.visit(begin.header("location").unwrap());
    let other = visitor.get(&back).await;
    assert!(problem(&visitor, &other).await.contains("another browser"));
    let late = visitor.with("Cookie", &begin.cookie()).get(&back).await;
    assert!(problem(&visitor, &late).await.contains("too long"));

    // Now new people may come. They are never admins and have no password.
    let change = json!({ "name": "Home ID", "signup": true });
    at_home.json("PATCH", &format!("{providers}/{id}"), change).await.ok();
    service.state.lock().unwrap().who = json!({ "sub": "78", "name": "Alex" });
    let answer = travel(&visitor, &service, &id, "").await;
    let mut guest = visitor.clone();
    guest.headers.push(("Cookie".into(), answer.cookie()));
    let guest = guest.with("Origin", "https://share.example.com");
    let state = guest.get("/api/v1/session").await.ok();
    assert_eq!(
        (&state["user"]["name"], &state["user"]["role"], &state["has_password"]),
        (&json!("Alex 2"), &json!("user"), &json!(false))
    );
    for password in ["", "x"] {
        let answer = visitor
            .post("/api/v1/session", json!({ "name": "Alex 2", "password": password }))
            .await;
        assert_eq!(answer.code(), "wrong_login");
    }
    let path = format!("/api/v1/account/services/{id}");
    assert_eq!(guest.send("DELETE", &path, b"").await.code(), "last_way");
    let set = json!({ "new": "my first password" });
    guest.json("PUT", "/api/v1/account/password", set).await.ok();
    guest.send("DELETE", &path, b"").await.ok();
    let answer = visitor
        .post(
            "/api/v1/session",
            json!({ "name": "Alex 2", "password": "my first password" }),
        )
        .await;
    assert_eq!(answer.status, 200);

    // The database sees no capital letter in Æ, and still two people cannot have one name.
    for (number, name) in [("79", "Ærø"), ("80", "Ærø")] {
        service.state.lock().unwrap().who = json!({ "sub": number, "name": name });
        let answer = travel(&visitor, &service, &id, "").await;
        let inside = visitor.with("Cookie", &answer.cookie());
        let state = inside.get("/api/v1/session").await.ok();
        let expected = if number == "79" { "Ærø" } else { "Ærø 2" };
        assert_eq!(state["user"]["name"], expected);
    }

    at_home.send("DELETE", &format!("{providers}/{id}"), b"").await.ok();
    assert_eq!(alex.get("/api/v1/account").await.ok()["services"], json!([]));
    stop(server).await;
}
