//! Who may open a link and when, its own look, collections, cleaning up, sign-ins and the nightly backup.

mod client;

use bf_server::backup;
use client::{Client, PASSWORD, config, ready, stop};
use serde_json::{Value, json};
use std::path::Path;

const HOUR: i64 = 3_600_000;
const PICTURE: &[u8] = &[0x89, b'P', b'N', b'G', 1, 2, 3];

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_else(|| panic!("no {name} in {value}"))
}

/// A link with one file that works already
async fn link(who: &Client, name: &str, content: &[u8], more: Value) -> Value {
    let mut wish = json!({ "files": [{ "path": name, "size": content.len() }] });
    wish.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let share = who.post("/api/v1/shares", wish).await.ok();
    who.part(text(&share["files"][0], "id"), 0, content).await.ok();
    let done = format!("/api/v1/shares/{}/complete", text(&share, "id"));
    let ready = who.post(&done, json!({})).await.ok();
    let mut share = share;
    share["expires"] = ready["expires"].clone();
    share
}

async fn person(admin: &Client, stranger: &Client, name: &str) -> Client {
    let new = json!({ "name": name, "password": PASSWORD });
    admin.post("/api/v1/admin/users", new.clone()).await.ok();
    stranger.signed_in(&stranger.post("/api/v1/session", new).await)
}

/// Every address that could give something away
fn doors(share: &Value) -> [String; 4] {
    let (slug, file) = (text(share, "slug"), text(&share["files"][0], "id"));
    [
        format!("/s/{slug}/file/{file}"),
        format!("/s/{slug}/zip"),
        format!("/s/{slug}/view/{file}"),
        format!("/api/v1/shares/{slug}/events"),
    ]
}

#[tokio::test]
async fn a_link_opens_at_its_time_and_not_before() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let opens = bf_core::now_ms() + HOUR;
    let wish = json!({ "title": "Surprise", "opens": opens, "lifetime": HOUR });
    let share = link(&admin, "party.txt", b"hello", wish).await;
    assert_eq!(share["expires"], opens + HOUR, "the time counts from the opening");

    let show = format!("/api/v1/shares/{}", text(&share, "slug"));
    let closed = stranger.get(&show).await.ok();
    assert_eq!(
        (text(&closed, "status"), text(&closed, "title")),
        ("closed", "Surprise")
    );
    let left = closed["opens_in"].as_i64().unwrap();
    assert!((HOUR - 60_000..=HOUR).contains(&left), "{left}");
    assert!(!closed.to_string().contains("party.txt"));
    for door in doors(&share) {
        assert_eq!(stranger.get(&door).await.code(), "not_open", "{door}");
    }
    let page = stranger.get(&format!("/s/{}", text(&share, "slug"))).await;
    let page = String::from_utf8(page.body).unwrap();
    assert!(!page.contains("party.txt") && !page.contains("1 file"));
    // The owner sees it, to check that everything is right.
    assert_eq!(text(&admin.get(&show).await.ok(), "status"), "ready");
    assert_eq!(admin.get(&doors(&share)[0]).await.body, b"hello");

    let change = format!("/api/v1/shares/{}", text(&share, "id"));
    admin.json("PATCH", &change, json!({ "opens": null })).await.ok();
    assert_eq!(stranger.get(&doors(&share)[0]).await.body, b"hello");
    // Later again, and the link still lasts longer than that.
    let later = bf_core::now_ms() + 5 * HOUR;
    let view = admin.json("PATCH", &change, json!({ "opens": later })).await.ok();
    assert_eq!(
        (&view["opens"], &view["expires"]),
        (&json!(later), &json!(later + HOUR))
    );
    assert_eq!(stranger.get(&doors(&share)[0]).await.status, 403);

    // A copy opens at the same time.
    let copy = admin.post(&format!("{change}/copy"), json!({})).await.ok();
    assert_eq!(copy["opens"], later);

    // The longest time of the server counts here too.
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    (settings["max_lifetime"], settings["default_lifetime"]) = (json!(HOUR), json!(HOUR));
    admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
    let refused = admin.json("PATCH", &change, json!({ "opens": later })).await;
    assert_eq!(refused.status, 422);
    stop(server).await;
}

#[tokio::test]
async fn a_link_for_some_people_stays_closed_for_all_others() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let sam = person(&admin, &stranger, "Sam").await;
    let kim = person(&admin, &stranger, "Kim").await;
    let wish = json!({ "title": "Secret trip", "audience": "users" });
    let share = link(&kim, "plan.txt", b"hello", wish).await;
    let show = format!("/api/v1/shares/{}", text(&share, "slug"));
    assert_eq!(stranger.get(&show).await.ok(), json!({ "status": "users_only" }));
    for door in doors(&share) {
        assert_eq!(stranger.get(&door).await.code(), "users_only", "{door}");
    }
    let page = stranger.get(&format!("/s/{}", text(&share, "slug"))).await;
    assert!(!String::from_utf8(page.body).unwrap().contains("Secret trip"));
    assert_eq!(sam.get(&doors(&share)[0]).await.body, b"hello");

    let change = format!("/api/v1/shares/{}", text(&share, "id"));
    let only = |names: Value| json!({ "audience": "some", "guests": names });
    let refused = kim.json("PATCH", &change, only(json!(["Nobody"]))).await;
    assert!(text(&refused.json()["error"], "message").contains("Nobody"));
    assert_eq!(kim.json("PATCH", &change, only(json!([]))).await.status, 422);
    assert_eq!(
        sam.get(&show).await.ok()["status"],
        "ready",
        "a refused change changes nothing"
    );
    // Alex is an admin, so they are not a test for this. Pat is.
    let pat = person(&admin, &stranger, "Pat").await;
    let view = kim.json("PATCH", &change, only(json!(["sam"]))).await.ok();
    assert_eq!(view["guests"], json!(["Sam"]));
    assert_eq!(sam.get(&doors(&share)[0]).await.body, b"hello");
    assert_eq!(pat.get(&show).await.ok(), json!({ "status": "not_for_you" }));
    for door in doors(&share) {
        assert_eq!(pat.get(&door).await.code(), "not_for_you", "{door}");
    }
    assert_eq!(kim.get(&doors(&share)[0]).await.body, b"hello", "the owner always can");
    // A key that may only upload does not read what is meant for its owner.
    let key = sam.post("/api/v1/account/keys", json!({ "name": "k", "scopes": ["upload"] }));
    let key = stranger.token(&key.await.ok()["key"]);
    assert_eq!(key.get(&doors(&share)[0]).await.status, 403);

    // Without an account, nobody can lock others out, and themselves too.
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    settings["uploaders"] = "anyone".into();
    admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
    let wish = json!({ "files": [{ "path": "a", "size": 1 }], "audience": "users" });
    assert_eq!(stranger.post("/api/v1/shares", wish).await.status, 401);
    stop(server).await;
}

#[tokio::test]
async fn a_link_has_a_look_of_its_own() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let sam = person(&admin, &stranger, "Sam").await;
    let wish = json!({ "password": "open", "opens": bf_core::now_ms() + HOUR });
    let share = link(&admin, "a.txt", b"hello", wish).await;
    let (id, slug) = (text(&share, "id"), text(&share, "slug"));
    let (change, picture) = (
        format!("/api/v1/shares/{id}"),
        format!("/api/v1/shares/{id}/background"),
    );
    assert_eq!(sam.send("PUT", &picture, PICTURE).await.status, 404);
    assert_eq!(admin.send("PUT", &picture, b"<svg/>").await.status, 422);
    let view = admin.send("PUT", &picture, PICTURE).await.ok();
    let address = text(&view["look"], "background").to_owned();
    assert_eq!(stranger.get(&address).await.code(), "locked");
    let unlock = format!("/api/v1/shares/{slug}/unlock");
    let visitor = stranger.signed_in(&stranger.post(&unlock, json!({ "password": "open" })).await);
    // It belongs to the page that counts down.
    assert_eq!(visitor.get(&address).await.body, PICTURE);
    assert_eq!(visitor.get(&doors(&share)[0]).await.code(), "not_open");

    let own = json!({ "accent": "custom", "accent_color": "#AA3300" });
    let view = admin.json("PATCH", &change, own).await.ok();
    assert_eq!(view["look"]["accent_color"], "#aa3300");
    let bad = json!({ "accent_color": "red\"><script>" });
    assert_eq!(admin.json("PATCH", &change, bad).await.status, 422);
    let copy = admin.post(&format!("{change}/copy"), json!({})).await.ok();
    let copied = root.path().join("data/looks").join(text(&copy, "id"));
    assert_eq!(std::fs::read(&copied).unwrap(), PICTURE);

    // The picture goes together with the link.
    admin
        .send("DELETE", &format!("/api/v1/shares/{}?now=true", text(&copy, "id")), b"")
        .await
        .ok();
    for _ in 0..100 {
        if !copied.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(!copied.exists());
    let view = admin.send("DELETE", &picture, b"").await.ok();
    assert!(view["look"]["background"].is_null());
    assert_eq!(visitor.get(&address).await.status, 404);
    stop(server).await;
}

#[tokio::test]
async fn a_collection_shows_links_and_keeps_their_secrets() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let sam = person(&admin, &stranger, "Sam").await;
    let open = link(&sam, "beach.jpg", b"hello", json!({})).await;
    let locked = link(
        &sam,
        "hidden name.txt",
        b"hello",
        json!({ "title": "Day two", "password": "open" }),
    )
    .await;
    let users = link(&sam, "hidden too.txt", b"hello", json!({ "audience": "users" })).await;
    let foreign = link(&admin, "c.txt", b"hello", json!({})).await;
    let ids = |list: &[&Value]| list.iter().map(|one| one["id"].clone()).collect::<Vec<_>>();

    let wish = json!({ "title": "Trip", "links": ids(&[&open, &foreign]) });
    assert_eq!(sam.post("/api/v1/collections", wish).await.status, 404);
    assert_eq!(
        sam.post("/api/v1/collections", json!({ "title": " " })).await.status,
        422
    );
    let wish = json!({ "title": "Trip", "links": ids(&[&locked, &open, &users]) });
    let made = sam.post("/api/v1/collections", wish).await.ok();
    let (id, slug) = (text(&made, "id"), text(&made, "url").rsplit('/').next().unwrap());

    let show = format!("/api/v1/collections/{slug}");
    let seen = stranger.get(&show).await.ok();
    let links = seen["links"].as_array().unwrap();
    assert_eq!(
        (text(&links[0], "title"), text(&links[0], "closed")),
        ("Day two", "locked")
    );
    assert_eq!((text(&links[1], "title"), &links[1]["files"]), ("beach.jpg", &json!(1)));
    assert_eq!(text(&links[2], "closed"), "users_only");
    assert!(!seen.to_string().contains("hidden"));
    assert_eq!(sam.get(&show).await.ok()["links"][2]["title"], "hidden too.txt");
    let page = stranger.get(&format!("/c/{slug}")).await;
    assert_eq!(page.status, 200);
    assert_eq!(stranger.get("/c/nothing").await.status, 404);

    // Another order, and one less. The link itself stays.
    let change = format!("/api/v1/collections/{id}");
    let kim = person(&admin, &stranger, "Kim").await;
    assert_eq!(kim.json("PATCH", &change, json!({ "title": "x" })).await.status, 404);
    assert_eq!(kim.get(&format!("{change}/details")).await.status, 404);
    // An admin can help, but not smuggle in links of others.
    let more = json!({ "links": ids(&[&open, &foreign]) });
    assert_eq!(admin.json("PATCH", &change, more).await.status, 404);
    let two = json!({ "links": ids(&[&open, &locked]) });
    let view = sam.json("PATCH", &change, two).await.ok();
    assert_eq!(view["links"].as_array().unwrap().len(), 2);
    assert_eq!(view["links"][0]["id"], open["id"]);

    sam.send("DELETE", &format!("/api/v1/shares/{}", text(&open, "id")), b"")
        .await
        .ok();
    assert_eq!(
        stranger.get(&show).await.ok()["links"].as_array().unwrap().len(),
        1,
        "a withdrawn link disappears"
    );
    sam.send("DELETE", &change, b"").await.ok();
    assert_eq!(stranger.get(&show).await.status, 404);
    let still = format!("/api/v1/shares/{}", text(&locked, "slug"));
    assert_eq!(stranger.get(&still).await.ok()["status"], "locked");
    stop(server).await;
}

#[tokio::test]
async fn cleaning_up_finds_what_takes_room() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let sam = person(&admin, &stranger, "Sam").await;
    let small = link(&admin, "small", b"1", json!({})).await;
    let large = link(&admin, "large", &[1; 5000], json!({})).await;
    let used = link(&admin, "used", &[1; 9000], json!({})).await;
    let foreign = link(&sam, "foreign", b"1", json!({})).await;
    assert_eq!(stranger.get(&doors(&used)[0]).await.status, 200);

    let sorted = async |by: &str| {
        let list = admin.get(&format!("/api/v1/shares?sort={by}")).await.ok();
        let names = list["shares"].as_array().unwrap().iter();
        names.map(|one| text(one, "first").to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(sorted("largest").await, ["used", "large", "small"]);
    assert_eq!(sorted("oldest").await, ["small", "large", "used"]);
    assert_eq!(sorted("unused").await, ["large", "small"]);

    let id = |one: &Value| one["id"].clone();
    let both = json!({ "ids": [id(&large), id(&small), "nothing"] });
    assert_eq!(
        sam.post("/api/v1/shares/withdraw", both.clone()).await.ok()["done"],
        0,
        "nobody withdraws the links of others"
    );
    assert_eq!(admin.post("/api/v1/shares/withdraw", both).await.ok()["done"], 2);
    assert_eq!(sorted("largest").await, ["used"]);
    // Everything can come back for a day.
    let back = format!("/api/v1/shares/{}/restore", text(&large, "id"));
    admin.post(&back, json!({})).await.ok();
    let gone = json!({ "ids": [id(&large)], "now": true });
    admin.post("/api/v1/shares/withdraw", gone).await.ok();
    assert_eq!(admin.post(&back, json!({})).await.status, 409);
    let theirs = format!("/api/v1/shares/{}", text(&foreign, "slug"));
    assert_eq!(stranger.get(&theirs).await.ok()["status"], "ready");
    stop(server).await;
}

#[tokio::test]
async fn people_see_their_browsers_and_sign_out_a_lost_one() {
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    person(&admin, &stranger, "Sam").await;
    let login = json!({ "name": "Sam", "password": PASSWORD });
    let phone = stranger.with("User-Agent", "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7) Safari/604.1");
    let phone = phone.signed_in(&phone.post("/api/v1/session", login.clone()).await);
    let laptop = stranger.with(
        "User-Agent",
        "Mozilla/5.0 (Windows NT 10.0) Gecko/20100101 Firefox/145.0",
    );
    let laptop = laptop.signed_in(&laptop.post("/api/v1/session", login).await);

    let list = laptop.get("/api/v1/account").await.ok()["sessions"].clone();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(
        (text(&list[0], "browser"), &list[0]["here"]),
        ("Firefox on Windows", &json!(true))
    );
    let lost = list
        .iter()
        .find(|one| one["browser"] == "Safari on iPhone")
        .expect("the phone");
    let end = |one: &Value| format!("/api/v1/account/sessions/{}", text(one, "id"));
    assert_eq!(admin.send("DELETE", &end(lost), b"").await.status, 404);
    assert_eq!(phone.get("/api/v1/account").await.status, 200);
    laptop.send("DELETE", &end(lost), b"").await.ok();
    assert_eq!(phone.get("/api/v1/account").await.status, 401);
    laptop.send("DELETE", "/api/v1/account/sessions", b"").await.ok();
    let left = laptop.get("/api/v1/account").await.ok()["sessions"].clone();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(admin.get("/api/v1/account").await.status, 200);
    stop(server).await;
}

fn backups(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn every_night_there_is_a_backup() {
    use jiff::ToSpan as _;
    let root = tempfile::tempdir().unwrap();
    let (server, stranger, admin) = ready(config(root.path())).await;
    let sam = person(&admin, &stranger, "Sam").await;
    let address = "/api/v1/admin/backup";
    let wish = |passphrase: Option<&str>| json!({ "place": "", "keep": 2, "passphrase": passphrase });
    assert_eq!(sam.json("PUT", address, wish(Some(PASSWORD))).await.status, 403);
    assert_eq!(admin.json("PUT", address, wish(None)).await.status, 422);
    assert_eq!(admin.json("PUT", address, wish(Some("short"))).await.status, 422);
    let view = admin.json("PUT", address, wish(Some(PASSWORD))).await.ok();
    assert!(view["plan"]["size"].as_i64().unwrap() > 10_000);
    let stored = admin.get(address).await;
    assert!(!String::from_utf8(stored.body).unwrap().contains("lock"));

    let folder = root.path().join("files/Bulkferry backups");
    assert_eq!(backups(&folder).len(), 1, "the first one comes at once");
    // Not made by the server, so it stays.
    std::fs::write(folder.join("bulkferry-old.backup"), b"mine").unwrap();
    let noon = jiff::Zoned::now().with().hour(12).build().unwrap();
    let tomorrow = noon.checked_add(1.day()).unwrap();
    backup::round(&server.app, &tomorrow).await.unwrap();
    let new = folder.join(&backups(&folder)[1]);
    std::fs::remove_file(&new).unwrap();
    backup::round(&server.app, &tomorrow.checked_add(11.hours()).unwrap())
        .await
        .unwrap();
    assert!(!new.exists(), "once a night is enough");
    for day in 2..=8 {
        backup::round(&server.app, &noon.checked_add(day.days()).unwrap())
            .await
            .unwrap();
    }
    let names = backups(&folder);
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.contains(&"bulkferry-old.backup".to_owned()));

    // It really opens, with the accounts in it.
    let last = std::fs::read(folder.join(&names[1])).unwrap();
    let other = tempfile::tempdir().unwrap();
    assert!(
        backup::prepare(other.path(), &last, "another passphrase")
            .await
            .is_err()
    );
    backup::prepare(other.path(), &last, PASSWORD).await.unwrap();

    // The disk is gone. Everybody hears about it, and it goes on by itself.
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, b"").unwrap();
    let night = noon.checked_add(9.days()).unwrap();
    backup::round(&server.app, &night).await.unwrap();
    bf_server::health::round(&server.app, night.timestamp().as_millisecond())
        .await
        .unwrap();
    let health = admin.get("/api/v1/admin/health").await.ok();
    // The disk of this computer may be almost full, which is another problem.
    let problems = health["problems"].as_array().unwrap();
    assert!(problems.iter().any(|problem| problem["kind"] == "backup"), "{health}");
    std::fs::remove_file(&folder).unwrap();
    backup::round(&server.app, &night.checked_add(30.minutes()).unwrap())
        .await
        .unwrap();
    assert!(!folder.exists(), "it waits an hour");
    backup::round(&server.app, &night.checked_add(61.minutes()).unwrap())
        .await
        .unwrap();
    assert_eq!(backups(&folder).len(), 1);
    let plan = admin.send("DELETE", address, b"").await.ok();
    assert!(plan["plan"].is_null());
    stop(server).await;
}
