//! Mistakes that a review found, so that they do not come back.

mod client;

use client::{Client, MIB, PASSWORD, config, noise, read, ready, stop};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::AsyncWriteExt as _;

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap()
}

async fn reserve(who: &Client, files: &[(&str, usize)], more: Value) -> Value {
    let list = files.iter().map(|(path, size)| json!({ "path": path, "size": size }));
    let mut body = json!({ "files": list.collect::<Vec<_>>() });
    body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    who.post("/api/v1/shares", body).await.ok()
}

async fn complete(who: &Client, share: &Value) -> client::Answer {
    let path = format!("/api/v1/shares/{}/complete", text(share, "id"));
    who.post(&path, json!({})).await
}

async fn link(who: &Client, path: &str, data: &[u8], more: Value) -> Value {
    let share = reserve(who, &[(path, data.len())], more).await;
    who.part(text(&share["files"][0], "id"), 0, data).await.ok();
    complete(who, &share).await.ok();
    share
}

#[tokio::test]
async fn nobody_writes_more_than_they_announced() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(config(root.path())).await;
    let length = MIB.to_string();
    for headers in [
        [("Content-Length", length.as_str()), ("Transfer-Encoding", "chunked")],
        [("Transfer-Encoding", "chunked"), ("Content-Length", length.as_str())],
    ] {
        let share = reserve(&admin, &[("a.bin", MIB)], json!({})).await;
        let file = text(&share["files"][0], "id");
        let liar = headers
            .iter()
            .fold(admin.clone(), |client, (name, value)| client.with(name, value))
            .with("Part-Hash", &blake3::hash(b"").to_hex());
        let path = format!("/api/v1/uploads/{file}/parts/0");
        let mut stream = liar.open("PUT", &path, None).await;
        let piece = [b"10000\r\n".as_slice(), &noise(0x10000, 1), b"\r\n"].concat();
        for _ in 0..80 {
            if stream.write_all(&piece).await.is_err() {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        let stored = root.path().join("files").join(text(&share, "id")).join(file);
        let size = std::fs::metadata(stored).map_or(0, |file| file.len());
        assert!(size <= MIB as u64, "{size} bytes instead of {MIB}");
    }
    stop(server).await;
}

#[tokio::test]
async fn names_with_other_letters_are_found() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(config(root.path())).await;
    link(&admin, "a.txt", b"abc", json!({ "title": "Årsrapport" })).await;
    link(&admin, "Billeder/SMØRREBRØD.jpg", b"abc", json!({})).await;
    let found = async |typed: &str| {
        let typed: String = typed.bytes().map(|b| format!("%{b:02X}")).collect();
        let list = admin.get(&format!("/api/v1/shares?search={typed}")).await.ok();
        list["shares"].as_array().unwrap().len()
    };
    for typed in [
        "Årsrapport",
        "årsrapport",
        "ÅRSRAPPORT",
        "års",
        "smørrebrød",
        "Smørrebrød",
        "billeder",
    ] {
        assert_eq!(found(typed).await, 1, "{typed}");
    }
    assert_eq!((found("ærø").await, found("").await), (0, 2));
    stop(server).await;
}

#[tokio::test]
async fn an_addition_that_was_broken_off_does_not_block_the_next_one() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let share = link(&admin, "a.txt", b"abc", json!({})).await;
    let own = format!("/api/v1/shares/{}", text(&share, "id"));
    let add = async |files: Value| {
        admin
            .post(&format!("{own}/files"), json!({ "files": files }))
            .await
            .ok()
    };
    // Somebody closes the page in the middle.
    let first = add(json!([{ "path": "film.mp4", "size": 2 * MIB }, { "path": "b.txt", "size": 5 }])).await;
    admin.part(text(&first["files"][0], "id"), 0, &noise(MIB, 1)).await.ok();
    assert_eq!(complete(&admin, &share).await.code(), "incomplete");
    let second = add(json!([{ "path": "b.txt", "size": 3 }])).await;
    admin.part(text(&second["files"][0], "id"), 0, b"new").await.ok();
    let view = complete(&admin, &share).await.ok();
    let names = |list: &Value| -> Vec<String> {
        let list = list.as_array().into_iter().flatten();
        list.map(|file| text(file, "path").to_owned()).collect()
    };
    assert_eq!(names(&view["files"]), ["a.txt", "b.txt"]);
    assert_eq!(
        names(&view["adding"]),
        ["film.mp4", "b.txt"],
        "they can still be finished"
    );
    assert_eq!(names(&view["old"]), [""; 0], "half a file is no old version");
    admin.part(text(&first["files"][0], "id"), 1, &noise(MIB, 2)).await.ok();
    admin.part(text(&first["files"][1], "id"), 0, b"older").await.ok();
    let view = complete(&admin, &share).await.ok();
    assert_eq!(names(&view["files"]), ["a.txt", "film.mp4", "b.txt"]);
    assert_eq!(names(&view["old"]), ["b.txt"]);
    let film = format!("/s/{}/file/{}", text(&share, "slug"), text(&first["files"][0], "id"));
    assert_eq!(stranger.get(&film).await.body.len(), 2 * MIB);
    stop(server).await;
}

#[tokio::test]
async fn senders_learn_nothing_about_what_becomes_of_their_files() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let request = admin.post("/api/v1/requests", json!({ "title": "Send" })).await.ok();
    let slug = text(&request, "url").rsplit('/').next().unwrap();
    let wish = json!({ "files": [{ "path": "a.txt", "size": 3 }] });
    let sent = stranger
        .post(&format!("/api/v1/requests/{slug}/shares"), wish)
        .await
        .ok();
    let sender = stranger.token(&sent["upload_token"]);
    sender.part(text(&sent["files"][0], "id"), 0, b"abc").await.ok();
    complete(&sender, &sent).await.ok();
    let own = format!("/api/v1/shares/{}", text(&sent, "id"));
    let added = admin
        .post(
            &format!("{own}/files"),
            json!({ "files": [{ "path": "my secret plan.txt", "size": 3 }] }),
        )
        .await
        .ok();
    admin.part(text(&added["files"][0], "id"), 0, b"abc").await.ok();
    complete(&admin, &sent).await.ok();
    // The token of the sender ended with the one for the addition. Nobody should need that.
    let seen = sender.get(&format!("{own}/details")).await;
    let seen = String::from_utf8_lossy(&seen.body).into_owned();
    assert!(!seen.contains("secret plan"), "{seen}");
    let again = stranger
        .post(
            &format!("/api/v1/requests/{slug}/shares"),
            json!({ "files": [{ "path": "b.txt", "size": 3 }] }),
        )
        .await
        .ok();
    let sender = stranger.token(&again["upload_token"]);
    sender.part(text(&again["files"][0], "id"), 0, b"abc").await.ok();
    let done = complete(&sender, &again).await.ok();
    for secret in ["url", "downloads", "purge", "password", "card", "old"] {
        assert!(done.get(secret).is_none(), "{secret} in {done}");
    }
    assert_eq!((&done["status"], &done["files"]), (&json!("ready"), &json!([])));
    stop(server).await;
}

#[tokio::test]
async fn numbers_beyond_reason_are_refused() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(config(root.path())).await;
    let wish = json!({ "files": [{ "path": "a", "size": 3 }], "lifetime": i64::MAX - 5 });
    assert_eq!(admin.post("/api/v1/shares", wish).await.code(), "invalid");
    let wish = json!({ "title": "Send", "lifetime": i64::MAX - 5 });
    assert_eq!(admin.post("/api/v1/requests", wish).await.code(), "invalid");
    link(&admin, "a", b"abc", json!({})).await;
    let wish = json!({ "files": [{ "path": "a", "size": i64::MAX }] });
    assert_eq!(admin.post("/api/v1/shares", wish).await.code(), "disk_full");
    let users = admin.get("/api/v1/admin/users").await.ok();
    let path = format!("/api/v1/admin/users/{}", text(&users["users"][0], "id"));
    admin.json("PATCH", &path, json!({ "storage_limit": 1000 })).await.ok();
    let wish = json!({ "files": [{ "path": "a", "size": i64::MAX }] });
    assert_eq!(admin.post("/api/v1/shares", wish).await.code(), "storage_full");
    stop(server).await;
}

#[tokio::test]
async fn a_new_password_ends_an_open_link_for_another_one() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let users = admin.get("/api/v1/admin/users").await.ok();
    let path = format!("/api/v1/admin/users/{}/reset", text(&users["users"][0], "id"));
    let reset = admin.post(&path, json!({})).await.ok();
    let token = text(&reset, "url").split_once('#').unwrap().1.to_owned();
    let change = json!({ "old": PASSWORD, "new": "another long password" });
    admin.json("PUT", "/api/v1/account/password", change).await.ok();
    let wish = json!({ "token": token, "password": "taken over by somebody" });
    let answer = stranger.json("PUT", "/api/v1/session/reset", wish).await;
    assert_eq!(answer.code(), "reset_gone");
    stop(server).await;
}

#[tokio::test]
async fn a_file_that_is_there_already_takes_no_more_parts() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let film = noise(3 * MIB, 1);
    let first = link(&admin, "film.mp4", &film, json!({})).await;
    let second = reserve(&admin, &[("again.mp4", film.len())], json!({})).await;
    let file = text(&second["files"][0], "id");
    // One part is on its way, slowly, while the file is recognised.
    let other = noise(2 * MIB, 7);
    let slow = admin.with("Part-Hash", &blake3::hash(&other).to_hex());
    let path = format!("/api/v1/uploads/{file}/parts/1");
    let mut stream = slow.open("PUT", &path, Some(other.len())).await;
    stream.write_all(&other[..MIB]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let hash = json!({ "hash": blake3::hash(&film).to_hex().as_str() });
    let same = admin.post(&format!("/api/v1/uploads/{file}/same"), hash).await.ok();
    assert_eq!(same["same"], true);
    _ = stream.write_all(&other[MIB..]).await;
    assert_eq!(read(stream).await.code(), "replaced");
    complete(&admin, &second).await.ok();
    for share in [&first, &second] {
        let path = format!("/s/{}/file/{}", text(share, "slug"), text(&share["files"][0], "id"));
        assert!(stranger.get(&path).await.body == film);
    }
    stop(server).await;
}

#[tokio::test]
async fn the_live_log_ends_with_the_session() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let other = json!({ "name": "Alex", "password": PASSWORD });
    let other = stranger.signed_in(&stranger.post("/api/v1/session", other).await);
    let watching = admin.open("GET", "/api/v1/admin/logs/live", None).await;
    link(&other, "a.txt", b"abc", json!({})).await;
    other.send("DELETE", "/api/v1/account/sessions", b"").await.ok();
    link(&other, "b.txt", b"abc", json!({})).await;
    let seen = tokio::time::timeout(Duration::from_secs(5), read(watching)).await;
    let seen = String::from_utf8(seen.expect("it ends by itself").body).unwrap();
    assert_eq!(seen.matches("Upload finished").count(), 1, "{seen}");
    stop(server).await;
}

#[tokio::test]
async fn a_backup_that_is_switched_off_while_it_runs_stays_off() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(config(root.path())).await;
    let plan = json!({ "place": "", "keep": 3, "passphrase": "a long passphrase" });
    let tomorrow = jiff::Zoned::now().saturating_add(jiff::Span::new().hours(30));
    for _ in 0..5 {
        admin.json("PUT", "/api/v1/admin/backup", plan.clone()).await.ok();
        let off = async {
            tokio::time::sleep(Duration::from_millis(3)).await;
            admin.send("DELETE", "/api/v1/admin/backup", b"").await.ok()
        };
        let (round, _) = tokio::join!(bf_server::backup::round(&server.app, &tomorrow), off);
        assert!(round.is_ok());
        let shown = admin.get("/api/v1/admin/backup").await.ok();
        assert_eq!(shown["plan"], Value::Null);
    }
    stop(server).await;
}

#[tokio::test]
async fn what_a_phone_shares_never_lands_on_the_server() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, _) = ready(config(root.path())).await;
    // Chrome sends the form without a sender. Everywhere else, that is refused.
    let phone = stranger
        .with("Origin", "null")
        .with("Content-Type", "multipart/form-data; boundary=x");
    let form = b"--x\r\nContent-Disposition: form-data; name=\"files\"; filename=\"a.jpg\"\r\n\r\nphoto\r\n--x--\r\n";
    let answer = phone.send("POST", "/shared", form).await;
    assert_eq!((answer.status, answer.header("location")), (303, Some("/?shared")));
    assert_eq!(phone.send("POST", "/api/v1/shares", form).await.status, 403);
    assert_eq!(stranger.get("/shared").await.header("location"), Some("/"));
    assert_eq!(std::fs::read_dir(root.path().join("files")).unwrap().count(), 0);

    let mut settings = (*server.app.settings()).clone();
    settings.name = "Our \"house\"".into();
    assert!(server.app.save_settings(settings).await.is_ok());
    let manifest = stranger.get("/manifest.webmanifest").await;
    assert_eq!(manifest.header("content-type"), Some("application/manifest+json"));
    assert_eq!(manifest.json()["name"], "Our \"house\"");
    stop(server).await;
}
