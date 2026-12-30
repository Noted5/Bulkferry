//! Whole transfers between two devices.

mod common;

use bf_core::devices::Trust;
use bf_core::history::Direction;
use bf_lan::message::Reason;
use bf_lan::{Answer, Error, Event, Phase, Target, What};
use common::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const MB: usize = 1 << 20;

async fn pair() -> (tempfile::TempDir, Device, Device) {
    let dir = tempfile::tempdir().unwrap();
    let sender = Device::start(&dir.path().join("sender"), "Sender", 0).await;
    let receiver = Device::start(&dir.path().join("receiver"), "Receiver", 0).await;
    (dir, sender, receiver)
}

#[tokio::test(flavor = "multi_thread")]
async fn files_and_folders_arrive_complete() {
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    write(&from, "Holiday/Day 1/photo.jpg", 3 * MB + 17);
    write(&from, "Holiday/Day 1/exact.bin", 2 * MB);
    write(&from, "Holiday/empty.txt", 0);
    std::fs::create_dir_all(from.join("Holiday/Nothing here/deep")).unwrap();
    let single = write(&from, "日本語 ü.txt", 5);
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    std::fs::File::options()
        .write(true)
        .open(&single)
        .unwrap()
        .set_modified(time)
        .unwrap();

    let selected = vec![from.join("Holiday"), single];
    let outgoing = sender.node.send(receiver.target(), files(&selected), selected.clone());
    let offer = receiver.offer().await;
    assert_eq!((offer.peer.name.as_str(), offer.peer.standing.known), ("Sender", false));
    assert_eq!((offer.files.len(), offer.total), (5, (5 * MB + 22) as u64));
    assert!(offer.free.unwrap() > 0);
    // Nothing may be written before somebody says yes.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!receiver.downloads().exists());
    yes(offer);

    let report = finish(outgoing).await.unwrap();
    assert_eq!(
        (report.files, report.bytes, report.resumed, report.failed.len()),
        (5, (5 * MB + 22) as u64, 0, 0)
    );
    let received = receiver.received().await;
    assert_eq!(
        (received.files, received.bytes, received.peer_name.as_str()),
        (5, report.bytes, "Sender")
    );
    assert_eq!(list(&receiver.downloads()), list(&from));
    let arrived = std::fs::metadata(receiver.downloads().join("日本語 ü.txt")).unwrap();
    assert_eq!(arrived.modified().unwrap(), time);
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        assert_eq!(arrived.file_attributes() & 2, 0, "still hidden");
        let zone = std::fs::read_to_string(receiver.downloads().join("日本語 ü.txt:Zone.Identifier")).unwrap();
        assert!(zone.contains("ZoneId=3"));
    }
    // Both sides know each other now, and both have it in their history.
    assert!(sender.node.devices(|d| d.standing(receiver.node.id(), "").known));
    assert!(receiver.node.devices(|d| d.standing(sender.node.id(), "").known));
    let sent = sender.node.history(|h| h.entries().unwrap()).remove(0);
    assert_eq!(
        (sent.direction, sent.sources, sent.problem),
        (Direction::Sent, selected, None)
    );
    let entry = receiver.node.history(|h| h.entries().unwrap()).remove(0);
    assert_eq!(
        (entry.direction, entry.files, entry.problem),
        (Direction::Received, 5, None)
    );
    assert!(list(&receiver.home.join("data/unfinished")).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_answer_decides() {
    let (dir, sender, mut receiver) = pair().await;
    let paths: Vec<_> = (0..5).map(|i| write(dir.path(), &format!("{i}.txt"), 100)).collect();
    let send = || sender.node.send(receiver.target(), files(&paths), vec![]);

    let outgoing = send();
    _ = receiver.offer().await.answer.send(Answer::Decline);
    assert!(matches!(finish(outgoing).await, Err(Error::Declined(Reason::Declined))));
    assert!(!receiver.downloads().exists());

    // Only some of the files, in another folder, while a file with the same name exists.
    let folder = receiver.home.join("other");
    write(&folder, "3.txt", 7);
    let before = list(&folder);
    let send = || sender.node.send(receiver.target(), files(&paths), vec![]);
    let outgoing = send();
    let offer = receiver.offer().await;
    _ = offer.answer.send(Answer::Accept {
        files: Some(vec![3, 1, 3, 99]),
        folder: Some(folder.clone()),
        replace: false,
    });
    assert_eq!(finish(outgoing).await.unwrap().files, 2);
    receiver.received().await;
    let after = list(&folder);
    assert_eq!(after.len(), 3);
    assert!(after.contains(&before[0]), "the old file changed");
    assert!(folder.join("1.txt").exists() && folder.join("3 (2).txt").exists());

    // Nothing at all counts as done.
    let send = || sender.node.send(receiver.target(), files(&paths), vec![]);
    let outgoing = send();
    let offer = receiver.offer().await;
    _ = offer.answer.send(Answer::Accept {
        files: Some(vec![]),
        folder: None,
        replace: false,
    });
    assert_eq!(finish(outgoing).await.unwrap().files, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn trusted_and_blocked_devices_do_not_ask() {
    let (dir, sender, mut receiver) = pair().await;
    let path = write(dir.path(), "a.txt", 100);
    let id = sender.node.id();
    receiver.node.devices(|d| d.remember(id, "Sender").unwrap());
    receiver.node.devices(|d| d.set_trust(id, Trust::Trusted).unwrap());
    let outgoing = sender
        .node
        .send(receiver.target(), files(std::slice::from_ref(&path)), vec![]);
    finish(outgoing).await.unwrap();
    // `received` fails if the person was asked.
    receiver.received().await;

    receiver.node.devices(|d| d.set_trust(id, Trust::Blocked).unwrap());
    let outgoing = sender.node.send(receiver.target(), files(&[path]), vec![]);
    assert!(matches!(finish(outgoing).await, Err(Error::Declined(Reason::Declined))));
    let outgoing = sender.node.send(receiver.target(), What::Text("hello".into()), vec![]);
    assert!(matches!(finish(outgoing).await, Err(Error::Declined(Reason::Declined))));
    assert!(receiver.events.try_recv().is_err(), "the owner was bothered");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_known_name_with_another_id_gives_a_warning() {
    let (dir, _, mut receiver) = pair().await;
    let real = Device::start(&dir.path().join("real"), "Mac", 0).await;
    let fake = Device::start(&dir.path().join("fake"), "mac ", 0).await;
    receiver.node.devices(|d| d.remember(real.node.id(), "Mac").unwrap());
    for (device, expected) in [(&real, (true, false)), (&fake, (false, true))] {
        let _outgoing = device
            .node
            .send(receiver.target(), files(&[write(dir.path(), "a", 1)]), vec![]);
        let standing = receiver.offer().await.peer.standing;
        assert_eq!((standing.known, standing.name_taken), expected);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_survives_a_broken_network() {
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    write(&from, "big.bin", 60 * MB + 5);
    (0..300).for_each(|i| _ = write(&from, &format!("small/{i}.txt"), 2000 + i));
    let wire = Wire::new(
        (HERE, receiver.node.port()).into(),
        vec![4, 9, 10, 21, 33, 34, 50]
            .into_iter()
            .map(|c| c * MB as u64)
            .collect(),
    )
    .await;
    let paths = [from.join("big.bin"), from.join("small")];
    let outgoing = sender.node.send(wire.target(&receiver), files(&paths), vec![]);
    let mut progress = outgoing.progress.clone();
    let reconnected = tokio::spawn(async move { progress.wait_for(|p| p.phase == Phase::Reconnecting).await.is_ok() });
    yes(receiver.offer().await);
    let report = finish(outgoing).await.unwrap();
    assert!(report.failed.is_empty());
    assert!(reconnected.await.unwrap(), "the wire was never cut");
    receiver.received().await;
    assert_eq!(list(&receiver.downloads()), list(&from));
    // Every cut may repeat what was on its way, but never the whole file.
    let carried = wire.carried.load(Ordering::Relaxed);
    assert!(
        carried < 60 * MB as u64 * 3 / 2 + 7 * 8 * 4 * MB as u64,
        "{} MB for 60",
        carried / MB as u64
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_survives_a_restart_of_both_sides() {
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    write(&from, "big.bin", 80 * MB);
    write(&from, "folder/a.txt", 10);
    write(&from, "folder/b.bin", 3 * MB);
    sender.node.set_speed_limit(Some(30 * MB as u64));
    let paths = [from.join("folder"), from.join("big.bin")];
    let mut outgoing = sender.node.send(receiver.target(), files(&paths), vec![]);
    yes(receiver.offer().await);
    outgoing.progress.wait_for(|p| p.bytes > 20 * MB as u64).await.unwrap();

    // The receiver goes away, and part of what it wrote is damaged.
    let (home, port) = (receiver.home.clone(), receiver.node.port());
    drop(receiver);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let part = std::fs::read_dir(home.join("downloads"))
        .unwrap()
        .flatten()
        .map(|e| e.path());
    let part = part
        .into_iter()
        .find(|p| p.to_string_lossy().ends_with(".bspart"))
        .unwrap();
    let file = std::fs::File::options().write(true).open(part).unwrap();
    std::io::Seek::seek(&mut &file, std::io::SeekFrom::Start(3 * MB as u64)).unwrap();
    std::io::Write::write_all(&mut &file, b"damaged").unwrap();
    drop(file);

    let mut receiver = Device::start(&home, "Receiver", port).await;
    outgoing
        .progress
        .wait_for(|p| p.phase == Phase::Sending && p.bytes > 30 * MB as u64)
        .await
        .unwrap();
    // Now the sender goes away, too, and the same files are sent again.
    outgoing.result.abort();
    drop(sender);
    let sender = Device::start(&dir.path().join("sender"), "Sender", 0).await;
    let wire = Wire::new((HERE, port).into(), vec![]).await;
    let outgoing = sender.node.send(wire.target(&receiver), files(&paths), vec![]);
    let report = finish(outgoing).await.unwrap();
    assert!(report.failed.is_empty());
    receiver.received().await;
    assert_eq!(list(&receiver.downloads()), list(&from));
    assert_eq!(report.bytes, 83 * MB as u64 + 10);
    let resumed = report.resumed / MB as u64;
    assert!((25..83).contains(&resumed), "{resumed} MB were there already");
    let carried = wire.carried.load(Ordering::Relaxed);
    assert!(carried < 60 * MB as u64, "sent {} MB again", carried / MB as u64);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_leaves_nothing_unfinished() {
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    write(&from, "folder/deep/big.bin", 80 * MB);
    sender.node.set_speed_limit(Some(20 * MB as u64));
    for by_sender in [true, false] {
        let mut outgoing = sender
            .node
            .send(receiver.target(), files(&[from.join("folder")]), vec![]);
        yes(receiver.offer().await);
        let Event::Started { cancel, .. } = receiver.event().await else {
            panic!()
        };
        outgoing.progress.wait_for(|p| p.bytes > 4 * MB as u64).await.unwrap();
        if by_sender {
            outgoing.cancel.cancel()
        } else {
            cancel.cancel()
        }
        let result = finish(outgoing).await;
        assert!(
            matches!(result, Err(Error::Cancelled { by_other }) if by_other != by_sender),
            "{result:?}"
        );
        receiver.failure().await;
        assert_eq!(list(&receiver.downloads()), Vec::<String>::new());
        assert!(list(&receiver.home.join("data/unfinished")).is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offer_can_be_taken_back() {
    let (dir, sender, mut receiver) = pair().await;
    let outgoing = sender
        .node
        .send(receiver.target(), files(&[write(dir.path(), "a", 1)]), vec![]);
    let _offer = receiver.offer().await;
    outgoing.cancel.cancel();
    assert!(matches!(
        finish(outgoing).await,
        Err(Error::Cancelled { by_other: false })
    ));
    assert!(matches!(receiver.event().await, Event::OfferGone { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zip_arrives_even_after_a_break() {
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    write(&from, "Trip/a.jpg", 12 * MB);
    std::fs::write(from.join("Trip/text.txt"), "hello ".repeat(100_000)).unwrap();
    let wire = Wire::new((HERE, receiver.node.port()).into(), vec![5 * MB as u64]).await;
    let list = bf_core::sources::collect(&[from.join("Trip")]).files;
    let outgoing = sender
        .node
        .send(wire.target(&receiver), What::Zip("Trip.zip".into(), list), vec![]);
    let offer = receiver.offer().await;
    assert_eq!(
        (offer.files.len(), offer.files[0].path.as_str(), offer.files[0].size),
        (1, "Trip.zip", None)
    );
    yes(offer);
    finish(outgoing).await.unwrap();
    let received = receiver.received().await;
    let bytes = std::fs::read(receiver.downloads().join("Trip.zip")).unwrap();
    assert_eq!(received.bytes, bytes.len() as u64);
    // The names stand in the list at the end, and the first file is stored without changes.
    let end = &bytes[bytes.len() - 400..];
    assert!(end.windows(13).any(|w| w == b"Trip/text.txt"));
    let photo = std::fs::read(from.join("Trip/a.jpg")).unwrap();
    assert!(bytes.windows(64).take(200).any(|w| w == &photo[..64]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_or_missing_file_fails_alone() {
    let (dir, sender, mut receiver) = pair().await;
    let paths: Vec<_> = ["a", "b", "c"]
        .iter()
        .map(|name| write(dir.path(), name, 3 * MB))
        .collect();
    let outgoing = sender.node.send(receiver.target(), files(&paths), vec![]);
    let offer = receiver.offer().await;
    std::fs::write(&paths[1], "changed").unwrap();
    std::fs::remove_file(&paths[2]).unwrap();
    yes(offer);
    let report = finish(outgoing).await.unwrap();
    let failed: Vec<_> = report.failed.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!((report.files, failed), (1, vec!["b", "c"]));
    assert_eq!(receiver.received().await.failed.len(), 2);
    assert_eq!(list(&receiver.downloads()).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn text_and_wrong_targets() {
    let (dir, sender, mut receiver) = pair().await;
    let send = |target: Target, text: &str| finish(sender.node.send(target, What::Text(text.into()), vec![]));
    send(receiver.target(), "https://share.example.com").await.unwrap();
    let Event::Text { peer, body } = receiver.event().await else {
        panic!()
    };
    assert_eq!(
        (peer.name.as_str(), body.as_str()),
        ("Sender", "https://share.example.com")
    );
    assert!(matches!(
        send(receiver.target(), &"x".repeat(70_000)).await,
        Err(Error::Local(_))
    ));

    let wrong = Target {
        id: Some(sender.node.id().to_string()),
        ..receiver.target()
    };
    assert!(matches!(send(wrong, "x").await, Err(Error::WrongDevice)));
    assert!(
        matches!(send(sender.target(), "x").await, Err(Error::Local(_))),
        "to itself"
    );
    let nobody = Target {
        addresses: vec![(HERE, 1).into()],
        id: None,
        localsend: false,
    };
    assert!(matches!(send(nobody, "x").await, Err(Error::Unreachable(_))));
    let looked = sender.node.look(&receiver.target()).await.unwrap();
    assert_eq!((looked.name.as_str(), looked.id), ("Receiver", receiver.node.id()));
    drop(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn several_receivers_and_a_speed_limit() {
    let (dir, sender, mut first) = pair().await;
    let mut second = Device::start(&dir.path().join("second"), "Second", 0).await;
    let path = write(&dir.path().join("from"), "a.bin", 10 * MB);
    sender.node.set_speed_limit(Some(10 * MB as u64));
    let start = Instant::now();
    let outgoing = [&first, &second].map(|d| sender.node.send(d.target(), files(std::slice::from_ref(&path)), vec![]));
    // The same files to the same device a second time would only disturb the first.
    yes(first.offer().await);
    yes(second.offer().await);
    let again = sender
        .node
        .send(first.target(), files(std::slice::from_ref(&path)), vec![]);
    assert!(matches!(finish(again).await, Err(Error::AlreadyRunning)));
    for outgoing in outgoing {
        finish(outgoing).await.unwrap();
    }
    let seconds = start.elapsed().as_secs_f64();
    assert!((1.7..4.0).contains(&seconds), "20 MB at 10 MB/s took {seconds:.1} s");
    first.received().await;
    second.received().await;
    assert_eq!(list(&first.downloads()), list(&second.downloads()));
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_sorted_replaced_or_kept() {
    use bf_core::settings::{Settings, Sort};
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    let paths = [
        write(&from, "photo.jpg", 100),
        write(&from, "notes.xyz", 5),
        write(&from, "Trip/film.mp4", 50),
    ];
    let paths = [paths[0].clone(), paths[1].clone(), from.join("Trip")];
    let base = receiver.downloads();
    let settings = |sort| Settings {
        name: "Receiver".into(),
        download_dir: Some(base.clone()),
        sort,
        ..Settings::default()
    };
    let content = |name: &str| std::fs::read(base.join(name)).map_or(0, |bytes| bytes.len());

    receiver.node.set_settings(settings(Sort::Type));
    for (replace, taken) in [(false, 0), (true, 3), (false, 3)] {
        let outgoing = sender.node.send(receiver.target(), files(&paths), vec![]);
        let offer = receiver.offer().await;
        assert_eq!(offer.taken, taken);
        std::fs::write(base.join("Pictures/photo.jpg"), "old").ok();
        _ = offer.answer.send(Answer::Accept {
            files: None,
            folder: None,
            replace,
        });
        finish(outgoing).await.unwrap();
        let received = receiver.received().await;
        assert_eq!((received.files, received.failed.len()), (3, 0));
        assert!(received.saved.starts_with(&base) && received.saved.exists());
        assert_eq!(content("Pictures/photo (2).jpg") > 0, taken == 3 && !replace);
        // The third round keeps the old picture and adds a second one.
        assert_eq!(
            content("Pictures/photo.jpg"),
            if replace || taken == 0 { 100 } else { 3 }
        );
        assert_eq!((content("Other/notes.xyz"), content("Trip/film.mp4")), (5, 50));
    }

    // A folder that somebody picked by hand is used as it is.
    let outgoing = sender.node.send(receiver.target(), files(&paths[..1]), vec![]);
    let mut offer = receiver.offer().await;
    let other = dir.path().join("other");
    offer.choose_folder(other.clone());
    assert_eq!((offer.taken, &offer.folder), (0, &other));
    _ = offer.answer.send(Answer::Accept {
        files: None,
        folder: Some(other.clone()),
        replace: false,
    });
    finish(outgoing).await.unwrap();
    assert_eq!(receiver.received().await.saved, other.join("photo.jpg"));

    receiver.node.set_settings(settings(Sort::Date));
    let outgoing = sender.node.send(receiver.target(), files(&paths[..1]), vec![]);
    yes(receiver.offer().await);
    finish(outgoing).await.unwrap();
    let day = receiver.received().await.folder;
    assert_eq!(
        (day.parent(), day.join("photo.jpg").exists()),
        (Some(base.as_path()), true)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_can_change_while_it_runs() {
    use bf_core::settings::Settings;
    use bf_lan::Listen;
    let (dir, sender, mut receiver) = pair().await;
    let mut picture = b"\xFF\xD8\xFF".to_vec();
    picture.resize(60_000, 7);
    receiver.node.set_picture(Some(&picture));
    let target = receiver.target();
    let peer = sender.node.look(&target).await.unwrap();
    assert_eq!(peer.picture.as_deref(), Some(&picture[..]));
    receiver.node.set_picture(Some(b"<svg onload='bad()'/>"));
    assert_eq!(sender.node.look(&target).await.unwrap().picture, None);

    receiver.node.set_picture(Some(&picture));
    let port = receiver.node.port();
    receiver.node.set_settings(Settings {
        name: "Secret name".into(),
        anonymous: true,
        port,
        download_dir: Some(receiver.downloads()),
        ..Settings::default()
    });
    let peer = sender.node.look(&target).await.unwrap();
    assert_eq!((peer.name.as_str(), peer.picture.is_none()), ("Anonymous", true));

    receiver.node.listen(Listen::Off).await.unwrap();
    assert_eq!(receiver.node.port(), 0);
    assert!(sender.node.look(&target).await.is_err());
    receiver.node.listen(Listen::Only(HERE)).await.unwrap();
    assert_eq!(receiver.node.port(), port);

    // Offline in the middle of a transfer only pauses it.
    let big = write(dir.path(), "big.bin", 40 * MB);
    sender.node.set_speed_limit(Some(30 * MB as u64));
    let mut outgoing = sender.node.send(target, files(&[big]), vec![]);
    yes(receiver.offer().await);
    outgoing.progress.wait_for(|p| p.bytes > 5 * MB as u64).await.unwrap();
    receiver.node.listen(Listen::Off).await.unwrap();
    outgoing
        .progress
        .wait_for(|p| p.phase == Phase::Reconnecting)
        .await
        .unwrap();
    receiver.node.listen(Listen::Only(HERE)).await.unwrap();
    finish(outgoing).await.unwrap();
    assert_eq!(receiver.received().await.bytes, 40 * MB as u64);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_transfer_can_be_cancelled() {
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    write(&from, "folder/big.bin", 40 * MB);
    sender.node.set_speed_limit(Some(20 * MB as u64));
    let wire = Wire::new((HERE, receiver.node.port()).into(), vec![8 * MB as u64]).await;
    let outgoing = sender
        .node
        .send(wire.target(&receiver), files(&[from.join("folder")]), vec![]);
    yes(receiver.offer().await);
    let Event::Started { cancel, .. } = receiver.event().await else {
        panic!()
    };
    while !matches!(receiver.event().await, Event::Paused { .. }) {}
    cancel.cancel();
    // At once, not only when the sender comes back.
    let gone = tokio::time::timeout(Duration::from_millis(700), receiver.failure()).await;
    assert_eq!(gone.expect("nothing happened"), "Cancelled");
    assert_eq!(list(&receiver.downloads()), Vec::<String>::new());
    // The sender hears about it, and nobody is asked a second time.
    let result = finish(outgoing).await;
    assert!(matches!(result, Err(Error::Cancelled { by_other: true })), "{result:?}");
    assert!(receiver.events.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_cannot_be_used_is_reported() {
    let (dir, sender, mut receiver) = pair().await;
    let file = write(dir.path(), "a.txt", 10);
    let outgoing = sender
        .node
        .send(receiver.target(), files(std::slice::from_ref(&file)), vec![]);
    // There is a file where the folder should be.
    let answer = Answer::Accept {
        files: None,
        folder: Some(file.join("folder")),
        replace: false,
    };
    _ = receiver.offer().await.answer.send(answer);
    let Event::NotStarted { peer, reason, .. } = receiver.event().await else {
        panic!()
    };
    assert_eq!(peer.name, "Sender");
    assert!(reason.contains("Choose another folder"), "{reason}");
    assert!(finish(outgoing).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn old_leftovers_disappear_even_while_offline() {
    let (dir, sender, mut receiver) = pair().await;
    let from = dir.path().join("from");
    write(&from, "big.bin", 40 * MB);
    sender.node.set_speed_limit(Some(20 * MB as u64));
    let mut outgoing = sender
        .node
        .send(receiver.target(), files(&[from.join("big.bin")]), vec![]);
    yes(receiver.offer().await);
    outgoing.progress.wait_for(|p| p.bytes > 4 * MB as u64).await.unwrap();
    outgoing.result.abort();
    drop(sender);
    while !matches!(receiver.event().await, Event::Paused { .. }) {}
    let home = receiver.home.clone();
    drop(receiver);
    let notes = home.join("data/unfinished");
    // As if it had been interrupted two days ago.
    let plan = std::fs::read_dir(&notes).unwrap().flatten().map(|entry| entry.path());
    let plan = plan
        .into_iter()
        .find(|path| path.extension().unwrap() == "json")
        .unwrap();
    assert!(!list(&home.join("downloads")).is_empty());
    let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(&plan).unwrap()).unwrap();
    value["created"] = 0.into();
    std::fs::write(&plan, value.to_string()).unwrap();
    let start = async || {
        let mut config = bf_lan::Config::new(home.join("data"), Default::default());
        config.listen = bf_lan::Listen::Off;
        bf_lan::Node::start(config).await.unwrap().0
    };
    // Something came just now, so it is a large transfer that takes days and not a leftover.
    let node = start().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!list(&notes).is_empty() && !list(&home.join("downloads")).is_empty());
    drop(node);
    let log = std::fs::File::options().write(true).open(plan.with_extension("log"));
    log.unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    let _node = start().await;
    for _ in 0..50 {
        if list(&notes).is_empty() && list(&home.join("downloads")).is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{:?} {:?}", list(&notes), list(&home.join("downloads")));
}
