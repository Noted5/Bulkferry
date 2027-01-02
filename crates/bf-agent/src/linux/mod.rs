//! The agent on Linux. The icon, notifications, the safe for keys and the file manager are all reached over D-Bus.

mod desktop;
mod entries;
mod secret;
mod sound;
mod tray;

use crate::agent::Handle;
use crate::update::Updater;
use crate::view::View;
use crate::{Host, Note, Options, Problem};
use bf_core::settings::Happening;
use bf_core::store;
use bf_ipc::{Command, Place, Show, State};
use bf_lan::Listen;
use desktop::{Ask, Desktop};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read as _;
use std::os::unix::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, oneshot, watch};

/// Longer texts are cut off. They could not be sent anyway.
const MAX_TEXT: usize = 128 << 10;

const HELP: &str = "\
Bulkferry sends files to people nearby and makes links.

  bulkferry                Open the window
  bulkferry --send FILE... Open the window with these files. - reads them from the input, each ended by a zero byte
  bulkferry --copied       Open the window with what was copied. Give this command a key in the system settings
  bulkferry --background   Only start the icon
  bulkferry --quit         End Bulkferry
  bulkferry --uninstall    End it and remove its entries from file managers and from the start of the system
  bulkferry --version";

/// What has to be remembered only on this system.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    /// The person knows that there is no icon.
    no_icon: bool,
}

pub fn run() -> i32 {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let Some(data_dir) = bf_core::dirs::data_dir() else {
        eprintln!("This system does not say where settings belong. Set HOME");
        return 1;
    };
    let mut quiet = false;
    let mut updated = false;
    let show = match first.as_ref().map(|first| first.to_string_lossy()).as_deref() {
        None => Show::Home,
        Some("--background") => {
            quiet = true;
            Show::Home
        }
        // The version before this one starts it like that.
        Some("--updated") => {
            updated = true;
            quiet = arguments.next().is_some_and(|next| next == "--background");
            Show::Update
        }
        Some("--send") => match selection(arguments) {
            files if files.is_empty() => Show::Home,
            files => Show::Send(files),
        },
        Some("--copied") => copied(),
        Some("--quit") => {
            _ = bf_ipc::send(&data_dir, Command::Quit);
            return 0;
        }
        Some("--uninstall") => {
            _ = bf_ipc::send(&data_dir, Command::Quit);
            entries::remove_all();
            // The next start is a first one again.
            _ = std::fs::remove_file(data_dir.join("linux.json"));
            return 0;
        }
        Some("--version") => {
            println!("{} {}", bf_core::PRODUCT_NAME, bf_core::VERSION);
            return 0;
        }
        Some(_) => {
            println!("{HELP}");
            return i32::from(!matches!(
                first.and_then(|first| first.into_string().ok()).as_deref(),
                Some("--help" | "-h")
            ));
        }
    };
    let open = Command::Open(show, Place::Centre);
    if !quiet && bf_ipc::send(&data_dir, open.clone()).is_ok() {
        return 0;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(1 << 20)
        .enable_all()
        .build();
    let result = runtime.map_err(|error| error.to_string()).and_then(|runtime| {
        let result = runtime.block_on(start(data_dir, (!quiet).then_some(open), updated));
        runtime.shutdown_background();
        result
    });
    match result {
        Ok(()) => 0,
        Err(problem) => {
            eprintln!("Bulkferry cannot start. {problem}");
            1
        }
    }
}

/// The package with the part that the window needs, by the family of this system
fn webkit() -> &'static str {
    let system = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let family = system
        .lines()
        .filter(|line| line.starts_with("ID=") || line.starts_with("ID_LIKE="))
        .collect::<String>();
    let has = |name| family.contains(name);
    match () {
        () if has("debian") || has("ubuntu") => "libwebkit2gtk-4.1-0",
        () if has("fedora") || has("rhel") => "webkit2gtk4.1",
        () if has("suse") => "libwebkit2gtk-4_1-0",
        () => "webkit2gtk-4.1",
    }
}

/// The files that a file manager hands over.
fn selection(arguments: impl Iterator<Item = OsString>) -> Vec<PathBuf> {
    let mut files: Vec<OsString> = arguments.collect();
    if files.len() == 1 && files[0] == "-" {
        let mut bytes = Vec::new();
        _ = std::io::stdin().lock().read_to_end(&mut bytes);
        let paths = bytes.split(|byte| *byte == 0).filter(|path| !path.is_empty());
        files = paths.map(|path| OsString::from_vec(path.to_vec())).collect();
    }
    files
        .into_iter()
        .filter_map(|file| std::path::absolute(file).ok())
        .collect()
}

/// Something to open the window with. Without anything useful, it is the first screen.
fn copied() -> Show {
    let Ok(mut clipboard) = arboard::Clipboard::new() else {
        return Show::Home;
    };
    if let Ok(files) = clipboard.get().file_list()
        && !files.is_empty()
    {
        return Show::Send(files);
    }
    match clipboard.get_text() {
        Ok(text) if !text.trim().is_empty() => Show::Text(text.chars().take(MAX_TEXT).collect()),
        _ => Show::Home,
    }
}

async fn start(data_dir: PathBuf, first: Option<Command>, updated: bool) -> Result<(), String> {
    let notes_file = data_dir.join("linux.json");
    let new = !notes_file.exists();
    // Another agent may be running, and then its entries are the right ones.
    if bf_ipc::listener(&data_dir).is_err_and(|error| error.kind() == std::io::ErrorKind::AddrInUse) {
        return Ok(());
    }
    entries::repair(new);
    let bus = zbus::Connection::session().await.ok();
    let (view, views) = watch::channel(View::default());
    let (asks, asked) = mpsc::unbounded_channel();
    let handle = Arc::new(OnceLock::<Handle>::new());
    let quiet = Arc::default();
    let secrets = match &bus {
        // Without a server there is nothing to look for, and nobody is asked to unlock anything.
        Some(bus) if data_dir.join("servers.json").exists() || data_dir.join("server.json").exists() => {
            secret::all(bus).await
        }
        _ => HashMap::new(),
    };
    let desktop = Desktop::new(bus.clone(), handle.clone(), Arc::clone(&quiet));
    let (end, ended) = oneshot::channel();
    let host = Linux {
        asks: asks.clone(),
        view,
        bus: bus.clone(),
        secrets: Mutex::new(secrets),
        quiet,
        clipboard: None,
        autostart: entries::autostart(),
        menu: entries::menu(),
        folder: data_dir.clone(),
        end: Some(end),
    };
    let options = Options {
        updates: Updater::new(&data_dir).map(|updater| Arc::new(updater) as _),
        data_dir,
        listen: Listen::Everywhere,
        discovery: true,
        localsend: Some(bf_lan::LOCALSEND_PORT),
    };
    let agent = match crate::start(options, host).await {
        Ok(agent) => agent,
        // Two starts at the same moment. The other one won.
        Err(Problem::AlreadyRunning) => return Ok(()),
        Err(Problem::Other(problem)) => return Err(problem),
    };
    _ = handle.set(agent.clone());
    let mut notes: Notes = store::load(&notes_file).unwrap_or_default();
    if new {
        _ = store::save(&notes_file, &notes);
    }
    let desktop = tokio::spawn(desktop.run(asked));
    if updated {
        agent.send(Command::LookForUpdate);
        if first.is_none() {
            _ = asks.send(Ask::Show(crate::release::installed()));
        }
    }
    first.into_iter().for_each(|command| agent.send(command));
    let without = tokio::spawn(tray::run(agent.clone(), views, bus));
    let explain = {
        let asks = asks.clone();
        async move {
            if without.await.is_ok_and(|without| without) && !notes.no_icon {
                _ = asks.send(Ask::Show(tray::explain()));
                notes.no_icon = true;
                _ = store::save(&notes_file, &notes);
            }
            std::future::pending::<()>().await;
        }
    };
    let stop = async {
        let kinds = [SignalKind::terminate(), SignalKind::interrupt(), SignalKind::hangup()];
        let [mut first, mut second, mut third] = kinds.map(|kind| signal(kind).expect("signals work"));
        tokio::select! {
            _ = first.recv() => {}
            _ = second.recv() => {}
            _ = third.recv() => {}
        }
        agent.send(Command::Quit);
        std::future::pending::<()>().await;
    };
    tokio::select! {
        _ = ended => {}
        () = explain => {}
        () = stop => {}
    }
    // It takes back the notifications, because nobody would hear a click on them.
    _ = asks.send(Ask::End);
    _ = tokio::time::timeout(std::time::Duration::from_secs(2), desktop).await;
    Ok(())
}

struct Linux {
    asks: mpsc::UnboundedSender<Ask>,
    view: watch::Sender<View>,
    bus: Option<zbus::Connection>,
    /// Read once at the start, because the safe may ask for a password.
    secrets: Mutex<HashMap<String, String>>,
    /// The person has switched notifications off for now.
    quiet: Arc<std::sync::atomic::AtomicBool>,
    /// What was copied is gone as soon as this is.
    clipboard: Option<arboard::Clipboard>,
    autostart: bool,
    menu: bool,
    folder: PathBuf,
    end: Option<oneshot::Sender<()>>,
}

impl Host for Linux {
    fn open_window(&mut self, _front: bool) -> Result<bool, String> {
        let own = std::env::current_exe().map_err(|error| error.to_string())?;
        let program = own.with_file_name("bulkferry-window");
        let mut window = std::process::Command::new(&program);
        window.env("BULKFERRY_HOME", &self.folder).env(bf_ipc::OPENED, "1");
        // With the driver of NVIDIA, windows of WebKit stay empty otherwise.
        if Path::new("/proc/driver/nvidia/version").exists() {
            window.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        let mut child = window.spawn().map_err(|error| {
            format!(
                "{} cannot be started ({error}). Install Bulkferry again",
                program.display()
            )
        })?;
        let asks = self.asks.clone();
        // Otherwise it would stay in the list of processes after its end.
        std::thread::spawn(move || {
            // The system says so when a library is missing.
            if child.wait().is_ok_and(|status| status.code() == Some(127)) {
                _ = asks.send(Ask::Show(Note {
                    id: "window".into(),
                    title: "Bulkferry cannot show its window".into(),
                    body: format!("It needs WebKitGTK 4.1. Install the package {}", webkit()),
                    buttons: crate::Buttons::None,
                }));
            }
        });
        Ok(true)
    }

    fn changed(&mut self, state: &State) {
        let view = View::new(state);
        self.view.send_if_modified(|shown| {
            let new = *shown != view;
            *shown = view;
            new
        });
    }

    fn notify(&mut self, note: Note) {
        _ = self.asks.send(Ask::Show(note));
    }

    fn withdraw(&mut self, id: &str) {
        _ = self.asks.send(Ask::Remove(id.to_owned()));
    }

    fn play(&mut self, what: Happening, volume: u8) {
        sound::play(what, volume);
    }

    /// Programs cannot see here whether another one fills the screen. "Do not disturb" of the desktop counts.
    fn busy(&self) -> bool {
        self.quiet.load(std::sync::atomic::Ordering::Relaxed) || desktop::gnome_is_quiet()
    }

    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        _ = self.asks.send(Ask::Reveal(path.to_owned()));
        Ok(())
    }

    fn autostart(&self) -> bool {
        self.autostart
    }

    fn set_autostart(&mut self, on: bool) -> Result<(), String> {
        let result = entries::set_autostart(on);
        self.autostart = entries::autostart();
        result.map_err(|error| format!("This change is not possible ({error})"))
    }

    fn menu(&self) -> bool {
        self.menu
    }

    fn set_menu(&mut self, on: bool) -> Result<(), String> {
        let result = entries::set_menu(on);
        self.menu = entries::menu();
        result
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let clipboard = self.clipboard.as_mut();
        if clipboard.is_some_and(|clipboard| clipboard.set_text(text).is_ok()) {
            return Ok(());
        }
        // The next try gets a new connection.
        self.clipboard = None;
        Err("This cannot be copied right now. Try again".into())
    }

    fn secret(&self, name: &str) -> Option<String> {
        self.secrets.lock().unwrap().get(name).cloned()
    }

    fn set_secret(&mut self, name: &str, secret: Option<&str>) -> Result<(), String> {
        let problem = |why: String| format!("This system cannot keep the key of the server ({why})");
        let bus = self.bus.clone().ok_or_else(|| problem("there is no D-Bus".into()))?;
        let runtime = tokio::runtime::Handle::current();
        // The safe may ask the person for a password, and everything else waits for the answer.
        std::thread::scope(|scope| {
            let work = scope.spawn(|| runtime.block_on(secret::write(&bus, name, secret)));
            work.join().unwrap_or_else(|_| Err("it does not answer".into()))
        })
        .map_err(problem)?;
        let mut secrets = self.secrets.lock().unwrap();
        match secret {
            Some(secret) => _ = secrets.insert(name.into(), secret.into()),
            None => _ = secrets.remove(name),
        }
        Ok(())
    }

    fn quit(&mut self) {
        _ = self.end.take().map(|end| end.send(()));
    }
}
