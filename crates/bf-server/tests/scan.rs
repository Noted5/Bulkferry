//! The virus scan, with a stand-in for ClamAV. It finds "a virus" in everything that contains the word below.
//! `docs/m9-results.md` says what was tested with the real one.

mod client;

use bf_server::{Config, Server};
use client::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

const BAD: &[u8] = b"this-is-only-a-test-virus";
const BREAKS_IT: &[u8] = b"this-makes-the-scanner-crash";

#[derive(Default)]
struct Mood {
    /// It takes files, but does not answer yet.
    slow: AtomicBool,
    /// It hangs up when somebody connects.
    down: AtomicBool,
    scans: AtomicUsize,
    largest: Mutex<Option<usize>>,
}

struct Clam {
    mood: Arc<Mood>,
    address: String,
}

impl Clam {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let mood = Arc::<Mood>::default();
        let all = mood.clone();
        tokio::spawn(async move {
            let mut polite = false;
            while let Ok((mut stream, _)) = listener.accept().await {
                if !all.down.load(Ordering::Relaxed) {
                    tokio::spawn(Self::talk(stream, all.clone()));
                    continue;
                }
                // Every second time it reads the question first. Then the line ends without an error and without a word.
                polite = !polite;
                if polite {
                    while stream.read_u8().await.is_ok_and(|byte| byte != 0) {}
                }
            }
        });
        Self { mood, address }
    }

    async fn talk(mut stream: TcpStream, mood: Arc<Mood>) -> Option<()> {
        let mut command = Vec::new();
        loop {
            match stream.read_u8().await.ok()? {
                0 => break,
                byte => command.push(byte),
            }
        }
        if command == b"zVERSION" {
            return stream
                .write_all(b"ClamAV 1.5.5/27865/Tue Dec 29 08:24:11 2026\0")
                .await
                .ok();
        }
        assert_eq!(command, b"zINSTREAM");
        let mut data = Vec::new();
        while let size @ 1.. = stream.read_u32().await.ok()? {
            let mut chunk = vec![0; size as usize];
            stream.read_exact(&mut chunk).await.ok()?;
            data.extend(chunk);
            if mood.largest.lock().unwrap().is_some_and(|largest| data.len() > largest) {
                stream.write_all(b"INSTREAM size limit exceeded. ERROR\0").await.ok()?;
                // Windows throws the answer away if something unread is left.
                stream.shutdown().await.ok()?;
                _ = tokio::io::copy(&mut stream, &mut tokio::io::sink()).await;
                return None;
            }
        }
        mood.scans.fetch_add(1, Ordering::Relaxed);
        while mood.slow.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let has = |word: &[u8]| data.windows(word.len()).any(|part| part == word);
        if has(BREAKS_IT) {
            return None;
        }
        let answer: &[u8] = if has(BAD) {
            b"stream: Test.Virus-1 FOUND\0"
        } else {
            b"stream: OK\0"
        };
        stream.write_all(answer).await.ok()
    }

    fn slow(&self, slow: bool) {
        self.mood.slow.store(slow, Ordering::Relaxed);
    }

    fn down(&self, down: bool) {
        self.mood.down.store(down, Ordering::Relaxed);
    }

    async fn server(&self, root: &Path) -> (Server, Client, Client) {
        std::fs::create_dir_all(root.join("scanner")).unwrap();
        let config = Config {
            scanner: Some(self.address.clone()),
            scanner_folder: Some(root.join("scanner")),
            ..config(root)
        };
        let all = ready(config).await;
        all.0.app.scanner.hurry();
        all
    }
}

async fn set(admin: &Client, change: Value) -> Answer {
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].take();
    for (name, value) in change.as_object().unwrap() {
        settings[name] = value.clone();
    }
    admin.json("PUT", "/api/v1/admin/settings", settings).await
}

/// Reserves files and sends them. The answer is what the owner sees afterwards.
async fn send(who: &Client, files: &[(&str, &[u8])], more: Value) -> Value {
    let list: Vec<Value> = files
        .iter()
        .map(|(path, data)| json!({ "path": path, "size": data.len() }))
        .collect();
    let mut wish = json!({ "files": list });
    wish.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let share = who.post("/api/v1/shares", wish).await.ok();
    finish(who, &share, files).await
}

async fn finish(who: &Client, share: &Value, files: &[(&str, &[u8])]) -> Value {
    for (place, (_, data)) in share["files"].as_array().unwrap().iter().zip(files) {
        if !data.is_empty() {
            who.part(place["id"].as_str().unwrap(), 0, data).await.ok();
        }
    }
    let path = format!("/api/v1/shares/{}/complete", share["id"].as_str().unwrap());
    who.post(&path, json!({})).await.ok()
}

fn slug(share: &Value) -> &str {
    share["url"].as_str().unwrap().rsplit('/').next().unwrap()
}

async fn until(who: &Client, path: &str, wanted: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let view = who.get(path).await.ok();
        if wanted(&view) {
            return view;
        }
        assert!(Instant::now() < end, "this never happened: {view:#}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

const SCANNER: &str = "/api/v1/admin/scanner";

async fn on(admin: &Client) {
    set(admin, json!({ "scan": true })).await.ok();
    until(admin, SCANNER, |view| view["state"] == "ready").await;
}

fn details(share: &Value) -> String {
    format!("/api/v1/shares/{}/details", share["id"].as_str().unwrap())
}

#[tokio::test]
async fn nobody_gets_a_file_before_it_was_checked() {
    let (root, clam) = (tempfile::tempdir().unwrap(), Clam::new().await);
    let (server, stranger, admin) = clam.server(root.path()).await;
    let view = until(&admin, SCANNER, |view| view["state"] == "off").await;
    assert!(!root.path().join("scanner/on").exists());
    assert_eq!((&view["sleeps"], &view["waiting"]), (&json!(true), &json!(0)));
    assert_eq!(stranger.get(SCANNER).await.status, 401);

    // Switched off, nothing is checked and nothing waits.
    let before = send(&admin, &[("old.txt", BAD)], json!({})).await;
    assert_eq!(before["files"][0]["scan"], Value::Null);
    on(&admin).await;
    assert!(
        root.path().join("scanner/on").exists(),
        "the other container sees that it has to work"
    );
    let audit = admin.get("/api/v1/admin/audit").await.ok()["entries"].to_string();
    assert!(audit.contains("scan: false to true"), "{audit}");
    let view = admin.get(SCANNER).await.ok();
    assert_eq!(
        (&view["version"], &view["definitions"]),
        (&json!("1.5.5"), &json!(1_798_532_651_000_i64))
    );

    clam.slow(true);
    let picture = noise(300, 1);
    let share = send(
        &admin,
        &[("a.jpg", &picture), ("b.jpg", b"fine"), ("empty", b"")],
        json!({}),
    )
    .await;
    assert_eq!((&share["status"], &share["scanning"]), (&json!("ready"), &json!(true)));
    let link = slug(&share);
    let file = |n: usize| share["files"][n]["id"].as_str().unwrap().to_owned();
    let public = stranger.get(&format!("/api/v1/shares/{link}")).await.ok();
    assert_eq!(
        (&public["files"][0]["scanning"], &public["files"][0]["held_back"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        public["files"][2]["held_back"],
        Value::Null,
        "an empty file has nothing in it"
    );
    for path in [format!("file/{}", file(0)), "zip".into()] {
        let answer = stranger.get(&format!("/s/{link}/{path}")).await;
        assert_eq!((answer.status, answer.code().as_str()), (409, "scanning"), "{path}");
    }
    assert_eq!(stranger.get(&format!("/s/{link}/view/{}", file(0))).await.status, 404);
    assert_eq!(stranger.get(&format!("/s/{link}/file/{}", file(2))).await.status, 200);

    // The page of the visitor hears about it by itself, and the stream ends after that.
    let live = stranger.clone();
    let path = format!("/api/v1/shares/{link}/events");
    let live = tokio::spawn(async move { live.get(&path).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    clam.slow(false);
    let live = tokio::time::timeout(Duration::from_secs(20), live)
        .await
        .unwrap()
        .unwrap();
    let text = String::from_utf8(live.body).unwrap();
    let last = text.lines().rfind(|line| line.starts_with("data:")).unwrap();
    assert!(
        text.contains("\"scanning\":true") && !last.contains("scanning"),
        "{text}"
    );
    assert_eq!(stranger.get(&format!("/s/{link}/file/{}", file(0))).await.body, picture);
    assert_eq!(stranger.get(&format!("/s/{link}/zip")).await.status, 200);
    let after = admin.get(&details(&share)).await.ok();
    assert_eq!(
        (&after["files"][0]["scan"], &after["files"][2]["scan"]),
        (&json!("clean"), &Value::Null)
    );
    stop(server).await;
}

#[tokio::test]
async fn files_in_a_room_wait_too() {
    let (root, clam) = (tempfile::tempdir().unwrap(), Clam::new().await);
    let (server, stranger, admin) = clam.server(root.path()).await;
    on(&admin).await;
    clam.slow(true);
    let made = admin.post("/api/v1/rooms", json!({ "title": "Trip" })).await.ok();
    let room = slug(&made);
    let files: [(&str, &[u8]); 2] = [("tool.exe", BAD), ("notes.txt", b"fine")];
    let list: Vec<Value> = files
        .iter()
        .map(|(path, data)| json!({ "path": path, "size": data.len() }))
        .collect();
    let wish = json!({ "files": list, "sender": "Sam" });
    let share = stranger.post(&format!("/api/v1/rooms/{room}/shares"), wish).await.ok();
    finish(&stranger.token(&share["upload_token"]), &share, &files).await;

    let path = format!("/api/v1/rooms/{room}");
    let view = stranger.get(&path).await.ok();
    assert_eq!(view["files"][0]["scanning"], true, "{view:#}");
    let id = |n: usize| share["files"][n]["id"].as_str().unwrap();
    for way in [format!("file/{}", id(1)), "zip".into()] {
        let answer = stranger.get(&format!("/room/{room}/{way}")).await;
        assert_eq!((answer.status, answer.code().as_str()), (409, "scanning"), "{way}");
    }
    assert_eq!(stranger.get(&format!("/room/{room}/view/{}", id(1))).await.status, 404);

    // Everybody who looks at the room hears of the result.
    let live = stranger.clone();
    let events = format!("{path}/events");
    let live = tokio::spawn(async move { live.get(&events).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    clam.slow(false);
    until(&stranger, &path, |view| {
        let waits = |file: &Value| file["scanning"] == true;
        !view["files"].as_array().unwrap().iter().any(waits)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let made = format!("/api/v1/rooms/{}", made["id"].as_str().unwrap());
    let bad = stranger.get(&format!("/room/{room}/file/{}", id(0))).await;
    assert_eq!((bad.status, bad.code().as_str()), (403, "virus"));
    assert_eq!(
        stranger.get(&format!("/room/{room}/file/{}", id(1))).await.body,
        b"fine"
    );
    let zip = stranger.get(&format!("/room/{room}/zip")).await;
    assert!(zip.status == 200 && !String::from_utf8_lossy(&zip.body).contains("tool.exe"));
    admin.send("DELETE", &made, b"").await.ok();
    let live = tokio::time::timeout(Duration::from_secs(20), live)
        .await
        .unwrap()
        .unwrap();
    let text = String::from_utf8(live.body).unwrap();
    let rooms: Vec<&str> = text.lines().filter(|line| line.contains("\"title\"")).collect();
    assert!(
        rooms[0].contains("\"scanning\":true") && !rooms.last().unwrap().contains("\"scanning\":true"),
        "{text}"
    );
    stop(server).await;
}

#[tokio::test]
async fn a_virus_is_held_back_and_can_be_let_go() {
    let (root, clam) = (tempfile::tempdir().unwrap(), Clam::new().await);
    let (server, stranger, admin) = clam.server(root.path()).await;
    // These were there before.
    let bad = [noise(MIB, 3), BAD.to_vec()].concat();
    let old = send(&admin, &[("old.exe", &bad)], json!({})).await;
    on(&admin).await;
    let share = send(&admin, &[("tool.exe", BAD), ("notes.txt", b"fine")], json!({})).await;
    let view = until(&admin, &details(&share), |view| view["scanning"].is_null()).await;
    assert_eq!(view["files"][0]["scan"], "infected");
    assert_eq!(view["files"][0]["held_back"], "A virus was found: Test.Virus-1");
    let file = view["files"][0]["id"].as_str().unwrap();
    let link = slug(&share);
    let public = stranger.get(&format!("/api/v1/shares/{link}")).await.ok();
    assert_eq!(
        (&public["files"][0]["held_back"], &public["files"][1]["held_back"]),
        (&json!(true), &Value::Null)
    );
    let answer = stranger.get(&format!("/s/{link}/file/{file}")).await;
    assert_eq!((answer.status, answer.code().as_str()), (403, "virus"));
    let zip = stranger.get(&format!("/s/{link}/zip")).await;
    assert!(zip.status == 200 && !String::from_utf8_lossy(&zip.body).contains("tool.exe"));
    let logs = admin.get("/api/v1/admin/logs").await.ok()["entries"].to_string();
    assert!(logs.contains("Test.Virus-1") && !logs.contains("tool.exe"), "{logs}");

    // Files from before stay available until somebody wants to know.
    let path = format!("/s/{}/file/{}", slug(&old), old["files"][0]["id"].as_str().unwrap());
    assert_eq!(stranger.get(&path).await.status, 200);
    assert_eq!(admin.get(SCANNER).await.ok()["unchecked"], 1);
    let path_of_copy = format!("/api/v1/shares/{}/copy", old["id"].as_str().unwrap());
    let copy = admin.post(&path_of_copy, json!({})).await.ok();
    clam.slow(true);
    assert_eq!(stranger.post("/api/v1/admin/scanner/old", json!({})).await.status, 401);
    assert_eq!(
        admin.post("/api/v1/admin/scanner/old", json!({})).await.ok()["files"],
        2
    );
    assert_eq!(stranger.get(&path).await.status, 200, "it does not have to wait");
    clam.slow(false);
    for share in [&old, &copy] {
        until(&admin, &details(share), |view| view["files"][0]["scan"] == "infected").await;
    }
    assert_eq!(stranger.get(&path).await.code(), "virus");
    assert_eq!(admin.get(SCANNER).await.ok()["infected"], 3);

    // A false alarm
    admin
        .json(
            "PUT",
            &format!("/api/v1/admin/files/{file}/hold"),
            json!({ "reason": null }),
        )
        .await
        .ok();
    assert_eq!(stranger.get(&format!("/s/{link}/file/{file}")).await.body, BAD);
    assert_eq!(admin.get(&details(&share)).await.ok()["files"][0]["scan"], "released");
    assert_eq!(
        admin.post("/api/v1/admin/scanner/old", json!({})).await.ok()["files"],
        0
    );

    // Whoever sends the same content again does not get around the check.
    let again = send(&admin, &[("again.exe", &bad)], json!({})).await;
    let view = until(&admin, &details(&again), |view| view["scanning"].is_null()).await;
    assert_eq!(view["files"][0]["scan"], "infected");
    stop(server).await;
}

#[tokio::test]
async fn trouble_with_the_scanner() {
    let (root, clam) = (tempfile::tempdir().unwrap(), Clam::new().await);
    let (server, stranger, admin) = clam.server(root.path()).await;
    on(&admin).await;

    // It broke. New files wait, and the other container says why.
    clam.down(true);
    std::fs::write(root.path().join("scanner/state"), "error memory\n").unwrap();
    let share = send(&admin, &[("a.txt", b"fine")], json!({})).await;
    let view = until(&admin, SCANNER, |view| view["state"] == "error").await;
    assert!(
        view["problem"].as_str().unwrap().contains("too little memory"),
        "{view}"
    );
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let link = format!("/s/{}/file/{}", slug(&share), share["files"][0]["id"].as_str().unwrap());
    assert_eq!(stranger.get(&link).await.code(), "scanning", "nothing slips through");
    let now = bf_core::now_ms();
    bf_server::health::round(&server.app, now).await.unwrap();
    bf_server::health::round(&server.app, now + 6 * 60_000).await.unwrap();
    let health = admin.get("/api/v1/admin/health").await.ok()["problems"].to_string();
    assert!(
        health.contains("The virus scanner does not work") && health.contains("New files wait"),
        "{health}"
    );

    // The admin wants files to go through. They are checked as soon as it works again.
    set(&admin, json!({ "scan_trouble": "let_through" })).await.ok();
    until(&admin, &details(&share), |view| view["files"][0]["scan"] == "queued").await;
    assert_eq!(stranger.get(&link).await.body, b"fine");
    // It tries to start again and again, and stops each time. That is still the same problem.
    let state = root.path().join("scanner/state");
    let restless = tokio::spawn(async move {
        for text in ["starting\n", "error memory\n"].iter().cycle() {
            std::fs::write(&state, text).unwrap();
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    });
    let bad = send(&admin, &[("b.exe", BAD)], json!({})).await;
    until(&admin, &details(&bad), |view| view["scanning"].is_null()).await;
    let view = until(&admin, SCANNER, |view| view["state"] == "starting").await;
    assert!(
        view["problem"].as_str().unwrap().contains("too little memory"),
        "{view}"
    );
    restless.abort();
    clam.down(false);
    until(&admin, &details(&share), |view| view["files"][0]["scan"] == "clean").await;
    until(&admin, &details(&bad), |view| view["files"][0]["scan"] == "infected").await;

    // One file that it cannot read does not stop the others.
    set(&admin, json!({ "scan_trouble": "hold" })).await.ok();
    let share = send(&admin, &[("crash", BREAKS_IT), ("fine", b"fine")], json!({})).await;
    let view = until(&admin, &details(&share), |view| view["scanning"].is_null()).await;
    assert_eq!(
        (&view["files"][0]["scan"], &view["files"][1]["scan"]),
        (&json!("failed"), &json!("clean"))
    );
    assert_eq!(
        view["files"][0]["held_back"],
        "The virus scanner could not check this file"
    );

    // Too much for it
    *clam.mood.largest.lock().unwrap() = Some(MIB);
    let large = [noise(MIB, 1), noise(MIB, 2)].concat();
    let share = admin
        .post(
            "/api/v1/shares",
            json!({ "files": [{ "path": "large", "size": large.len() }] }),
        )
        .await
        .ok();
    admin
        .part(share["files"][0]["id"].as_str().unwrap(), 0, &large)
        .await
        .ok();
    let share = admin
        .post(
            &format!("/api/v1/shares/{}/complete", share["id"].as_str().unwrap()),
            json!({}),
        )
        .await
        .ok();
    let view = until(&admin, &details(&share), |view| view["scanning"].is_null()).await;
    assert_eq!(
        (&view["files"][0]["scan"], &view["files"][0]["held_back"]),
        (&json!("large"), &Value::Null)
    );

    // Switched off, nothing waits any more.
    clam.slow(true);
    let share = send(&admin, &[("c.txt", b"more")], json!({})).await;
    assert_eq!(share["scanning"], true);
    set(&admin, json!({ "scan": false })).await.ok();
    let view = until(&admin, &details(&share), |view| view["scanning"].is_null()).await;
    assert_eq!(view["files"][0]["scan"], Value::Null);
    clam.slow(false);
    until(&admin, SCANNER, |view| view["state"] == "off").await;
    assert!(!root.path().join("scanner/on").exists());
    assert_eq!(admin.post("/api/v1/admin/scanner/old", json!({})).await.code(), "off");
    stop(server).await;
}

#[tokio::test]
async fn a_restart_forgets_nothing_and_without_a_scanner_the_switch_stays_off() {
    let (root, clam) = (tempfile::tempdir().unwrap(), Clam::new().await);
    let (server, stranger, admin) = clam.server(root.path()).await;
    on(&admin).await;
    clam.slow(true);
    let share = send(&admin, &[("a.txt", b"fine")], json!({})).await;
    stop(server).await;
    let config = Config {
        scanner: Some(clam.address.clone()),
        ..config(root.path())
    };
    let server = Server::start(config).await.unwrap();
    server.app.scanner.hurry();
    let move_to = |who: &Client| Client {
        address: server.address,
        ..who.clone()
    };
    let (stranger, admin) = (move_to(&stranger), move_to(&admin));
    let link = format!("/s/{}/file/{}", slug(&share), share["files"][0]["id"].as_str().unwrap());
    assert_eq!(stranger.get(&link).await.code(), "scanning");
    clam.slow(false);
    until(&admin, &details(&share), |view| view["files"][0]["scan"] == "clean").await;
    assert_eq!(stranger.get(&link).await.status, 200);
    stop(server).await;

    // Without a scanner, the switch cannot be turned on.
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(client::config(root.path())).await;
    assert_eq!(admin.get(SCANNER).await.ok()["state"], "missing");
    let refused = set(&admin, json!({ "scan": true })).await;
    assert!(
        refused.status == 422
            && refused.json()["error"]["message"]
                .as_str()
                .unwrap()
                .contains("no virus scanner")
    );
    stop(server).await;
}

#[tokio::test]
async fn files_for_a_computer_wait_too() {
    let (root, clam) = (tempfile::tempdir().unwrap(), Clam::new().await);
    let (server, stranger, admin) = clam.server(root.path()).await;
    on(&admin).await;
    let code = admin.post("/api/v1/devices/codes", json!({})).await.ok()["code"].take();
    let body = json!({ "code": code, "name": "Desk", "os": "windows" });
    let paired = stranger.post("/api/v1/device/pair", body).await.ok();
    let desk = stranger.token(&paired["token"]);
    let news = async || {
        let body = json!({ "name": "Desk", "receiving": true });
        desk.post("/api/v1/device/wait", body).await.ok()["offers"].take()
    };
    assert_eq!(news().await, json!([]));

    // Offered on the website
    clam.slow(true);
    let files: [(&str, &[u8]); 2] = [("a.txt", b"fine"), ("b.txt", b"good")];
    let list: Vec<Value> = files
        .iter()
        .map(|(path, data)| json!({ "path": path, "size": data.len() }))
        .collect();
    let share = admin
        .post("/api/v1/shares", json!({ "files": list, "device": paired["id"] }))
        .await
        .ok();
    let offer = format!("/api/v1/device/offers/{}", share["id"].as_str().unwrap());
    desk.post(&offer, json!({ "answer": "accept" })).await.ok();
    finish(&admin, &share, &files).await;
    let offers = news().await;
    assert_eq!(
        (&offers[0]["ready"], offers[0]["files"].as_array().unwrap().len()),
        (&json!(false), 2)
    );
    let piece = format!("{offer}/files/{}/pieces/0", share["files"][0]["id"].as_str().unwrap());
    assert_eq!(desk.get(&piece).await.code(), "scanning");
    clam.slow(false);
    until(&admin, &details(&share), |view| view["scanning"].is_null()).await;
    assert_eq!(news().await[0]["ready"], true);
    assert_eq!(desk.get(&piece).await.body, b"fine");
    desk.post(&format!("{offer}/taken"), json!({})).await.ok();

    // Through a link for receiving, everything comes together or not at all.
    let wish = json!({ "title": "For me", "to_me": true });
    let request = desk.post("/api/v1/requests", wish).await.ok();
    let inbox = request["url"].as_str().unwrap().rsplit('/').next().unwrap();
    clam.slow(true);
    let path = format!("/api/v1/requests/{inbox}/shares");
    let share = stranger
        .post(&path, json!({ "files": list, "sender": "Kim" }))
        .await
        .ok();
    finish(&stranger.token(&share["upload_token"]), &share, &files).await;
    assert_eq!(news().await, json!([]), "half of it would look like all of it");
    clam.slow(false);
    until(&admin, SCANNER, |view| view["waiting"] == 0).await;
    let offers = news().await;
    assert_eq!(
        (&offers[0]["ready"], offers[0]["files"].as_array().unwrap().len()),
        (&json!(true), 2)
    );
    assert!(clam.mood.scans.load(Ordering::Relaxed) >= 4);
    stop(server).await;
}

#[tokio::test]
async fn a_result_counts_also_if_the_file_got_a_twin_meanwhile() {
    let (root, clam) = (tempfile::tempdir().unwrap(), Clam::new().await);
    let (server, _, admin) = clam.server(root.path()).await;
    on(&admin).await;
    let first = send(&admin, &[("a.txt", b"fine")], json!({})).await;
    until(&admin, &details(&first), |view| view["files"][0]["scan"] == "clean").await;
    clam.slow(true);
    let second = send(&admin, &[("b.txt", b"good")], json!({})).await;
    while clam.mood.scans.load(Ordering::Relaxed) < 2 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // While it is being checked, the server finds out that both have the same content.
    let id = |share: &Value| share["files"][0]["id"].as_str().unwrap().to_owned();
    sqlx::query("UPDATE files SET origin = ? WHERE id = ?")
        .bind(id(&first))
        .bind(id(&second))
        .execute(&server.app.db)
        .await
        .unwrap();
    clam.slow(false);
    until(&admin, &details(&second), |view| view["files"][0]["scan"] == "clean").await;
    assert_eq!(clam.mood.scans.load(Ordering::Relaxed), 2, "once is enough");
    stop(server).await;
}
