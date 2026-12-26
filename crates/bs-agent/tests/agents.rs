//! Two agents on one computer, each used through its pipe, exactly as the window does it.

use bs_agent::{Buttons, Host, Note, Options, Updates};
use bs_core::devices::Trust;
use bs_core::settings::{Existing, Happening, Settings, Shortcut};
use bs_ipc::{Command, Place, Push, Show, Stage, State, Update};
use bs_lan::Listen;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
enum Heard {
    Window,
    Note(Note),
    Withdrawn(String),
    Sound(Happening),
    Reveal(PathBuf),
    Quit,
}

struct Ears(Sender<Heard>, Arc<AtomicBool>);

impl Host for Ears {
    fn open_window(&mut self, _front: bool) -> Result<(), String> {
        _ = self.0.send(Heard::Window);
        Ok(())
    }
    fn notify(&mut self, note: Note) {
        _ = self.0.send(Heard::Note(note));
    }
    fn withdraw(&mut self, id: &str) {
        _ = self.0.send(Heard::Withdrawn(id.into()));
    }
    fn play(&mut self, what: Happening, _volume: u8) {
        _ = self.0.send(Heard::Sound(what));
    }
    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        _ = self.0.send(Heard::Reveal(path.into()));
        Ok(())
    }
    fn busy(&self) -> bool {
        self.1.load(Ordering::Relaxed)
    }
    fn set_shortcut(&mut self, keys: Option<Shortcut>) -> Result<(), String> {
        // As if another program had this one.
        let taken = keys.is_some_and(|keys| keys.key == 0x41);
        if taken { Err("taken".into()) } else { Ok(()) }
    }
    fn quit(&mut self) {
        _ = self.0.send(Heard::Quit);
    }
}

struct Agent {
    home: PathBuf,
    /// Whether a game is running.
    game: Arc<AtomicBool>,
    heard: Receiver<Heard>,
}

impl Agent {
    async fn start(home: PathBuf, name: &str) -> Self {
        let settings = Settings {
            name: name.into(),
            welcomed: true,
            port: 0,
            download_dir: Some(home.join("downloads")),
            ..Settings::default()
        };
        bs_core::settings::save(&home, &settings).unwrap();
        Self::resume(home).await
    }

    async fn resume(home: PathBuf) -> Self {
        let (send, heard) = channel();
        let game = Arc::<AtomicBool>::default();
        Self::with(options(&home), home, send, heard, game).await
    }

    async fn with(
        options: Options,
        home: PathBuf,
        send: Sender<Heard>,
        heard: Receiver<Heard>,
        game: Arc<AtomicBool>,
    ) -> Self {
        let mut tries = 0;
        let again = || Options {
            data_dir: options.data_dir.clone(),
            updates: options.updates.clone(),
            ..options
        };
        // The one before may still hold the pipe or the port.
        while let Err(problem) = bs_agent::start(again(), Ears(send.clone(), game.clone())).await {
            tries += 1;
            assert!(tries < 50, "{problem:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Self { home, game, heard }
    }

    async fn ask(&self, command: Command) -> Result<Option<String>, String> {
        let home = self.home.clone();
        let reply = tokio::task::spawn_blocking(move || bs_ipc::send(&home, command));
        reply
            .await
            .unwrap()
            .map(|reply| reply.id)
            .map_err(|error| error.to_string())
    }

    fn window(&self) -> Window {
        let (send, pushes) = channel();
        let watch = bs_ipc::watch(&self.home).unwrap();
        std::thread::spawn(move || watch.into_iter().try_for_each(|push| send.send(push)));
        Window {
            pushes,
            state: State::default(),
        }
    }

    /// Waits for something that a person would notice.
    fn hear(&self, wanted: impl Fn(&Heard) -> bool) -> Heard {
        loop {
            let heard = self.heard.recv_timeout(Duration::from_secs(20)).expect("nothing heard");
            if wanted(&heard) {
                return heard;
            }
        }
    }
}

struct Window {
    pushes: Receiver<Push>,
    state: State,
}

impl Window {
    fn until(&mut self, wanted: impl Fn(&State) -> bool) -> &State {
        let end = Instant::now() + Duration::from_secs(20);
        while !wanted(&self.state) {
            let left = end.saturating_duration_since(Instant::now());
            match self.pushes.recv_timeout(left) {
                Ok(Push::State(state)) => self.state = *state,
                Ok(Push::Show(..)) => {}
                Err(_) => panic!("this never happened: {:#?}", self.state),
            }
        }
        &self.state
    }

    fn show(&mut self) -> (Show, Place) {
        loop {
            match self
                .pushes
                .recv_timeout(Duration::from_secs(20))
                .expect("nothing to show")
            {
                Push::State(state) => self.state = *state,
                Push::Show(show, place) => return (show, place),
            }
        }
    }
}

fn options(home: &Path) -> Options {
    Options {
        data_dir: home.into(),
        listen: Listen::Only(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        discovery: false,
        updates: None,
    }
}

fn port(home: &Path) -> u16 {
    let state = bs_ipc::watch(home).unwrap().find_map(|push| match push {
        Push::State(state) if state.port != 0 => Some(state),
        _ => None,
    });
    state.unwrap().port
}

fn write(path: &Path, size: usize) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![7; size]).unwrap();
    path.to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn from_selection_to_open_folder() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let picked = dir.path().join("picked");
    let paths = vec![write(&picked.join("photo.jpg"), 3_000_000), picked.join("Trip")];
    write(&picked.join("Trip/film.mp4"), 2_000_000);

    // A right-click starts the window, which then learns what was selected.
    alex.ask(Command::Open(Show::Send(paths.clone()), Place::Centre))
        .await
        .unwrap();
    alex.hear(|heard| *heard == Heard::Window);
    let mut window = alex.window();
    assert_eq!(window.show(), (Show::Send(paths.clone()), Place::Centre));
    alex.ask(Command::Shown).await.unwrap();

    let address = format!("127.0.0.1:{}", port(&sam.home));
    let to = alex.ask(Command::Find(address)).await.unwrap().unwrap();
    let person = &window.until(|state| !state.nearby.is_empty()).nearby[0];
    assert_eq!((person.name.as_str(), &person.id, person.known), ("Sam", &to, false));

    let last = |state: &State| state.transfers.last().map(|transfer| transfer.stage.clone());
    let send = |paths: &[PathBuf], zip| Command::Send {
        to: vec![to.clone()],
        paths: paths.to_vec(),
        zip,
    };
    let id = alex.ask(send(&paths, false)).await.unwrap().unwrap();
    // The other side gets a sound, a notification, and a window that does not take the keyboard.
    sam.hear(|heard| *heard == Heard::Sound(Happening::Incoming));
    let Heard::Note(note) = sam.hear(|heard| matches!(heard, Heard::Note(_))) else {
        unreachable!()
    };
    assert_eq!(
        (note.title.as_str(), note.buttons),
        ("Alex wants to send you 2 files", Buttons::Offer)
    );
    sam.hear(|heard| *heard == Heard::Window);
    let mut other = sam.window();
    assert_eq!(other.show(), (Show::Offer(note.id.clone()), Place::Quiet));
    sam.ask(Command::Shown).await.unwrap();
    let offer = other.until(|state| !state.offers.is_empty()).offers[0].clone();
    assert_eq!((offer.count, offer.total, offer.taken), (2, 5_000_000, 0));
    window.until(|state| last(state) == Some(Stage::Asking));
    sam.ask(Command::Accept {
        offer: offer.id.clone(),
        files: None,
        replace: None,
    })
    .await
    .unwrap();

    let sent = window.until(|state| last(state) == Some(Stage::Done)).transfers[0].clone();
    assert_eq!(
        (sent.id, sent.bytes, sent.count, sent.receiving),
        (id, 5_000_000, 2, false)
    );
    alex.hear(|heard| *heard == Heard::Sound(Happening::Sent));
    let got = other.until(|state| state.transfers.iter().any(|t| t.stage == Stage::Done));
    assert!(got.offers.is_empty() && got.transfers[0].receiving);
    assert_eq!(got.transfers[0].files.len(), 2);
    sam.hear(|heard| matches!(heard, Heard::Note(note) if note.buttons == Buttons::OpenFolder));
    sam.ask(Command::Reveal(offer.id)).await.unwrap();
    let Heard::Reveal(path) = sam.hear(|heard| matches!(heard, Heard::Reveal(_))) else {
        unreachable!()
    };
    assert!(path.starts_with(sam.home.join("downloads")) && path.exists());
    assert_eq!(
        std::fs::read(sam.home.join("downloads/Trip/film.mp4")).unwrap().len(),
        2_000_000
    );

    // As a zip, into another folder, with a name that is taken, and only after "No" the first time.
    let id = alex.ask(send(&paths, true)).await.unwrap().unwrap();
    let offer = other.until(|state| !state.offers.is_empty()).offers[0].clone();
    assert_eq!(offer.files[0].path, "picked.zip");
    assert!(offer.from.known);
    sam.ask(Command::Decline(offer.id)).await.unwrap();
    window.until(|state| matches!(last(state), Some(Stage::Failed(_))));
    alex.hear(|heard| matches!(heard, Heard::Note(note) if note.buttons == Buttons::Retry));
    other.until(|state| state.offers.is_empty());
    alex.ask(Command::Retry(id.clone())).await.unwrap();
    let offer = other.until(|state| !state.offers.is_empty()).offers[0].clone();
    let folder = dir.path().join("elsewhere");
    write(&folder.join("picked.zip"), 9);
    sam.ask(Command::Folder {
        offer: offer.id.clone(),
        folder: folder.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        other
            .until(|state| state.offers.first().is_some_and(|offer| offer.folder == folder))
            .offers[0]
            .taken,
        1
    );
    sam.ask(Command::Accept {
        offer: offer.id,
        files: None,
        replace: Some(false),
    })
    .await
    .unwrap();
    window.until(|state| last(state) == Some(Stage::Done));
    assert!(folder.join("picked (2).zip").exists());
    window.until(|state| state.transfers.len() == 2);
    alex.ask(Command::Dismiss(id)).await.unwrap();
    window.until(|state| state.transfers.len() == 1);

    // A trusted device is not asked about, and a blocked one gets nowhere.
    let me = other.state.devices[0].id.clone();
    let trust = |trust| Command::Trust {
        device: me.clone(),
        trust,
    };
    sam.ask(trust(Trust::Trusted)).await.unwrap();
    alex.ask(send(&paths[..1], false)).await.unwrap();
    window.until(|state| state.transfers.len() == 2 && last(state) == Some(Stage::Done));
    assert!(other.until(|state| state.transfers.len() == 3).offers.is_empty());
    sam.ask(trust(Trust::Blocked)).await.unwrap();
    alex.ask(send(&paths[..1], false)).await.unwrap();
    window.until(|state| matches!(last(state), Some(Stage::Failed(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn settings_apply_at_once_and_stay() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alex");
    std::fs::create_dir(&home).unwrap();
    let alex = Agent::resume(home.clone()).await;
    let mut window = alex.window();
    assert_eq!(window.show(), (Show::Home, Place::Centre));
    // Nothing listens before the first screen was seen.
    assert!(!window.state.online && !window.state.settings.welcomed);
    assert!(matches!(
        bs_agent::start(options(&home), Ears(channel().0, Arc::default())).await,
        Err(bs_agent::Problem::AlreadyRunning)
    ));

    let mut settings = window.state.settings.clone();
    settings.name = "  ".into();
    assert!(alex.ask(Command::Save(Box::new(settings.clone()))).await.is_err());
    (settings.name, settings.welcomed) = (" Alex ".into(), true);
    (settings.port, settings.existing) = (0, Existing::Ask);
    alex.ask(Command::Save(Box::new(settings))).await.unwrap();
    let state = window.until(|state| state.online);
    assert_eq!(
        (state.settings.name.as_str(), state.addresses.is_empty()),
        ("Alex", false)
    );
    // Keys that are taken or would block typing change nothing.
    for key in [0x41, 0x0D] {
        let mut settings = window.state.settings.clone();
        settings.shortcut = Some(Shortcut {
            key,
            ..Shortcut::default()
        });
        assert!(alex.ask(Command::Save(Box::new(settings))).await.is_err());
    }
    alex.ask(Command::Online(false)).await.unwrap();
    assert!(window.until(|state| !state.online).addresses.is_empty());
    alex.ask(Command::Play(Happening::Failed)).await.unwrap();
    alex.hear(|heard| *heard == Heard::Sound(Happening::Failed));

    alex.ask(Command::Quit).await.unwrap();
    alex.hear(|heard| *heard == Heard::Quit);
    let again = Agent::resume(home).await;
    let mut window = again.window();
    window.show();
    let settings = &window.state.settings;
    assert_eq!(
        (settings.name.as_str(), settings.online, settings.existing),
        ("Alex", false, Existing::Ask)
    );
}

impl Agent {
    /// Finds another one, which then is in the list. Returns its short ID.
    async fn find(&self, other: &Agent) -> String {
        let address = format!("127.0.0.1:{}", port(&other.home));
        self.ask(Command::Find(address)).await.unwrap().unwrap()
    }

    async fn send(&self, to: &[&String], paths: &[PathBuf]) -> String {
        let command = Command::Send {
            to: to.iter().map(|to| (*to).clone()).collect(),
            paths: paths.to_vec(),
            zip: false,
        };
        self.ask(command).await.unwrap().unwrap()
    }

    /// Takes the next offer.
    async fn accept(&self) {
        let Heard::Note(note) = self.hear(|heard| matches!(heard, Heard::Note(note) if note.buttons == Buttons::Offer))
        else {
            unreachable!()
        };
        let command = Command::Accept {
            offer: note.id,
            files: None,
            replace: None,
        };
        self.ask(command).await.unwrap();
        self.hear(|heard| matches!(heard, Heard::Note(note) if note.buttons == Buttons::OpenFolder));
    }

    async fn quit(self) -> PathBuf {
        self.ask(Command::Quit).await.unwrap();
        self.hear(|heard| *heard == Heard::Quit);
        self.home
    }
}

fn stages(state: &State) -> Vec<Stage> {
    state.transfers.iter().map(|transfer| transfer.stage.clone()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn files_and_texts_for_several_people() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let kim = Agent::start(dir.path().join("kim"), "Kim").await;
    let (to_sam, to_kim) = (alex.find(&sam).await, alex.find(&kim).await);
    let mut window = alex.window();
    let file = [write(&dir.path().join("a.jpg"), 1_000_000)];
    alex.send(&[&to_sam, &to_kim], &file).await;
    kim.accept().await;
    // One person says no, which does not matter for the other one.
    window.until(|state| stages(state).contains(&Stage::Done) && stages(state).contains(&Stage::Asking));
    let mut other = sam.window();
    let offer = other.until(|state| !state.offers.is_empty()).offers[0].id.clone();
    sam.ask(Command::Decline(offer)).await.unwrap();
    window.until(|state| matches!(stages(state)[0], Stage::Failed(_)));
    let unknown = Command::Send {
        to: vec![to_kim.clone(), "0123456789abcdef".into()],
        paths: file.to_vec(),
        zip: false,
    };
    assert!(alex.ask(unknown).await.is_err());
    assert_eq!(window.state.transfers.len(), 2, "either all or nobody");

    let text = |to: &[&String]| Command::Text {
        to: to.iter().map(|to| (*to).clone()).collect(),
        body: "https://example.com".into(),
    };
    alex.ask(text(&[&to_sam, &to_kim])).await.unwrap();
    assert_eq!(
        other.until(|state| !state.texts.is_empty()).texts[0].body,
        "https://example.com"
    );

    // Both know each other now, so the speed can be measured.
    alex.ask(Command::Check(to_kim.clone())).await.unwrap();
    let done = |state: &State| state.check.as_ref().and_then(|check| check.result.clone());
    let result = done(window.until(|state| done(state).is_some())).unwrap().unwrap();
    assert!(result.there > 0 && result.back > 0);
    kim.quit().await;
    let problem = alex.ask(text(&[&to_kim])).await.unwrap_err();
    assert!(problem.contains("Not sent to Kim"), "{problem}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn files_wait_until_the_device_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let paths = [
        write(&dir.path().join("a.jpg"), 2_000_000),
        write(&dir.path().join("b.txt"), 10),
    ];
    let to = alex.find(&sam).await;
    alex.send(&[&to], &paths[..1]).await;
    sam.accept().await;
    // The same port after the restart, like in real life.
    let same = Settings {
        port: port(&sam.home),
        ..bs_core::settings::load(&sam.home).unwrap()
    };
    let home = sam.quit().await;
    bs_core::settings::save(&home, &same).unwrap();

    // The list still says that Sam is there. After the failure, the person lets it wait.
    let id = alex.send(&[&to], &paths[..1]).await;
    let mut window = alex.window();
    window.until(|state| state.transfers.len() == 2 && matches!(stages(state)[1], Stage::Failed(_)));
    alex.ask(Command::Wait(id)).await.unwrap();
    window.until(|state| stages(state)[1] == Stage::Waiting);
    // Now it is known to be away, so the next one waits at once.
    window.until(|state| state.nearby.is_empty());
    alex.send(&[&to], &paths[1..]).await;
    window.until(|state| state.transfers.len() == 3 && stages(state)[2] == Stage::Waiting);
    let list = alex.home.join("waiting.json");
    while std::fs::read_to_string(&list).is_ok_and(|text| text.matches("made").count() < 2) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // A restart forgets nothing. One file changes meanwhile, so it must not simply be sent.
    drop(window);
    let alex = Agent::resume(alex.quit().await).await;
    let mut window = alex.window();
    window.until(|state| stages(state) == [Stage::Waiting, Stage::Waiting]);
    write(&paths[1], 11);
    let sam = Agent::resume(home).await;
    sam.accept().await;
    window.until(|state| stages(state)[0] == Stage::Done && matches!(stages(state)[1], Stage::Failed(_)));
    let Heard::Note(note) = alex.hear(|heard| matches!(heard, Heard::Note(note) if note.buttons == Buttons::Retry))
    else {
        unreachable!()
    };
    assert!(note.body.contains("changed"), "{}", note.body);
    assert_eq!(std::fs::read_to_string(&list).unwrap().trim(), "[]");
    alex.ask(Command::Retry(note.id)).await.unwrap();
    sam.accept().await;
    window.until(|state| stages(state) == [Stage::Done, Stage::Done]);
    assert_eq!(std::fs::read(sam.home.join("downloads/b.txt")).unwrap().len(), 11);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_game_is_not_disturbed() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let to = alex.find(&sam).await;
    sam.game.store(true, Ordering::Relaxed);
    alex.send(&[&to], &[write(&dir.path().join("a.jpg"), 1000)]).await;
    let mut window = alex.window();
    window.until(|state| stages(state) == [Stage::Asking]);
    std::thread::sleep(Duration::from_secs(4));
    assert!(sam.heard.try_recv().is_err(), "it was not quiet");
    // The tray icon shows it all the time.
    let state = bs_ipc::watch(&sam.home).unwrap().find_map(|push| match push {
        Push::State(state) => Some(state),
        Push::Show(..) => None,
    });
    assert_eq!(state.unwrap().offers.len(), 1);
    sam.game.store(false, Ordering::Relaxed);
    sam.hear(|heard| *heard == Heard::Sound(Happening::Incoming));
    sam.accept().await;
    window.until(|state| stages(state) == [Stage::Done]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_page_for_a_guest_closes_with_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let mut window = alex.window();
    window.show();
    let missing = Command::Invite(Some(vec![dir.path().join("missing")]));
    assert!(alex.ask(missing).await.is_err());
    let files = vec![write(&dir.path().join("a.jpg"), 1000)];
    alex.ask(Command::Invite(Some(files))).await.unwrap();
    let guest = window.until(|state| state.guest.is_some()).guest.clone().unwrap();
    assert_eq!((guest.files, guest.browser), (1, None));
    let host = guest.address.split('/').nth(2).unwrap().to_owned();
    assert!(std::net::TcpStream::connect(&host).is_ok());
    alex.ask(Command::Invite(None)).await.unwrap();
    window.until(|state| state.guest.is_none());

    // Whoever closes the window must not leave a door open.
    alex.ask(Command::Invite(Some(vec![]))).await.unwrap();
    let guest = window.until(|state| state.guest.is_some()).guest.clone().unwrap();
    let host = guest.address.split('/').nth(2).unwrap().to_owned();
    let home = alex.home.clone();
    drop((window, alex));
    // The test window lives in a thread that ends with the next news.
    bs_ipc::send(&home, Command::Online(false)).unwrap();
    bs_ipc::send(&home, Command::Online(true)).unwrap();
    let mut tries = 0;
    while std::net::TcpStream::connect(&host).is_ok() {
        tries += 1;
        assert!(tries < 50, "the page is still there");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quiet_ends_while_a_transfer_is_still_running() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let to = alex.find(&sam).await;
    let slow = Settings {
        speed_limit: Some(1_000_000),
        ..alex.window().until(|state| state.online).settings.clone()
    };
    alex.ask(Command::Save(Box::new(slow))).await.unwrap();
    alex.send(&[&to], &[write(&dir.path().join("film.mp4"), 12_000_000)])
        .await;
    let mut window = sam.window();
    let offer = window.until(|state| !state.offers.is_empty()).offers[0].id.clone();
    let accept = Command::Accept {
        offer,
        files: None,
        replace: None,
    };
    sam.ask(accept).await.unwrap();
    window.until(|state| stages(state) == [Stage::Running]);
    while sam.heard.try_recv().is_ok() {}
    sam.game.store(true, Ordering::Relaxed);
    alex.send(&[&to], &[write(&dir.path().join("a.jpg"), 1000)]).await;
    window.until(|state| !state.offers.is_empty());
    std::thread::sleep(Duration::from_secs(1));
    assert!(sam.heard.try_recv().is_err(), "it was not quiet");
    sam.game.store(false, Ordering::Relaxed);
    sam.hear(|heard| *heard == Heard::Sound(Happening::Incoming));
    // The news are read up to now.
    while let Ok(Push::State(state)) = window.pushes.try_recv() {
        window.state = *state;
    }
    assert_eq!(
        stages(&window.state),
        [Stage::Running],
        "it only woke up after the transfer"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_ends_without_a_word() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let to = alex.find(&sam).await;
    let file = [write(&dir.path().join("a.jpg"), 1000)];
    alex.send(&[&to], &file).await;
    let mut window = sam.window();
    let offer = window.until(|state| !state.offers.is_empty()).offers[0].id.clone();
    // A file has the name of the folder.
    let folder = file[0].join("folder");
    let (id, files) = (offer.clone(), None);
    sam.ask(Command::Folder { offer: id, folder }).await.unwrap();
    let accept = Command::Accept {
        offer: offer.clone(),
        files,
        replace: None,
    };
    sam.ask(accept).await.unwrap();
    let Heard::Note(note) = sam.hear(|heard| matches!(heard, Heard::Note(note) if note.title.starts_with("Not")))
    else {
        unreachable!()
    };
    assert_eq!(
        (note.id.as_str(), note.title.as_str()),
        (offer.as_str(), "Not received from Alex")
    );
    // The window has gone to this transfer, so it has to find it there.
    let shown = &window.until(|state| !state.transfers.is_empty()).transfers[0];
    assert_eq!(shown.id, offer);
    assert!(matches!(&shown.stage, Stage::Failed(reason) if reason.contains("Choose another folder")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nobody_stays_in_the_list_after_leaving() {
    let dir = tempfile::tempdir().unwrap();
    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let paths = [write(&dir.path().join("a.jpg"), 1000)];
    let to = alex.find(&sam).await;
    alex.send(&[&to], &paths).await;
    sam.accept().await;
    // Sam leaves while no window is open. The first news still show them, and then somebody checks.
    sam.quit().await;
    let mut window = alex.window();
    window.until(|state| state.nearby.len() == 1);
    window.until(|state| state.nearby.is_empty());
    alex.send(&[&to], &paths).await;
    window.until(|state| state.transfers.len() == 2 && stages(state)[1] == Stage::Waiting);
    // Forgetting Sam ends what waits for them.
    alex.ask(Command::Forget(to)).await.unwrap();
    window.until(|state| stages(state)[1] == Stage::Cancelled && state.devices.is_empty());
}

/// As if there were releases on GitHub.
struct Releases {
    newest: Mutex<Result<Option<String>, String>>,
    damaged: AtomicBool,
    installed: Mutex<Option<bool>>,
}

impl Updates for Releases {
    fn check(&self) -> Result<Option<String>, String> {
        self.newest.lock().unwrap().clone()
    }
    fn download(&self, progress: &mut dyn FnMut(u8)) -> Result<(), String> {
        (0..=10).for_each(|part| progress(part * 10));
        if self.damaged.load(Ordering::Relaxed) {
            Err("damaged".into())
        } else {
            Ok(())
        }
    }
    fn install(&self, window: bool) -> Result<(), String> {
        *self.installed.lock().unwrap() = Some(window);
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_version_waits_for_the_person_and_for_transfers() {
    let dir = tempfile::tempdir().unwrap();
    let releases = Arc::new(Releases {
        newest: Mutex::new(Err("no connection".into())),
        damaged: AtomicBool::new(true),
        installed: Mutex::default(),
    });
    let home = dir.path().join("alex");
    // The first start only writes the settings.
    Agent::start(home.clone(), "Alex").await.quit().await;
    let (send, heard) = channel();
    let updates = Some(releases.clone() as Arc<dyn Updates>);
    let with = Options {
        updates,
        ..options(&home)
    };
    let alex = Agent::with(with, home, send, heard, Arc::default()).await;
    let sam = Agent::start(dir.path().join("sam"), "Sam").await;
    let mut window = alex.window();
    window.until(|state| state.update == Update::Unknown);
    assert!(alex.ask(Command::InstallUpdate).await.is_err(), "nothing was found yet");
    let look = || alex.ask(Command::LookForUpdate);
    look().await.unwrap();
    window.until(|state| state.update == Update::Failed("no connection".into()));
    *releases.newest.lock().unwrap() = Ok(None);
    look().await.unwrap();
    window.until(|state| state.update == Update::Newest);
    *releases.newest.lock().unwrap() = Ok(Some("9.0.0".into()));
    look().await.unwrap();
    window.until(|state| state.update == Update::Found("9.0.0".into()));

    // A damaged download changes nothing.
    alex.ask(Command::InstallUpdate).await.unwrap();
    window.until(|state| state.update == Update::Failed("damaged".into()));
    releases.damaged.store(false, Ordering::Relaxed);
    look().await.unwrap();
    window.until(|state| matches!(state.update, Update::Found(_)));

    // While something is on its way, the installer has to wait.
    let to = alex.find(&sam).await;
    alex.send(&[&to], &[write(&dir.path().join("a.jpg"), 1000)]).await;
    window.until(|state| stages(state) == [Stage::Asking]);
    alex.ask(Command::InstallUpdate).await.unwrap();
    window.until(|state| state.update == Update::Ready("9.0.0".into()));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(*releases.installed.lock().unwrap(), None);
    sam.accept().await;
    alex.hear(|heard| *heard == Heard::Quit);
    assert_eq!(*releases.installed.lock().unwrap(), Some(true), "the window was open");
}
