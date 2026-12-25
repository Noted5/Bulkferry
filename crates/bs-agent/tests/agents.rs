//! Two agents on one computer, each used through its pipe, exactly as the window does it.

use bs_agent::{Buttons, Host, Note, Options};
use bs_core::devices::Trust;
use bs_core::settings::{Existing, Happening, Settings};
use bs_ipc::{Command, Place, Push, Show, Stage, State};
use bs_lan::Listen;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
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

struct Ears(Sender<Heard>);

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
    fn quit(&mut self) {
        _ = self.0.send(Heard::Quit);
    }
}

struct Agent {
    home: PathBuf,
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
        bs_agent::start(options(&home), Ears(send)).await.unwrap();
        Self { home, heard }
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
        to: to.clone(),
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
        bs_agent::start(options(&home), Ears(channel().0)).await,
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
    alex.ask(Command::Online(false)).await.unwrap();
    assert!(window.until(|state| !state.online).addresses.is_empty());
    alex.ask(Command::Play(Happening::Failed)).await.unwrap();
    alex.hear(|heard| *heard == Heard::Sound(Happening::Failed));

    alex.ask(Command::Quit).await.unwrap();
    alex.hear(|heard| *heard == Heard::Quit);
    let mut tries = 0;
    while bs_ipc::watch(&home).is_ok() && tries < 50 {
        tries += 1;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let again = Agent::resume(home).await;
    let mut window = again.window();
    window.show();
    let settings = &window.state.settings;
    assert_eq!(
        (settings.name.as_str(), settings.online, settings.existing),
        ("Alex", false, Existing::Ask)
    );
}
