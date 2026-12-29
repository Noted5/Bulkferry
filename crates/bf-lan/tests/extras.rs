//! Receiving rules, quiet times, the connection check, and guests with a browser.

mod common;

use bf_core::devices::Trust;
use bf_core::history::Direction;
use bf_core::kind::Kind;
use bf_core::settings::Settings;
use bf_lan::message::Reason;
use bf_lan::{Answer, Error, Event, GuestNews, What};
use common::*;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

const MB: usize = 1 << 20;

async fn pair() -> (tempfile::TempDir, Device, Device) {
    let dir = tempfile::tempdir().unwrap();
    let sender = Device::start(&dir.path().join("sender"), "Sender", 0).await;
    let receiver = Device::start(&dir.path().join("receiver"), "Receiver", 0).await;
    (dir, sender, receiver)
}

async fn deliver(sender: &Device, receiver: &mut Device, what: What) {
    let outgoing = sender.node.send(receiver.target(), what, vec![]);
    yes(receiver.offer().await);
    finish(outgoing).await.unwrap();
    receiver.received().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_decide_about_the_folder() {
    let (dir, sender, mut receiver) = pair().await;
    let (photos, from) = (dir.path().join("Photos"), dir.path().join("from"));
    let settings = Settings {
        download_dir: Some(receiver.downloads()),
        kind_folders: [(Kind::Picture, photos.clone())].into(),
        ..Settings::default()
    };
    receiver.node.set_settings(settings);
    let picture = write(&from, "a.jpg", 10);
    let text = write(&from, "a.txt", 10);
    write(&from, "Trip/b.jpg", 10);
    let all = || files(&[picture.clone(), text.clone(), from.join("Trip")]);

    // Pictures in a folder stay with the folder.
    let outgoing = sender.node.send(receiver.target(), all(), vec![]);
    let offer = receiver.offer().await;
    assert_eq!((offer.elsewhere, offer.taken), (1, 0));
    yes(offer);
    finish(outgoing).await.unwrap();
    receiver.received().await;
    assert!(photos.join("a.jpg").exists() && receiver.downloads().join("a.txt").exists());
    assert!(receiver.downloads().join("Trip/b.jpg").exists());

    // A folder for the device counts more than one for the kind.
    let own = dir.path().join("From sender");
    let id = sender.node.id();
    let set = receiver
        .node
        .devices(|devices| devices.set_folder(id, Some(own.clone())));
    assert!(set.unwrap());
    deliver(&sender, &mut receiver, all()).await;
    assert_eq!(list(&own), list(&from));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offer_waits_while_it_is_quiet() {
    let (dir, sender, mut receiver) = pair().await;
    let paths = [write(dir.path(), "a.txt", 10)];
    receiver.node.set_quiet(true);
    let outgoing = sender.node.send(receiver.target(), files(&paths), vec![]);
    let _offer = receiver.offer().await;
    // Longer than the normal time in these tests.
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(!outgoing.result.is_finished());
    receiver.node.set_quiet(false);
    assert!(matches!(finish(outgoing).await, Err(Error::Declined(Reason::Expired))));
    assert!(matches!(receiver.event().await, Event::OfferGone { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_known_devices_measure_and_only_trusted_ones_wake() {
    let (dir, sender, mut receiver) = pair().await;
    let denied = sender.node.check(receiver.target()).await;
    assert!(denied.is_err(), "a stranger must not use the network");
    deliver(&sender, &mut receiver, files(&[write(dir.path(), "a.txt", 10)])).await;
    let check = sender.node.check(receiver.target()).await.unwrap();
    println!(
        "{} MB/s there, {} MB/s back",
        check.there / 1_000_000,
        check.back / 1_000_000
    );
    assert!(check.there > 1_000_000 && check.back > 1_000_000);
    assert_eq!(check.peer.name, "Receiver");

    // The receiver has noted how to reach the sender, and the other way round.
    let (here, there) = (sender.node.id(), receiver.node.id());
    let wake = |device: &Device, id| device.node.devices(|devices| devices.get(id).unwrap().wake.clone());
    let port = sender
        .node
        .devices(|devices| devices.get(there).unwrap().addresses[0].port());
    assert_eq!(port, receiver.node.port());
    assert!(wake(&sender, there).is_empty());
    receiver
        .node
        .devices(|devices| devices.set_trust(here, Trust::Trusted))
        .unwrap();
    sender.node.look(&receiver.target()).await.unwrap();
    // A computer without a real network card has nothing to tell.
    println!("{} hardware addresses", wake(&sender, there).len());
    assert!(wake(&receiver, here).is_empty(), "trust only works in one direction");

    receiver
        .node
        .devices(|devices| devices.set_trust(here, Trust::Blocked))
        .unwrap();
    assert!(sender.node.check(receiver.target()).await.is_err());
}

/// Just enough of a browser. It knows its ticket and nothing else.
struct Browser {
    host: SocketAddr,
    path: String,
    ticket: String,
}

struct Page {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Browser {
    fn new(address: &str) -> Self {
        let (host, path) = address.strip_prefix("http://").unwrap().split_once('/').unwrap();
        Self {
            host: host.parse().unwrap(),
            path: format!("/{path}"),
            ticket: String::new(),
        }
    }

    async fn ask(&self, method: &str, what: &str, body: &[u8]) -> Page {
        self.ask_as(&self.host.to_string(), method, &format!("{}{what}", self.path), body)
            .await
    }

    async fn ask_as(&self, host: &str, method: &str, path: &str, body: &[u8]) -> Page {
        let mut stream = TcpStream::connect(self.host).await.unwrap();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Mozilla/5.0 (iPhone; CPU like Mac OS X)\r\n\
             Cookie: ticket={}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.ticket,
            body.len()
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        // The other side may answer and close before it has read everything.
        _ = stream.write_all(body).await;
        let mut answer = Vec::new();
        _ = stream.read_to_end(&mut answer).await;
        let end = answer
            .windows(4)
            .position(|part| part == b"\r\n\r\n")
            .expect("an answer");
        let head = String::from_utf8(answer[..end].to_vec()).unwrap().to_lowercase();
        Page {
            status: head[9..12].parse().unwrap(),
            body: answer[end + 4..].to_vec(),
            head,
        }
    }

    async fn join(&mut self) -> Page {
        let page = self.ask("POST", "join", b"").await;
        if let Some((_, rest)) = page.head.split_once("ticket=") {
            self.ticket = rest.split(';').next().unwrap().to_owned();
        }
        page
    }

    async fn until(&self, state: &str) -> String {
        for _ in 0..100 {
            let page = String::from_utf8(self.ask("GET", "status", b"").await.body).unwrap();
            if page.contains(&format!("\"state\":\"{state}\"")) {
                return page;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never {state}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_loads_files_and_nobody_else_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut device = Device::start(&dir.path().join("here"), "Alex", 0).await;
    let from = dir.path().join("from");
    let paths = vec![write(&from, "Trip/ü 1.jpg", 3 * MB + 5), write(&from, "notes.txt", 0)];
    let What::Files(list) = files(&paths) else {
        unreachable!()
    };
    let invitation = device.node.invite(Some(HERE), list, paths.clone()).unwrap();
    let mut guest = Browser::new(&invitation.address);
    let mut thief = Browser::new(&invitation.address);

    // Nothing without the code, the right host name and a ticket.
    assert_eq!(guest.ask_as(&guest.host.to_string(), "GET", "/", b"").await.status, 404);
    let wrong = format!("/{}/", "0".repeat(32));
    assert_eq!(
        guest.ask_as(&guest.host.to_string(), "GET", &wrong, b"").await.status,
        404
    );
    assert_eq!(guest.ask_as("evil.example", "GET", &guest.path, b"").await.status, 404);
    let page = guest.ask("GET", "", b"").await;
    assert_eq!(page.status, 200);
    assert!(page.head.contains("default-src 'none'") && page.head.contains("no-store"));
    // Only looking at the page, as some apps do for a preview, does not use up the code.
    for path in ["file/0", "all", "status"] {
        assert_eq!(guest.ask("GET", path, b"").await.status, 403, "{path}");
    }

    let welcome = guest.join().await;
    let words = String::from_utf8(welcome.body).unwrap();
    assert!(words.contains("Alex") && words.contains("ü 1.jpg") && welcome.head.contains("httponly"));
    assert!(matches!(device.event().await, Event::Guest(GuestNews { browser: Some(name), .. }) if name == "iPhone"));
    assert_eq!(thief.join().await.status, 410);
    assert_eq!(thief.ask("GET", "file/0", b"").await.status, 403);
    assert_eq!(guest.join().await.status, 200, "loading the page again is fine");

    let file = guest.ask("GET", "file/0", b"").await;
    assert_eq!(file.body, std::fs::read(&paths[0]).unwrap());
    assert!(
        file.head.contains("attachment; filename*=utf-8''%c3%bc%201.jpg"),
        "{}",
        file.head
    );
    assert!(guest.ask("GET", "file/1", b"").await.body.is_empty());
    assert_eq!(guest.ask("GET", "file/2", b"").await.status, 404);
    let zip = guest.ask("GET", "all", b"").await;
    assert!(zip.status == 200 && zip.body.len() > 3 * MB);
    loop {
        if let Event::Guest(GuestNews {
            downloaded: 2,
            busy: false,
            ..
        }) = device.event().await
        {
            break;
        }
    }

    let address = guest.host;
    drop(invitation);
    // A busy computer needs a moment.
    let closed = async {
        while TcpStream::connect(address).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let closed = tokio::time::timeout(Duration::from_secs(10), closed).await;
    assert!(closed.is_ok(), "the page is still there");
    let entry = device.node.history(|history| history.entries().unwrap()).remove(0);
    assert_eq!(
        (entry.direction, entry.files, entry.sources),
        (Direction::Sent, 2, paths)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn files_from_a_guest_need_a_yes() {
    let dir = tempfile::tempdir().unwrap();
    let mut device = Device::start(&dir.path().join("here"), "Alex", 0).await;
    let invitation = device.node.invite(Some(HERE), vec![], vec![]).unwrap();
    let mut guest = Browser::new(&invitation.address);
    guest.join().await;
    let photo = std::fs::read(write(dir.path(), "photo", 2 * MB + 7)).unwrap();
    let list = format!(
        r#"[{{"name":"image.jpg","size":{0},"modified":1500000000000}},{{"name":"image.jpg","size":{0}}},
           {{"name":"..\\..\\../evil.bat","size":3}},{{"name":"empty.txt","size":0}}]"#,
        photo.len()
    );
    let offer = || guest.ask("POST", "offer", list.as_bytes());

    // Without a yes, nothing gets through.
    assert_eq!(offer().await.status, 202);
    let first = device.offer().await;
    assert!(first.peer.guest && first.peer.os == "iPhone" && !first.peer.standing.known);
    assert_eq!(
        (offer().await.status, guest.ask("PUT", "file/0", b"x").await.status),
        (409, 409)
    );
    _ = first.answer.send(Answer::Decline);
    assert!(guest.until("failed").await.contains("declined"));
    assert!(!device.downloads().exists());

    // Taken back before the answer.
    offer().await;
    let _second = device.offer().await;
    guest.ask("POST", "cancel", b"").await;
    guest.until("failed").await;

    // Three of four files. One of them is cut off first, another one has too many bytes.
    offer().await;
    let third = device.offer().await;
    assert_eq!(third.files[2].path, ".._.._.._evil.bat");
    _ = third.answer.send(Answer::Accept {
        files: Some(vec![0, 1, 3]),
        folder: None,
        replace: false,
    });
    assert!(guest.until("running").await.contains("[0,1,3]"));
    assert_eq!(guest.ask("PUT", "file/0", &photo[..MB + 9]).await.status, 400);
    assert_eq!(
        guest.ask("PUT", "file/1", &[&photo[..], b"more"].concat()).await.status,
        413
    );
    assert_eq!(guest.ask("PUT", "file/2", b"bad").await.status, 400);
    assert_eq!(guest.ask("PUT", "file/0", &photo).await.status, 204);
    assert_eq!(guest.ask("PUT", "file/1", &photo).await.status, 204);
    guest.until("done").await;
    // The refused offers have left their own news.
    let received = loop {
        match device.event().await {
            Event::Received(received) => break received,
            Event::Failed { reason, .. } => panic!("{reason}"),
            _ => {}
        }
    };
    assert_eq!(
        (received.files, received.bytes, received.failed.len()),
        (3, 2 * photo.len() as u64, 0)
    );
    let names: Vec<_> = list_names(&device.downloads());
    assert_eq!(names, ["empty.txt", "image (2).jpg", "image.jpg"]);
    assert_eq!(std::fs::read(device.downloads().join("image (2).jpg")).unwrap(), photo);
    assert_eq!(
        device.node.devices(|devices| devices.iter().count()),
        0,
        "guests are not remembered"
    );

    // Closing the page in the middle leaves nothing behind.
    offer().await;
    yes(device.offer().await);
    guest.until("running").await;
    guest.ask("PUT", "file/0", &photo[..MB + 9]).await;
    drop(invitation);
    assert!(device.failure().await.contains("cancelled"));
    assert_eq!(
        list_names(&device.downloads()).len(),
        4,
        "only another empty file is new"
    );
}

fn list_names(folder: &std::path::Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).unwrap().flatten();
    let mut names: Vec<_> = files.map(|file| file.file_name().into_string().unwrap()).collect();
    names.sort();
    names
}
