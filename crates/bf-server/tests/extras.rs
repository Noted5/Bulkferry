//! Editing links, versions, requests, previews, cards and statistics.

mod client;

use client::{Client, config, noise, ready, stop};
use serde_json::{Value, json};
use std::time::Duration;

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_else(|| panic!("no {name} in {value}"))
}

async fn send(up: &Client, reserved: &Value, contents: &[&[u8]]) -> Value {
    for (file, content) in reserved["files"].as_array().unwrap().iter().zip(contents) {
        up.part(text(file, "id"), 0, content).await.ok();
    }
    up.post(&format!("/api/v1/shares/{}/complete", text(reserved, "id")), json!({}))
        .await
        .ok()
}

async fn share(who: &Client, files: &[(&str, &[u8])], more: Value) -> Value {
    let list: Vec<Value> = files
        .iter()
        .map(|(path, content)| json!({ "path": path, "size": content.len() }))
        .collect();
    let mut body = json!({ "files": list });
    body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let reserved = who.post("/api/v1/shares", body).await.ok();
    let contents: Vec<&[u8]> = files.iter().map(|(_, content)| *content).collect();
    send(who, &reserved, &contents).await;
    reserved
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|file| text(file, "path")).collect()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n and so on";

#[tokio::test]
async fn a_link_can_be_edited_and_old_versions_come_back() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let old = share(&admin, &[("plan.txt", b"one"), ("photo.jpg", b"picture")], json!({})).await;
    let own = format!("/api/v1/shares/{}", text(&old, "id"));
    let public = format!("/api/v1/shares/{}", text(&old, "slug"));
    let first = text(&old["files"][0], "id").to_owned();

    // The link works as before until the new files are complete.
    let wish = json!({ "files": [{ "path": "plan.txt", "size": 5 }, { "path": "new.txt", "size": 3 }] });
    assert_eq!(stranger.post(&format!("{own}/files"), wish.clone()).await.status, 401);
    let added = admin.post(&format!("{own}/files"), wish).await.ok();
    assert_eq!(
        names(&stranger.get(&public).await.ok()["files"]),
        ["plan.txt", "photo.jpg"]
    );
    assert_eq!(
        admin.get(&format!("{own}/details")).await.ok()["adding"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let up = stranger.token(&added["upload_token"]);
    assert_eq!(
        up.part(&first, 0, b"xxx").await.code(),
        "over",
        "finished files cannot change"
    );
    let view = send(&up, &added, &[b"three", b"abc"]).await;
    assert_eq!(
        names(&stranger.get(&public).await.ok()["files"]),
        ["photo.jpg", "plan.txt", "new.txt"]
    );
    assert_eq!(
        (names(&view["old"]), &view["old"][0]["size"]),
        (vec!["plan.txt"], &json!(3))
    );
    assert_eq!(
        stranger
            .get(&format!("/s/{}/file/{first}", text(&old, "slug")))
            .await
            .status,
        404
    );
    let used = |account: Value| account["used"].as_i64().unwrap();
    assert_eq!(
        used(admin.get("/api/v1/account").await.ok()),
        3 + 7 + 5 + 3,
        "old versions count"
    );

    let view = admin
        .post(&format!("{own}/files/{first}/restore"), json!({}))
        .await
        .ok();
    assert_eq!(
        (names(&view["files"]), &view["old"][0]["size"]),
        (vec!["plan.txt", "photo.jpg", "new.txt"], &json!(5))
    );
    assert_eq!(
        stranger
            .get(&format!("/s/{}/file/{first}", text(&old, "slug")))
            .await
            .body,
        b"one"
    );
    let newer = text(&view["old"][0], "id").to_owned();
    let path = root.path().join("files").join(text(&old, "id")).join(&newer);
    assert!(path.exists());
    admin.send("DELETE", &format!("{own}/files/{newer}"), b"").await.ok();
    assert!(!path.exists(), "an old version can be deleted for good");
    assert_eq!(used(admin.get("/api/v1/account").await.ok()), 3 + 7 + 3);

    for file in ["photo.jpg", "new.txt"] {
        let view = admin.get(&format!("{own}/details")).await.ok();
        let found = view["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|one| one["path"] == file)
            .unwrap();
        admin
            .send("DELETE", &format!("{own}/files/{}", text(found, "id")), b"")
            .await
            .ok();
    }
    assert_eq!(
        admin.send("DELETE", &format!("{own}/files/{first}"), b"").await.code(),
        "last_file"
    );

    // After some days, old versions go by themselves.
    sqlx::query("UPDATE files SET replaced = 1 WHERE path = 'photo.jpg'")
        .execute(&server.app.db)
        .await
        .unwrap();
    server.app.tidy.notify_one();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        names(&admin.get(&format!("{own}/details")).await.ok()["old"]),
        ["new.txt"]
    );

    let change = json!({ "title": "Better", "message": "Hello", "as_zip": true });
    let view = admin.json("PATCH", &own, change).await.ok();
    assert_eq!(
        (text(&view, "title"), text(&view, "message"), &view["as_zip"]),
        ("Better", "Hello", &json!(true))
    );
    stop(server).await;
}

#[tokio::test]
async fn withdrawing_can_be_undone_and_copies_live_on_their_own() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let data = noise(300_000, 1);
    let old = share(
        &admin,
        &[("a.bin", &data)],
        json!({ "title": "Trip", "password": "open sesame" }),
    )
    .await;
    let (own, link) = (
        format!("/api/v1/shares/{}", text(&old, "id")),
        format!("/s/{}/zip", text(&old, "slug")),
    );
    let copy = admin.post(&format!("{own}/copy"), json!({})).await.ok();
    assert_eq!((text(&copy, "title"), &copy["password"]), ("Trip", &json!(true)));
    assert_ne!(text(&copy, "url"), text(&old, "url"));

    admin.send("DELETE", &own, b"").await.ok();
    assert_eq!(stranger.get(&link).await.code(), "revoked");
    tokio::time::sleep(Duration::from_millis(400)).await;
    let list = admin.get("/api/v1/shares").await.ok();
    let gone = list["shares"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["id"] == old["id"])
        .unwrap();
    assert!(gone["status"] == "revoked" && gone["purge"].is_i64());
    admin.post(&format!("{own}/restore"), json!({})).await.ok();
    assert_eq!(
        stranger.get(&link).await.code(),
        "locked",
        "it is back, with its password"
    );
    let unlock = json!({ "password": "open sesame" });
    let answer = stranger
        .post(&format!("/api/v1/shares/{}/unlock", text(&old, "slug")), unlock.clone())
        .await;
    assert!(
        stranger.with("Cookie", &answer.cookie()).get(&link).await.body.len() > data.len(),
        "downloads work again"
    );

    // For good. The copy does not care.
    admin.send("DELETE", &own, b"").await.ok();
    admin.send("DELETE", &format!("{own}?now=true"), b"").await.ok();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!root.path().join("files").join(text(&old, "id")).exists());
    assert_eq!(admin.post(&format!("{own}/restore"), json!({})).await.code(), "over");
    let slug = text(&copy, "url").rsplit('/').next().unwrap().to_owned();
    let answer = stranger.post(&format!("/api/v1/shares/{slug}/unlock"), unlock).await;
    let file = text(&copy["files"][0], "id");
    assert!(
        stranger
            .with("Cookie", &answer.cookie())
            .get(&format!("/s/{slug}/file/{file}"))
            .await
            .body
            == data
    );

    // A day later, a withdrawn link goes by itself.
    let own = format!("/api/v1/shares/{}", text(&copy, "id"));
    admin.send("DELETE", &own, b"").await.ok();
    sqlx::query("UPDATE shares SET purge = 1 WHERE purge IS NOT NULL")
        .execute(&server.app.db)
        .await
        .unwrap();
    server.app.tidy.notify_one();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!root.path().join("files").join(text(&copy, "id")).exists());
    stop(server).await;
}

#[tokio::test]
async fn others_send_files_and_see_nothing() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    share(&admin, &[("private.txt", b"secret")], json!({})).await;
    assert_eq!(
        admin.post("/api/v1/requests", json!({ "title": " " })).await.code(),
        "invalid"
    );
    let wish = json!({ "title": "Photos of the party", "password": "cake", "max_size": 10, "max_uploads": 2, "keep": 3_600_000 });
    let request = admin.post("/api/v1/requests", wish).await.ok();
    let slug = text(&request, "url").rsplit('/').next().unwrap().to_owned();
    let path = format!("/api/v1/requests/{slug}");
    assert_eq!(stranger.get(&path).await.ok(), json!({ "status": "locked" }));
    let files = |size: usize| json!({ "files": [{ "path": "a.jpg", "size": size }], "sender": "Kim" });
    assert_eq!(
        stranger.post(&format!("{path}/shares"), files(5)).await.code(),
        "locked"
    );
    let unlocked = stranger
        .post(&format!("{path}/unlock"), json!({ "password": "cake" }))
        .await;
    let guest = stranger.with("Cookie", &unlocked.cookie());
    let view = guest.get(&path).await.ok();
    assert_eq!(
        (text(&view, "owner"), text(&view, "title"), &view["max_size"]),
        ("Alex", "Photos of the party", &json!(10))
    );

    assert_eq!(
        guest.post(&format!("{path}/shares"), files(11)).await.code(),
        "too_large"
    );
    let sent = guest.post(&format!("{path}/shares"), files(5)).await.ok();
    assert!(sent["url"].is_null() && sent["slug"].is_null(), "senders get no link");
    let up = guest.token(&sent["upload_token"]);
    let done = send(&up, &sent, &[b"hello"]).await;
    assert!(done["url"].is_null(), "{done}");
    let listed = admin.get("/api/v1/shares").await.ok();
    let got = &listed["shares"][0];
    assert_eq!(
        (text(got, "title"), text(got, "sender"), &got["received_files"]),
        ("Photos of the party", "Kim", &json!(true))
    );
    let kept = got["expires"].as_i64().unwrap() - got["created"].as_i64().unwrap();
    assert!((3_600_000..3_660_000).contains(&kept));
    assert_eq!(
        stranger
            .get(&format!("/s/{}/zip", text(got, "url").rsplit('/').next().unwrap()))
            .await
            .status,
        200
    );

    // A cancelled upload gives its place back.
    let second = guest.post(&format!("{path}/shares"), files(5)).await.ok();
    assert_eq!(
        guest.post(&format!("{path}/shares"), files(5)).await.code(),
        "request_full"
    );
    let cancel = format!("/api/v1/shares/{}", text(&second, "id"));
    guest
        .token(&second["upload_token"])
        .send("DELETE", &cancel, b"")
        .await
        .ok();
    guest.post(&format!("{path}/shares"), files(5)).await.ok();

    assert_eq!(admin.get("/api/v1/requests").await.ok()["requests"][0]["uploads"], 2);
    admin
        .send("DELETE", &format!("/api/v1/requests/{}", text(&request, "id")), b"")
        .await
        .ok();
    assert_eq!(guest.get(&path).await.code(), "request_over");
    assert_eq!(guest.get(&format!("/r/{slug}")).await.status, 410);
    stop(server).await;
}

#[tokio::test]
async fn previews_can_do_nothing_and_cards_keep_secrets() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let evil = b"<script>alert(1)</script>";
    let files = json!({ "files": [{ "path": "evil.html", "size": evil.len() }, { "path": "photo.JPG", "size": 5 }, { "path": "x.exe", "size": 1 }],
        "title": "\"><script>alert(2)</script>" });
    let reserved = admin.post("/api/v1/shares", files).await.ok();
    let (slug, photo) = (text(&reserved, "slug"), text(&reserved["files"][1], "id"));
    assert_eq!(
        admin
            .send("PUT", &format!("/api/v1/uploads/{photo}/thumb"), b"<svg>")
            .await
            .code(),
        "invalid"
    );
    assert_eq!(
        stranger
            .send("PUT", &format!("/api/v1/uploads/{photo}/thumb"), PNG)
            .await
            .status,
        401
    );
    admin
        .send("PUT", &format!("/api/v1/uploads/{photo}/thumb"), PNG)
        .await
        .ok();
    send(&admin, &reserved, &[evil, b"photo", b"x"]).await;
    let view = stranger.get(&format!("/api/v1/shares/{slug}")).await.ok();
    let kinds: Vec<&Value> = view["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| &file["view"])
        .collect();
    assert_eq!(kinds, [&json!("text"), &json!("image"), &Value::Null]);

    let page = stranger
        .get(&format!("/s/{slug}/view/{}", text(&reserved["files"][0], "id")))
        .await;
    assert_eq!(
        (page.header("content-type"), page.header("x-content-type-options")),
        (Some("text/plain; charset=utf-8"), Some("nosniff"))
    );
    assert!(
        page.header("content-security-policy")
            .unwrap()
            .starts_with("default-src 'none'")
    );
    let picture = stranger
        .with("Range", "bytes=1-2")
        .get(&format!("/s/{slug}/view/{photo}"))
        .await;
    assert_eq!(
        (picture.status, picture.header("content-type"), &picture.body[..]),
        (206, Some("image/jpeg"), &b"ho"[..])
    );
    assert_eq!(
        stranger
            .get(&format!("/s/{slug}/view/{}", text(&reserved["files"][2], "id")))
            .await
            .status,
        404
    );
    assert_eq!(stranger.get(&format!("/s/{slug}/thumb/{photo}")).await.body, PNG);
    assert_eq!(
        admin
            .get(&format!("/api/v1/shares/{}/details", text(&reserved, "id")))
            .await
            .ok()["downloads"],
        0
    );

    // Only if the website is built in. The checks on GitHub for Rust alone run without it.
    let html = String::from_utf8(stranger.get(&format!("/s/{slug}")).await.body).unwrap();
    if html.contains("<html") {
        assert!(!html.contains("<script>alert(2)"));
        assert!(
            html.contains("&quot;&gt;&lt;script&gt;alert(2)&lt;/script&gt;")
                && html.contains(&format!("/s/{slug}/thumb/{photo}"))
        );
        let own = format!("/api/v1/shares/{}", text(&reserved, "id"));
        for hide in [
            json!({ "card": false, "title": "Holiday" }),
            json!({ "card": true, "password": "open sesame" }),
        ] {
            admin.json("PATCH", &own, hide).await.ok();
            let html = String::from_utf8(stranger.get(&format!("/s/{slug}")).await.body).unwrap();
            assert!(
                html.contains("Shared files") && !html.contains("Holiday") && !html.contains("thumb"),
                "{html}"
            );
        }
        assert_eq!(stranger.get(&format!("/s/{slug}/thumb/{photo}")).await.code(), "locked");
    }
    stop(server).await;
}

#[tokio::test]
async fn statistics_legal_texts_and_backgrounds() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("data")).unwrap();
    std::fs::write(root.path().join("data/background"), PNG).unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let first = share(&admin, &[("a.txt", b"same"), ("b.txt", b"other")], json!({})).await;
    share(&admin, &[("c.txt", b"same")], json!({})).await;
    admin
        .post(&format!("/api/v1/shares/{}/copy", text(&first, "id")), json!({}))
        .await
        .ok();
    stranger.get(&format!("/s/{}/zip", text(&first, "slug"))).await;
    let stats = admin.get("/api/v1/admin/statistics").await.ok();
    let day = &stats["days"][0];
    assert_eq!(
        (&day["uploads"], &day["received"], &day["downloads"], &day["stored"]),
        (&json!(2), &json!(13), &json!(1), &json!(22))
    );
    let doubles = stats["doubles"].as_array().unwrap();
    assert_eq!(doubles.len(), 1, "copies of a link do not count: {stats}");
    assert_eq!((text(&doubles[0], "path"), &doubles[0]["copies"]), ("a.txt", &json!(2)));

    let state = stranger.get("/api/v1/session").await.ok();
    assert_eq!(
        (state["backgrounds"].as_array().unwrap().len(), &state["imprint"]),
        (1, &json!(false))
    );
    let added = admin.send("POST", "/api/v1/look/backgrounds", PNG).await.ok();
    assert_eq!(
        stranger
            .get(&format!("/api/v1/look/backgrounds/{}", text(&added, "id")))
            .await
            .body,
        PNG
    );
    assert_eq!(
        stranger.get("/api/v1/look/backgrounds/..%2Fserver.key").await.status,
        404
    );
    admin
        .json(
            "PUT",
            "/api/v1/admin/settings",
            json!({ "imprint": " Alex, Example Street 1 ", "slideshow": 20 }),
        )
        .await
        .ok();
    assert_eq!(
        stranger.get("/api/v1/legal").await.ok(),
        json!({ "imprint": "Alex, Example Street 1", "privacy": "" })
    );
    assert_eq!(
        admin
            .json("PUT", "/api/v1/admin/settings", json!({ "slideshow": 1 }))
            .await
            .code(),
        "invalid"
    );
    stop(server).await;
}

#[tokio::test]
async fn every_type_can_have_a_folder_and_a_disk_of_its_own() {
    let root = tempfile::tempdir().unwrap();
    let second = root.path().join("second disk");
    let mut settings = config(root.path());
    settings
        .places
        .push(serde_json::from_value(json!({ "id": "2", "path": second, "name": "/mnt/large" })).unwrap());
    let (server, stranger, admin) = ready(settings.clone()).await;
    let before = share(&admin, &[("old.mp4", b"old film")], json!({})).await;
    let mut wish = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    let save = async |wish: &Value| admin.json("PUT", "/api/v1/admin/settings", wish.clone()).await;
    for bad in [
        json!({ "place": "3", "folder": "" }),
        json!({ "place": "2", "folder": "../../data" }),
    ] {
        wish["folders"]["usual"] = bad;
        assert_eq!(save(&wish).await.code(), "invalid");
    }
    wish["folders"] = json!({ "usual": { "place": "", "folder": "All" }, "types": { "video": { "place": "2", "folder": "Films/New" } } });
    save(&wish).await.ok();

    let mixed = share(
        &admin,
        &[("film.MP4", b"a film"), ("note.txt", b"a note")],
        json!({ "title": "Mixed" }),
    )
    .await;
    let id = text(&mixed, "id");
    let (film, note) = (text(&mixed["files"][0], "id"), text(&mixed["files"][1], "id"));
    let film_at = second.join("Films/New").join(id).join(film);
    let note_at = root.path().join("files/All").join(id).join(note);
    assert_eq!(std::fs::read(&film_at).unwrap(), b"a film");
    assert_eq!(std::fs::read(&note_at).unwrap(), b"a note");
    let slug = text(&mixed, "slug");
    assert_eq!(stranger.get(&format!("/s/{slug}/file/{film}")).await.body, b"a film");
    let zip = stranger.get(&format!("/s/{slug}/zip")).await;
    assert_eq!(zip::ZipArchive::new(std::io::Cursor::new(zip.body)).unwrap().len(), 2);
    let storage = admin.get("/api/v1/admin/storage").await.ok();
    assert_eq!(
        (&storage["places"][1]["name"], &storage["stored"]["2"]),
        (&json!("/mnt/large"), &json!(6))
    );

    // What was there before stays where it is.
    let old = format!("/s/{}/file/{}", text(&before, "slug"), text(&before["files"][0], "id"));
    assert_eq!(stranger.get(&old).await.body, b"old film");
    // A copy lies on the same disk, and deleting takes away everything.
    let copy = admin.post(&format!("/api/v1/shares/{id}/copy"), json!({})).await.ok();
    let copied = second.join("Films/New").join(text(&copy, "id"));
    assert!(copied.is_dir());
    for link in [id, text(&copy, "id")] {
        admin
            .send("DELETE", &format!("/api/v1/shares/{link}?now=true"), b"")
            .await
            .ok();
    }
    for _ in 0..100 {
        if !copied.exists() && !film_at.exists() && !note_at.parent().unwrap().exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!copied.exists() && !film_at.exists() && !note_at.parent().unwrap().exists());

    // Without the disk, the rest goes on, new films go to the first one, and nothing is forgotten.
    let last = share(&admin, &[("last.mp4", b"last"), ("b.txt", b"b")], json!({})).await;
    stop(server).await;
    settings.places.pop();
    let server = bf_server::Server::start(settings).await.unwrap();
    let (stranger, admin) = (
        Client {
            address: server.address,
            ..stranger
        },
        {
            let new = Client::new(server.address);
            new.signed_in(
                &new.post(
                    "/api/v1/session",
                    json!({ "name": "Alex", "password": client::PASSWORD }),
                )
                .await,
            )
        },
    );
    let file = |n: usize| format!("/s/{}/file/{}", text(&last, "slug"), text(&last["files"][n], "id"));
    assert_eq!(stranger.get(&file(0)).await.code(), "folder_missing");
    assert_eq!(stranger.get(&file(1)).await.body, b"b", "the other disk still works");
    let new = share(&admin, &[("new.mp4", b"new")], json!({})).await;
    assert!(root.path().join("files").join(text(&new, "id")).is_dir());
    bf_server::health::round(&server.app, bf_core::now_ms()).await.unwrap();
    let health = admin.get("/api/v1/admin/health").await.ok();
    assert!(
        health["problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|problem| problem["kind"] == "folder")
    );
    stop(server).await;
}

#[tokio::test]
async fn admins_manage_users() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let users = "/api/v1/admin/users";
    let wish = json!({ "name": "Sam", "password": "correct horse battery", "limits": { "storage_limit": 1000 } });
    assert_eq!(stranger.post(users, wish.clone()).await.status, 401);
    let id = text(&admin.post(users, wish.clone()).await.ok(), "id").to_owned();
    assert_eq!(admin.post(users, wish).await.code(), "name_taken");
    let login = json!({ "name": "Sam", "password": "correct horse battery" });
    let sam = stranger.signed_in(&stranger.post("/api/v1/session", login).await);
    // Letters outside of English, typed as they were chosen
    let other = json!({ "name": "Ärin", "password": "correct horse battery" });
    admin.post(users, other.clone()).await.ok();
    stranger.post("/api/v1/session", other).await.ok();
    assert_eq!(sam.get(users).await.status, 403);
    share(&sam, &[("a.txt", b"abc")], json!({})).await;
    let list = admin.get(users).await.ok();
    let of = |list: &Value| {
        list["users"]
            .as_array()
            .unwrap()
            .iter()
            .find(|user| user["id"] == *id)
            .unwrap()
            .clone()
    };
    let one = of(&list);
    assert_eq!(
        (&one["sessions"], &one["used"], &one["password"]),
        (&json!(1), &json!(3), &json!(true))
    );
    assert!(one["seen"].is_i64());
    share(&admin, &[("mine.txt", b"abc")], json!({})).await;
    let links = admin.get(&format!("/api/v1/shares?all=true&owner={id}")).await.ok();
    assert_eq!(links["shares"].as_array().unwrap().len(), 1);
    assert_eq!(
        sam.get(&format!("/api/v1/shares?all=true&owner={id}")).await.status,
        403
    );

    let path = format!("{users}/{id}");
    assert_eq!(
        admin.json("PATCH", &path, json!({ "name": "ALEX" })).await.code(),
        "name_taken"
    );
    admin.json("PATCH", &path, json!({ "name": "Samuel" })).await.ok();
    assert_eq!(sam.get("/api/v1/session").await.ok()["user"]["name"], "Samuel");
    admin.send("DELETE", &format!("{path}/sessions"), b"").await.ok();
    assert_eq!(sam.get("/api/v1/account").await.status, 401);
    stop(server).await;
}

#[tokio::test]
async fn two_additions_together_cannot_pass_the_limit() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let old = share(&admin, &[("a.txt", b"four")], json!({})).await;
    let own = format!("/api/v1/shares/{}", text(&old, "id"));
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].take();
    settings["max_share_size"] = json!(10);
    admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
    // Each of them fits on its own.
    let mut added = Vec::new();
    for name in ["b.txt", "c.txt"] {
        let wish = json!({ "files": [{ "path": name, "size": 5 }] });
        added.push(admin.post(&format!("{own}/files"), wish).await.ok());
    }
    let complete = format!("{own}/complete");
    admin.part(text(&added[0]["files"][0], "id"), 0, b"first").await.ok();
    admin.post(&complete, json!({})).await.ok();
    admin.part(text(&added[1]["files"][0], "id"), 0, b"other").await.ok();
    assert_eq!(admin.post(&complete, json!({})).await.code(), "too_large");
    let public = format!("/api/v1/shares/{}", text(&old, "slug"));
    assert_eq!(names(&stranger.get(&public).await.ok()["files"]), ["a.txt", "b.txt"]);
    stop(server).await;
}
