//! A device that breaks the rules. Nothing it does may write outside the chosen folder,
//! bother the owner without need, or stop other transfers.

mod common;

use bs_core::devices::DeviceId;
use bs_lan::BLOCK;
use bs_lan::identity::Identity;
use bs_lan::internals::*;
use bs_lan::message::{Accept, File, Hello, Hex, LARGE, Message, Offer, Reason};
use common::*;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

struct Attacker {
    tls: Tls,
    to: SocketAddr,
    _dir: tempfile::TempDir,
}

impl Attacker {
    fn new(victim: &Device) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let tls = Tls::new(&Identity::load_or_create(dir.path()).unwrap()).unwrap();
        Self {
            tls,
            to: (HERE, victim.node.port()).into(),
            _dir: dir,
        }
    }

    async fn open(&self, kind: u8) -> Stream {
        let (mut stream, _): (_, DeviceId) = self
            .tls
            .connect(TcpStream::connect(self.to).await.unwrap())
            .await
            .unwrap();
        stream.write_u8(kind).await.unwrap();
        stream
    }

    /// A control connection after a normal hello.
    async fn control(&self) -> Stream {
        let mut stream = self.open(KIND_CONTROL).await;
        stream
            .write_all(
                &Message::Hello(Hello {
                    name: "Evil\u{202e}\n".into(),
                    ..Hello::default()
                })
                .encode(),
            )
            .await
            .unwrap();
        assert!(matches!(read(&mut stream).await, Some(Message::Hello(_))));
        stream
    }

    async fn data(&self, transfer: Hex<16>, token: Hex<32>) -> Stream {
        let mut stream = self.open(KIND_DATA).await;
        stream.write_all(&transfer.0).await.unwrap();
        stream.write_all(&token.0).await.unwrap();
        stream
    }

    async fn offer(&self, files: Vec<File>) -> Stream {
        let mut stream = self.control().await;
        stream.write_all(&Message::Offer(offer(files)).encode()).await.unwrap();
        stream.flush().await.unwrap();
        stream
    }
}

fn offer(files: Vec<File>) -> Offer {
    Offer {
        transfer: Hex([7; 16]),
        files,
    }
}

fn file(path: &str, size: u64) -> File {
    File {
        path: path.into(),
        size: Some(size),
        ..File::default()
    }
}

/// The next message, or `None` if the connection was closed.
async fn read(stream: &mut Stream) -> Option<Message> {
    let read = async {
        loop {
            let length = stream.read_u32().await.ok()?;
            let mut body = vec![0; length as usize];
            stream.read_exact(&mut body).await.ok()?;
            match Message::decode(&body).unwrap() {
                Message::Ping | Message::Progress { .. } => {}
                message => return Some(message),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(15), read)
        .await
        .expect("no reaction")
}

async fn closed(mut stream: Stream) -> bool {
    let mut rest = Vec::new();
    // Without a flush, the end of the data can stay on this side.
    _ = stream.flush().await;
    tokio::time::timeout(Duration::from_secs(15), stream.read_to_end(&mut rest))
        .await
        .is_ok()
}

fn block(file: u32, offset: u64, data: &[u8]) -> Vec<u8> {
    let mut bytes = [0; HEADER];
    Header {
        file,
        offset,
        length: data.len() as u32,
        hash: blake3::hash(data).into(),
    }
    .write(&mut bytes);
    [&bytes[..], data].concat()
}

async fn victim() -> (tempfile::TempDir, Device) {
    let dir = tempfile::tempdir().unwrap();
    let victim = Device::start(&dir.path().join("home"), "Victim", 0).await;
    (dir, victim)
}

/// Other devices can still send.
async fn still_works(dir: &tempfile::TempDir, victim: &mut Device) {
    let friend = Device::start(&dir.path().join("friend"), "Friend", 0).await;
    let outgoing = friend
        .node
        .send(victim.target(), files(&[write(dir.path(), "friendly.txt", 9)]), vec![]);
    yes(victim.offer().await);
    finish(outgoing).await.unwrap();
    victim.received().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn broken_first_messages() {
    let (dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);

    // Not TLS at all.
    let mut plain = TcpStream::connect(attacker.to).await.unwrap();
    plain.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    let mut rest = Vec::new();
    _ = tokio::time::timeout(Duration::from_secs(5), plain.read_to_end(&mut rest))
        .await
        .expect("stays open");

    let text = |body: &str| [&(body.len() as u32).to_be_bytes()[..], body.as_bytes()].concat();
    let messages = [
        text("{"),
        text("[]"),
        text(r#"{"v":1}"#),
        text(r#"{"v":2,"type":"hello"}"#),
        text(r#"{"v":1,"type":"something new"}"#),
        text(&"[".repeat(100_000)),
        text(r#"{"v":1,"type":"offer","transfer":"00","files":[]}"#),
        Message::Offer(offer(vec![file("a", 1)])).encode(),
        // Announces 4 GB.
        vec![255; 20],
    ];
    for message in messages {
        let mut stream = attacker.open(KIND_CONTROL).await;
        stream.write_all(&message).await.unwrap();
        assert!(
            closed(stream).await,
            "{}",
            String::from_utf8_lossy(&message[..message.len().min(60)])
        );
    }
    assert!(closed(attacker.open(99).await).await, "an unknown kind of connection");
    assert!(victim.events.try_recv().is_err(), "the owner was bothered");
    still_works(&dir, &mut victim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn offers_with_dangerous_content_never_reach_the_owner() {
    let (dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);
    let bad = [
        vec![],
        vec![file("../evil.txt", 1)],
        vec![file("a/../../evil.txt", 1)],
        vec![file("/etc/passwd", 1)],
        vec![file("", 1)],
        vec![file("good.txt", 1), file("a//b", 1)],
        vec![file("huge", u64::MAX)],
        vec![file("a", 1 << 50), file("b", 1 << 63), file("c", 1 << 63)],
        vec![File {
            path: "no size".into(),
            ..File::default()
        }],
        vec![File {
            dir: true,
            ..file("folder with data", 5)
        }],
        vec![File {
            estimate: Some(1),
            ..file("both", 5)
        }],
        vec![file("x", 0); 100_001],
    ];
    for files in bad {
        let name = files.first().map(|f| f.path.clone());
        let mut stream = attacker.offer(files).await;
        let answer = read(&mut stream).await;
        assert!(
            matches!(
                answer,
                Some(Message::Decline {
                    reason: Reason::Invalid
                })
            ),
            "{name:?}: {answer:?}"
        );
    }
    // Larger than any message may be.
    let mut stream = attacker.control().await;
    stream.write_all(&(LARGE as u32 + 1).to_be_bytes()).await.unwrap();
    assert!(closed(stream).await);
    assert!(victim.events.try_recv().is_err(), "the owner was bothered");
    assert!(!victim.downloads().exists());
    still_works(&dir, &mut victim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_device_cannot_flood_the_owner_with_offers() {
    let (dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);
    let mut open = Vec::new();
    for _ in 0..3 {
        open.push(attacker.offer(vec![file("a", 1)]).await);
        let offer = victim.offer().await;
        assert_eq!(offer.peer.name.lines().count(), 1);
        assert!(!offer.peer.name.contains('\u{202e}'));
        // Keep the question open.
        std::mem::forget(offer);
    }
    let mut fourth = attacker.offer(vec![file("a", 1)]).await;
    assert!(matches!(
        read(&mut fourth).await,
        Some(Message::Decline { reason: Reason::Busy })
    ));
    // Others are not affected.
    still_works(&dir, &mut victim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_device_cannot_flood_the_owner_with_texts() {
    let (dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);
    let mut shown = 0;
    for _ in 0..15 {
        let mut stream = attacker.control().await;
        stream
            .write_all(&Message::Text { body: "buy".into() }.encode())
            .await
            .unwrap();
        stream.flush().await.unwrap();
        match read(&mut stream).await {
            Some(Message::Complete { .. }) => shown += 1,
            Some(Message::Decline { reason: Reason::Busy }) => {}
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(shown, 10);
    while let Ok(event) = victim.events.try_recv() {
        assert!(matches!(event, bs_lan::Event::Text { .. }));
        shown -= 1;
    }
    assert_eq!(shown, 0);
    still_works(&dir, &mut victim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn data_connections_get_nothing_for_free() {
    let (dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);
    let size = 2 * BLOCK as u64 + 10;
    let list = vec![
        file("wanted.bin", size),
        file("unwanted.bin", 10),
        File {
            dir: true,
            ..file("folder", 0)
        },
    ];
    let list = list
        .into_iter()
        .map(|f| if f.dir { File { size: None, ..f } } else { f })
        .collect();
    let mut control = attacker.offer(list).await;
    let question = victim.offer().await;
    let transfer = question.transfer;
    _ = question.answer.send(bs_lan::Answer::Accept {
        files: Some(vec![0, 2]),
        folder: None,
        replace: false,
    });
    let Some(Message::Accept(Accept { token, files, have })) = read(&mut control).await else {
        panic!()
    };
    assert_eq!(
        (files, have.len()),
        (vec![(0, 1), (2, 3)], 1),
        "the folder is there already"
    );

    let wrong = {
        let mut token = token;
        token.0[31] ^= 1;
        token
    };
    assert!(closed(attacker.data(transfer, wrong).await).await, "a wrong token");
    assert!(
        closed(attacker.data(Hex([8; 16]), token).await).await,
        "an unknown transfer"
    );
    let thief = Attacker::new(&victim);
    assert!(
        closed(thief.data(transfer, token).await).await,
        "a stolen token on another device"
    );

    let good: Vec<u8> = (0..BLOCK).map(|i| i as u8).collect();
    let mut long = [0; HEADER];
    Header::marker(0, BLOCK as u32 + 1).write(&mut long);
    let attempts = [
        ("a file that was not accepted", block(1, 0, &good[..10])),
        ("a folder", block(2, 0, &good[..10])),
        ("an unknown file", block(77, 0, &good[..10])),
        ("beyond the end", block(0, 3 * BLOCK as u64, &good)),
        ("far beyond the end", block(0, u64::MAX - 5, &good)),
        ("between two blocks", block(0, 5, &good)),
        ("too short", block(0, 0, &good[..100])),
        ("the last block too long", block(0, 2 * BLOCK as u64, &good)),
        ("a block above the limit", long.to_vec()),
    ];
    for (what, bytes) in attempts {
        let mut stream = attacker.data(transfer, token).await;
        assert_eq!(stream.read_u8().await.unwrap(), ANSWER_OK);
        _ = stream.write_all(&bytes).await;
        assert!(closed(stream).await, "{what}");
    }

    // Damaged data stays missing, and a second copy of a block changes nothing.
    let mut stream = attacker.data(transfer, token).await;
    assert_eq!(stream.read_u8().await.unwrap(), ANSWER_OK);
    let mut damaged = block(0, 0, &good);
    damaged[HEADER + 9] ^= 1;
    stream.write_all(&damaged).await.unwrap();
    stream.write_all(&block(0, BLOCK as u64, &good)).await.unwrap();
    stream
        .write_all(&block(0, BLOCK as u64, &vec![1; BLOCK]))
        .await
        .unwrap();
    let mut end = [0; HEADER];
    Header::marker(END, 0).write(&mut end);
    stream.write_all(&end).await.unwrap();
    stream.flush().await.unwrap();
    assert_eq!(stream.read_u8().await.unwrap(), ANSWER_OK);
    control.write_all(&Message::Finish.encode()).await.unwrap();
    control.flush().await.unwrap();
    let Some(Message::Missing { have }) = read(&mut control).await else {
        panic!()
    };
    assert_eq!(have[0], (0, vec![(1, 2)]));

    let mut stream = attacker.data(transfer, token).await;
    stream.write_all(&block(0, 0, &good)).await.unwrap();
    stream
        .write_all(&block(0, 2 * BLOCK as u64, &good[..10]))
        .await
        .unwrap();
    stream.write_all(&end).await.unwrap();
    stream.flush().await.unwrap();
    assert_eq!(
        [stream.read_u8().await.unwrap(), stream.read_u8().await.unwrap()],
        [ANSWER_OK; 2]
    );
    control.write_all(&Message::Finish.encode()).await.unwrap();
    control.flush().await.unwrap();
    assert!(matches!(read(&mut control).await, Some(Message::Complete { failed }) if failed.is_empty()));
    victim.received().await;
    let arrived = std::fs::read(victim.downloads().join("wanted.bin")).unwrap();
    assert!(arrived == [&good[..], &good, &good[..10]].concat());
    assert_eq!(list_names(&victim), ["folder", "wanted.bin"]);
    still_works(&dir, &mut victim).await;
}

fn list_names(device: &Device) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(device.downloads())
        .unwrap()
        .flatten()
        .collect::<Vec<_>>();
    names.sort_by_key(|entry| entry.file_name());
    names
        .iter()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zip_cannot_grow_beyond_its_announcement() {
    let (_dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);
    let zip = File {
        path: "bomb.zip".into(),
        estimate: Some(1000),
        ..File::default()
    };
    let mut control = attacker.offer(vec![zip]).await;
    let question = victim.offer().await;
    let transfer = question.transfer;
    yes(question);
    let Some(Message::Accept(accept)) = read(&mut control).await else {
        panic!()
    };
    for (what, bytes) in [
        ("too much", block(0, 0, &[1; 1001])),
        ("a gap", block(0, 500, &[1; 100])),
    ] {
        let mut stream = attacker.data(transfer, accept.token).await;
        stream.write_all(&bytes).await.unwrap();
        assert!(closed(stream).await, "{what}");
    }
    control.write_all(&Message::Cancel.encode()).await.unwrap();
    control.flush().await.unwrap();
    victim.failure().await;
    assert!(list(&victim.downloads()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_connections_are_closed_and_make_room() {
    let (dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);
    let start = Instant::now();
    let mut silent = Vec::new();
    for _ in 0..80 {
        silent.push(TcpStream::connect(attacker.to).await.unwrap());
    }
    let mut buffer = [0];
    for mut stream in silent {
        let read = tokio::time::timeout(Duration::from_secs(15), stream.read(&mut buffer)).await;
        assert!(matches!(read.expect("still open"), Ok(0) | Err(_)));
    }
    assert!(start.elapsed() < Duration::from_secs(14));
    still_works(&dir, &mut victim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_list_arrives() {
    let (_dir, mut victim) = victim().await;
    let attacker = Attacker::new(&victim);
    for _ in 0..5 {
        let files = (0..50_000).map(|i| file(&format!("folder/{i}"), 1)).collect();
        let _control = attacker.offer(files).await;
        assert_eq!(victim.offer().await.files.len(), 50_000);
    }
}
