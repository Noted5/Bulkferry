//! The agent on macOS: the icon in the menu bar, notifications, the entry in the Finder and the keychain.
//! AppKit belongs to the first thread, so the agent itself runs on others.
#![allow(unsafe_code)]

mod keys;
mod menu;
mod notify;
mod secret;

use crate::agent::Handle;
use crate::update::Updater;
use crate::view::View;
use crate::{Host, Note, Options, Problem, sounds};
use bf_core::settings::{Happening, Shortcut};
use bf_ipc::{Command, Place, Show, State};
use bf_lan::Listen;
use dispatch2::DispatchQueue;
use menu::Delegate;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread as _, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationPresentationOptions, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardTypeString, NSSound, NSWorkspace,
};
use objc2_foundation::{NSArray, NSBundle, NSData, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Longer texts are cut off. They could not be sent anyway.
const MAX_TEXT: usize = 128 << 10;

const HELP: &str = "\
Bulkferry sends files to people nearby and makes links.

  bulkferry-agent                Open the window
  bulkferry-agent --send FILE... Open the window with these files
  bulkferry-agent --background   Only start the icon
  bulkferry-agent --quit         End Bulkferry
  bulkferry-agent --version";

/// Reaches the agent from everything that macOS calls.
static AGENT: OnceLock<Handle> = OnceLock::new();
/// What came before the agent was ready
static EARLY: Mutex<Vec<Command>> = Mutex::new(Vec::new());

thread_local! {
    /// Only the first thread has it.
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
    /// A sound ends when nobody holds it any more.
    static SOUNDS: RefCell<Vec<Retained<NSSound>>> = const { RefCell::new(Vec::new()) };
}

fn send(command: Command) {
    let mut early = EARLY.lock().unwrap();
    match AGENT.get() {
        Some(agent) => agent.send(command),
        None => early.push(command),
    }
}

/// Does something on the first thread, soon.
fn on_main(work: impl FnOnce(&Delegate, MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        let main = MainThreadMarker::new().expect("this is its queue");
        DELEGATE.with_borrow(|delegate| {
            if let Some(delegate) = delegate {
                work(delegate, main);
            }
        });
    });
}

/// macOS allows 256 open files and connections. A few transfers with many small files need more.
pub fn allow_many_files() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    const ENOUGH: u64 = 4096;
    let mut limit = getrlimit(Resource::Nofile);
    if limit.current.is_some_and(|current| current < ENOUGH) {
        limit.current = Some(limit.maximum.unwrap_or(ENOUGH).min(ENOUGH));
        _ = setrlimit(Resource::Nofile, limit);
    }
}

pub fn run() -> i32 {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let Some(data_dir) = bf_core::dirs::data_dir() else {
        eprintln!("This system does not say where settings belong. Set HOME");
        return 1;
    };
    let (mut quiet, mut show, mut updated) = (false, None, false);
    match first.as_ref().map(|first| first.to_string_lossy()).as_deref() {
        // The Finder used to add a number that starts like this.
        None => {}
        Some(first) if first.starts_with("-psn") => {}
        Some("--background") => quiet = true,
        // The version before this one starts it like that.
        Some("--updated") => {
            updated = true;
            quiet = arguments.next().is_some_and(|next| next == "--background");
            show = (!quiet).then_some(Show::Update);
        }
        Some("--send") => {
            let files: Vec<PathBuf> = arguments.filter_map(|file| std::path::absolute(file).ok()).collect();
            show = Some(if files.is_empty() {
                Show::Home
            } else {
                Show::Send(files)
            });
        }
        Some("--quit") => {
            _ = bf_ipc::send(&data_dir, Command::Quit);
            return 0;
        }
        Some("--version") => {
            println!("{} {}", bf_core::PRODUCT_NAME, bf_core::VERSION);
            return 0;
        }
        Some(other) => {
            println!("{HELP}");
            return i32::from(!matches!(other, "--help" | "-h"));
        }
    }
    let open = Command::Open(show.clone().unwrap_or(Show::Home), Place::Centre);
    if !quiet && bf_ipc::send(&data_dir, open.clone()).is_ok() {
        return 0;
    }
    if show.is_some() {
        send(open);
    }
    allow_many_files();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(1 << 20)
        .enable_all()
        .build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Bulkferry cannot start. {error}");
            return 1;
        }
    };
    let main = MainThreadMarker::new().expect("the program begins on the first thread");
    let app = NSApplication::sharedApplication(main);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = Delegate::new(main, quiet || show.is_some());
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // SAFETY: the delegate has the method that Info.plist names, and it lives as long as the program.
    unsafe { app.setServicesProvider(Some(&delegate)) };
    DELEGATE.set(Some(delegate));
    notify::prepare();
    runtime.spawn(start(data_dir, updated && quiet));
    if updated {
        send(Command::LookForUpdate);
    }
    // It ends with `terminate`.
    app.run();
    0
}

async fn start(data_dir: PathBuf, tell: bool) {
    let marker = data_dir.join("macos.json");
    let new = !marker.exists();
    let host = Mac {
        autostart: autostart(),
        folder: data_dir.clone(),
    };
    let options = Options {
        updates: Updater::new(&data_dir).map(|updater| Arc::new(updater) as _),
        data_dir,
        listen: Listen::Everywhere,
        discovery: true,
        localsend: Some(bf_lan::LOCALSEND_PORT),
    };
    if tell {
        notify::show(&crate::release::installed());
    }
    match crate::start(options, host).await {
        Ok(agent) => {
            if new && in_bundle() {
                agent.send(Command::Autostart(true));
                _ = std::fs::write(&marker, "{}\n");
            }
            let mut early = EARLY.lock().unwrap();
            _ = AGENT.set(agent);
            for command in early.drain(..) {
                AGENT.get().expect("it was just set").send(command);
            }
        }
        // Two starts at the same moment. The other one won.
        Err(Problem::AlreadyRunning) => std::process::exit(0),
        Err(Problem::Other(problem)) => {
            eprintln!("Bulkferry cannot start. {problem}");
            std::process::exit(1);
        }
    }
    let kinds = [
        tokio::signal::unix::SignalKind::terminate(),
        tokio::signal::unix::SignalKind::interrupt(),
        tokio::signal::unix::SignalKind::hangup(),
    ];
    let [mut first, mut second, mut third] = kinds.map(|kind| tokio::signal::unix::signal(kind).expect("signals work"));
    tokio::select! {
        _ = first.recv() => {}
        _ = second.recv() => {}
        _ = third.recv() => {}
    }
    send(Command::Quit);
}

/// Without its folder `Bulkferry.app`, macOS gives a program no notifications and no start at login.
fn in_bundle() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

fn autostart() -> bool {
    // SAFETY: only asks for a state.
    in_bundle() && unsafe { SMAppService::mainAppService().status() } == SMAppServiceStatus::Enabled
}

/// The files on a pasteboard, as the Finder puts them there
fn files(board: &NSPasteboard) -> Vec<PathBuf> {
    let Some(items) = board.pasteboardItems() else {
        return Vec::new();
    };
    // SAFETY: the name of a type, which never changes.
    let kind = unsafe { NSPasteboardTypeFileURL };
    let paths = items.iter().filter_map(|item| {
        let address = NSURL::URLWithString(&*item.stringForType(kind)?)?;
        // The Finder may only give a number for the file.
        let path = address.filePathURL()?.path()?;
        Some(PathBuf::from(path.to_string()))
    });
    paths.collect()
}

/// Something to open the window with. Without anything useful, it is the first screen.
fn copied() -> Show {
    let board = NSPasteboard::generalPasteboard();
    let files = files(&board);
    if !files.is_empty() {
        return Show::Send(files);
    }
    // SAFETY: the name of a type, which never changes.
    let text = board.stringForType(unsafe { NSPasteboardTypeString });
    match text.map(|text| text.to_string()) {
        Some(text) if !text.trim().is_empty() => Show::Text(text.chars().take(MAX_TEXT).collect()),
        _ => Show::Home,
    }
}

struct Mac {
    autostart: bool,
    folder: PathBuf,
}

impl Host for Mac {
    fn open_window(&mut self, _front: bool) -> Result<bool, String> {
        let own = std::env::current_exe().map_err(|error| error.to_string())?;
        let program = own.with_file_name("bulkferry-macos");
        let mut window = std::process::Command::new(&program);
        window.env("BULKFERRY_HOME", &self.folder).env(bf_ipc::OPENED, "1");
        let mut child = window.spawn().map_err(|error| {
            format!(
                "{} cannot be started ({error}). Install Bulkferry again",
                program.display()
            )
        })?;
        // Otherwise it would stay in the list of processes after its end.
        std::thread::spawn(move || _ = child.wait());
        Ok(true)
    }

    fn changed(&mut self, state: &State) {
        let view = View::new(state);
        on_main(move |delegate, main| delegate.show(view, main));
    }

    fn notify(&mut self, note: Note) {
        notify::show(&note);
    }

    fn withdraw(&mut self, id: &str) {
        notify::remove(id);
    }

    fn play(&mut self, what: Happening, volume: u8) {
        // Ears hear loudness in steps, so half the volume needs a quarter of the strength.
        let strength = (f32::from(volume.min(100)) / 100.0).powi(2);
        on_main(move |_, _| {
            let data = NSData::with_bytes(sounds::data(what));
            if let Some(sound) = NSSound::initWithData(NSSound::alloc(), &data) {
                sound.setVolume(strength);
                SOUNDS.with_borrow_mut(|sounds| {
                    sounds.retain(|sound| sound.isPlaying());
                    if sound.play() {
                        sounds.push(sound);
                    }
                });
            }
        });
    }

    /// Whether a program fills the screen. The focus mode of macOS holds notifications back by itself.
    fn busy(&self) -> bool {
        let mut busy = false;
        DispatchQueue::main().exec_sync(|| {
            let main = MainThreadMarker::new().expect("this is its queue");
            let options = NSApplication::sharedApplication(main).currentSystemPresentationOptions();
            busy = options.intersects(
                NSApplicationPresentationOptions::FullScreen | NSApplicationPresentationOptions::HideMenuBar,
            );
        });
        busy
    }

    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        let path = path.to_string_lossy().into_owned();
        on_main(move |_, _| {
            let address = NSURL::fileURLWithPath(&NSString::from_str(&path));
            NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[address]));
        });
        Ok(())
    }

    fn autostart(&self) -> bool {
        self.autostart
    }

    fn set_autostart(&mut self, on: bool) -> Result<(), String> {
        if !in_bundle() {
            return Err("Move Bulkferry to the folder Applications first".into());
        }
        // SAFETY: it changes the entry of this app and nothing else.
        let result = unsafe {
            let own = SMAppService::mainAppService();
            if on {
                own.registerAndReturnError()
            } else {
                own.unregisterAndReturnError()
            }
        };
        self.autostart = autostart();
        result.map_err(|error| format!("macOS does not allow this change ({})", error.localizedDescription()))
    }

    /// It belongs to the app itself. macOS decides in its settings whether it is shown.
    fn menu(&self) -> bool {
        in_bundle()
    }

    fn set_shortcut(&mut self, keys: Option<Shortcut>) -> Result<(), String> {
        let mut free = true;
        DispatchQueue::main().exec_sync(|| free = keys::set(keys));
        if free {
            return Ok(());
        }
        let name = keys.map(|keys| keys.to_string()).unwrap_or_default();
        Err(format!("Another program uses {name} already"))
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: the name of a type, which never changes.
        let done = board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
        done.then_some(())
            .ok_or_else(|| "This cannot be copied right now. Try again".into())
    }

    fn secret(&self, name: &str) -> Option<String> {
        secret::read(name)
    }

    fn set_secret(&mut self, name: &str, secret: Option<&str>) -> Result<(), String> {
        secret::write(name, secret).map_err(|why| format!("The keychain cannot keep the key of the server ({why})"))
    }

    fn quit(&mut self) {
        notify::remove_all();
        on_main(|delegate, main| delegate.end(main));
    }
}
