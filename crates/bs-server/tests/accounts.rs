//! Accounts, roles, second steps, keys, moderation, logs and backups against a real server.

mod client;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bs_server::crypt::totp;
use bs_server::{Config, Server, session};
use client::{Answer, Client, PASSWORD, config, ready, stop};
use serde_json::{Value, json};
use std::time::Duration;

async fn login(who: &Client, name: &str, password: &str, code: Option<&str>) -> Answer {
    who.post(
        "/api/v1/session",
        json!({ "name": name, "password": password, "code": code }),
    )
    .await
}

/// The sender of an upload with one small file
async fn upload(who: &Client) -> Value {
    let share = who
        .post(
            "/api/v1/shares",
            json!({ "files": [{ "path": "secret plan.txt", "size": 5 }] }),
        )
        .await
        .ok();
    who.part(share["files"][0]["id"].as_str().unwrap(), 0, b"hello")
        .await
        .ok();
    who.post(
        &format!("/api/v1/shares/{}/complete", share["id"].as_str().unwrap()),
        json!({}),
    )
    .await
    .ok();
    share
}

async fn join(stranger: &Client, admin: &Client, name: &str, limits: Value) -> Client {
    let invite = admin
        .post("/api/v1/admin/invites", json!({ "limits": limits }))
        .await
        .ok();
    let accept = json!({ "token": invite["token"], "name": name, "password": PASSWORD });
    let member = stranger.signed_in(&stranger.post("/api/v1/invites/accept", accept.clone()).await);
    assert_eq!(
        stranger.post("/api/v1/invites/accept", accept).await.code(),
        "invite_gone",
        "works once"
    );
    member
}

#[tokio::test]
async fn setup_and_signing_in() {
    let root = tempfile::tempdir().unwrap();
    let server = Server::start(config(root.path())).await.unwrap();
    let stranger = Client::new(server.address);
    let state = stranger.get("/api/v1/session").await.ok();
    assert_eq!(
        (&state["setup_needed"], &state["user"], &state["https"]),
        (&json!(true), &Value::Null, &json!(false))
    );
    assert!(state["warning"].as_str().unwrap().contains("not encrypted"));

    let code = server.app.setup_code.lock().unwrap().clone().unwrap();
    let setup = async |code: &str, password: &str| {
        stranger
            .post(
                "/api/v1/setup",
                json!({ "code": code, "name": "Alex", "password": password }),
            )
            .await
    };
    assert_eq!(setup("aaaaa-aaaaa", PASSWORD).await.code(), "wrong_code");
    assert_eq!(setup(&code, "short").await.code(), "invalid");
    let admin = stranger.signed_in(&setup(&code.to_uppercase(), PASSWORD).await);
    assert_eq!(setup(&code, PASSWORD).await.code(), "set_up", "only once");
    assert_eq!(admin.get("/api/v1/session").await.ok()["user"]["role"], "admin");

    // Another page, or a request that does not say where it comes from
    let cookie = &admin.headers[0].1;
    let forged = stranger.with("Cookie", cookie);
    let lock = json!({ "password": PASSWORD });
    assert_eq!(
        forged
            .with("Origin", "https://evil.example.com")
            .post("/api/v1/session/confirm", lock.clone())
            .await
            .status,
        403
    );
    assert_eq!(
        forged
            .with("Origin", "null")
            .post("/api/v1/session/confirm", lock.clone())
            .await
            .status,
        403
    );
    assert_eq!(forged.post("/api/v1/session/confirm", lock.clone()).await.status, 403);
    admin.post("/api/v1/session/confirm", lock).await.ok();

    let again = stranger.signed_in(&login(&stranger, " ALEX ", PASSWORD, None).await);
    let change = json!({ "old": PASSWORD, "new": "another long password" });
    again.json("PUT", "/api/v1/account/password", change).await.ok();
    assert_eq!(
        admin.get("/api/v1/account").await.status,
        401,
        "signed out everywhere else"
    );
    again.send("DELETE", "/api/v1/session", b"").await.ok();
    assert_eq!(again.get("/api/v1/account").await.status, 401);

    let unknown = login(&stranger, "nobody", PASSWORD, None).await;
    let wrong = login(&stranger, "Alex", PASSWORD, None).await;
    assert_eq!(unknown.json(), wrong.json(), "nobody can find out which names exist");
    for _ in 0..8 {
        login(&stranger, "Alex", "guess", None).await;
    }
    assert_eq!(
        login(&stranger, "Alex", "another long password", None).await.status,
        429
    );

    // The way back in
    let (name, password) = session::reset_admin(&server.app.db, None).await.unwrap();
    assert_eq!(name, "Alex");
    let hash: String = sqlx::query_scalar("SELECT password FROM users")
        .fetch_one(&server.app.db)
        .await
        .unwrap();
    assert!(bs_server::crypt::check_password(&password, Some(&hash)).await);
    assert!(session::reset_admin(&server.app.db, Some("nobody")).await.is_err());
    stop(server).await;
}

#[tokio::test]
async fn members_see_and_change_only_their_own_things() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let sam = join(
        &stranger,
        &admin,
        "Sam",
        json!({ "storage_limit": 12, "share_limit": 8, "lifetime_limit": 3_600_000 }),
    )
    .await;
    let kim = join(&stranger, &admin, "Kim", json!({})).await;
    let share = upload(&sam).await;
    assert_eq!(
        share["lifetime"], 3_600_000,
        "the usual week is shortened to the own limit"
    );
    let own = format!("/api/v1/shares/{}", share["id"].as_str().unwrap());
    assert_eq!(kim.get(&format!("{own}/details")).await.status, 404);
    assert_eq!(kim.json("PATCH", &own, json!({ "password": null })).await.status, 404);
    assert_eq!(kim.send("DELETE", &own, b"").await.status, 404);
    assert_eq!(kim.get("/api/v1/shares").await.ok()["shares"], json!([]));
    assert_eq!(kim.get("/api/v1/shares?all=true").await.status, 403);
    assert_eq!(
        admin.get("/api/v1/shares?all=true").await.ok()["shares"][0]["owner"],
        "Sam"
    );
    for path in [
        "settings",
        "storage",
        "logs",
        "logs/live",
        "logs/export",
        "audit",
        "blocked",
        "users",
        "invites",
    ] {
        assert_eq!(sam.get(&format!("/api/v1/admin/{path}")).await.status, 403, "{path}");
        assert_eq!(
            stranger.get(&format!("/api/v1/admin/{path}")).await.status,
            401,
            "{path}"
        );
    }

    let new = async |size: i64| {
        sam.post("/api/v1/shares", json!({ "files": [{ "path": "a", "size": size }] }))
            .await
    };
    assert_eq!(new(9).await.code(), "too_large");
    assert_eq!(new(8).await.code(), "storage_full");

    let users = admin.get("/api/v1/admin/users").await.ok();
    let id = |name: &str| {
        let user = users["users"]
            .as_array()
            .unwrap()
            .iter()
            .find(|user| user["name"] == name)
            .unwrap();
        format!("/api/v1/admin/users/{}", user["id"].as_str().unwrap())
    };
    assert_eq!(
        admin.json("PATCH", &id("Alex"), json!({ "role": "user" })).await.code(),
        "last_admin"
    );
    assert_eq!(admin.send("DELETE", &id("Alex"), b"").await.code(), "yourself");
    admin
        .json("PATCH", &id("Sam"), json!({ "storage_limit": null }))
        .await
        .ok();
    new(8).await.ok();
    admin.json("PATCH", &id("Kim"), json!({ "active": false })).await.ok();
    assert_eq!(kim.get("/api/v1/account").await.status, 401);
    assert_eq!(login(&stranger, "Kim", PASSWORD, None).await.code(), "wrong_login");

    // Whoever sits down at an open browser cannot do much.
    sqlx::query("UPDATE sessions SET confirmed = 0")
        .execute(&server.app.db)
        .await
        .unwrap();
    assert_eq!(admin.send("DELETE", &id("Sam"), b"").await.code(), "confirm");
    admin
        .post("/api/v1/session/confirm", json!({ "password": PASSWORD }))
        .await
        .ok();
    admin.send("DELETE", &id("Sam"), b"").await.ok();
    assert_eq!(
        stranger
            .get(&format!("/s/{}/zip", share["slug"].as_str().unwrap()))
            .await
            .code(),
        "revoked"
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!root.path().join("files").join(share["id"].as_str().unwrap()).exists());

    let audit = admin.get("/api/v1/admin/audit").await.ok();
    let last = &audit["entries"][0];
    assert_eq!(
        (&last["user_name"], &last["action"], &last["target"]),
        (&json!("Alex"), &json!("user.remove"), &json!("Sam"))
    );
    stop(server).await;
}

fn from_base32(text: &str) -> Vec<u8> {
    let (mut bits, mut count, mut out) = (0u64, 0, Vec::new());
    for c in text.chars() {
        bits = bits << 5 | "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".find(c).unwrap() as u64;
        count += 5;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

#[tokio::test]
async fn an_authenticator_app_and_recovery_codes() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let new = admin.post("/api/v1/account/authenticator", json!({})).await.ok();
    let secret = from_base32(new["secret"].as_str().unwrap());
    let step = bs_core::now_ms() / 1000 / totp::STEP_SECONDS;
    let add = async |code: &str| {
        admin
            .json(
                "PUT",
                "/api/v1/account/authenticator",
                json!({ "proof": new["proof"], "code": code }),
            )
            .await
    };
    assert_eq!(add("000000").await.code(), "invalid");
    // The code of the last 30 seconds still counts, so the next one stays unused for signing in.
    let codes = add(&totp::code(&secret, step - 1)).await.ok()["recovery_codes"].clone();
    assert_eq!(codes.as_array().unwrap().len(), 10);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT totp FROM users")
        .fetch_one(&server.app.db)
        .await
        .unwrap();
    assert!(
        !stored.windows(secret.len()).any(|w| w == secret),
        "encrypted in the database"
    );

    let asked = login(&stranger, "Alex", PASSWORD, None).await;
    assert_eq!(
        (asked.code().as_str(), &asked.json()["error"]["authenticator"]),
        ("second_step", &json!(true))
    );
    assert_eq!(
        login(&stranger, "Alex", "wrong", Some("123456")).await.code(),
        "wrong_login",
        "says nothing about the second step"
    );
    let code = totp::code(&secret, step);
    stranger.signed_in(&login(&stranger, "Alex", PASSWORD, Some(&code)).await);
    assert_eq!(
        login(&stranger, "Alex", PASSWORD, Some(&code)).await.code(),
        "wrong_code",
        "a code works once"
    );
    let recovery = codes[3].as_str().unwrap().to_uppercase();
    let inside = stranger.signed_in(&login(&stranger, "Alex", PASSWORD, Some(&recovery)).await);
    assert_eq!(
        login(&stranger, "Alex", PASSWORD, Some(&recovery)).await.code(),
        "wrong_code"
    );
    assert_eq!(inside.get("/api/v1/account").await.ok()["recovery_codes"], 9);
    inside.send("DELETE", "/api/v1/account/authenticator", b"").await.ok();
    assert_eq!(inside.get("/api/v1/account").await.ok()["recovery_codes"], 0);
    stranger.signed_in(&login(&stranger, "Alex", PASSWORD, None).await);
    stop(server).await;
}

/// What a phone or a security key does.
struct Device {
    key: EcdsaKeyPair,
    id: [u8; 16],
}

impl Device {
    fn new() -> Self {
        Self {
            key: EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING).unwrap(),
            id: bs_server::crypt::random(),
        }
    }

    fn client_data(kind: &str, options: &Value, origin: &str) -> Vec<u8> {
        json!({ "type": kind, "challenge": options["publicKey"]["challenge"], "origin": origin, "crossOrigin": false })
            .to_string()
            .into_bytes()
    }

    fn data(rp: &str, flags: u8, count: u32) -> Vec<u8> {
        [digest(&SHA256, rp.as_bytes()).as_ref(), &[flags], &count.to_be_bytes()].concat()
    }

    fn register(&self, options: &Value, origin: &str) -> Value {
        let point = self.key.public_key().as_ref();
        let key = [
            &[0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32],
            &point[1..33],
            &[0x22, 0x58, 32],
            &point[33..],
        ]
        .concat();
        let data = [
            &Self::data("share.example.com", 0x45, 0)[..],
            &[0; 16],
            &[0, 16],
            &self.id,
            &key,
        ]
        .concat();
        let mut object = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58".to_vec();
        object.push(data.len() as u8);
        object.extend(&data);
        self.credential(json!({
            "attestationObject": URL_SAFE_NO_PAD.encode(object),
            "clientDataJSON": URL_SAFE_NO_PAD.encode(Self::client_data("webauthn.create", options, origin)),
        }))
    }

    fn sign_in(&self, options: &Value, origin: &str, flags: u8) -> Value {
        let data = Self::data("share.example.com", flags, 0);
        let client = Self::client_data("webauthn.get", options, origin);
        let message = [&data[..], digest(&SHA256, &client).as_ref()].concat();
        let signature = self.key.sign(&aws_lc_rs::rand::SystemRandom::new(), &message).unwrap();
        self.credential(json!({
            "authenticatorData": URL_SAFE_NO_PAD.encode(data),
            "clientDataJSON": URL_SAFE_NO_PAD.encode(client),
            "signature": URL_SAFE_NO_PAD.encode(signature),
        }))
    }

    fn credential(&self, response: Value) -> Value {
        let id = URL_SAFE_NO_PAD.encode(self.id);
        json!({ "id": id, "rawId": id, "type": "public-key", "response": response, "extensions": {} })
    }
}

/// As behind Caddy, reached through https://share.example.com.
fn online(root: &std::path::Path) -> Config {
    Config {
        public_url: Some("https://share.example.com".into()),
        proxies: vec!["127.0.0.1/32".parse().unwrap()],
        ..config(root)
    }
}

fn from_outside(server: &Server, ip: &str) -> Client {
    Client::new(server.address)
        .with("Host", "share.example.com")
        .with("X-Forwarded-Proto", "https")
        .with("X-Forwarded-For", ip)
}

#[tokio::test]
async fn a_passkey_on_the_public_address() {
    let origin = "https://share.example.com";
    let root = tempfile::tempdir().unwrap();
    let (server, home, at_home) = ready(online(root.path())).await;
    assert_eq!(home.get("/api/v1/session").await.ok()["passkeys"], false);
    assert_eq!(
        at_home.post("/api/v1/account/passkeys", json!({})).await.code(),
        "no_passkeys",
        "browsers refuse it there"
    );

    let outside = from_outside(&server, "203.0.113.10");
    let answer = login(&outside, "Alex", PASSWORD, None).await;
    assert!(answer.header("set-cookie").unwrap().contains("; Secure"));
    let admin = outside.with("Cookie", &answer.cookie()).with("Origin", origin);
    assert_eq!(admin.get("/api/v1/session").await.ok()["passkeys"], true);

    let device = Device::new();
    let begin = admin.post("/api/v1/account/passkeys", json!({})).await.ok();
    let finish =
        json!({ "id": begin["id"], "name": "Phone", "credential": device.register(&begin["options"], origin) });
    let added = admin.json("PUT", "/api/v1/account/passkeys", finish.clone()).await.ok();
    assert_eq!(added["recovery_codes"].as_array().unwrap().len(), 10);
    assert_eq!(
        admin.json("PUT", "/api/v1/account/passkeys", finish).await.code(),
        "invalid",
        "a question has one answer"
    );
    assert_eq!(
        begin["options"]["publicKey"]["authenticatorSelection"]["residentKey"],
        "required"
    );
    assert_eq!(
        login(&outside, "Alex", PASSWORD, None).await.status,
        200,
        "a passkey that never worked locks nobody out"
    );

    let browser = outside.with("Origin", origin);
    let attempt = async |answer: &dyn Fn(&Value) -> Value| {
        let begin = browser
            .post("/api/v1/session/passkey", json!({ "name": "Alex" }))
            .await
            .ok();
        let body = json!({ "id": begin["id"], "credential": answer(&begin["options"]) });
        browser.json("PUT", "/api/v1/session/passkey", body).await
    };
    let signed = attempt(&|options| device.sign_in(options, origin, 0x05)).await;
    let inside = browser.with("Cookie", &signed.cookie());
    assert_eq!(inside.get("/api/v1/account").await.ok()["passkeys"][0]["name"], "Phone");
    assert_eq!(
        login(&outside, "Alex", PASSWORD, None).await.json()["error"]["passkey"],
        true,
        "now the password alone is no longer enough"
    );
    let mut thief = Device::new();
    thief.id = device.id;
    assert_eq!(
        attempt(&|options| thief.sign_in(options, origin, 0x05)).await.code(),
        "passkey_refused"
    );
    assert_eq!(
        attempt(&|options| device.sign_in(options, "https://evil.example.com", 0x05))
            .await
            .code(),
        "passkey_refused"
    );
    assert_eq!(
        attempt(&|options| device.sign_in(options, origin, 0x01)).await.code(),
        "passkey_refused",
        "without a finger or PIN"
    );

    // Without a name, and also with a wrong one, the browser offers what it has.
    let handle = begin["options"]["publicKey"]["user"]["id"].clone();
    let offer = async |name: Value, device: &Device, handle: Value| {
        let begin = browser.post("/api/v1/session/passkey", name).await.ok();
        assert_eq!(begin["options"]["publicKey"]["allowCredentials"], json!([]));
        let mut answer = device.sign_in(&begin["options"], origin, 0x05);
        answer["response"]["userHandle"] = handle;
        let body = json!({ "id": begin["id"], "credential": answer });
        browser.json("PUT", "/api/v1/session/passkey", body).await
    };
    for name in [json!({}), json!({ "name": "nobody" })] {
        let signed = offer(name, &device, handle.clone()).await;
        assert_eq!(signed.status, 200, "{}", String::from_utf8_lossy(&signed.body));
        let inside = browser.with("Cookie", &signed.cookie());
        assert_eq!(inside.get("/api/v1/session").await.ok()["user"]["name"], "Alex");
    }
    assert_eq!(offer(json!({}), &thief, handle.clone()).await.code(), "passkey_refused");
    for (device, handle) in [
        (&Device::new(), handle.clone()),
        (&device, json!("AAAAAAAAAAAAAAAAAAAAAA")),
    ] {
        let answer = offer(json!({}), device, handle).await;
        assert_eq!((answer.status, answer.code().as_str()), (404, "unknown_passkey"));
    }

    let id = added["id"].as_str().unwrap();
    inside
        .send("DELETE", &format!("/api/v1/account/passkeys/{id}"), b"")
        .await
        .ok();
    assert_eq!(login(&outside, "Alex", PASSWORD, None).await.status, 200);
    stop(server).await;
}

#[tokio::test]
async fn a_lost_login_comes_back() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let member = join(&stranger, &admin, "Sam", json!({})).await;
    let users = admin.get("/api/v1/admin/users").await.ok();
    let sam = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|user| user["name"] == "Sam")
        .unwrap()["id"]
        .clone();
    let path = format!("/api/v1/admin/users/{}/reset", sam.as_str().unwrap());

    // An admin makes a link for somebody, and never learns the password.
    assert_eq!(member.post(&path, json!({})).await.status, 403);
    let first = admin.post(&path, json!({})).await.ok();
    let link = admin.post(&path, json!({})).await.ok();
    let token = |link: &Value| {
        link["url"]
            .as_str()
            .unwrap()
            .split_once("/reset#")
            .unwrap()
            .1
            .to_owned()
    };
    let set = async |token: &str, password: &str| {
        stranger
            .json(
                "PUT",
                "/api/v1/session/reset",
                json!({ "token": token, "password": password }),
            )
            .await
    };
    assert_eq!(
        set(&token(&first), "a brand new password").await.code(),
        "reset_gone",
        "only the newest one works"
    );
    assert_eq!(set(&token(&link), "short").await.code(), "invalid");
    assert_eq!(member.get("/api/v1/account").await.status, 200, "nothing changed yet");
    let back = stranger.signed_in(&set(&token(&link), "a brand new password").await);
    assert_eq!(back.get("/api/v1/session").await.ok()["user"]["name"], "Sam");
    assert_eq!(
        member.get("/api/v1/account").await.status,
        401,
        "signed out everywhere else"
    );
    assert_eq!(set(&token(&link), "a brand new password").await.code(), "reset_gone");
    assert_eq!(login(&stranger, "Sam", "a brand new password", None).await.status, 200);

    // An admin reads a code in the log of the container.
    let reset = async |code: &str, name: &str| {
        let body = json!({ "code": code, "name": name, "password": "found again, at last" });
        stranger.json("PUT", "/api/v1/session/forgot", body).await
    };
    assert_eq!(reset("aaaaa-aaaaa", "Alex").await.code(), "wrong_code");
    let answer = stranger.post("/api/v1/session/forgot", json!({})).await;
    let code = server.app.reset_code.lock().unwrap().clone().unwrap().0;
    assert!(!String::from_utf8_lossy(&answer.body).contains(&code));
    stranger.post("/api/v1/session/forgot", json!({})).await.ok();
    assert_eq!(
        server.app.reset_code.lock().unwrap().clone().unwrap().0,
        code,
        "a stranger cannot replace it"
    );
    let log = admin.get("/api/v1/admin/logs").await;
    assert!(
        !String::from_utf8_lossy(&log.body).contains(&code),
        "only in the log of the container"
    );
    assert_eq!(reset(&code, "Sam").await.code(), "invalid", "only for admins");
    let again = stranger.signed_in(&reset(&code, " alex ").await);
    assert_eq!(again.get("/api/v1/session").await.ok()["user"]["role"], "admin");
    assert_eq!(admin.get("/api/v1/account").await.status, 401);
    assert_eq!(reset(&code, "Alex").await.code(), "wrong_code", "only once");
    stop(server).await;
}

#[tokio::test]
async fn passwords_from_the_internet_and_blocked_addresses() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(online(root.path())).await;
    let plain = Client::new(server.address).with("X-Forwarded-For", "203.0.113.10");
    assert_eq!(login(&plain, "Alex", PASSWORD, None).await.code(), "https_needed");

    // The limit follows the real address, not the proxy.
    let (one, other) = (
        from_outside(&server, "203.0.113.10"),
        from_outside(&server, "198.51.100.7"),
    );
    for _ in 0..11 {
        login(&one, "Alex", "guess", None).await;
    }
    assert_eq!(login(&one, "Alex", PASSWORD, None).await.status, 429);
    assert_eq!(login(&other, "Alex", PASSWORD, None).await.status, 200);

    let blocked = admin
        .post(
            "/api/v1/admin/blocked",
            json!({ "net": "203.0.113.77/24", "reason": "guessing" }),
        )
        .await
        .ok();
    assert_eq!(blocked["net"], "203.0.113.0/24");
    assert_eq!(one.get("/").await.status, 403);
    assert_eq!(other.get("/").await.status, 200);
    assert_eq!(
        admin
            .post("/api/v1/admin/blocked", json!({ "net": "127.0.0.1" }))
            .await
            .code(),
        "yourself"
    );
    assert_eq!(
        admin
            .post("/api/v1/admin/blocked", json!({ "net": "0.0.0.0/0" }))
            .await
            .code(),
        "yourself"
    );
    let id = blocked["id"].as_str().unwrap();
    admin
        .send("DELETE", &format!("/api/v1/admin/blocked/{id}"), b"")
        .await
        .ok();
    assert_eq!(one.get("/").await.status, 200);

    let mut settings = admin.get("/api/v1/admin/settings").await.ok();
    assert_eq!(settings["locked"], json!(["public_url"]));
    settings["settings"]["public_url"] = "https://other.example.com".into();
    assert_eq!(
        admin
            .json("PUT", "/api/v1/admin/settings", settings["settings"].clone())
            .await
            .code(),
        "locked"
    );
    settings["settings"]["public_url"] = "https://share.example.com".into();
    settings["settings"]["uploaders"] = "anyone".into();
    let saved = admin
        .json("PUT", "/api/v1/admin/settings", settings["settings"].clone())
        .await
        .ok();
    assert_eq!(
        saved["warnings"].as_array().unwrap().len(),
        1,
        "anyone, on the internet"
    );
    let share = one
        .post("/api/v1/shares", json!({ "files": [{ "path": "a", "size": 1 }] }))
        .await
        .ok();
    assert!(
        share["url"]
            .as_str()
            .unwrap()
            .starts_with("https://share.example.com/s/")
    );
    one.token(&share["upload_token"])
        .part(share["files"][0]["id"].as_str().unwrap(), 0, b"x")
        .await
        .ok();
    stop(server).await;
}

#[tokio::test]
async fn api_keys_do_only_what_they_are_for() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let key = async |scopes: Value| {
        let new = admin
            .post("/api/v1/account/keys", json!({ "name": "Script", "scopes": scopes }))
            .await
            .ok();
        (stranger.token(&new["key"]), new["id"].as_str().unwrap().to_owned())
    };
    let (sender, id) = key(json!(["upload"])).await;
    let (reader, _) = key(json!(["read"])).await;
    let share = upload(&sender).await;
    let own = format!("/api/v1/shares/{}", share["id"].as_str().unwrap());
    assert_eq!(sender.get("/api/v1/shares").await.status, 403);
    assert_eq!(
        reader.get("/api/v1/shares").await.ok()["shares"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(reader.get(&format!("{own}/details")).await.status, 200);
    assert_eq!(reader.send("DELETE", &own, b"").await.status, 403);
    assert_eq!(
        reader
            .post("/api/v1/shares", json!({ "files": [{ "path": "a", "size": 1 }] }))
            .await
            .status,
        403
    );
    // Even the key of an admin is no admin.
    assert_eq!(reader.get("/api/v1/admin/users").await.status, 403);
    assert_eq!(reader.get("/api/v1/account").await.status, 403);
    assert_eq!(
        reader
            .post("/api/v1/account/keys", json!({ "name": "b", "scopes": ["upload"] }))
            .await
            .status,
        403
    );
    let list = admin.get("/api/v1/account").await.ok();
    assert!(
        list["keys"][0]["key"].is_null() && list["keys"][0]["used"].is_i64(),
        "shown once"
    );
    admin
        .send("DELETE", &format!("/api/v1/account/keys/{id}"), b"")
        .await
        .ok();
    assert_eq!(sender.get("/api/v1/session").await.code(), "bad_key");
    stop(server).await;
}

#[tokio::test]
async fn files_can_be_held_back_and_the_log_keeps_secrets() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let share = upload(&admin).await;
    let (slug, file) = (
        share["slug"].as_str().unwrap(),
        share["files"][0]["id"].as_str().unwrap(),
    );
    let hold = format!("/api/v1/admin/files/{file}/hold");
    admin.json("PUT", &hold, json!({ "reason": "suspicious" })).await.ok();
    let view = stranger.get(&format!("/api/v1/shares/{slug}")).await.ok();
    assert_eq!(view["files"][0]["held_back"], true, "without the reason");
    assert_eq!(stranger.get(&format!("/s/{slug}/file/{file}")).await.status, 403);
    assert_eq!(stranger.get(&format!("/s/{slug}/zip")).await.status, 403);
    admin.json("PUT", &hold, json!({ "reason": null })).await.ok();
    assert_eq!(stranger.get(&format!("/s/{slug}/file/{file}")).await.body, b"hello");

    login(&stranger, "Alex", "my other password", None).await;
    let log = admin.get("/api/v1/admin/logs").await.ok().to_string();
    let audit = admin.get("/api/v1/admin/audit").await.ok().to_string();
    let export = String::from_utf8(admin.get("/api/v1/admin/logs/export").await.body).unwrap();
    assert!(export.lines().count() > 5 && export.contains("\"warning\",\"auth\",\"Signing in failed\""));
    let token = admin.headers[0].1.split_once('=').unwrap().1;
    for secret in [
        slug,
        PASSWORD,
        "my other password",
        "secret plan",
        token,
        share["upload_token"].as_str().unwrap(),
    ] {
        assert!(
            ![&log, &audit, &export].iter().any(|text| text.contains(secret)),
            "{secret} is in the log"
        );
    }
    let found = admin
        .get("/api/v1/admin/logs?level=warning&category=auth&search=FAILED")
        .await
        .ok();
    assert_eq!(found["entries"].as_array().unwrap().len(), 1);
    assert_eq!(found["entries"][0]["ip"], "127.0.0.1");
    admin
        .json("PUT", "/api/v1/admin/settings", json!({ "log_addresses": false }))
        .await
        .ok();
    login(&stranger, "Alex", "my other password", None).await;
    let last = admin.get("/api/v1/admin/logs?search=failed").await.ok();
    assert_eq!(last["entries"][0]["ip"], Value::Null);
    stop(server).await;
}

#[tokio::test]
async fn a_backup_brings_everything_back() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let share = upload(&admin).await;
    let passphrase = "a long passphrase";
    assert_eq!(
        admin
            .post("/api/v1/admin/backup", json!({ "passphrase": "short" }))
            .await
            .code(),
        "invalid"
    );
    let backup = admin
        .post("/api/v1/admin/backup", json!({ "passphrase": passphrase }))
        .await;
    assert_eq!(backup.status, 200);
    assert!(!backup.body.windows(6).any(|w| w == b"SQLite"), "encrypted");
    let left: Vec<_> = std::fs::read_dir(root.path().join("data"))
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .collect();
    assert!(
        !left.iter().any(|name| name.to_string_lossy().ends_with(".tmp")),
        "{left:?}"
    );

    // On a new, empty server
    let new = tempfile::tempdir().unwrap();
    let second = config(new.path());
    std::fs::create_dir_all(&second.data).unwrap();
    assert!(
        bs_server::backup::prepare(&second.data, &backup.body, "wrong passphrase")
            .await
            .unwrap_err()
            .contains("wrong")
    );
    assert!(
        bs_server::backup::prepare(&second.data, b"something else", passphrase)
            .await
            .is_err()
    );
    bs_server::backup::prepare(&second.data, &backup.body, passphrase)
        .await
        .unwrap();
    let moved = Server::start(second).await.unwrap();
    let there = Client::new(moved.address);
    assert_eq!(there.get("/api/v1/session").await.ok()["setup_needed"], false);
    assert_eq!(
        there
            .with("Cookie", &admin.headers[0].1)
            .get("/api/v1/account")
            .await
            .status,
        401,
        "old sessions are gone"
    );
    there.signed_in(&login(&there, "Alex", PASSWORD, None).await);
    let log: Vec<String> = sqlx::query_scalar("SELECT message FROM logs")
        .fetch_all(&moved.app.db)
        .await
        .unwrap();
    assert!(log.iter().any(|m| m.contains("1 link without files")), "{log:?}");
    stop(moved).await;

    // On the running server, through the website: it starts again by itself.
    admin
        .send(
            "DELETE",
            &format!("/api/v1/shares/{}?now=true", share["id"].as_str().unwrap()),
            b"",
        )
        .await
        .ok();
    let header = URL_SAFE_NO_PAD.encode(passphrase);
    let answer = admin
        .with("Backup-Passphrase", &header)
        .send("POST", "/api/v1/admin/restore", &backup.body)
        .await;
    assert_eq!(answer.status, 200);
    assert!(server.wait().await, "wants to start again");
    let server = Server::start(config(root.path())).await.unwrap();
    let back = stranger.clone();
    let back = Client {
        address: server.address,
        ..back
    };
    let view = back
        .get(&format!("/api/v1/shares/{}", share["slug"].as_str().unwrap()))
        .await
        .ok();
    assert_eq!(view["status"], "ready", "as it was at the time of the backup");
    assert_eq!(
        back.get(&format!("/s/{}/zip", share["slug"].as_str().unwrap()))
            .await
            .code(),
        "files_gone"
    );
    stop(server).await;
}

/// Every call in the description exists, and needs the rights that it names.
#[tokio::test]
async fn the_description_of_the_api_is_true() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, _) = ready(config(root.path())).await;
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/openapi.yaml")).unwrap();
    let (mut path, mut method, mut calls) = (String::new(), String::new(), 0);
    for line in text
        .lines()
        .skip_while(|line| *line != "paths:")
        .take_while(|line| *line != "components:")
    {
        let name = line.trim().trim_end_matches(':');
        match line.len() - line.trim_start().len() {
            2 => path = name.replace(['{', '}'], ""),
            4 if name != "parameters" => method = name.to_uppercase(),
            6 if line.trim().starts_with("security:") => {
                calls += 1;
                let answer = stranger
                    .with("Content-Type", "application/json")
                    .send(&method, &format!("/api/v1{path}"), b"{}")
                    .await;
                assert!(
                    answer.status != 405 && (answer.status == 303 || answer.code() != "no_such_page"),
                    "{method} {path} does not exist"
                );
                let open = line.trim_end().ends_with("security: []");
                if !open && !path.starts_with("/uploads") && !path.starts_with("/shares/id") {
                    assert_eq!(answer.status, 401, "{method} {path} is open to strangers");
                }
            }
            _ => {}
        }
    }
    assert_eq!(
        calls, 130,
        "a new call belongs into the description and into this number"
    );
    stop(server).await;
}
