//! Links that the server cannot read.

mod client;

use client::{Client, config, ready, stop};
use serde_json::{Value, json};

fn wish(more: Value) -> Value {
    let mut body = json!({ "files": [{ "path": "1", "size": 40 }, { "path": "2", "size": 0 }], "sealed": "bm90aGluZyByZWFkYWJsZQ" });
    body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    body
}

async fn change(admin: &Client, more: Value) {
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    settings
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
}

#[tokio::test]
async fn only_what_nobody_can_read_comes_in() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let shares = "/api/v1/shares";
    for wrong in [
        json!({ "files": [{ "path": "diary.txt", "size": 40 }] }),
        json!({ "files": [{ "path": "2", "size": 40 }] }),
        json!({ "title": "My diary" }),
        json!({ "message": "Do not read" }),
        json!({ "sealed": "" }),
        json!({ "sealed": "{\"path\": \"diary.txt\"}" }),
    ] {
        assert_eq!(
            admin.post(shares, wish(wrong.clone())).await.code(),
            "invalid",
            "{wrong}"
        );
    }
    // Files for a request or a computer have no link that could hold the key.
    let request = admin.post("/api/v1/requests", json!({ "title": "Send" })).await.ok();
    let slug = request["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let path = format!("/api/v1/requests/{slug}/shares");
    assert_eq!(stranger.post(&path, wish(json!({}))).await.code(), "invalid");

    // An admin can switch it off, and a rule for types does the same.
    assert_eq!(admin.get("/api/v1/session").await.ok()["encrypted"], true);
    for (more, back) in [
        (json!({ "encrypted": false }), json!({ "encrypted": true })),
        (
            json!({ "type_rule": "except", "types": ["exe"] }),
            json!({ "type_rule": "all" }),
        ),
    ] {
        change(&admin, more.clone()).await;
        assert_eq!(admin.get("/api/v1/session").await.ok()["encrypted"], false, "{more}");
        assert_eq!(
            admin.post(shares, wish(json!({}))).await.code(),
            "no_encryption",
            "{more}"
        );
        change(&admin, back).await;
    }
    change(&admin, json!({ "public_url": "https://share.example.com" })).await;
    let made = admin.post(shares, wish(json!({}))).await.ok();
    assert!(
        made["url"]
            .as_str()
            .unwrap()
            .starts_with("https://share.example.com/s/")
    );
    stop(server).await;

    // Without https, no browser could decrypt it.
    let root = tempfile::tempdir().unwrap();
    let mut plain = config(root.path());
    plain.public_url = Some("http://192.168.1.10:8080".into());
    let (server, _, admin) = ready(plain).await;
    assert_eq!(admin.get("/api/v1/session").await.ok()["encrypted"], false);
    assert_eq!(admin.post(shares, wish(json!({}))).await.code(), "no_encryption");
    stop(server).await;
}

#[tokio::test]
async fn the_server_does_only_what_works_without_the_key() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let made = admin
        .post("/api/v1/shares", wish(json!({ "password": "open it", "as_zip": true })))
        .await
        .ok();
    let (id, slug) = (made["id"].as_str().unwrap(), made["slug"].as_str().unwrap());
    let own = format!("/api/v1/shares/{id}");
    let file = made["files"][0]["id"].as_str().unwrap();
    // Whoever uploads can go on after a reload.
    let up = stranger.token(&made["upload_token"]);
    assert_eq!(
        up.get(&format!("{own}/sealed")).await.ok()["sealed"],
        "bm90aGluZyByZWFkYWJsZQ"
    );
    assert_eq!(stranger.get(&format!("{own}/sealed")).await.status, 401);
    let picture = b"\x89PNG and so on";
    let thumb = format!("/api/v1/uploads/{file}/thumb");
    assert_eq!(up.send("PUT", &thumb, picture).await.code(), "encrypted");
    up.part(file, 0, &[9; 40]).await.ok();
    up.post(&format!("{own}/complete"), json!({})).await.ok();

    // The names are as protected as the files.
    let names = format!("/api/v1/shares/{slug}/sealed");
    assert_eq!(stranger.get(&names).await.status, 401);
    let unlock = json!({ "password": "open it" });
    let answer = stranger.post(&format!("/api/v1/shares/{slug}/unlock"), unlock).await;
    let visitor = stranger.signed_in(&answer);
    assert_eq!(visitor.get(&names).await.ok()["sealed"], "bm90aGluZyByZWFkYWJsZQ");
    let view = visitor.get(&format!("/api/v1/shares/{slug}")).await.ok();
    assert_eq!(
        (&view["encrypted"], &view["files"][0]["path"]),
        (&json!(true), &json!("1"))
    );
    assert!(view.get("zip_size").is_none());
    // The browser makes the zip, out of the single files.
    let path = format!("/s/{slug}/file/{file}");
    assert_eq!(visitor.get(&path).await.body, [9; 40]);
    assert_eq!(visitor.get(&format!("{path}?quiet=true")).await.body, [9; 40]);
    assert_eq!(visitor.get(&format!("/s/{slug}/zip")).await.code(), "encrypted");
    let list = admin.get("/api/v1/shares").await.ok();
    let one = &list["shares"][0];
    assert_eq!(
        (&one["encrypted"], &one["first"], &one["downloads"]),
        (&json!(true), &Value::Null, &json!(1))
    );

    // Everything that would need the key, or a name
    let more = json!({ "files": [{ "path": "new.txt", "size": 1 }] });
    assert_eq!(admin.post(&format!("{own}/files"), more).await.code(), "encrypted");
    let title = admin.json("PATCH", &own, json!({ "title": "Diary" })).await;
    assert_eq!(title.code(), "encrypted");
    let held = json!({ "title": "All", "links": [id] });
    assert_eq!(admin.post("/api/v1/collections", held).await.code(), "encrypted");
    admin.json("PATCH", &own, json!({ "lifetime": 3_600_000 })).await.ok();

    // A copy opens with the same key. When the files are gone, so are their names.
    let copy = admin.post(&format!("{own}/copy"), json!({})).await.ok();
    let copied = format!("/api/v1/shares/{}/sealed", copy["id"].as_str().unwrap());
    assert_eq!(admin.get(&copied).await.ok()["sealed"], "bm90aGluZyByZWFkYWJsZQ");
    admin.send("DELETE", &format!("{own}?now=true"), b"").await.ok();
    bs_server::tidy::round(&server.app).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sealed")
        .fetch_one(&server.app.db)
        .await
        .unwrap();
    assert_eq!(left, 1);
    stop(server).await;
}
