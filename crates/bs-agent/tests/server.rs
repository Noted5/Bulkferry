//! An agent and a real BulkShare Server.

mod common;
#[path = "../../bs-server/tests/client/mod.rs"]
mod web;

use bs_ipc::{Transfer, Way};
use common::*;
use serde_json::{Value, json};
use web::{Client, MIB, noise};

struct Home {
    server: bs_server::Server,
    admin: Client,
    folder: tempfile::TempDir,
}

impl Home {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (server, _, admin) = web::ready(web::config(folder.path())).await;
        Self { server, admin, folder }
    }

    async fn connect(&self, agent: &Agent) {
        let code = self.admin.post("/api/v1/devices/codes", json!({})).await.ok();
        let command = Command::Connect {
            address: self.server.address.to_string(),
            code: code["code"].as_str().unwrap().into(),
        };
        agent.ask(command).await.unwrap();
    }

    /// Offers files to the only computer, as the website does it.
    async fn offer(&self, files: &[(&str, &[u8])]) -> Value {
        let list = self.admin.get("/api/v1/devices").await.ok();
        let files: Vec<Value> = files
            .iter()
            .map(|(path, data)| json!({ "path": path, "size": data.len() }))
            .collect();
        let body = json!({ "files": files, "device": list["own"][0]["id"] });
        self.admin.post("/api/v1/shares", body).await.ok()
    }

    async fn upload(&self, share: &Value, file: usize, data: &[u8]) {
        let id = share["files"][file]["id"].as_str().unwrap();
        for (n, part) in data.chunks(8 * MIB).enumerate() {
            self.admin.part(id, n * 8, part).await.ok();
        }
    }

    async fn complete(&self, share: &Value) {
        let path = format!("/api/v1/shares/{}/complete", share["id"].as_str().unwrap());
        self.admin.post(&path, json!({})).await.ok();
    }

    async fn fate(&self, share: &Value) -> Value {
        let path = format!("/api/v1/shares/{}/details", share["id"].as_str().unwrap());
        self.admin.get(&path).await.ok()["offer"].clone()
    }
}

fn way(state: &State) -> Option<&Way> {
    state.server.as_ref().map(|server| &server.way)
}

fn write_noise(path: &Path, size: usize) -> Vec<u8> {
    let data = noise(size, 9);
    write(path, 1);
    std::fs::write(path, &data).unwrap();
    data
}

fn last(state: &State) -> &Transfer {
    state.transfers.last().unwrap()
}

fn share(paths: Vec<PathBuf>) -> Command {
    Command::Share {
        paths,
        zip: false,
        password: None,
        lifetime: Some(3_600_000),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn from_files_to_a_copied_link() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    let mut window = agent.window();
    let files = root.path().join("Trip");
    let data = write_noise(&files.join("day/large.bin"), 12 * MIB);
    write(&files.join("empty.txt"), 0);
    assert!(
        agent
            .ask(share(vec![files.clone()]))
            .await
            .unwrap_err()
            .contains("Connect a server")
    );
    let wrong = Command::Connect {
        address: home.server.address.to_string(),
        code: "nonsense".into(),
    };
    assert!(agent.ask(wrong).await.unwrap_err().contains("code is wrong"));

    home.connect(&agent).await;
    let state = window.until(|state| way(state) == Some(&Way::Home));
    let server = state.server.clone().unwrap();
    assert_eq!(
        (server.user.as_str(), server.uploads, server.room > 0),
        ("Alex", true, true)
    );

    let id = agent.ask(share(vec![files.clone()])).await.unwrap().unwrap();
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.stage == Stage::Done));
    let link = last(state).link.clone().unwrap();
    assert!(link.expires.is_some() && last(state).count == 2);
    assert_eq!(
        agent.hear(|heard| matches!(heard, Heard::Copied(_))),
        Heard::Copied(link.url.clone())
    );
    assert_eq!(
        agent.hear(|heard| matches!(heard, Heard::Sound(_))),
        Heard::Sound(Happening::LinkReady)
    );
    let Heard::Note(note) = agent.hear(|heard| matches!(heard, Heard::Note(_))) else {
        panic!()
    };
    assert_eq!((note.buttons, note.id.as_str()), (Buttons::CopyLink, id.as_str()));
    agent.ask(Command::CopyLink(id)).await.unwrap();
    agent.hear(|heard| *heard == Heard::Copied(link.url.clone()));

    // A visitor gets exactly these files, and sees the name.
    let slug = link.url.rsplit('/').next().unwrap();
    let visitor = Client::new(home.server.address);
    let view = visitor.get(&format!("/api/v1/shares/{slug}")).await.ok();
    assert_eq!(
        (&view["sender"], &view["files"][0]["path"]),
        (&json!("Alex"), &json!("Trip/day/large.bin"))
    );
    let file = view["files"][0]["id"].as_str().unwrap();
    assert!(visitor.get(&format!("/s/{slug}/file/{file}")).await.body == data);
    let history = bs_core::history::History::new(agent.home.join("history.json"))
        .entries()
        .unwrap();
    assert_eq!(history.last().unwrap().link.as_deref(), Some(link.url.as_str()));

    // Disconnecting removes the key here and the computer there.
    let access: Value = bs_core::store::load(&agent.home.join("server.json")).unwrap();
    let device = access["device"].as_str().unwrap();
    assert!(SECRETS.lock().unwrap()[device].starts_with("bsd_"));
    agent.ask(Command::Disconnect).await.unwrap();
    window.until(|state| state.server.is_none());
    assert!(!SECRETS.lock().unwrap().contains_key(device));
    let start = Instant::now();
    while !home.admin.get("/api/v1/devices").await.ok()["own"]
        .as_array()
        .unwrap()
        .is_empty()
    {
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!agent.home.join("server.json").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_upload_goes_on_after_a_restart() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    home.connect(&agent).await;
    let file = root.path().join("large.bin");
    let data = write_noise(&file, 40 * MIB);
    let mut settings = bs_core::settings::load(&agent.home).unwrap();
    settings.speed_limit = Some(25_000_000);
    agent.ask(Command::Save(Box::new(settings.clone()))).await.unwrap();
    agent.ask(share(vec![file])).await.unwrap();
    let mut window = agent.window();
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.bytes > 12 * MIB as u64));
    let url = last(state).link.clone().unwrap().url;
    assert!(!url.is_empty(), "the link is there before the end");

    agent.ask(Command::Quit).await.unwrap();
    agent.hear(|heard| *heard == Heard::Quit);
    drop(window);
    settings.speed_limit = None;
    bs_core::settings::save(&agent.home, &settings).unwrap();
    let agent = Agent::resume(agent.home).await;
    let mut window = agent.window();
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.stage == Stage::Done));
    assert_eq!(last(state).link.clone().unwrap().url, url);
    let slug = url.rsplit('/').next().unwrap();
    let visitor = Client::new(home.server.address);
    let view = visitor.get(&format!("/api/v1/shares/{slug}")).await.ok();
    let id = view["files"][0]["id"].as_str().unwrap();
    assert!(visitor.get(&format!("/s/{slug}/file/{id}")).await.body == data);
    // Nothing is left to do after the next start.
    let kept: Vec<Value> = bs_core::store::load(&agent.home.join("uploads.json")).unwrap();
    assert!(kept.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn files_from_the_website() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Kim").await;
    home.connect(&agent).await;
    let mut window = agent.window();
    window.until(|state| way(state) == Some(&Way::Home));
    let (large, small) = (noise(17 * MIB + 3, 1), noise(9, 2));

    let sent = home
        .offer(&[("Trip/large.bin", &large), ("Trip/small.txt", &small), ("no.exe", b"x")])
        .await;
    let state = window.until(|state| !state.offers.is_empty());
    let offer = state.offers[0].clone();
    assert_eq!(
        (offer.from.name.as_str(), offer.from.server, offer.count),
        ("Alex", Some(true), 3)
    );
    assert!(!offer.from.trusted && !offer.from.known);
    // Only some of it.
    let accept = Command::Accept {
        offer: offer.id.clone(),
        files: Some(vec![0, 1]),
        replace: None,
    };
    agent.ask(accept).await.unwrap();
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.count == 2));
    assert_eq!(last(state).stage, Stage::Connecting, "the browser still uploads");
    while home.fate(&sent).await != "accepted" {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    home.upload(&sent, 0, &large).await;
    home.upload(&sent, 1, &small).await;
    home.complete(&sent).await;
    window.until(|state| last(state).stage == Stage::Done);
    let folder = agent.home.join("downloads/Trip");
    assert!(std::fs::read(folder.join("large.bin")).unwrap() == large);
    assert!(std::fs::read(folder.join("small.txt")).unwrap() == small);
    assert_eq!(std::fs::read_dir(agent.home.join("downloads")).unwrap().count(), 1);
    agent.hear(|heard| *heard == Heard::Sound(Happening::Received));
    let start = Instant::now();
    while home.fate(&sent).await != "taken" {
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    while home.folder.path().join("files").read_dir().unwrap().count() > 0 {
        assert!(start.elapsed() < Duration::from_secs(5), "files stay on the server");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Declined here
    let sent = home.offer(&[("a.txt", &small)]).await;
    let offer = window.until(|state| !state.offers.is_empty()).offers[0].id.clone();
    agent.ask(Command::Decline(offer)).await.unwrap();
    while home.fate(&sent).await != "declined" {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    window.until(|state| state.offers.is_empty());
    // Taken back there
    let sent = home.offer(&[("b.txt", &small)]).await;
    window.until(|state| !state.offers.is_empty());
    let path = format!("/api/v1/shares/{}", sent["id"].as_str().unwrap());
    home.admin.send("DELETE", &path, b"").await.ok();
    window.until(|state| state.offers.is_empty());

    // Offline means that nobody can send anything.
    agent.ask(Command::Online(false)).await.unwrap();
    let start = Instant::now();
    loop {
        let list = home.admin.get("/api/v1/devices").await.ok();
        if list["own"][0]["receiving"] == false {
            assert_eq!(list["own"][0]["connected"], true);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accepted_offer_survives_both_restarts() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Kim").await;
    home.connect(&agent).await;
    let mut window = agent.window();
    window.until(|state| way(state) == Some(&Way::Home));
    let data = noise(5 * MIB, 3);
    let sent = home.offer(&[("a.bin", &data)]).await;
    let offer = window.until(|state| !state.offers.is_empty()).offers[0].id.clone();
    let accept = Command::Accept {
        offer,
        files: None,
        replace: None,
    };
    agent.ask(accept).await.unwrap();
    while home.fate(&sent).await != "accepted" {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    agent.ask(Command::Quit).await.unwrap();
    agent.hear(|heard| *heard == Heard::Quit);
    drop(window);
    home.upload(&sent, 0, &data).await;
    home.complete(&sent).await;

    let agent = Agent::resume(agent.home).await;
    let mut window = agent.window();
    window.until(|state| state.transfers.last().is_some_and(|t| t.stage == Stage::Done));
    assert!(std::fs::read(agent.home.join("downloads/a.bin")).unwrap() == data);

    // The server goes away and says so.
    web::stop(home.server).await;
    window.until(|state| matches!(way(state), Some(Way::Lost(_))));
}
