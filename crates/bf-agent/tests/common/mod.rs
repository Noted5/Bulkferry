//! Agents that are used through their pipe, exactly as the window does it.
#![allow(dead_code, unused_imports)]

pub use bf_agent::{Buttons, Host, Note, Options, Updates};
pub use bf_core::devices::Trust;
pub use bf_core::settings::{Existing, Happening, Settings, Shortcut};
pub use bf_ipc::{Command, Place, Push, Show, Stage, State, Update};
pub use bf_lan::Listen;
pub use std::collections::BTreeMap;
pub use std::net::{IpAddr, Ipv4Addr};
pub use std::path::{Path, PathBuf};
pub use std::sync::Arc;
pub use std::sync::Mutex;
pub use std::sync::atomic::{AtomicBool, Ordering};
pub use std::sync::mpsc::{Receiver, Sender, channel};
pub use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub enum Heard {
    Window,
    Note(Note),
    Withdrawn(String),
    Sound(Happening),
    Reveal(PathBuf),
    Copied(String),
    Quit,
}

pub struct Ears(pub Sender<Heard>, pub Arc<AtomicBool>);

/// The safe of the system. It outlives an agent.
pub static SECRETS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

impl Host for Ears {
    fn open_window(&mut self, _front: bool) -> Result<bool, String> {
        _ = self.0.send(Heard::Window);
        Ok(true)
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
    fn copy(&mut self, text: &str) -> Result<(), String> {
        _ = self.0.send(Heard::Copied(text.into()));
        Ok(())
    }
    fn secret(&self, name: &str) -> Option<String> {
        SECRETS.lock().unwrap().get(name).cloned()
    }
    fn set_secret(&mut self, name: &str, secret: Option<&str>) -> Result<(), String> {
        let mut secrets = SECRETS.lock().unwrap();
        match secret {
            Some(secret) => _ = secrets.insert(name.into(), secret.into()),
            None => _ = secrets.remove(name),
        }
        Ok(())
    }
    fn quit(&mut self) {
        _ = self.0.send(Heard::Quit);
    }
}

pub struct Agent {
    pub home: PathBuf,
    /// Whether a game is running.
    pub game: Arc<AtomicBool>,
    pub heard: Receiver<Heard>,
}

impl Agent {
    pub async fn start(home: PathBuf, name: &str) -> Self {
        let settings = Settings {
            name: name.into(),
            welcomed: true,
            port: 0,
            download_dir: Some(home.join("downloads")),
            ..Settings::default()
        };
        bf_core::settings::save(&home, &settings).unwrap();
        Self::resume(home).await
    }

    pub async fn resume(home: PathBuf) -> Self {
        let (send, heard) = channel();
        let game = Arc::<AtomicBool>::default();
        Self::with(options(&home), home, send, heard, game).await
    }

    pub async fn with(
        options: Options,
        home: PathBuf,
        send: Sender<Heard>,
        heard: Receiver<Heard>,
        game: Arc<AtomicBool>,
    ) -> Self {
        // Several agents and servers share the limit of this one program.
        #[cfg(target_os = "macos")]
        bf_agent::macos::allow_many_files();
        let mut tries = 0;
        let again = || Options {
            data_dir: options.data_dir.clone(),
            updates: options.updates.clone(),
            ..options
        };
        // The one before may still hold the pipe or the port.
        while let Err(problem) = bf_agent::start(again(), Ears(send.clone(), game.clone())).await {
            tries += 1;
            assert!(tries < 50, "{problem:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Self { home, game, heard }
    }

    pub async fn ask(&self, command: Command) -> Result<Option<String>, String> {
        let home = self.home.clone();
        let reply = tokio::task::spawn_blocking(move || bf_ipc::send(&home, command));
        reply
            .await
            .unwrap()
            .map(|reply| reply.id)
            .map_err(|error| error.to_string())
    }

    pub fn window(&self) -> Window {
        let (send, pushes) = channel();
        let watch = bf_ipc::watch(&self.home).unwrap();
        std::thread::spawn(move || watch.into_iter().try_for_each(|push| send.send(push)));
        Window {
            pushes,
            state: State::default(),
        }
    }

    /// Waits for something that a person would notice.
    pub fn hear(&self, wanted: impl Fn(&Heard) -> bool) -> Heard {
        loop {
            let heard = self.heard.recv_timeout(Duration::from_secs(20)).expect("nothing heard");
            if wanted(&heard) {
                return heard;
            }
        }
    }
}

pub struct Window {
    pub pushes: Receiver<Push>,
    pub state: State,
}

impl Window {
    pub fn until(&mut self, wanted: impl Fn(&State) -> bool) -> &State {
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

    pub fn show(&mut self) -> (Show, Place) {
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

pub fn options(home: &Path) -> Options {
    Options {
        data_dir: home.into(),
        listen: Listen::Only(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        discovery: false,
        localsend: None,
        updates: None,
    }
}

pub fn port(home: &Path) -> u16 {
    let state = bf_ipc::watch(home).unwrap().find_map(|push| match push {
        Push::State(state) if state.port != 0 => Some(state),
        _ => None,
    });
    state.unwrap().port
}

pub fn write(path: &Path, size: usize) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![7; size]).unwrap();
    path.to_owned()
}
