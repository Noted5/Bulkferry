//! An agent and a real BulkShare Server.

mod common;
#[path = "../../bs-server/tests/client/mod.rs"]
mod web;

use bs_ipc::{Change, Life, Transfer, Way};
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

    /// Returns the ID of the computer on this server.
    async fn connect(&self, agent: &Agent) -> String {
        let code = self.admin.post("/api/v1/devices/codes", json!({})).await.ok();
        let command = Command::Connect {
            address: self.server.address.to_string(),
            code: code["code"].as_str().unwrap().into(),
            instead: None,
        };
        agent.ask(command).await.unwrap().unwrap()
    }

    /// A phone that sends files through a link for receiving
    async fn phone(&self, inbox: &str, files: &[(&str, &[u8])]) -> Value {
        let visitor = Client::new(self.server.address);
        let list: Vec<Value> = files
            .iter()
            .map(|(path, data)| json!({ "path": path, "size": data.len() }))
            .collect();
        let slug = inbox.rsplit('/').next().unwrap();
        let body = json!({ "files": list, "sender": "Phone" });
        let sent = visitor
            .post(&format!("/api/v1/requests/{slug}/shares"), body)
            .await
            .ok();
        let visitor = visitor.token(&sent["upload_token"]);
        for (file, (_, data)) in files.iter().enumerate() {
            let id = sent["files"][file]["id"].as_str().unwrap();
            for (n, part) in data.chunks(8 * MIB).enumerate() {
                visitor.part(id, n * 8, part).await.ok();
            }
        }
        let path = format!("/api/v1/shares/{}/complete", sent["id"].as_str().unwrap());
        visitor.post(&path, json!({})).await.ok();
        sent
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
    state.servers.first().map(|server| &server.way)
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

fn share(server: &str, paths: Vec<PathBuf>) -> Command {
    Command::Share {
        server: server.into(),
        paths,
        zip: false,
        encrypt: false,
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
            .ask(share("", vec![files.clone()]))
            .await
            .unwrap_err()
            .contains("Connect a server")
    );
    let wrong = Command::Connect {
        address: home.server.address.to_string(),
        code: "nonsense".into(),
        instead: None,
    };
    assert!(agent.ask(wrong).await.unwrap_err().contains("code is wrong"));

    let device = home.connect(&agent).await;
    let state = window.until(|state| way(state) == Some(&Way::Home));
    let server = state.servers[0].clone();
    assert_eq!(
        (server.user.as_str(), server.uploads, server.room > 0),
        ("Alex", true, true)
    );

    let id = agent.ask(share(&device, vec![files.clone()])).await.unwrap().unwrap();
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
    assert!(SECRETS.lock().unwrap()[&device].starts_with("bsd_"));
    agent.ask(Command::Disconnect(device.clone())).await.unwrap();
    window.until(|state| state.servers.is_empty());
    assert!(!SECRETS.lock().unwrap().contains_key(&device));
    let start = Instant::now();
    while !home.admin.get("/api/v1/devices").await.ok()["own"]
        .as_array()
        .unwrap()
        .is_empty()
    {
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let left: Vec<Value> = bs_core::store::load(&agent.home.join("servers.json")).unwrap();
    assert!(left.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_upload_goes_on_after_a_restart() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    let device = home.connect(&agent).await;
    let file = root.path().join("large.bin");
    let data = write_noise(&file, 40 * MIB);
    let mut settings = bs_core::settings::load(&agent.home).unwrap();
    settings.speed_limit = Some(25_000_000);
    agent.ask(Command::Save(Box::new(settings.clone()))).await.unwrap();
    agent.ask(share(&device, vec![file])).await.unwrap();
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

fn limited(agent: &Agent, limit: Option<u64>) -> Command {
    let mut settings = bs_core::settings::load(&agent.home).unwrap();
    settings.speed_limit = limit;
    Command::Save(Box::new(settings))
}

fn stage(state: &State, id: &str) -> Stage {
    let found = state.transfers.iter().find(|transfer| transfer.id == id);
    found.unwrap().stage.clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_servers_and_their_links() {
    let (first, second, root) = (Home::new().await, Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    let one = first.connect(&agent).await;
    // As the version before has left it.
    agent.ask(Command::Quit).await.unwrap();
    agent.hear(|heard| *heard == Heard::Quit);
    let (new, old) = (agent.home.join("servers.json"), agent.home.join("server.json"));
    let mut list: Vec<Value> = bs_core::store::load(&new).unwrap();
    list[0].as_object_mut().unwrap().remove("heard");
    bs_core::store::save(&old, &list[0]).unwrap();
    std::fs::remove_file(&new).unwrap();
    let agent = Agent::resume(agent.home).await;
    let mut window = agent.window();
    window.until(|state| way(state) == Some(&Way::Home) && state.servers[0].id == one);
    assert!(new.exists() && !old.exists());

    let two = second.connect(&agent).await;
    window.until(|state| state.servers.len() == 2 && state.servers.iter().all(|server| server.way == Way::Home));
    let file = write(&root.path().join("a.txt"), 5);
    for device in [&one, &two] {
        let id = agent.ask(share(device, vec![file.clone()])).await.unwrap().unwrap();
        window.until(|state| state.transfers.iter().any(|t| t.id == id && t.stage == Stage::Done));
        window.until(|state| state.settings.link_server == **device);
    }
    assert_eq!(bs_core::settings::load(&agent.home).unwrap().link_server, two);

    // The list has the links of both, and only while somebody looks.
    assert!(window.state.links.is_none());
    agent.ask(Command::Links(true)).await.unwrap();
    let both = |state: &State| state.links.as_ref().is_some_and(|links| links.links.len() == 2);
    let links = window.until(both).links.clone().unwrap().links;
    // The newest first
    assert_eq!((&links[0].server, &links[1].server), (&two, &one));
    assert_eq!((links[0].name.as_str(), &links[0].life), ("a.txt", &Life::Ready));
    let change = |what| Command::Change {
        server: two.clone(),
        link: links[0].id.clone(),
        what,
    };
    agent.ask(change(Change::Extend(None))).await.unwrap();
    window.until(|state| both(state) && state.links.as_ref().unwrap().links[0].expires.is_none());
    agent.ask(change(Change::Withdraw)).await.unwrap();
    let life = |state: &State| state.links.as_ref().unwrap().links[0].life.clone();
    window.until(|state| matches!(life(state), Life::Withdrawn(Some(_))));
    let slug = links[0].url.rsplit('/').next().unwrap();
    let visitor = Client::new(second.server.address);
    let path = format!("/api/v1/shares/{slug}");
    assert_ne!(visitor.get(&path).await.json()["status"], "ready");
    agent.ask(change(Change::Restore)).await.unwrap();
    window.until(|state| life(state) == Life::Ready);
    assert_eq!(visitor.get(&path).await.ok()["status"], "ready");
    agent.ask(Command::Links(false)).await.unwrap();
    window.until(|state| state.links.is_none());

    // One server goes. The other one stays, also after a restart.
    agent.ask(Command::Disconnect(one.clone())).await.unwrap();
    window.until(|state| state.servers.len() == 1);
    let gone = agent.ask(share(&one, vec![file])).await.unwrap_err();
    assert!(gone.contains("not connected any more"), "{gone}");
    // The same server once more takes the place of the old connection.
    let again = second.connect(&agent).await;
    window.until(|state| state.servers.len() == 1 && state.servers[0].id == again);
    // Without its key, a server stays in the list and says what is wrong.
    agent.ask(Command::Quit).await.unwrap();
    agent.hear(|heard| *heard == Heard::Quit);
    SECRETS.lock().unwrap().remove(&again);
    let agent = Agent::resume(agent.home).await;
    let mut window = agent.window();
    window.until(|state| matches!(way(state), Some(Way::Lost(why)) if why.contains("key")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn files_from_a_phone_come_by_themselves() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Kim").await;
    let device = home.connect(&agent).await;
    let mut window = agent.window();
    window.until(|state| way(state) == Some(&Way::Home));
    let open = Command::OpenInbox {
        server: device.clone(),
        title: "Holiday: photos".into(),
        lifetime: None,
    };
    let inbox = agent.ask(open).await.unwrap().unwrap();
    agent.ask(Command::Links(true)).await.unwrap();
    let state = window.until(|state| state.links.as_ref().is_some_and(|links| !links.inboxes.is_empty()));
    let shown = state.links.as_ref().unwrap().inboxes[0].clone();
    assert_eq!(
        (shown.id.as_str(), shown.title.as_str()),
        (inbox.as_str(), "Holiday: photos")
    );

    let (large, small) = (noise(17 * MIB + 3, 1), noise(9, 2));
    home.phone(&shown.url, &[("a.jpg", &large), ("b.jpg", &small)]).await;
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.stage == Stage::Done));
    assert!(state.offers.is_empty() && last(state).other.name == "Phone");
    let downloads = agent.home.join("downloads");
    let folders: Vec<_> = downloads
        .read_dir()
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let [folder] = folders.as_slice() else {
        panic!("{folders:?}")
    };
    assert!(folder.file_name().unwrap().to_str().unwrap().starts_with("Holiday"));
    assert!(std::fs::read(folder.join("a.jpg")).unwrap() == large);
    assert!(std::fs::read(folder.join("b.jpg")).unwrap() == small);
    // Nobody has to say yes, and the server keeps them for one more day.
    let start = Instant::now();
    loop {
        let list = home.admin.get("/api/v1/shares").await.ok();
        if let Some(end) = list["shares"][0]["expires"].as_i64() {
            let hours = (end - bs_core::now_ms()) / 3_600_000;
            assert!((23..=24).contains(&hours), "{hours}");
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // While the computer is off, they wait.
    agent.ask(Command::Quit).await.unwrap();
    agent.hear(|heard| *heard == Heard::Quit);
    drop(window);
    home.phone(&shown.url, &[("c.jpg", &small)]).await;
    let agent = Agent::resume(agent.home).await;
    let mut window = agent.window();
    window.until(|state| state.transfers.last().is_some_and(|t| t.stage == Stage::Done));
    assert!(std::fs::read(folder.join("c.jpg")).unwrap() == small);
    assert_eq!(window.state.transfers.len(), 1, "the first ones do not come twice");

    // A server that only says that somebody here waits for files changes nothing. The person is asked.
    let key = SECRETS.lock().unwrap()[&device].clone();
    let computer = Client::new(home.server.address).token(&json!(key));
    let wish = json!({ "title": "Not from here", "to_me": true });
    let other = computer.post("/api/v1/requests", wish).await.ok();
    home.phone(other["url"].as_str().unwrap(), &[("d.jpg", &small)]).await;
    let state = window.until(|state| !state.offers.is_empty());
    assert_eq!(state.offers[0].from.name, "Phone");
    assert_eq!(downloads.read_dir().unwrap().count(), 1, "nothing is saved yet");
    let offer = state.offers[0].id.clone();
    let accept = Command::Accept {
        offer,
        files: None,
        replace: None,
    };
    agent.ask(accept).await.unwrap();
    window.until(|state| state.transfers.len() == 2 && last(state).stage == Stage::Done);
    assert!(std::fs::read(downloads.join("d.jpg")).unwrap() == small);

    // A closed link takes nothing.
    let close = Command::CloseInbox { server: device, inbox };
    agent.ask(close).await.unwrap();
    let slug = shown.url.rsplit('/').next().unwrap();
    let visitor = Client::new(home.server.address);
    let answer = visitor.get(&format!("/api/v1/requests/{slug}")).await;
    assert_eq!(answer.status, 410);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_is_news_once() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    let device = home.connect(&agent).await;
    let mut window = agent.window();
    let file = write(&root.path().join("plan.pdf"), 5);
    agent.ask(share(&device, vec![file])).await.unwrap();
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.stage == Stage::Done));
    let url = last(state).link.clone().unwrap().url;
    let slug = url.rsplit('/').next().unwrap();
    let (own, other) = (&home.admin, Client::new(home.server.address));
    let view = other.get(&format!("/api/v1/shares/{slug}")).await.ok();
    let path = format!("/s/{slug}/file/{}", view["files"][0]["id"].as_str().unwrap());
    // The owner looks at their own files. That is no news.
    assert_eq!(own.get(&path).await.status, 200);
    assert_eq!(other.get(&path).await.status, 200);
    let about = |heard: &Heard| matches!(heard, Heard::Note(note) if note.buttons == Buttons::Links);
    let Heard::Note(note) = agent.hear(about) else { panic!() };
    assert_eq!(note.title, "Somebody downloads plan.pdf");
    assert_eq!(other.get(&path).await.status, 200);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let more: Vec<_> = agent.heard.try_iter().filter(about).collect();
    assert!(more.is_empty(), "{more:?}");

    // It is no news after a restart either.
    agent.ask(Command::Quit).await.unwrap();
    agent.hear(|heard| *heard == Heard::Quit);
    drop(window);
    let agent = Agent::resume(agent.home).await;
    let mut window = agent.window();
    window.until(|state| way(state) == Some(&Way::Home));
    tokio::time::sleep(Duration::from_secs(1)).await;
    let more: Vec<_> = agent.heard.try_iter().filter(about).collect();
    assert!(more.is_empty(), "{more:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn uploads_can_pause_and_let_others_go_first() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    let device = home.connect(&agent).await;
    let mut window = agent.window();
    agent.ask(limited(&agent, Some(10_000_000))).await.unwrap();
    let mut files = Vec::new();
    let mut ids = Vec::new();
    for name in ["one.bin", "two.bin"] {
        let path = root.path().join(name);
        files.push(write_noise(&path, 30 * MIB));
        ids.push(agent.ask(share(&device, vec![path])).await.unwrap().unwrap());
    }
    let running = |state: &State, id: &str| {
        let found = state.transfers.iter().find(|transfer| transfer.id == id).unwrap();
        found.stage == Stage::Running && found.bytes > 0
    };
    window.until(|state| state.transfers.len() == 2 && ids.iter().all(|id| running(state, id)));

    agent.ask(Command::Pause(ids[0].clone())).await.unwrap();
    window.until(|state| stage(state, &ids[0]) == Stage::Held);
    let before = window.state.transfers[0].bytes;
    let state = window.until(|state| state.transfers[1].bytes > 14 * MIB as u64);
    // Only what was on its way already still goes out, and nothing starts again.
    let more = state.transfers[0].bytes.checked_sub(before).unwrap();
    assert!(more < 2 * MIB as u64, "a paused upload goes on: {more}");

    // The other way round: the first one goes, and the second one waits for it by itself.
    agent.ask(Command::First(ids[0].clone())).await.unwrap();
    window.until(|state| running(state, &ids[0]) && stage(state, &ids[1]) == Stage::Queued);
    agent.ask(limited(&agent, None)).await.unwrap();
    window.until(|state| stage(state, &ids[0]) == Stage::Done);
    window.until(|state| stage(state, &ids[1]) == Stage::Done);
    let visitor = Client::new(home.server.address);
    for (transfer, data) in window.state.transfers.iter().zip(&files) {
        let url = transfer.link.clone().unwrap().url;
        let slug = url.rsplit('/').next().unwrap();
        let view = visitor.get(&format!("/api/v1/shares/{slug}")).await.ok();
        let id = view["files"][0]["id"].as_str().unwrap();
        assert!(visitor.get(&format!("/s/{slug}/file/{id}")).await.body == *data);
    }
}

/// Longer than a silent connection may stay open. Too slow for every day.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "takes 80 seconds"]
async fn a_long_pause_sends_nothing_twice() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    let device = home.connect(&agent).await;
    let mut window = agent.window();
    agent.ask(limited(&agent, Some(10_000_000))).await.unwrap();
    let path = root.path().join("one.bin");
    let data = write_noise(&path, 40 * MIB);
    let id = agent.ask(share(&device, vec![path])).await.unwrap().unwrap();
    window.until(|state| state.transfers.last().is_some_and(|t| t.bytes > 4 * MIB as u64));
    agent.ask(Command::Pause(id.clone())).await.unwrap();
    let before = window.until(|state| stage(state, &id) == Stage::Held).transfers[0].bytes;
    tokio::time::sleep(Duration::from_secs(75)).await;
    agent.ask(Command::Resume(id.clone())).await.unwrap();
    let after = window.until(|state| stage(state, &id) == Stage::Running).transfers[0].bytes;
    assert!((before..before + 2 * MIB as u64).contains(&after), "{before} {after}");
    agent.ask(limited(&agent, None)).await.unwrap();
    let state = window.until(|state| stage(state, &id) == Stage::Done);
    let url = last(state).link.clone().unwrap().url;
    let slug = url.rsplit('/').next().unwrap();
    let visitor = Client::new(home.server.address);
    let view = visitor.get(&format!("/api/v1/shares/{slug}")).await.ok();
    let file = view["files"][0]["id"].as_str().unwrap();
    assert!(visitor.get(&format!("/s/{slug}/file/{file}")).await.body == data);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_encrypted_link_survives_a_restart() {
    let (home, root) = (Home::new().await, tempfile::tempdir().unwrap());
    let address = home.server.address;
    let public = json!({ "public_url": "https://share.example.com" });
    let mut settings = home.admin.get("/api/v1/admin/settings").await.ok()["settings"].clone();
    settings
        .as_object_mut()
        .unwrap()
        .extend(public.as_object().unwrap().clone());
    home.admin.json("PUT", "/api/v1/admin/settings", settings).await.ok();
    let agent = Agent::start(root.path().join("a"), "Alex").await;
    let device = home.connect(&agent).await;
    let mut window = agent.window();
    window.until(|state| state.servers.first().is_some_and(|server| server.encrypted));
    let folder = root.path().join("Diary");
    let data = write_noise(&folder.join("large.bin"), 40 * MIB + 5);
    write(&folder.join("empty.txt"), 0);
    agent.ask(limited(&agent, Some(25_000_000))).await.unwrap();
    let wish = Command::Share {
        server: device.clone(),
        paths: vec![folder],
        zip: false,
        encrypt: true,
        password: None,
        lifetime: None,
    };
    agent.ask(wish).await.unwrap();
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.bytes > 12 * MIB as u64));
    let url = last(state).link.clone().unwrap().url;
    let (open, secret) = url.split_once('#').unwrap();
    agent.ask(Command::Quit).await.unwrap();
    agent.hear(|heard| *heard == Heard::Quit);
    drop(window);
    let mut settings = bs_core::settings::load(&agent.home).unwrap();
    settings.speed_limit = None;
    bs_core::settings::save(&agent.home, &settings).unwrap();
    let agent = Agent::resume(agent.home).await;
    let mut window = agent.window();
    let state = window.until(|state| state.transfers.last().is_some_and(|t| t.stage == Stage::Done));
    assert_eq!(last(state).link.clone().unwrap().url, url);
    agent.hear(|heard| *heard == Heard::Copied(url.clone()));

    // The server has only numbers and noise, and whoever has the link gets everything back.
    let visitor = Client::new(address);
    let slug = open.rsplit('/').next().unwrap();
    let view = visitor.get(&format!("/api/v1/shares/{slug}")).await.ok();
    assert!(!view.to_string().contains("large") && !view.to_string().contains("Diary"));
    let mut found = 0;
    for file in view["files"].as_array().unwrap() {
        let n: usize = file["path"].as_str().unwrap().parse().unwrap();
        let key = bs_client::secret::file_key(secret, n).unwrap();
        let sealed = visitor
            .get(&format!("/s/{slug}/file/{}", file["id"].as_str().unwrap()))
            .await
            .body;
        assert!(!sealed.windows(16).any(|some| some == &data[..16]));
        let pieces = sealed.chunks(MIB).zip(0..);
        let plain: Vec<u8> = pieces
            .flat_map(|(piece, n)| bs_client::secret::open_piece(&key, n, piece).expect("damaged"))
            .collect();
        found += usize::from(plain == data) + usize::from(plain.is_empty());
    }
    assert_eq!(found, 2);

    // The list of the server lacks the key and the name. This computer has both.
    agent.ask(Command::Links(true)).await.unwrap();
    let state = window.until(|state| state.links.as_ref().is_some_and(|links| !links.links.is_empty()));
    let link = &state.links.as_ref().unwrap().links[0];
    assert_eq!(
        (link.encrypted, link.url.as_str(), link.name.as_str()),
        (true, url.as_str(), "Diary")
    );
}
