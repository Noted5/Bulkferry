//! Guessing: passwords, codes and links, from one address and from many.

mod client;

use bf_server::crypt::totp;
use bf_server::{Config, Server};
use client::{Answer, Client, PASSWORD, config, ready, stop};
use serde_json::{Value, json};
use std::path::Path;
use tokio::task::JoinSet;

const QUARTER: u64 = 15 * 60;

/// As behind a proxy on the same computer, so that every visitor can have an address of their own
fn behind_a_proxy(root: &Path) -> Config {
    Config {
        proxies: vec!["127.0.0.1/32".parse().unwrap()],
        ..config(root)
    }
}

fn from(server: &Server, address: &str) -> Client {
    Client::new(server.address).with("X-Forwarded-For", address)
}

/// A fresh address for each number. From outside the home, passwords would need HTTPS.
fn visitor(server: &Server, number: usize) -> Client {
    from(server, &format!("10.0.0.{number}"))
}

async fn login(who: &Client, name: &str, password: &str) -> Answer {
    who.post("/api/v1/session", json!({ "name": name, "password": password }))
        .await
}

async fn join(server: &Server, admin: &Client, name: &str) -> Client {
    let home = Client::new(server.address);
    let invite = admin.post("/api/v1/admin/invites", json!({ "limits": {} })).await.ok();
    let accept = json!({ "token": invite["token"], "name": name, "password": PASSWORD });
    home.signed_in(&home.post("/api/v1/invites/accept", accept).await)
}

/// Many tries at the same moment: how many were looked at, and how many were refused
async fn rush(who: &Client, path: &str, guess: &Value, tries: usize, wrong: &str) -> (usize, usize) {
    let mut all = JoinSet::new();
    for _ in 0..tries {
        let (who, path, guess) = (who.clone(), path.to_owned(), guess.clone());
        all.spawn(async move { who.post(&path, guess).await.code() });
    }
    let codes = all.join_all().await;
    let count = |code: &str| codes.iter().filter(|one| *one == code).count();
    (count(wrong), count("too_many"))
}

#[track_caller]
fn refused(answer: &Answer) {
    assert_eq!((answer.status, answer.code().as_str()), (429, "too_many"));
    let wait: u64 = answer.header("retry-after").unwrap().parse().unwrap();
    assert!((QUARTER - 120..=QUARTER).contains(&wait), "{wait}");
}

#[tokio::test]
async fn many_addresses_guess_one_password() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(behind_a_proxy(root.path())).await;
    join(&server, &admin, "Kim").await;
    let guess = json!({ "name": "Alex", "password": "guess" });
    let rush = async |who: &Client, tries| rush(who, "/api/v1/session", &guess, tries, "wrong_login").await;
    // What was refused is no try, so one address alone cannot lock the account.
    assert_eq!(rush(&visitor(&server, 1), 60).await, (10, 50));
    assert_eq!(rush(&visitor(&server, 1), 60).await, (0, 60));
    for number in 2..10 {
        assert_eq!(rush(&visitor(&server, number), 10).await, (10, 0));
    }
    // One network of IPv6 is one visitor.
    assert_eq!(rush(&from(&server, "fd00::1"), 6).await, (6, 0));
    assert_eq!(rush(&from(&server, "fd00::ffff:2"), 6).await, (4, 2));

    // These were 100 tries for this name, however it is written.
    for (number, name) in [(20, "Alex"), (21, " ALEX ")] {
        refused(&login(&visitor(&server, number), name, PASSWORD).await);
    }
    assert_eq!(login(&visitor(&server, 22), "Kim", PASSWORD).await.status, 200);
    assert_eq!(
        admin.get("/api/v1/account").await.status,
        200,
        "whoever is inside stays"
    );
    stop(server).await;
}

#[tokio::test]
async fn an_own_account_is_no_way_around_the_limit() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(behind_a_proxy(root.path())).await;
    join(&server, &admin, "Kim").await;
    let one = visitor(&server, 1);
    // Signing in starts the count of the address again, and not the count of the other account.
    let guess = json!({ "name": "Alex", "password": "guess" });
    for _ in 0..11 {
        assert_eq!(rush(&one, "/api/v1/session", &guess, 9, "wrong_login").await, (9, 0));
        assert_eq!(login(&one, "Kim", PASSWORD).await.status, 200);
    }
    assert_eq!(rush(&one, "/api/v1/session", &guess, 5, "wrong_login").await, (1, 4));
    refused(&login(&visitor(&server, 2), "Alex", PASSWORD).await);

    // The same with a browser that somebody left open, before a sensitive change
    let open = admin.with("X-Forwarded-For", "10.0.0.3");
    let (confirm, guess) = ("/api/v1/session/confirm", json!({ "password": "guess" }));
    for _ in 0..11 {
        assert_eq!(rush(&open, confirm, &guess, 9, "wrong_login").await, (9, 0));
        assert_eq!(login(&visitor(&server, 3), "Kim", PASSWORD).await.status, 200);
    }
    assert_eq!(rush(&open, confirm, &guess, 5, "wrong_login").await, (1, 4));
    refused(&open.post(confirm, json!({ "password": PASSWORD })).await);
    stop(server).await;
}

#[tokio::test]
async fn nobody_guesses_the_second_step() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(behind_a_proxy(root.path())).await;
    let (secret, step) = (b"12345678901234567890", bf_core::now_ms() / 1000 / totp::STEP_SECONDS);
    let sealed = server.app.key.seal("totp", secret);
    sqlx::query("UPDATE users SET totp = ?")
        .bind(sealed)
        .execute(&server.app.db)
        .await
        .unwrap();
    let near: Vec<String> = (-3..8).map(|i| totp::code(secret, step + i)).collect();
    let wrong = (0..).map(|i| format!("{i:06}")).find(|code| !near.contains(code));
    let body = |code: &str| json!({ "name": "Alex", "password": PASSWORD, "code": code });
    let (one, guess) = (visitor(&server, 1), body(&wrong.unwrap()));
    let right = || body(&totp::code(secret, bf_core::now_ms() / 1000 / totp::STEP_SECONDS));
    assert_eq!(rush(&one, "/api/v1/session", &guess, 15, "wrong_code").await, (10, 5));
    refused(&one.post("/api/v1/session", right()).await);
    assert_eq!(visitor(&server, 2).post("/api/v1/session", right()).await.status, 200);
    assert_eq!(admin.get("/api/v1/account").await.status, 200);
    stop(server).await;
}

/// The same for links with files and for links that ask for files
async fn guess_a_link(server: &Server, path: &str, other: &str) {
    let unlock = |path: &str| format!("{path}/unlock");
    let right = json!({ "password": "open sesame" });
    // People who know the password use nothing up.
    let inside = visitor(server, 1);
    let opened = inside.post(&unlock(path), right.clone()).await;
    let inside = inside.with("Cookie", &opened.cookie());
    for number in 2..8 {
        visitor(server, number).post(&unlock(path), right.clone()).await.ok();
    }
    let guess = json!({ "password": "guess" });
    let rush = async |number, tries| {
        let who = visitor(server, number);
        rush(&who, &unlock(path), &guess, tries, "wrong_password").await
    };
    assert_eq!(rush(10, 60).await, (10, 50));
    for number in 11..29 {
        assert_eq!(rush(number, 10).await, (10, 0));
    }
    visitor(server, 50).post(&unlock(path), right.clone()).await.ok();
    assert_eq!(rush(29, 10).await, (10, 0));
    // These were 200 tries.
    refused(&visitor(server, 51).post(&unlock(path), right.clone()).await);
    assert_ne!(
        inside.get(path).await.ok()["status"],
        "locked",
        "whoever is inside stays"
    );
    visitor(server, 10).post(&unlock(other), right).await.ok();
}

#[tokio::test]
async fn many_addresses_guess_the_password_of_a_link() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(behind_a_proxy(root.path())).await;
    let wish = json!({ "files": [{ "path": "a", "size": 1 }], "password": "open sesame" });
    let mut paths = Vec::new();
    for _ in 0..2 {
        let share = admin.post("/api/v1/shares", wish.clone()).await.ok();
        paths.push(format!("/api/v1/shares/{}", share["slug"].as_str().unwrap()));
    }
    guess_a_link(&server, &paths[0], &paths[1]).await;
    stop(server).await;
}

#[tokio::test]
async fn many_addresses_guess_the_password_of_a_request() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(behind_a_proxy(root.path())).await;
    let wish = json!({ "title": "Photos", "password": "open sesame" });
    let mut paths = Vec::new();
    for _ in 0..2 {
        let request = admin.post("/api/v1/requests", wish.clone()).await.ok();
        let slug = request["url"].as_str().unwrap().rsplit('/').next().unwrap();
        paths.push(format!("/api/v1/requests/{slug}"));
    }
    guess_a_link(&server, &paths[0], &paths[1]).await;
    stop(server).await;
}

#[tokio::test]
async fn nobody_guesses_the_codes_of_an_admin() {
    // For the first start
    let root = tempfile::tempdir().unwrap();
    let server = Server::start(behind_a_proxy(root.path())).await.unwrap();
    let body = |code: &str| json!({ "code": code, "name": "Alex", "password": PASSWORD });
    let right = server.app.setup_code.lock().unwrap().clone().unwrap();
    let tries = rush(
        &visitor(&server, 1),
        "/api/v1/setup",
        &body("aaaaa-aaaaa"),
        15,
        "wrong_code",
    )
    .await;
    assert_eq!(tries, (10, 5));
    refused(&visitor(&server, 1).post("/api/v1/setup", body(&right)).await);
    assert_eq!(
        visitor(&server, 2).post("/api/v1/setup", body(&right)).await.status,
        200
    );

    // For a new password. Asking for it again and again makes the log no longer than this.
    let forgot = "/api/v1/session/forgot";
    for _ in 0..10 {
        visitor(&server, 3).post(forgot, json!({})).await.ok();
    }
    refused(&visitor(&server, 3).post(forgot, json!({})).await);
    let right = server.app.reset_code.lock().unwrap().clone().unwrap().0;
    for _ in 0..10 {
        let answer = visitor(&server, 4).json("PUT", forgot, body("aaaaa-aaaaa")).await;
        assert_eq!(answer.code(), "wrong_code");
    }
    refused(&visitor(&server, 4).json("PUT", forgot, body(&right)).await);
    assert_eq!(visitor(&server, 5).json("PUT", forgot, body(&right)).await.status, 200);
    stop(server).await;
}
