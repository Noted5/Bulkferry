//! Computers with BulkShare: connecting, news, and files that go to one of them.

mod client;

use client::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

async fn code(user: &Client) -> String {
    let answer = user.post("/api/v1/devices/codes", json!({})).await.ok();
    answer["code"].as_str().unwrap().to_owned()
}

/// A connected computer: its ID, and a client with its key
async fn connect(user: &Client, stranger: &Client, name: &str) -> (String, Client) {
    let body = json!({ "code": code(user).await, "name": name, "os": "windows" });
    let answer = stranger.post("/api/v1/device/pair", body).await.ok();
    (
        answer["id"].as_str().unwrap().to_owned(),
        stranger.token(&answer["token"]),
    )
}

async fn news(device: &Client, seen: Option<&Value>, receiving: bool) -> Answer {
    let body = json!({ "seen": seen, "name": "Desk", "receiving": receiving });
    device.post("/api/v1/device/wait", body).await
}

/// Offers two files to a computer.
async fn offer(user: &Client, device: &str, sizes: [usize; 2]) -> Answer {
    let files = json!([{ "path": "a.bin", "size": sizes[0] }, { "path": "Trip/b.bin", "size": sizes[1] }]);
    user.post(
        "/api/v1/shares",
        json!({ "files": files, "device": device, "sender": "The boss" }),
    )
    .await
}

#[tokio::test]
async fn a_code_connects_one_computer() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let old = code(&admin).await;
    let new = code(&admin).await;
    let pair = |code: String| {
        let stranger = stranger.clone();
        async move {
            let body = json!({ "code": code, "name": "Desk", "os": "windows" });
            stranger.post("/api/v1/device/pair", body).await
        }
    };
    assert_eq!(pair(old).await.code(), "wrong_code", "only the newest code works");
    let answer = pair(new.to_uppercase()).await.ok();
    assert_eq!(pair(new).await.code(), "wrong_code", "a code works once");
    let device = stranger.token(&answer["token"]);
    let id = answer["id"].as_str().unwrap();

    // It may upload like its account, but nothing that needs a person.
    let state = news(&device, None, true).await.ok();
    assert_eq!(
        (&state["server"]["user"], &state["server"]["uploads"]),
        (&json!("Alex"), &json!(true))
    );
    assert!(state["room"].as_i64().unwrap() > 0);
    let link = device.post("/api/v1/shares", json!({ "files": [{ "path": "a", "size": 0 }] }));
    assert!(link.await.ok()["url"].as_str().unwrap().contains("/s/"));
    for path in ["/api/v1/account", "/api/v1/admin/settings", "/api/v1/devices"] {
        assert_eq!(device.get(path).await.status, 403, "{path}");
    }
    assert_eq!(device.post("/api/v1/devices/codes", json!({})).await.status, 403);
    assert_eq!(
        admin
            .post("/api/v1/device/wait", json!({ "name": "", "receiving": true }))
            .await
            .status,
        403
    );

    // Without encryption, the server shows that it knows the key. The address belongs to the answer.
    let token = answer["token"].as_str().unwrap();
    let key: [u8; 32] = *blake3::hash(token.as_bytes()).as_bytes();
    let proof = |host: &str| {
        let text = format!("{}\n{host}\nabc", bs_core::net::HELLO);
        blake3::keyed_hash(&key, text.as_bytes()).to_hex().to_string()
    };
    let hello = format!("/api/v1/device/hello?id={id}&nonce=abc");
    let here = stranger.get(&hello).await.ok();
    assert_eq!(here["proof"], proof(&server.address.to_string()));
    let elsewhere = stranger.with("Host", "192.0.2.7").get(&hello).await.ok();
    assert_eq!(
        elsewhere["proof"],
        proof("192.0.2.7"),
        "so it is of no use at another address"
    );
    let passed_on = stranger.with("X-Forwarded-For", "203.0.113.9").get(&hello).await;
    assert_eq!(passed_on.status, 403, "it came through a proxy or tunnel");
    assert_eq!(
        stranger.get("/api/v1/device/hello?id=nobody&nonce=abc").await.code(),
        "bad_device"
    );

    // Removing it ends a question that is still open.
    let (seen, waiting) = (state["version"].clone(), device.clone());
    let open = tokio::spawn(async move { news(&waiting, Some(&seen), true).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let list = admin.get("/api/v1/devices").await.ok();
    assert_eq!(
        (&list["own"][0]["name"], &list["own"][0]["connected"]),
        (&json!("Desk"), &json!(true))
    );
    admin.send("DELETE", &format!("/api/v1/devices/{id}"), b"").await.ok();
    let answer = tokio::time::timeout(Duration::from_secs(3), open)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(answer.code(), "bad_device");
    stop(server).await;
}

#[tokio::test]
async fn guessing_codes_becomes_slow() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let right = code(&admin).await;
    let pair = |code: &str| json!({ "code": code, "name": "", "os": "" });
    for _ in 0..10 {
        let answer = stranger.post("/api/v1/device/pair", pair("aaaaa-aaaaa")).await;
        assert_eq!(answer.code(), "wrong_code");
    }
    let answer = stranger.post("/api/v1/device/pair", pair(&right)).await;
    assert_eq!((answer.status, answer.code().as_str()), (429, "too_many"));
    stop(server).await;
}

#[tokio::test]
async fn files_from_the_website_to_a_computer() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let (id, device) = connect(&admin, &stranger, "Desk").await;
    let (_, other) = connect(&admin, &stranger, "Laptop").await;
    let sizes = [9 * MIB, 5];
    assert_eq!(offer(&admin, &id, sizes).await.code(), "device_away");
    news(&device, None, false).await.ok();
    assert_eq!(
        offer(&admin, &id, sizes).await.code(),
        "device_away",
        "it does not take files"
    );

    // The offer arrives at once.
    let state = news(&device, None, true).await.ok();
    let (seen, waiting) = (state["version"].clone(), device.clone());
    let open = tokio::spawn(async move { (news(&waiting, Some(&seen), true).await.ok(), Instant::now()) });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        stranger
            .post(
                "/api/v1/shares",
                json!({ "files": [{ "path": "a", "size": 1 }], "device": id })
            )
            .await
            .status
            == 401
    );
    let sent = Instant::now();
    let reserved = offer(&admin, &id, sizes).await.ok();
    assert!(
        reserved["url"].is_null() && reserved["slug"].is_null(),
        "this is no link"
    );
    let (state, heard) = open.await.unwrap();
    assert!(heard - sent < Duration::from_secs(1));
    let shown = &state["offers"][0];
    assert_eq!(
        (&shown["from"], &shown["near"], &shown["accepted"]),
        (&json!("Alex"), &json!(true), &json!(false))
    );

    // Nothing is uploaded before somebody says yes, not even without content.
    let share = reserved["id"].as_str().unwrap().to_owned();
    let upload = stranger.token(&reserved["upload_token"]);
    let files: Vec<String> = (0..2)
        .map(|i| reserved["files"][i]["id"].as_str().unwrap().to_owned())
        .collect();
    let data = noise(sizes[0], 1);
    assert_eq!(upload.part(&files[0], 0, &data).await.code(), "not_accepted");
    assert_eq!(
        upload
            .post(&format!("/api/v1/shares/{share}/complete"), json!({}))
            .await
            .code(),
        "not_accepted"
    );

    // Another computer has no say, and no part of it.
    let path = format!("/api/v1/device/offers/{share}");
    let yes = json!({ "answer": "accept", "files": [files[0]] });
    assert_eq!(other.post(&path, yes.clone()).await.status, 404);
    device.post(&path, yes.clone()).await.ok();
    device.post(&path, yes).await.ok();
    let details = format!("/api/v1/shares/{share}/details");
    let view = upload.get(&details).await.ok();
    assert_eq!(
        (&view["offer"], &view["size"], view["files"].as_array().unwrap().len()),
        (&json!("accepted"), &json!(sizes[0]), 1)
    );
    let piece = |client: &Client, n: usize| {
        let (client, path) = (client.clone(), format!("{path}/files/{}/pieces/{n}", files[0]));
        async move { client.get(&path).await }
    };
    assert_eq!(piece(&device, 0).await.code(), "over", "the upload is not finished");
    assert_eq!(upload.part(&files[0], 0, &data).await.status, 200);
    upload
        .post(&format!("/api/v1/shares/{share}/complete"), json!({}))
        .await
        .ok();

    let state = news(&device, Some(&state["version"]), true).await.ok();
    assert_eq!(state["offers"][0]["ready"], true);
    assert_eq!(piece(&other, 0).await.status, 404);
    let mut whole = Vec::new();
    for n in 0..2 {
        let answer = piece(&device, n).await;
        assert_eq!(
            answer.header("part-hash").unwrap(),
            blake3::hash(&answer.body).to_hex().as_str()
        );
        whole.extend(answer.body);
    }
    assert!(whole == data);
    assert_eq!(piece(&device, 2).await.status, 404);
    // It never shows up as a link.
    assert!(
        admin.get("/api/v1/shares").await.ok()["shares"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        admin
            .post(&format!("/api/v1/shares/{share}/copy"), json!({}))
            .await
            .code(),
        "over"
    );

    device.post(&format!("{path}/taken"), json!({})).await.ok();
    device.post(&format!("{path}/taken"), json!({})).await.ok();
    let start = Instant::now();
    while root.path().join("files").join(&share).exists() {
        assert!(start.elapsed() < Duration::from_secs(5), "the files stay on the server");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The files go first, the record a moment later.
    while upload.get(&details).await.status != 401 {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "the token ends with the files"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(admin.get(&details).await.ok()["offer"], "taken");
    assert!(
        news(&device, Some(&state["version"]), true).await.ok()["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    stop(server).await;
}

#[tokio::test]
async fn offers_end_when_somebody_says_no_or_leaves() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let (id, device) = connect(&admin, &stranger, "Desk").await;
    news(&device, None, true).await.ok();
    let details = |share: &Value| {
        let (admin, path) = (
            admin.clone(),
            format!("/api/v1/shares/{}/details", share["id"].as_str().unwrap()),
        );
        async move { admin.get(&path).await.ok() }
    };
    let declined = offer(&admin, &id, [1, 1]).await.ok();
    let path = format!("/api/v1/device/offers/{}", declined["id"].as_str().unwrap());
    device.post(&path, json!({ "answer": "decline" })).await.ok();
    assert_eq!(details(&declined).await["offer"], "declined");
    assert_eq!(device.post(&path, json!({ "answer": "accept" })).await.code(), "over");

    // The sender takes it back.
    let taken_back = offer(&admin, &id, [1, 1]).await.ok();
    admin
        .send(
            "DELETE",
            &format!("/api/v1/shares/{}", taken_back["id"].as_str().unwrap()),
            b"",
        )
        .await
        .ok();
    assert!(
        news(&device, None, true).await.ok()["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Nobody can bury a computer in questions.
    let mut last = Value::Null;
    for _ in 0..3 {
        last = offer(&admin, &id, [1, 1]).await.ok();
    }
    assert_eq!(offer(&admin, &id, [1, 1]).await.code(), "device_busy");

    // Disconnected by itself. What was offered never becomes a link.
    device.send("DELETE", "/api/v1/device", b"").await.ok();
    assert_eq!(news(&device, None, true).await.code(), "bad_device");
    let view = details(&last).await;
    assert_eq!(
        (&view["offer"], &view["status"]),
        (&json!("declined"), &json!("revoked"))
    );
    assert!(
        admin.get("/api/v1/shares").await.ok()["shares"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    stop(server).await;
}

#[tokio::test]
async fn files_through_a_link_go_on_to_a_computer() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let (id, device) = connect(&admin, &stranger, "Desk").await;
    let (_, other) = connect(&admin, &stranger, "Laptop").await;
    let wish = json!({ "title": "Photos", "lifetime": null, "to_me": true });
    let refused = admin.post("/api/v1/requests", wish.clone()).await;
    assert_eq!(refused.status, 403, "a person has no computer to send them to");
    let made = device.post("/api/v1/requests", wish).await.ok();
    let slug = made["url"].as_str().unwrap().rsplit('/').next().unwrap().to_owned();
    let list = admin.get("/api/v1/requests").await.ok();
    assert_eq!(
        (&list["requests"][0]["device"], &list["requests"][0]["device_name"]),
        (&json!(id), &json!("Desk"))
    );

    let send = async || {
        let body = json!({ "files": [{ "path": "a.jpg", "size": 3 }], "sender": "Phone" });
        let sent = stranger
            .post(&format!("/api/v1/requests/{slug}/shares"), body)
            .await
            .ok();
        let phone = stranger.token(&sent["upload_token"]);
        assert!(
            news(&device, None, true).await.ok()["offers"]
                .as_array()
                .unwrap()
                .is_empty(),
            "only when everything is there"
        );
        phone
            .part(sent["files"][0]["id"].as_str().unwrap(), 0, b"abc")
            .await
            .ok();
        let path = format!("/api/v1/shares/{}/complete", sent["id"].as_str().unwrap());
        phone.post(&path, json!({})).await.ok();
        sent["id"].as_str().unwrap().to_owned()
    };
    let expires = async |share: &str| {
        let list = admin.get("/api/v1/shares").await.ok();
        let found = list["shares"].as_array().unwrap().iter().find(|one| one["id"] == share);
        found.unwrap()["expires"].as_i64()
    };

    // It stays until the computer has it, and then for one more day.
    let share = send().await;
    assert_eq!(expires(&share).await, None);
    let state = news(&device, None, true).await.ok();
    let offer = &state["offers"][0];
    assert_eq!(
        (&offer["expected"], &offer["title"], &offer["from"]),
        (&json!(true), &json!("Photos"), &json!("Phone"))
    );
    assert!(
        news(&other, None, true).await.ok()["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let piece = format!(
        "/api/v1/device/offers/{share}/files/{}/pieces/0",
        offer["files"][0]["id"].as_str().unwrap()
    );
    assert_eq!(device.get(&piece).await.body, b"abc");
    assert_eq!(other.get(&piece).await.status, 404);
    let taken = format!("/api/v1/device/offers/{share}/taken");
    assert_eq!(other.post(&taken, json!({})).await.status, 404);
    device.post(&taken, json!({})).await.ok();
    let hours = (expires(&share).await.unwrap() - bs_core::now_ms()) / 3_600_000;
    assert!((23..=24).contains(&hours), "{hours}");
    let state = news(&device, None, true).await.ok();
    assert!(state["offers"].as_array().unwrap().is_empty());

    // Not wanted on the computer: it stays on the website.
    let share = send().await;
    let path = format!("/api/v1/device/offers/{share}");
    device.post(&path, json!({ "answer": "decline" })).await.ok();
    assert_eq!(expires(&share).await, None);
    let state = news(&device, None, true).await.ok();
    assert!(state["offers"].as_array().unwrap().is_empty());

    // Without the computer, the link goes on, and the files stay on the server.
    device.send("DELETE", "/api/v1/device", b"").await.ok();
    let list = admin.get("/api/v1/requests").await.ok();
    assert_eq!(list["requests"][0]["device"], Value::Null);
    assert_eq!(
        admin.get("/api/v1/shares").await.ok()["shares"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    stop(server).await;
}

#[tokio::test]
async fn computers_hear_about_downloads() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let make = async || {
        let body = json!({ "files": [{ "path": "a.txt", "size": 1 }, { "path": "b.txt", "size": 1 }] });
        let share = admin.post("/api/v1/shares", body).await.ok();
        for file in [0, 1] {
            let id = share["files"][file]["id"].as_str().unwrap();
            admin.part(id, 0, b"x").await.ok();
        }
        let path = format!("/api/v1/shares/{}/complete", share["id"].as_str().unwrap());
        admin.post(&path, json!({})).await.ok();
        let slug = share["url"].as_str().unwrap().rsplit('/').next().unwrap().to_owned();
        let file = |n: usize| format!("/s/{slug}/file/{}", share["files"][n]["id"].as_str().unwrap());
        (share["id"].clone(), file(0), file(1))
    };
    let (_, early, _) = make().await;
    // Without a computer, nobody has to remember it.
    stranger.get(&early).await;
    let (_, device) = connect(&admin, &stranger, "Desk").await;
    let state = news(&device, None, true).await.ok();
    assert_eq!(state["downloads"], json!([]));

    let (share, one, two) = make().await;
    let seen = news(&device, None, true).await.ok()["version"].clone();
    let waiting = {
        let (device, seen) = (device.clone(), seen.clone());
        tokio::spawn(async move { news(&device, Some(&seen), true).await.ok() })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let start = Instant::now();
    assert_eq!(admin.get(&one).await.status, 200, "the owner is no news");
    assert_eq!(stranger.get(&one).await.status, 200);
    let state = waiting.await.unwrap();
    assert!(start.elapsed() < Duration::from_secs(5), "it is told at once");
    let news_of = |state: &Value| state["downloads"].as_array().unwrap().clone();
    let first = news_of(&state);
    assert_eq!(first.len(), 1);
    assert_eq!(
        (&first[0]["link"], &first[0]["first"], &first[0]["files"]),
        (&share, &json!("a.txt"), &json!(2))
    );
    // The next file of the same visit is not a new one.
    assert_eq!(stranger.get(&two).await.status, 200);
    assert_eq!(news_of(&news(&device, None, true).await.ok()), first);
    stop(server).await;
}
