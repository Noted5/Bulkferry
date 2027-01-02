//! Shared rooms: several people add, load and delete files together.

mod client;

use bf_server::tidy;
use client::{Answer, Client, MIB, PASSWORD, config, noise, ready, stop};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

/// Path and content
type File<'a> = (&'a str, &'a [u8]);

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_else(|| panic!("no {name}: {value}"))
}

/// The address of the room behind `/api/v1/rooms/` and `/room/`
async fn room(owner: &Client, more: Value) -> (String, String) {
    let mut wish = json!({ "title": "Trip to the sea" });
    wish.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let made = owner.post("/api/v1/rooms", wish).await.ok();
    let slug = text(&made, "url").rsplit('/').next().unwrap().to_owned();
    assert!(text(&made, "url").ends_with(&format!("/room/{slug}")));
    (text(&made, "id").to_owned(), slug)
}

async fn person(admin: &Client, stranger: &Client, name: &str) -> Client {
    let invite = admin.post("/api/v1/admin/invites", json!({ "limits": {} })).await.ok();
    let accept = json!({ "token": invite["token"], "name": name, "password": PASSWORD });
    stranger.signed_in(&stranger.post("/api/v1/invites/accept", accept).await)
}

async fn reserve(who: &Client, slug: &str, name: &str, files: &[File<'_>]) -> Answer {
    let list: Vec<Value> = files
        .iter()
        .map(|(path, data)| json!({ "path": path, "size": data.len() }))
        .collect();
    let wish = json!({ "files": list, "sender": name });
    who.post(&format!("/api/v1/rooms/{slug}/shares"), wish).await
}

async fn send(who: &Client, reserved: &Value, files: &[File<'_>]) -> Value {
    let up = Client::new(who.address).token(&reserved["upload_token"]);
    for (place, (_, data)) in reserved["files"].as_array().unwrap().iter().zip(files) {
        for (n, part) in data.chunks(MIB).enumerate() {
            up.part(text(place, "id"), n, part).await.ok();
        }
    }
    up.post(&format!("/api/v1/shares/{}/complete", text(reserved, "id")), json!({}))
        .await
        .ok()
}

/// Returns the person as the room knows them from now on.
async fn add(who: &Client, slug: &str, name: &str, files: &[File<'_>]) -> Client {
    let answer = reserve(who, slug, name, files).await;
    let known = match answer.header("set-cookie") {
        Some(_) => who.with("Cookie", &answer.cookie()),
        None => who.clone(),
    };
    send(who, &answer.ok(), files).await;
    known
}

async fn look(who: &Client, slug: &str) -> Value {
    who.get(&format!("/api/v1/rooms/{slug}")).await.ok()
}

/// Paths, and who brought them, in the order of the room
fn list(view: &Value) -> Vec<(String, String)> {
    let files = view["files"].as_array().unwrap();
    let mut all: Vec<_> = files
        .iter()
        .map(|file| (text(file, "path").to_owned(), text(file, "by").to_owned()))
        .collect();
    all.sort();
    all
}

fn id_of(view: &Value, path: &str) -> String {
    let files = view["files"].as_array().unwrap();
    let file = files.iter().find(|file| file["path"] == path).unwrap();
    text(file, "id").to_owned()
}

fn on_disk(root: &Path) -> usize {
    std::fs::read_dir(root.join("files")).unwrap().count()
}

async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    for _ in 0..200 {
        if done().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} never happened");
}

#[tokio::test]
async fn several_people_fill_a_room_at_the_same_time() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let kim = person(&admin, &stranger, "Kim").await;
    let (id, slug) = room(&admin, json!({ "message": "Bring everything" })).await;
    let live = {
        let (stranger, path) = (stranger.clone(), format!("/api/v1/rooms/{slug}/events"));
        tokio::spawn(async move { stranger.get(&path).await })
    };

    let (sea, hill, boat) = (noise(3 * MIB + 7, 1), noise(2 * MIB, 2), noise(50_000, 3));
    let (one, two, three): ([File; 2], [File; 2], [File; 1]) = (
        [("IMG_1.jpg", &sea), ("empty.txt", b"")],
        [("img_1.JPG", &hill), ("trip/map.pdf", b"map")],
        [("IMG_1.jpg", &boat)],
    );
    let (sam, robin, kim) = tokio::join!(
        add(&stranger, &slug, "Sam", &one),
        add(&stranger, &slug, "Kim", &two),
        add(&kim, &slug, "Somebody else", &three),
    );
    add(&admin, &slug, "", &[("plan.txt", b"plan")]).await;
    // News are bundled, so that many people in a room do not keep the server busy.
    tokio::time::sleep(Duration::from_millis(900)).await;
    let view = look(&stranger, &slug).await;
    let pair = |path: &str, name: &str| (path.to_owned(), name.to_owned());
    assert_eq!(
        list(&view),
        [
            pair("IMG_1.jpg", "Kim"),
            pair("IMG_1.jpg", "Sam"),
            pair("empty.txt", "Sam"),
            pair("img_1.JPG", "Kim"),
            pair("plan.txt", "Alex"),
            pair("trip/map.pdf", "Kim"),
        ]
    );
    assert_eq!(
        (text(&view, "title"), text(&view, "message"), text(&view, "owner")),
        ("Trip to the sea", "Bring everything", "Alex")
    );
    // The name of an account is real, the other one only says so.
    let real = |path: &str| {
        view["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == path)
            .unwrap()["account"]
            .clone()
    };
    assert_eq!((real("img_1.JPG"), real("plan.txt")), (json!(false), json!(true)));

    // Everybody loads everything, one by one and together.
    let door = |path: &str| format!("/room/{slug}/file/{}", id_of(&view, path));
    assert_eq!(stranger.get(&door("trip/map.pdf")).await.body, b"map");
    assert_eq!(robin.get(&door("img_1.JPG")).await.body, hill);
    assert!(
        stranger
            .get(&format!("/room/{slug}/view/{}", id_of(&view, "img_1.JPG")))
            .await
            .status
            == 200
    );
    let all = stranger.get(&format!("/room/{slug}/zip")).await;
    assert!(
        all.header("content-disposition")
            .unwrap()
            .contains("Trip to the sea.zip")
    );
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(all.body)).unwrap();
    let mut names: Vec<String> = zip.file_names().map(|name| name.unwrap().to_lowercase()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "empty.txt",
            "img_1 (2).jpg",
            "img_1 (3).jpg",
            "img_1.jpg",
            "plan.txt",
            "trip/map.pdf"
        ]
    );
    let mut sizes = 0;
    for i in 0..zip.len() {
        sizes += std::io::copy(&mut zip.by_index(i).unwrap(), &mut std::io::sink()).unwrap();
    }
    assert_eq!(sizes as i64, view["size"].as_i64().unwrap());

    // Each one sees their own files as such, and can delete only those.
    let mine = async |who: &Client| {
        let view = look(who, &slug).await;
        let files = view["files"].as_array().unwrap();
        files.iter().filter(|file| file["mine"] == true).count()
    };
    assert_eq!(
        (
            mine(&sam).await,
            mine(&robin).await,
            mine(&kim).await,
            mine(&stranger).await
        ),
        (2, 2, 1, 0)
    );
    let file = |path: &str| format!("/api/v1/rooms/{slug}/files/{}", id_of(&view, path));
    for (who, path) in [
        (&robin, "empty.txt"),
        (&stranger, "empty.txt"),
        (&kim, "img_1.JPG"),
        (&sam, "plan.txt"),
    ] {
        assert_eq!(who.send("DELETE", &file(path), b"").await.status, 403, "{path}");
    }
    sam.send("DELETE", &file("empty.txt"), b"").await.ok();
    assert_eq!(sam.send("DELETE", &file("empty.txt"), b"").await.status, 404);
    admin.send("DELETE", &file("img_1.JPG"), b"").await.ok();
    admin.send("DELETE", &file("trip/map.pdf"), b"").await.ok();
    assert_eq!(stranger.get(&door("img_1.JPG")).await.status, 404);
    assert_eq!(look(&stranger, &slug).await["files"].as_array().unwrap().len(), 3);
    // The last file takes its folder with it.
    until("the empty folder goes", async || {
        tidy::round(&server.app).await.unwrap();
        on_disk(root.path()) == 3
    })
    .await;

    tokio::time::sleep(Duration::from_millis(900)).await;
    reserve(&robin, &slug, "Robin", &[("half.bin", &boat)]).await.ok();
    tokio::time::sleep(Duration::from_millis(900)).await;
    admin.send("DELETE", &format!("/api/v1/rooms/{id}"), b"").await.ok();
    let seen = String::from_utf8(live.await.unwrap().body).unwrap();
    for word in [
        "Sam",
        "IMG_1.jpg",
        "plan.txt",
        "event: adding",
        "Robin",
        "event: over",
        "room_over",
    ] {
        assert!(seen.contains(word), "nobody heard about {word}: {seen}");
    }
    assert_eq!(stranger.get(&format!("/api/v1/rooms/{slug}")).await.code(), "room_over");
    until("the files go", async || {
        tidy::round(&server.app).await.unwrap();
        on_disk(root.path()) == 0
    })
    .await;
    stop(server).await;
}

#[tokio::test]
async fn a_room_with_a_password_has_no_other_door() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let kim = person(&admin, &stranger, "Kim").await;
    let (id, slug) = room(&admin, json!({ "password": "sand castle" })).await;
    let unlock = format!("/api/v1/rooms/{slug}/unlock");
    let wrong = stranger.post(&unlock, json!({ "password": "guess" })).await;
    assert_eq!(wrong.code(), "wrong_password");
    let answer = stranger.post(&unlock, json!({ "password": "sand castle" })).await;
    let guest = stranger.with("Cookie", &answer.cookie());
    let guest = add(&guest, &slug, "Sam", &[("a.png", b"picture"), ("b.txt", b"text")]).await;
    let view = look(&guest, &slug).await;
    let file = id_of(&view, "a.png");
    let (share, inner): (String, String) = sqlx::query_as("SELECT id, slug FROM shares WHERE room_id = ?")
        .bind(&id)
        .fetch_one(&server.app.db)
        .await
        .unwrap();

    for who in [&stranger, &kim] {
        assert_eq!(look(who, &slug).await, json!({ "status": "locked" }));
        for path in [
            format!("/room/{slug}/file/{file}"),
            format!("/room/{slug}/view/{file}"),
            format!("/room/{slug}/thumb/{file}"),
            format!("/room/{slug}/zip"),
            format!("/api/v1/rooms/{slug}/events"),
        ] {
            assert_eq!(who.get(&path).await.code(), "locked", "{path}");
        }
        assert_eq!(reserve(who, &slug, "Me", &[("x", b"x")]).await.code(), "locked");
        let path = format!("/api/v1/rooms/{slug}/files/{file}");
        assert_eq!(who.send("DELETE", &path, b"").await.code(), "locked");
    }
    // What lies inside is no link, for nobody.
    for who in [&stranger, &guest, &admin] {
        for path in [
            format!("/api/v1/shares/{inner}"),
            format!("/api/v1/shares/{inner}/events"),
            format!("/s/{inner}/file/{file}"),
            format!("/s/{inner}/view/{file}"),
            format!("/s/{inner}/thumb/{file}"),
            format!("/s/{inner}/zip"),
        ] {
            assert_eq!(who.get(&path).await.code(), "unknown_link", "{path}");
        }
        assert_eq!(who.get(&format!("/s/{inner}")).await.status, 404);
    }
    // A file of another room does not open with this one.
    let (_, other) = room(&admin, json!({})).await;
    assert_eq!(stranger.get(&format!("/room/{other}/file/{file}")).await.status, 404);

    // The owner cannot make a link out of it either, and it is not among the links.
    for (method, path, body) in [
        ("PATCH", format!("/api/v1/shares/{share}"), json!({ "title": "x" })),
        (
            "POST",
            format!("/api/v1/shares/{share}/files"),
            json!({ "files": [{ "path": "x", "size": 1 }] }),
        ),
        ("POST", format!("/api/v1/shares/{share}/copy"), json!({})),
        (
            "POST",
            "/api/v1/collections".into(),
            json!({ "title": "x", "links": [share] }),
        ),
    ] {
        assert_eq!(
            admin.json(method, &path, body).await.code(),
            "in_room",
            "{method} {path}"
        );
    }
    let details = admin.get(&format!("/api/v1/shares/{share}/details")).await.ok();
    assert!(details["url"].is_null(), "{details}");
    assert_eq!(admin.get("/api/v1/shares?all=true").await.ok()["shares"], json!([]));

    // Who was inside is outside again with a new password. The owner never needs it.
    assert_eq!(guest.get(&format!("/room/{slug}/file/{file}")).await.status, 200);
    let change = json!({ "password": "new one" });
    admin.json("PATCH", &format!("/api/v1/rooms/{id}"), change).await.ok();
    assert_eq!(guest.get(&format!("/room/{slug}/file/{file}")).await.code(), "locked");
    assert_eq!(look(&admin, &slug).await["files"].as_array().unwrap().len(), 2);
    let html = String::from_utf8(stranger.get(&format!("/room/{slug}")).await.body).unwrap();
    assert!(!html.contains("Trip to the sea"), "not even the title");

    // Others cannot touch the room.
    for who in [&kim, &guest] {
        let path = format!("/api/v1/rooms/{id}");
        let refused = who.json("PATCH", &path, json!({ "title": "mine" })).await.status;
        assert!(matches!(refused, 401 | 404));
        assert!(matches!(who.send("DELETE", &path, b"").await.status, 401 | 404));
    }
    assert_eq!(kim.get("/api/v1/rooms?all=true").await.status, 403);
    assert_eq!(kim.get("/api/v1/rooms").await.ok()["rooms"], json!([]));
    stop(server).await;
}

#[tokio::test]
async fn limits_count_for_the_whole_room() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let kim = person(&admin, &stranger, "Kim").await;
    let (id, slug) = room(&admin, json!({ "max_size": 1000, "adders": "users" })).await;
    let refused = reserve(&stranger, &slug, "Sam", &[("a", b"a")]).await;
    assert_eq!((refused.status, refused.code().as_str()), (401, "users_only"));
    assert_eq!(look(&stranger, &slug).await["may_add"], false);
    let path = format!("/api/v1/rooms/{id}");
    admin.json("PATCH", &path, json!({ "adders": "anyone" })).await.ok();
    let nameless = reserve(&stranger, &slug, "  ", &[("a", b"a")]).await;
    assert!(nameless.status == 422 && nameless.json()["error"]["message"].as_str().unwrap().contains("name"));

    // Ten people want 300 bytes each at the same moment. Three of them fit.
    let data = [7; 300];
    let mut all = tokio::task::JoinSet::new();
    for n in 0..10 {
        let (who, slug) = (stranger.clone(), slug.clone());
        all.spawn(async move {
            let name = format!("{n}.bin");
            reserve(&who, &slug, "Sam", &[(&name, &data)]).await
        });
    }
    let answers = all.join_all().await;
    let full = answers
        .iter()
        .filter(|one| one.status == 413 && one.code() == "room_full")
        .count();
    assert_eq!(full, 7);
    let first = answers.into_iter().find(|one| one.status == 201).unwrap().ok();
    let view = look(&kim, &slug).await;
    assert_eq!(
        (view["adding"].as_array().unwrap().len(), &view["left"]),
        (3, &json!(100))
    );
    assert_eq!(view["files"], json!([]), "nothing is there before it is complete");
    send(&stranger, &first, &[("", &data)]).await;
    // It counts for the owner of the room, whoever brought it.
    assert_eq!(admin.get("/api/v1/account").await.ok()["used"], 900);
    assert_eq!(kim.get("/api/v1/account").await.ok()["used"], 0);

    // The owner can stop what others are sending, and its place is free again.
    let id = text(&view["adding"][1], "id").to_owned();
    let other = if id == text(&first, "id") {
        text(&view["adding"][0], "id").to_owned()
    } else {
        id
    };
    let cancel = format!("/api/v1/shares/{other}");
    assert!(matches!(kim.send("DELETE", &cancel, b"").await.status, 403 | 404));
    admin.send("DELETE", &cancel, b"").await.ok();
    assert_eq!(look(&kim, &slug).await["left"], 400);

    // Whoever sent something learns nothing about the link behind it.
    let up = stranger.token(&first["upload_token"]);
    let own = up
        .get(&format!("/api/v1/shares/{}/details", text(&first, "id")))
        .await
        .ok();
    assert!(own["url"].is_null() && own["files"] == json!([]), "{own}");
    let same = json!({ "hash": blake3::hash(&data).to_hex().as_str() });
    let file = text(&first["files"][0], "id");
    assert_ne!(up.post(&format!("/api/v1/uploads/{file}/same"), same).await.status, 200);

    // Who may not upload makes no rooms.
    let mut settings = (*server.app.settings()).clone();
    settings.uploaders = serde_json::from_value(json!("admin")).unwrap();
    assert!(server.app.save_settings(settings).await.is_ok());
    assert_eq!(kim.post("/api/v1/rooms", json!({ "title": "x" })).await.status, 403);
    for wish in [
        json!({}),
        json!({ "title": " " }),
        json!({ "title": "x", "max_size": 0 }),
        json!({ "title": "x", "lifetime": 5 }),
    ] {
        assert_eq!(admin.post("/api/v1/rooms", wish).await.code(), "invalid");
    }
    stop(server).await;
}

#[tokio::test]
async fn the_end_of_a_room_is_the_end_of_its_files() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let kim = person(&admin, &stranger, "Kim").await;
    let (id, slug) = room(&admin, json!({ "lifetime": 3_600_000 })).await;
    let sam = add(&stranger, &slug, "Sam", &[("a.txt", b"a")]).await;
    let half = reserve(&stranger, &slug, "Robin", &[("b.txt", b"b")]).await.ok();
    let (_, forever) = room(&kim, json!({ "lifetime": null })).await;
    add(&stranger, &forever, "Sam", &[("c.txt", b"c")]).await;
    assert!(look(&sam, &forever).await["expires"].is_null());
    let end = async |time: i64| {
        sqlx::query("UPDATE rooms SET expires = ? WHERE id = ?")
            .bind(bf_core::now_ms() + time)
            .bind(&id)
            .execute(&server.app.db)
            .await
            .unwrap();
    };
    end(-1).await;
    // On time, even before somebody cleans up
    for path in [format!("/api/v1/rooms/{slug}"), format!("/room/{slug}/zip")] {
        assert_eq!(stranger.get(&path).await.code(), "room_over");
    }
    assert_eq!(
        reserve(&stranger, &slug, "Sam", &[("d", b"d")]).await.code(),
        "room_over"
    );
    assert_eq!(stranger.get(&format!("/room/{slug}")).await.status, 410);
    tidy::round(&server.app).await.unwrap();
    let up = stranger.token(&half["upload_token"]);
    assert!(matches!(
        up.part(text(&half["files"][0], "id"), 0, b"b").await.status,
        404 | 410
    ));
    until("its files go", async || {
        tidy::round(&server.app).await.unwrap();
        on_disk(root.path()) == 1
    })
    .await;
    assert_eq!(look(&stranger, &forever).await["files"].as_array().unwrap().len(), 1);

    // With an account, its rooms go too. What was in them never becomes a link.
    let users = admin.get("/api/v1/admin/users").await.ok();
    let kim = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|user| user["name"] == "Kim")
        .unwrap();
    admin
        .post("/api/v1/session/confirm", json!({ "password": PASSWORD }))
        .await
        .ok();
    let path = format!("/api/v1/admin/users/{}", text(kim, "id"));
    admin.send("DELETE", &path, b"").await.ok();
    assert_eq!(
        stranger.get(&format!("/api/v1/rooms/{forever}")).await.code(),
        "unknown_link"
    );
    until("nothing is left", async || {
        tidy::round(&server.app).await.unwrap();
        on_disk(root.path()) == 0
    })
    .await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM shares WHERE deleted IS NULL")
        .fetch_one(&server.app.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
    stop(server).await;
}

#[tokio::test]
async fn a_running_download_stops_when_the_room_closes() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let (id, slug) = room(&admin, json!({})).await;
    let large = noise(40 * MIB, 9);
    add(&stranger, &slug, "Sam", &[("large.bin", &large)]).await;
    let view = look(&stranger, &slug).await;
    let mut all = Vec::new();
    for path in [
        format!("/room/{slug}/zip"),
        format!("/room/{slug}/file/{}", id_of(&view, "large.bin")),
    ] {
        all.push(stranger.open("GET", &path, None).await);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    admin.send("DELETE", &format!("/api/v1/rooms/{id}"), b"").await.ok();
    for stream in all {
        let got = client::read(stream).await;
        assert!(
            got.status == 200 && got.body.len() < large.len(),
            "it went on to the end"
        );
    }
    stop(server).await;
}
