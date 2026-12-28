//! The same file only once, files that move while their links work, and a storage that speaks S3.

mod client;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::Response;
use bf_server::{Config, Server};
use client::{Client, MIB, PASSWORD, noise, ready, stop};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncReadExt as _;

const PICTURE: &[u8] = &[0xff, 0xd8, 0xff, 9, 9];

fn two_disks(root: &Path) -> Config {
    let root = root.to_string_lossy().into_owned();
    Config::read(|name| match name {
        "BULKFERRY_LISTEN" => Some("127.0.0.1:0".into()),
        "BULKFERRY_DATA" => Some(format!("{root}/data")),
        "BULKFERRY_FILES" => Some(format!("{root}/files")),
        "BULKFERRY_FILES_2" => Some(format!("{root}/second")),
        _ => None,
    })
    .unwrap()
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_else(|| panic!("no {name} in {value}"))
}

async fn reserve(who: &Client, files: &[(&str, &[u8])]) -> Value {
    let files: Vec<Value> = files
        .iter()
        .map(|(path, data)| json!({ "path": path, "size": data.len() }))
        .collect();
    who.post("/api/v1/shares", json!({ "files": files })).await.ok()
}

async fn complete(who: &Client, share: &Value) -> Value {
    let path = format!("/api/v1/shares/{}/complete", text(share, "id"));
    who.post(&path, json!({})).await.ok()
}

async fn upload(who: &Client, files: &[(&str, &[u8])]) -> Value {
    let share = reserve(who, files).await;
    for (i, (_, data)) in files.iter().enumerate() {
        let id = text(&share["files"][i], "id");
        who.send("PUT", &format!("/api/v1/uploads/{id}/thumb"), PICTURE)
            .await
            .ok();
        if !data.is_empty() {
            who.part(id, 0, data).await.ok();
        }
    }
    complete(who, &share).await;
    share
}

async fn same(who: &Client, file: &str, data: &[u8]) -> Value {
    let hash = blake3::hash(data).to_hex().to_string();
    who.post(&format!("/api/v1/uploads/{file}/same"), json!({ "hash": hash }))
        .await
        .ok()
}

fn door(share: &Value, i: usize) -> String {
    format!("/s/{}/file/{}", text(share, "slug"), text(&share["files"][i], "id"))
}

async fn person(admin: &Client, stranger: &Client, name: &str) -> Client {
    let new = json!({ "name": name, "password": PASSWORD });
    admin.post("/api/v1/admin/users", new.clone()).await.ok();
    stranger.signed_in(&stranger.post("/api/v1/session", new).await)
}

async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    for _ in 0..400 {
        if done().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("this did not happen: {what}");
}

/// Everything goes here from now on.
async fn choose(admin: &Client, place: &str, folder: &str) {
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    settings["folders"] = json!({ "usual": { "place": place, "folder": folder }, "types": {} });
    admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
}

async fn moving(admin: &Client) -> Value {
    admin.get("/api/v1/admin/storage").await.ok()["moving"].clone()
}

async fn move_all(admin: &Client) {
    admin.post("/api/v1/admin/storage/move", json!({})).await.ok();
    until("everything has moved", async || {
        let state = moving(admin).await;
        assert!(state["problem"].is_null(), "{state}");
        state["files"] == 0
    })
    .await;
}

/// All files below a folder
fn lying(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path().is_dir() {
            found.extend(lying(&entry.path()));
        } else {
            found.push(entry.path());
        }
    }
    found
}

#[tokio::test]
async fn nobody_sends_the_same_file_twice() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(two_disks(root.path())).await;
    let (film, other) = (noise(3 * MIB + 5, 1), noise(3 * MIB + 5, 2));
    let first = upload(&admin, &[("film.mp4", &film), ("small", b"hello")]).await;
    assert!(first["files"][0].get("known").is_none());

    let second = reserve(
        &admin,
        &[("again.mp4", &film), ("other.mp4", &other), ("small", b"hello")],
    )
    .await;
    let file = |i: usize| text(&second["files"][i], "id").to_owned();
    assert_eq!(second["files"][0]["known"], true);
    assert_eq!(second["files"][1]["known"], true, "the size alone does not tell");
    assert!(second["files"][2].get("known").is_none(), "not worth it");
    // As the app and the website do it, with nothing but the token of the upload
    let token = stranger.token(&second["upload_token"]);
    assert_eq!(same(&token, &file(0), &film).await["same"], true);
    assert_eq!(
        same(&token, &file(0), &film).await["same"],
        true,
        "the answer can get lost"
    );
    assert_eq!(same(&token, &file(1), &other).await["same"], false);
    // Nobody can write into what two links share.
    let part = token.part(&file(0), 0, &noise(MIB, 3)).await;
    assert_eq!(part.code(), "overlaps");
    let half = stranger
        .get(&format!("/api/v1/shares/{}", text(&second, "slug")))
        .await
        .ok();
    assert_eq!(half["received"], film.len());
    token.part(&file(1), 0, &other).await.ok();
    token.part(&file(2), 0, b"hello").await.ok();
    complete(&token, &second).await;
    assert_eq!(stranger.get(&door(&second, 0)).await.body, film);
    assert_eq!(stranger.get(&door(&second, 1)).await.body, other);
    #[cfg(unix)]
    {
        let path = root.path().join("files").join(text(&second, "id")).join(file(0));
        let links = std::os::unix::fs::MetadataExt::nlink(&std::fs::metadata(path).unwrap());
        assert_eq!(links, 2, "both need the room of one");
    }

    // Others do not learn that somebody has it here, neither with an account nor through a link for receiving.
    let sam = person(&admin, &stranger, "Sam").await;
    let third = reserve(&sam, &[("film.mp4", &film)]).await;
    let id = text(&third["files"][0], "id").to_owned();
    assert!(third["files"][0].get("known").is_none());
    assert_eq!(same(&sam, &id, &film).await, json!({ "same": false, "pending": false }));
    let request = admin.post("/api/v1/requests", json!({ "title": "Send" })).await.ok();
    let slug = text(&request, "url").rsplit('/').next().unwrap();
    let wish = json!({ "files": [{ "path": "x", "size": film.len() }] });
    let sent = stranger
        .post(&format!("/api/v1/requests/{slug}/shares"), wish)
        .await
        .ok();
    assert!(sent["files"][0].get("known").is_none());
    let sender = stranger.token(&sent["upload_token"]);
    let answer = same(&sender, text(&sent["files"][0], "id"), &film).await;
    assert_eq!(answer, json!({ "same": false, "pending": false }));

    // But once it is here, it shares the room by itself.
    sam.part(&id, 0, &film).await.ok();
    complete(&sam, &third).await;
    until("the same content is there only once", async || {
        let doubles = admin.get("/api/v1/admin/statistics").await.ok()["doubles"].clone();
        doubles.as_array().unwrap().iter().all(|one| one["size"] == 5)
    })
    .await;
    // Everybody can delete theirs, and the others keep it.
    for share in [&first, &second] {
        let path = format!("/api/v1/shares/{}?now=true", text(share, "id"));
        admin.send("DELETE", &path, b"").await.ok();
    }
    let folder = root.path().join("files").join(text(&first, "id"));
    until("the files are deleted", async || !folder.exists()).await;
    assert_eq!(stranger.get(&door(&third, 0)).await.body, film);
    stop(server).await;
}

#[tokio::test]
async fn files_move_while_their_links_work() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(two_disks(root.path())).await;
    let data: Vec<Vec<u8>> = (1..=3).map(|n| noise(12 * MIB + n, n as u8)).collect();
    let share = upload(
        &admin,
        &[("a", &data[0]), ("b", &data[1]), ("c", &data[2]), ("empty", b"")],
    )
    .await;
    let id = text(&share, "id");
    let copy = admin.post(&format!("/api/v1/shares/{id}/copy"), json!({})).await.ok();
    assert_eq!(moving(&admin).await["elsewhere"]["files"], 0);
    choose(&admin, "2", "Moved/here").await;
    let state = moving(&admin).await;
    assert_eq!((&state["files"], &state["elsewhere"]["files"]), (&json!(0), &json!(8)));
    // Choosing another place alone moves nothing.
    assert!(lying(&root.path().join("second")).is_empty());

    // Somebody has begun to download everything and is still at the first file.
    let whole = stranger.get(&format!("/s/{}/zip", text(&share, "slug"))).await.body;
    let mut slow = stranger
        .open("GET", &format!("/s/{}/zip", text(&share, "slug")), None)
        .await;
    let mut begin = vec![0; 1000];
    slow.read_exact(&mut begin).await.unwrap();
    move_all(&admin).await;
    slow.read_to_end(&mut begin).await.unwrap();
    assert!(
        begin.ends_with(&whole),
        "the download got everything from the new place"
    );

    for (i, data) in data.iter().enumerate() {
        assert_eq!(&stranger.get(&door(&share, i)).await.body, data);
        let slug = text(&copy, "url").rsplit('/').next().unwrap();
        let path = format!("/s/{slug}/file/{}", text(&copy["files"][i], "id"));
        assert_eq!(&stranger.get(&path).await.body, data);
    }
    let thumb = format!("/s/{}/thumb/{}", text(&share, "slug"), text(&share["files"][0], "id"));
    assert_eq!(stranger.get(&thumb).await.body, PICTURE);
    assert_eq!(lying(&root.path().join("files")), Vec::<PathBuf>::new());
    let new = root.path().join("second/Moved/here");
    // Four files with their pictures, twice
    assert_eq!(lying(&new).len(), 16);
    #[cfg(unix)]
    {
        let file = new.join(id).join(text(&share["files"][0], "id"));
        let links = std::os::unix::fs::MetadataExt::nlink(&std::fs::metadata(file).unwrap());
        assert_eq!(links, 2, "copies still share their room");
    }

    // Deleting works at the new place too.
    for id in [id, text(&copy, "id")] {
        admin
            .send("DELETE", &format!("/api/v1/shares/{id}?now=true"), b"")
            .await
            .ok();
    }
    until("nothing is left", async || {
        lying(root.path())
            .iter()
            .all(|path| path.starts_with(root.path().join("data")))
    })
    .await;
    stop(server).await;
}

#[tokio::test]
async fn after_a_crash_nothing_is_lost_or_left_over() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(two_disks(root.path())).await;
    let data = noise(2 * MIB, 1);
    let share = upload(&admin, &[("a", &data), ("b", b"hello")]).await;
    let (id, file) = (text(&share, "id"), text(&share["files"][0], "id"));
    stop(server).await;
    // The server died while it was copying to the second disk, and another time after the record had changed.
    let half = root.path().join("second").join(id);
    std::fs::create_dir_all(&half).unwrap();
    std::fs::write(half.join(file), b"only the begin").unwrap();
    let db = bf_server::db::open(&root.path().join("data/bulkferry.db"))
        .await
        .unwrap();
    for (place, file) in [("2", file), ("", file), ("", text(&share["files"][1], "id"))] {
        sqlx::query("INSERT INTO leftovers (place, folder, share_id, file_id) VALUES (?, '', ?, ?)")
            .bind(place)
            .bind(id)
            .bind(file)
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE files SET goal_place = '2', goal_folder = '' WHERE id = ?")
        .bind(file)
        .execute(&db)
        .await
        .unwrap();
    db.close().await;

    let server = Server::start(two_disks(root.path())).await.unwrap();
    let stranger = Client::new(server.address).with("X", &stranger.address.to_string());
    let whole = half.join(file);
    until("the move goes on", async || {
        std::fs::read(&whole).is_ok_and(|found| found == data)
            && !root.path().join("files").join(id).join(file).exists()
    })
    .await;
    assert_eq!(stranger.get(&door(&share, 0)).await.body, data);
    assert_eq!(
        stranger.get(&door(&share, 1)).await.body,
        b"hello",
        "it was never moved"
    );
    stop(server).await;
}

#[tokio::test]
async fn a_damaged_file_is_not_moved_and_others_are() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(two_disks(root.path())).await;
    let share = upload(&admin, &[("bad", &noise(MIB, 1)), ("good", &noise(MIB + 1, 2))]).await;
    let folder = root.path().join("files").join(text(&share, "id"));
    std::fs::write(folder.join(text(&share["files"][0], "id")), noise(MIB, 9)).unwrap();
    choose(&admin, "2", "").await;
    admin.post("/api/v1/admin/storage/move", json!({})).await.ok();
    until("the good one has moved", async || moving(&admin).await["files"] == 1).await;
    until("the problem is known", async || {
        moving(&admin).await["problem"]
            .as_str()
            .is_some_and(|p| p.contains("has changed"))
    })
    .await;
    assert_eq!(stranger.get(&door(&share, 1)).await.body, noise(MIB + 1, 2));
    assert_eq!(
        stranger.get(&door(&share, 0)).await.status,
        200,
        "it stays where it was"
    );
    // An admin can stop, and then everything stays.
    admin.send("DELETE", "/api/v1/admin/storage/move", b"").await.ok();
    let state = moving(&admin).await;
    assert_eq!((&state["files"], &state["elsewhere"]["files"]), (&json!(0), &json!(1)));
    stop(server).await;
}

/// A storage in the memory with the rules that matter here
#[derive(Default)]
struct Fake {
    objects: Mutex<BTreeMap<String, Bytes>>,
    uploads: Mutex<HashMap<String, BTreeMap<u32, Bytes>>>,
    down: AtomicBool,
}

async fn fake(
    State(fake): State<Arc<Fake>>,
    method: Method,
    uri: Uri,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let answer = |status: u16, body: String| Response::builder().status(status).body(Body::from(body)).unwrap();
    let error = |status, code: &str| answer(status, format!("<Error><Code>{code}</Code></Error>"));
    if fake.down.load(Ordering::Relaxed) {
        return error(503, "ServiceUnavailable");
    }
    let sent = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    if !sent("authorization").contains("Credential=key/") {
        return error(403, "InvalidAccessKeyId");
    }
    let sum = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &body);
    let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if sum != sent("x-amz-content-sha256") {
        return error(400, "XAmzContentSHA256Mismatch");
    }
    let Some(name) = uri.path().strip_prefix("/bucket/").map(str::to_owned) else {
        return error(404, "NoSuchBucket");
    };
    let mut objects = fake.objects.lock().unwrap();
    let mut uploads = fake.uploads.lock().unwrap();
    let upload = query.get("uploadId").cloned().unwrap_or_default();
    match method {
        Method::POST if query.contains_key("uploads") => {
            uploads.insert(format!("up&{name}"), BTreeMap::new());
            answer(200, format!("<R><UploadId>up&amp;{name}</UploadId></R>"))
        }
        Method::PUT if query.contains_key("partNumber") => {
            let Some(parts) = uploads.get_mut(&upload) else {
                return error(404, "NoSuchUpload");
            };
            parts.insert(query["partNumber"].parse().unwrap(), body);
            let mut done = answer(200, String::new());
            done.headers_mut().insert(header::ETAG, "\"name\"".parse().unwrap());
            done
        }
        Method::POST => {
            let Some(parts) = uploads.remove(&upload) else {
                return error(404, "NoSuchUpload");
            };
            let last = parts.len();
            if parts.values().take(last - 1).any(|part| part.len() < 5 * MIB) {
                return answer(200, "<Error><Code>EntityTooSmall</Code></Error>".into());
            }
            assert_eq!(
                String::from_utf8_lossy(&body)
                    .matches("<ETag>&quot;name&quot;</ETag>")
                    .count(),
                last
            );
            let whole: Vec<u8> = parts.into_values().flatten().collect();
            objects.insert(name, whole.into());
            answer(200, "<R></R>".into())
        }
        Method::PUT => {
            objects.insert(name, body);
            answer(200, String::new())
        }
        Method::DELETE if !upload.is_empty() => {
            uploads.remove(&upload);
            answer(204, String::new())
        }
        Method::DELETE => {
            objects.remove(&name);
            answer(204, String::new())
        }
        _ => {
            let Some(data) = objects.get(&name) else {
                return error(404, "NoSuchKey");
            };
            let range = sent("range");
            let (start, end) = range
                .strip_prefix("bytes=")
                .and_then(|r| r.split_once('-'))
                .map_or((0, data.len() - 1), |(a, b)| (a.parse().unwrap(), b.parse().unwrap()));
            Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .body(Body::from(data.slice(start..=end.min(data.len() - 1))))
                .unwrap()
        }
    }
}

struct Storage {
    account: Value,
    fake: Option<Arc<Fake>>,
}

#[tokio::test]
async fn files_live_in_an_s3_storage() {
    let fake = Arc::new(Fake::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().fallback(self::fake).with_state(fake.clone());
    let router = router.layer(axum::extract::DefaultBodyLimit::disable());
    let service = hyper_util::service::TowerToHyperService::new(router);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let io = hyper_util::rt::TokioIo::new(stream);
            tokio::spawn(hyper::server::conn::http1::Builder::new().serve_connection(io, service.clone()));
        }
    });
    let account = json!({ "endpoint": endpoint, "region": "", "bucket": "bucket", "folder": "My files", "key_id": "key", "secret": "secret" });
    whole_life(Storage {
        account,
        fake: Some(fake),
    })
    .await;
}

/// With a real one: BULKFERRY_TEST_S3='{"endpoint": …}' cargo test -p bf-server --test storage -- --ignored
#[tokio::test]
#[ignore = "needs a storage"]
async fn files_live_in_a_real_s3_storage() {
    let account = std::env::var("BULKFERRY_TEST_S3").expect("the account as JSON, as the API takes it");
    whole_life(Storage {
        account: serde_json::from_str(&account).unwrap(),
        fake: None,
    })
    .await;
}

async fn whole_life(storage: Storage) {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(two_disks(root.path())).await;
    let sam = person(&admin, &stranger, "Sam").await;
    let address = "/api/v1/admin/storage/s3";
    let with = |name: &str, value: &str| {
        let mut account = storage.account.clone();
        account[name] = value.into();
        account
    };
    assert_eq!(sam.json("PUT", address, storage.account.clone()).await.status, 403);
    let refused = |answer: Value| text(&answer["error"], "message").to_owned();
    let wrong = admin.json("PUT", address, with("bucket", "other-bucket")).await.json();
    assert_eq!(refused(wrong), "There is no bucket with this name");
    let wrong = admin.json("PUT", address, with("key_id", "nobody")).await.json();
    assert_eq!(refused(wrong), "The storage does not know this access key");
    let wrong = admin.json("PUT", address, with("endpoint", "ftp://a")).await;
    assert_eq!(wrong.status, 422);
    let shown = admin.json("PUT", address, storage.account.clone()).await.ok();
    assert!(!shown.to_string().contains(text(&storage.account, "secret")) || storage.account["secret"] == "secret");
    assert!(shown["s3"].get("secret").is_none());

    // More than one part, a small one, and an empty one
    let (large, small) = (noise(40 * MIB + 7, 1), noise(300, 2));
    choose(&admin, "s3", "Größe 1").await;
    let share = upload(&admin, &[("large", &large), ("small", &small), ("empty", b"")]).await;
    assert_eq!(
        stranger.get(&door(&share, 1)).await.body,
        small,
        "the link works at once"
    );
    let gone = async || {
        until("everything is in the storage", async || {
            let state = moving(&admin).await;
            assert!(state["problem"].is_null(), "{state}");
            state["files"] == 0
                && lying(&root.path().join("files"))
                    .iter()
                    .all(|p| p.extension().is_some())
        })
        .await;
    };
    gone().await;
    assert!(stranger.get(&door(&share, 0)).await.body == large);
    let part = stranger
        .with("Range", &format!("bytes={}-{}", 15 * MIB, 17 * MIB))
        .get(&door(&share, 0))
        .await;
    assert_eq!(part.status, 206);
    assert!(part.body == large[15 * MIB..=17 * MIB]);
    assert_eq!(stranger.get(&door(&share, 2)).await.body, b"");
    let zip = stranger.get(&format!("/s/{}/zip", text(&share, "slug"))).await;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip.body)).unwrap();
    let mut found = Vec::new();
    std::io::Read::read_to_end(&mut zip.by_name("large").unwrap(), &mut found).unwrap();
    assert!(found == large);
    let thumb = format!("/s/{}/thumb/{}", text(&share, "slug"), text(&share["files"][0], "id"));
    assert_eq!(stranger.get(&thumb).await.body, PICTURE);

    // A computer that waits for received files gets them from there as well.
    let code = admin.post("/api/v1/devices/codes", json!({})).await.ok();
    let body = json!({ "code": code["code"], "name": "Desk", "os": "windows" });
    let desk = stranger.token(&stranger.post("/api/v1/device/pair", body).await.ok()["token"]);
    let wish = json!({ "title": "Send", "to_me": true });
    let inbox = desk.post("/api/v1/requests", wish).await.ok();
    let slug = text(&inbox, "url").rsplit('/').next().unwrap();
    let received = noise(9 * MIB, 4);
    let wish = json!({ "files": [{ "path": "x", "size": received.len() }] });
    let path = format!("/api/v1/requests/{slug}/shares");
    let sent = stranger.post(&path, wish).await.ok();
    let phone = stranger.token(&sent["upload_token"]);
    for (n, part) in received.chunks(8 * MIB).enumerate() {
        phone.part(text(&sent["files"][0], "id"), n * 8, part).await.ok();
    }
    complete(&phone, &sent).await;
    gone().await;
    let offer = format!("/api/v1/device/offers/{}", text(&sent, "id"));
    let mut found = Vec::new();
    for n in [0, 1] {
        let piece = format!("{offer}/files/{}/pieces/{n}", text(&sent["files"][0], "id"));
        found.extend(desk.get(&piece).await.body);
    }
    assert!(found == received);
    desk.post(&format!("{offer}/taken"), json!({})).await.ok();
    let path = format!("/api/v1/shares/{}?now=true", text(&sent, "id"));
    admin.send("DELETE", &path, b"").await.ok();
    if let Some(fake) = &storage.fake {
        let all = || fake.objects.lock().unwrap().len();
        until("the received file is gone", async || all() == 3).await;
    }

    // Copies and the same file again need no more room there.
    let copy = admin
        .post(&format!("/api/v1/shares/{}/copy", text(&share, "id")), json!({}))
        .await
        .ok();
    let again = reserve(&admin, &[("again", &large)]).await;
    assert_eq!(same(&admin, text(&again["files"][0], "id"), &large).await["same"], true);
    complete(&admin, &again).await;
    assert!(stranger.get(&door(&again, 0)).await.body == large);
    let stored = |fake: &Fake| fake.objects.lock().unwrap().len();
    if let Some(fake) = &storage.fake {
        assert_eq!(stored(fake), 3, "{:?}", fake.objects.lock().unwrap().keys());
        let names = fake.objects.lock().unwrap().keys().cloned().collect::<Vec<_>>();
        assert!(
            names
                .iter()
                .all(|name| name.starts_with("My%20files/Gr%C3%B6%C3%9Fe%201/"))
        );
    }
    for id in [text(&share, "id"), text(&copy, "id")] {
        admin
            .send("DELETE", &format!("/api/v1/shares/{id}?now=true"), b"")
            .await
            .ok();
    }
    if let Some(fake) = &storage.fake {
        until("only what is still used stays", async || stored(fake) == 1).await;
        assert!(fake.uploads.lock().unwrap().is_empty());
    }
    assert!(stranger.get(&door(&again, 0)).await.body == large);

    // Nobody loses files by accident.
    assert_eq!(admin.send("DELETE", address, b"").await.code(), "in_use");
    assert_eq!(
        admin.json("PUT", address, with("bucket", "another")).await.code(),
        "in_use"
    );
    if let Some(fake) = &storage.fake {
        fake.down.store(true, Ordering::Relaxed);
        let part = stranger.get(&door(&again, 0)).await;
        assert!(
            part.body.is_empty(),
            "the download breaks and does not pretend to be complete"
        );
        let new = upload(&admin, &[("new", b"works")]).await;
        assert_eq!(stranger.get(&door(&new, 0)).await.body, b"works", "uploads go on");
        until("the problem is known", async || {
            !moving(&admin).await["problem"].is_null()
        })
        .await;
        fake.down.store(false, Ordering::Relaxed);
    }

    // Everything comes back to a disk, and then the storage can go.
    choose(&admin, "2", "").await;
    move_all(&admin).await;
    assert!(stranger.get(&door(&again, 0)).await.body == large);
    if let Some(fake) = &storage.fake {
        until("the storage is empty", async || stored(fake) == 0).await;
    }
    until("the storage can go", async || {
        admin.send("DELETE", address, b"").await.status == 200
    })
    .await;
    assert!(stranger.get(&door(&again, 0)).await.body == large);
    stop(server).await;
}
