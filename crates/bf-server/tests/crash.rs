//! The program is killed in the middle of an upload, as by a power failure of the container.

mod client;

use client::{Client, MIB, PASSWORD, noise};
use serde_json::json;
use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use tokio::io::AsyncWriteExt as _;

/// Starts the real program. Returns the setup code as well, if it printed one.
fn start(folder: &Path) -> (Child, Client, Option<String>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bulkferry-server"))
        .env("BULKFERRY_LISTEN", "127.0.0.1:0")
        .env("BULKFERRY_DATA", folder.join("data"))
        .env("BULKFERRY_FILES", folder.join("files"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut code = None;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let address = loop {
        let line = lines.next().expect("it starts").unwrap();
        if let Some((_, found)) = line.split_once("setup code is:") {
            code = Some(found.trim().to_owned());
        }
        if let Some((_, address)) = line.split_once("started on ") {
            break address.parse().unwrap();
        }
    };
    // Keep reading, or the program would stop at a full pipe.
    std::thread::spawn(move || lines.for_each(drop));
    (child, Client::new(address), code)
}

#[tokio::test]
async fn an_upload_survives_a_killed_server() {
    let root = tempfile::tempdir().unwrap();
    let (mut server, stranger, code) = start(root.path());
    let setup = json!({ "code": code.unwrap(), "name": "Alex", "password": PASSWORD });
    let admin = stranger.signed_in(&stranger.post("/api/v1/setup", setup).await);
    // The disk of this computer may be almost full, and a server keeps some of it free.
    let mut settings = admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    settings["free_percent"] = 0.into();
    admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
    let data = noise(24 * MIB, 7);
    let share = admin
        .post(
            "/api/v1/shares",
            json!({ "files": [{ "path": "a", "size": data.len() }] }),
        )
        .await
        .ok();
    let id = share["files"][0]["id"].as_str().unwrap();
    admin.part(id, 0, &data[..8 * MIB]).await.ok();
    let path = format!("/api/v1/uploads/{id}/parts/8");
    let hash = blake3::hash(&data[8 * MIB..16 * MIB]).to_hex();
    let mut running = admin.with("Part-Hash", &hash).open("PUT", &path, Some(8 * MIB)).await;
    running.write_all(&data[8 * MIB..12 * MIB]).await.unwrap();
    server.kill().unwrap();
    server.wait().unwrap();

    let (mut server, stranger, code) = start(root.path());
    assert_eq!(code, None, "it is still set up");
    let up = stranger.token(&share["upload_token"]);
    let stored = up.get(&format!("/api/v1/uploads/{id}")).await.ok();
    assert_eq!(
        stored["parts"].as_array().unwrap().len(),
        1,
        "the finished part is safe, the half one does not count"
    );
    up.part(id, 8, &data[8 * MIB..16 * MIB]).await.ok();
    up.part(id, 16, &data[16 * MIB..]).await.ok();
    up.post(
        &format!("/api/v1/shares/{}/complete", share["id"].as_str().unwrap()),
        json!({}),
    )
    .await
    .ok();
    let link = format!("/s/{}/file/{id}", share["slug"].as_str().unwrap());
    assert!(stranger.get(&link).await.body == data);
    server.kill().unwrap();
    server.wait().unwrap();
}
