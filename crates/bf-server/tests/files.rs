//! Uploads, links and downloads against a real server.

mod client;

use bf_server::Server;
use client::{Client, MIB, config, noise, ready, stop};
use serde_json::{Value, json};
use std::io::Read as _;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt as _;

async fn reserve(who: &Client, files: &[(&str, usize)], more: Value) -> Value {
    let files: Vec<Value> = files
        .iter()
        .map(|(path, size)| json!({ "path": path, "size": size }))
        .collect();
    let mut body = json!({ "files": files });
    body.as_object_mut()
        .unwrap()
        .extend(more.as_object().cloned().unwrap_or_default());
    who.post("/api/v1/shares", body).await.ok()
}

fn file(share: &Value, i: usize) -> String {
    share["files"][i]["id"].as_str().unwrap().to_owned()
}

fn text<'a>(share: &'a Value, name: &str) -> &'a str {
    share[name].as_str().unwrap()
}

async fn finish(who: &Client, share: &Value) -> Value {
    who.post(&format!("/api/v1/shares/{}/complete", text(share, "id")), json!({}))
        .await
        .ok()
}

/// One small file, ready to download
async fn small(who: &Client, more: Value) -> Value {
    let share = reserve(who, &[("secret plan.txt", 5)], more).await;
    who.part(&file(&share, 0), 0, b"hello").await.ok();
    finish(who, &share).await;
    share
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("this did not happen: {what}");
}

fn folder(root: &Path, share: &Value) -> std::path::PathBuf {
    root.join("files").join(text(share, "id"))
}

#[tokio::test]
async fn parts_in_any_order_become_the_file_again() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let (big, tiny) = (noise(5 * MIB + 123, 1), b"hello".to_vec());
    let share = reserve(
        &admin,
        &[("Größe/big.bin", big.len()), ("tiny.txt", 5), ("empty", 0)],
        json!({ "title": "Trip" }),
    )
    .await;
    let (slug, first) = (text(&share, "slug"), file(&share, 0));
    assert_eq!(
        text(&share, "url"),
        format!("http://{}/s/{slug}", server.address),
        "the link exists before the upload"
    );

    // The token of the upload is enough, for example after a restart of the browser.
    let up = stranger.token(&share["upload_token"]);
    up.part(&first, 3, &big[3 * MIB..]).await.ok();
    assert_eq!(
        up.part(&first, 0, &big[..MIB + 1]).await.code(),
        "invalid",
        "not whole MiB"
    );
    assert_eq!(
        up.part(&first, 5, &big[..MIB]).await.code(),
        "invalid",
        "beyond the end"
    );
    assert_eq!(up.part(&first, 2, &big[2 * MIB..4 * MIB]).await.code(), "overlaps");
    assert_eq!(stranger.part(&first, 0, &big[..MIB]).await.status, 401);
    let wrong = up.with("Part-Hash", &blake3::hash(b"other").to_hex());
    assert_eq!(
        wrong
            .send("PUT", &format!("/api/v1/uploads/{first}/parts/0"), &big[..MIB])
            .await
            .code(),
        "damaged"
    );
    let incomplete = up
        .post(&format!("/api/v1/shares/{}/complete", text(&share, "id")), json!({}))
        .await;
    assert_eq!(
        (
            incomplete.code().as_str(),
            incomplete.json()["error"]["files"].as_array().unwrap().len()
        ),
        ("incomplete", 2)
    );

    // While it runs, visitors see how far it is, but cannot download.
    let view = stranger.get(&format!("/api/v1/shares/{slug}")).await.ok();
    assert_eq!(
        (text(&view, "status"), view["received"].as_u64().unwrap()),
        ("uploading", (2 * MIB + 123) as u64)
    );
    assert_eq!(
        stranger.get(&format!("/s/{slug}/file/{first}")).await.code(),
        "still_uploading"
    );

    up.part(&first, 0, &big[..3 * MIB]).await.ok();
    up.part(&first, 0, &big[..3 * MIB]).await.ok();
    up.part(&file(&share, 1), 0, &tiny).await.ok();
    finish(&up, &share).await;
    finish(&up, &share).await;

    let whole = stranger.get(&format!("/s/{slug}/file/{first}")).await;
    assert!(whole.body == big, "the file is the same");
    assert!(
        whole
            .header("content-disposition")
            .unwrap()
            .ends_with("filename*=UTF-8''big.bin")
    );
    assert!(whole.header("content-disposition").unwrap().starts_with("attachment"));
    assert_eq!(whole.header("x-content-type-options"), Some("nosniff"));
    let rest = stranger
        .with("Range", "bytes=5000000-")
        .with("If-Range", whole.header("etag").unwrap())
        .get(&format!("/s/{slug}/file/{first}"))
        .await;
    assert_eq!(rest.status, 206);
    assert!(rest.body == big[5_000_000..]);
    let changed = stranger
        .with("Range", "bytes=5-")
        .with("If-Range", "\"other\"")
        .get(&format!("/s/{slug}/file/{first}"))
        .await;
    assert_eq!(
        (changed.status, changed.body.len()),
        (200, big.len()),
        "another file starts from the beginning"
    );
    assert_eq!(
        stranger
            .with("Range", "bytes=99999999-")
            .get(&format!("/s/{slug}/file/{first}"))
            .await
            .status,
        416
    );

    let zip = stranger.get(&format!("/s/{slug}/zip")).await;
    assert_eq!(zip.header("content-length").unwrap(), zip.body.len().to_string());
    let part = stranger
        .with("Range", "bytes=77-4000000")
        .get(&format!("/s/{slug}/zip"))
        .await;
    assert!(part.body == zip.body[77..=4_000_000], "a zip can go on in the middle");
    let head = client::read(stranger.open("HEAD", &format!("/s/{slug}/zip"), None).await).await;
    assert_eq!(
        (head.header("content-length"), head.body.len()),
        (zip.header("content-length"), 0)
    );
    let mut archive = ::zip::ZipArchive::new(std::io::Cursor::new(zip.body)).unwrap();
    for (name, content) in [("Größe/big.bin", &big), ("tiny.txt", &tiny), ("empty", &Vec::new())] {
        let mut found = Vec::new();
        archive.by_name(name).unwrap().read_to_end(&mut found).unwrap();
        assert!(found == *content, "{name}");
    }

    let mine = admin.get("/api/v1/shares?search=TRIP").await.ok();
    assert_eq!(
        mine["shares"][0]["downloads"], 3,
        "two whole files and one zip, but no continued ones"
    );
    stop(server).await;
}

#[tokio::test]
async fn a_lost_connection_costs_one_part_and_a_second_try_takes_over() {
    let root = tempfile::tempdir().unwrap();
    let (server, _, admin) = ready(config(root.path())).await;
    let data = noise(2 * MIB, 2);
    let share = reserve(&admin, &[("a", data.len())], json!({})).await;
    let (id, path) = (file(&share, 0), format!("/api/v1/uploads/{}/parts/0", file(&share, 0)));
    let hash = blake3::hash(&data).to_hex();

    // Gone in the middle
    let mut cut = admin
        .with("Part-Hash", &hash)
        .open("PUT", &path, Some(data.len()))
        .await;
    cut.write_all(&data[..MIB]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(cut);
    let view = format!("/api/v1/shares/{}", text(&share, "slug"));
    let arrived = async |bytes: usize| {
        for _ in 0..200 {
            if admin.get(&view).await.ok()["received"] == bytes {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{bytes} bytes did not arrive");
    };
    arrived(0).await;
    // Not gone, but silent, as after a change from Wi-Fi to mobile data
    let mut silent = admin
        .with("Part-Hash", &hash)
        .open("PUT", &path, Some(data.len()))
        .await;
    silent.write_all(&data[..MIB]).await.unwrap();
    arrived(MIB).await;
    let parts = admin.get(&format!("/api/v1/uploads/{id}")).await.ok();
    assert_eq!(parts["parts"], json!([]), "half a part does not count");

    admin.part(&id, 0, &data).await.ok();
    assert_eq!(client::read(silent).await.code(), "replaced");
    let parts = admin.get(&format!("/api/v1/uploads/{id}")).await.ok();
    assert_eq!(
        parts["parts"],
        json!([{ "n": 0, "size": data.len(), "hash": hash.as_str() }])
    );

    // The person changed the file before going on.
    let other = noise(2 * MIB, 3);
    admin.part(&id, 0, &other).await.ok();
    finish(&admin, &share).await;
    assert!(admin.get(&format!("/s/{}/file/{id}", text(&share, "slug"))).await.body == other);
    assert_eq!(
        admin.part(&id, 0, &data).await.code(),
        "over",
        "a finished link cannot change"
    );
    stop(server).await;
}

#[tokio::test]
async fn an_expired_link_ends_at_once_and_leaves_the_disk() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let share = small(&admin, json!({ "title": "Holiday", "password": "open sesame" })).await;
    let (id, slug) = (text(&share, "id"), text(&share, "slug"));
    assert!(folder(root.path(), &share).join(file(&share, 0)).exists());

    let expire = |id: &str| {
        let (db, id) = (server.app.db.clone(), id.to_owned());
        async move {
            sqlx::query("UPDATE shares SET expires = 1 WHERE id = ?")
                .bind(id)
                .execute(&db)
                .await
                .unwrap();
        }
    };
    expire(id).await;
    let gone = stranger.get(&format!("/api/v1/shares/{slug}")).await;
    assert_eq!((gone.status, gone.code().as_str()), (410, "expired"));
    assert_eq!(stranger.get(&format!("/s/{slug}/zip")).await.status, 410);
    server.app.tidy.notify_one();
    until("the folder is gone", || !folder(root.path(), &share).exists()).await;
    until("the names are gone", || {
        let bytes = std::fs::read(root.path().join("data/bulkferry.db-wal")).unwrap_or_default();
        !bytes.is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let kept: (i64, String, Option<String>) =
        sqlx::query_as("SELECT (SELECT count(*) FROM files), title, password FROM shares WHERE id = ?")
            .bind(id)
            .fetch_one(&server.app.db)
            .await
            .unwrap();
    assert_eq!(kept, (0, String::new(), None), "only a record without names is left");
    assert_eq!(
        stranger.get(&format!("/s/{slug}/zip")).await.code(),
        "expired",
        "an old link still explains itself"
    );
    assert_eq!(stranger.get("/api/v1/shares/unknown").await.status, 404);
    assert_eq!(
        admin
            .json("PATCH", &format!("/api/v1/shares/{id}"), json!({ "lifetime": null }))
            .await
            .code(),
        "over"
    );

    // It expires while the server is off, as after a crash.
    let second = small(&admin, json!({})).await;
    let third = small(&admin, json!({})).await;
    expire(text(&second, "id")).await;
    stop(server).await;
    assert!(folder(root.path(), &second).exists());
    let server = Server::start(config(root.path())).await.unwrap();
    until("cleaned up at the start", || !folder(root.path(), &second).exists()).await;
    assert!(folder(root.path(), &third).exists());
    stop(server).await;
}

#[tokio::test]
async fn abandoned_and_withdrawn_uploads_are_removed() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let data = noise(2 * MIB, 4);
    let share = reserve(&admin, &[("a", data.len())], json!({})).await;
    admin.part(&file(&share, 0), 0, &data[..MIB]).await.ok();
    let day = 24 * 3_600_000;
    sqlx::query("UPDATE shares SET active = active - ?")
        .bind(day - 60_000)
        .execute(&server.app.db)
        .await
        .unwrap();
    let view = stranger
        .get(&format!("/api/v1/shares/{}", text(&share, "slug")))
        .await
        .ok();
    assert_eq!(
        (text(&view, "status"), &view["seconds_left"]),
        ("stalled", &Value::Null),
        "no false promise"
    );
    server.app.tidy.notify_one();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(folder(root.path(), &share).exists(), "not a whole day yet");
    sqlx::query("UPDATE shares SET active = active - 120000")
        .execute(&server.app.db)
        .await
        .unwrap();
    server.app.tidy.notify_one();
    until("the unfinished upload is gone", || {
        !folder(root.path(), &share).exists()
    })
    .await;
    assert_eq!(
        stranger
            .get(&format!("/api/v1/shares/{}", text(&share, "slug")))
            .await
            .code(),
        "failed"
    );

    // Withdrawn while a part is arriving
    let share = reserve(&admin, &[("a", data.len())], json!({})).await;
    let path = format!("/api/v1/uploads/{}/parts/0", file(&share, 0));
    let mut running = admin
        .with("Part-Hash", &blake3::hash(&data).to_hex())
        .open("PUT", &path, Some(data.len()))
        .await;
    running.write_all(&data[..MIB]).await.unwrap();
    until("the part is arriving", || folder(root.path(), &share).exists()).await;
    let own = format!("/api/v1/shares/{}", text(&share, "id"));
    assert_eq!(stranger.send("DELETE", &own, b"").await.status, 401);
    stranger
        .token(&share["upload_token"])
        .send("DELETE", &own, b"")
        .await
        .ok();
    assert_eq!(client::read(running).await.code(), "replaced");
    until("the withdrawn upload is gone", || !folder(root.path(), &share).exists()).await;
    assert_eq!(
        stranger
            .get(&format!("/api/v1/shares/{}", text(&share, "slug")))
            .await
            .code(),
        "revoked"
    );

    // After the upload, its token can no longer take the link back.
    let share = small(&admin, json!({})).await;
    let own = format!("/api/v1/shares/{}", text(&share, "id"));
    assert_eq!(
        stranger
            .token(&share["upload_token"])
            .send("DELETE", &own, b"")
            .await
            .status,
        401
    );
    stop(server).await;
}

#[tokio::test]
async fn a_password_keeps_everything_hidden() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let share = small(&admin, json!({ "title": "Surprise", "password": "open sesame" })).await;
    let (slug, unlock) = (
        text(&share, "slug"),
        format!("/api/v1/shares/{}/unlock", text(&share, "slug")),
    );
    assert_eq!(
        stranger.get(&format!("/api/v1/shares/{slug}")).await.ok(),
        json!({ "status": "locked" })
    );
    let link = format!("/s/{slug}/file/{}", file(&share, 0));
    for path in [
        &link,
        &format!("/s/{slug}/zip"),
        &format!("/api/v1/shares/{slug}/events"),
    ] {
        assert_eq!(stranger.get(path).await.code(), "locked", "{path}");
    }
    assert_eq!(
        stranger.post(&unlock, json!({ "password": "wrong" })).await.code(),
        "wrong_password"
    );
    let answer = stranger.post(&unlock, json!({ "password": "open sesame" })).await;
    let inside = stranger.with("Cookie", &answer.cookie());
    assert_eq!(inside.get(&link).await.body, b"hello");

    // The cookie belongs to this link and this password only.
    let other = small(&admin, json!({ "password": "open sesame" })).await;
    let stolen = answer.cookie().replace(slug, text(&other, "slug"));
    assert_eq!(
        stranger
            .with("Cookie", &stolen)
            .get(&format!("/s/{}/zip", text(&other, "slug")))
            .await
            .code(),
        "locked"
    );
    admin
        .json(
            "PATCH",
            &format!("/api/v1/shares/{}", text(&share, "id")),
            json!({ "password": "new one" }),
        )
        .await
        .ok();
    assert_eq!(inside.get(&link).await.code(), "locked");

    for _ in 0..10 {
        stranger.post(&unlock, json!({ "password": "guess" })).await;
    }
    let refused = stranger.post(&unlock, json!({ "password": "new one" })).await;
    assert_eq!((refused.status, refused.header("retry-after").is_some()), (429, true));
    stop(server).await;
}

#[tokio::test]
async fn visitors_follow_an_upload_live() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let share = reserve(&admin, &[("a.txt", 5)], json!({ "sender": "Alex" })).await;
    let path = format!("/api/v1/shares/{}/events", text(&share, "slug"));
    let watching = tokio::spawn({
        let stranger = stranger.clone();
        async move { stranger.get(&path).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    admin.part(&file(&share, 0), 0, b"hello").await.ok();
    finish(&admin, &share).await;
    let events = tokio::time::timeout(Duration::from_secs(20), watching)
        .await
        .expect("it ends by itself")
        .unwrap();
    let states: Vec<Value> = String::from_utf8(events.body)
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect();
    assert_eq!(
        (text(&states[0], "status"), text(&states[0], "sender")),
        ("uploading", "Alex")
    );
    assert_eq!(text(states.last().unwrap(), "status"), "ready");
    stop(server).await;
}

#[tokio::test]
async fn many_files_are_listed_only_at_the_start_and_at_the_end() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let names: Vec<String> = (0..101).map(|n| format!("{n}.txt")).collect();
    let mut files: Vec<(&str, usize)> = names.iter().map(|name| (name.as_str(), 0)).collect();
    files[0].1 = 5;
    let share = reserve(&admin, &files, json!({ "sender": "Alex" })).await;
    let path = format!("/api/v1/shares/{}/events", text(&share, "slug"));
    let watching = tokio::spawn({
        let stranger = stranger.clone();
        async move { stranger.get(&path).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    admin.part(&file(&share, 0), 0, b"hello").await.ok();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    finish(&admin, &share).await;
    let events = tokio::time::timeout(Duration::from_secs(20), watching)
        .await
        .unwrap()
        .unwrap();
    let states: Vec<Value> = String::from_utf8(events.body)
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect();
    let listed: Vec<Option<usize>> = states
        .iter()
        .map(|state| state["files"].as_array().map(Vec::len))
        .collect();
    assert_eq!(listed, [Some(101), None, Some(101)]);
    assert_eq!((&states[1]["received"], &states[1]["size"]), (&json!(5), &json!(5)));
    assert_eq!(text(&states[2], "status"), "ready");
    stop(server).await;
}

#[tokio::test]
async fn limits_and_hostile_names_are_refused_before_the_upload() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let new = async |who: &Client, path: &str, size: i64| {
        who.post("/api/v1/shares", json!({ "files": [{ "path": path, "size": size }] }))
            .await
    };
    for bad in ["../up", "/etc/passwd", "a//b", "C:\\x", "a\0b", ""] {
        assert_eq!(new(&admin, bad, 1).await.code(), "invalid", "{bad:?}");
    }
    assert_eq!(new(&admin, "a", -1).await.code(), "invalid");
    assert_eq!(new(&admin, "a", i64::MAX / 2).await.code(), "disk_full");
    assert_eq!(
        admin.post("/api/v1/shares", json!({ "files": [] })).await.code(),
        "invalid"
    );
    let twice = json!({ "files": [{ "path": "a", "size": 1 }, { "path": "a", "size": 2 }] });
    assert_eq!(admin.post("/api/v1/shares", twice).await.code(), "invalid");
    assert_eq!(new(&stranger, "a", 1).await.code(), "sign_in");

    let hour = 3_600_000;
    let limits = json!({ "max_share_size": 100, "storage_limit": 150, "max_lifetime": 48 * hour, "default_lifetime": hour,
        "type_rule": "except", "types": ["exe"], "anonymous": false, "free_percent": 0 });
    admin.json("PUT", "/api/v1/admin/settings", limits).await.ok();
    assert_eq!(new(&admin, "a", 101).await.code(), "too_large");
    assert_eq!(new(&admin, "photo.jpg.EXE", 1).await.code(), "type_not_allowed");
    new(&admin, "a", 90).await.ok();
    assert_eq!(new(&admin, "a", 90).await.code(), "storage_full");
    let hidden = json!({ "files": [{ "path": "a", "size": 1 }], "anonymous": true });
    assert_eq!(admin.post("/api/v1/shares", hidden).await.code(), "forbidden");
    for lifetime in [json!(null), json!(72 * hour), json!(5)] {
        let long = json!({ "files": [{ "path": "a", "size": 1 }], "lifetime": lifetime });
        assert_eq!(admin.post("/api/v1/shares", long).await.code(), "invalid");
    }
    stop(server).await;
}

#[tokio::test]
async fn pages_pictures_and_links_that_are_one_zip() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let share = small(&admin, json!({ "as_zip": true })).await;
    let slug = text(&share, "slug");
    let view = stranger.get(&format!("/api/v1/shares/{slug}")).await.ok();
    let zip = stranger.get(&format!("/s/{slug}/zip")).await;
    assert_eq!(
        (&view["as_zip"], view["zip_size"].as_u64().unwrap()),
        (&json!(true), zip.body.len() as u64)
    );
    assert_eq!(
        stranger
            .get(&format!("/s/{slug}/file/{}", file(&share, 0)))
            .await
            .status,
        404
    );

    // Browsers get a page with the right status, programs an error they can read.
    assert_eq!(stranger.get(&format!("/s/{slug}")).await.status, 200);
    assert_eq!(stranger.get("/s/unknown").await.status, 404);
    admin
        .send("DELETE", &format!("/api/v1/shares/{}", text(&share, "id")), b"")
        .await
        .ok();
    assert_eq!(stranger.get(&format!("/s/{slug}")).await.status, 410);
    for (path, status) in [
        ("/", 200),
        ("/settings/storage", 200),
        ("/nonsense", 404),
        ("/../server.key", 404),
    ] {
        assert_eq!(stranger.get(path).await.status, status, "{path}");
    }
    assert_eq!(stranger.get("/api/v1/nonsense").await.code(), "no_such_page");

    let png = b"\x89PNG\r\n\x1a\nand so on";
    assert_eq!(stranger.send("PUT", "/api/v1/look/logo", png).await.status, 401);
    assert_eq!(
        admin
            .send("PUT", "/api/v1/look/logo", b"<svg onload=alert(1)>")
            .await
            .code(),
        "invalid"
    );
    assert_eq!(admin.send("PUT", "/api/v1/look/server.key", png).await.status, 404);
    admin.send("PUT", "/api/v1/look/logo", png).await.ok();
    assert!(stranger.get("/api/v1/session").await.ok()["logo"].is_i64());
    let logo = stranger.get("/api/v1/look/logo").await;
    assert_eq!(
        (logo.header("content-type"), &logo.body[..]),
        (Some("image/png"), &png[..])
    );
    admin.send("DELETE", "/api/v1/look/logo", b"").await.ok();
    assert_eq!(stranger.get("/api/v1/look/logo").await.status, 404);
    stop(server).await;
}
