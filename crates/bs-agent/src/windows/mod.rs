//! The agent on Windows: a hidden window with a message loop, and the tray icon.
#![allow(unsafe_code)]

mod copied;
mod notify;
mod registry;
mod secret;
mod setup;
mod sound;
mod tray;
mod update;

use crate::agent::Handle;
use crate::view::View;
use crate::{Host, Note, Options, Problem};
use bs_core::settings::{Happening, Shortcut};
use bs_ipc::{Command, Place, Show, State};
use bs_lan::Listen;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use tray::Tray;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

/// Something new for the tray icon.
const NEWS: u32 = WM_APP + 1;
const END: u32 = WM_APP + 2;
/// New keys for copied files. Only the thread of the window can change them.
const SHORTCUT: u32 = WM_APP + 3;

pub fn run() -> i32 {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let asked = |name: &str| arguments.iter().any(|argument| argument == name);
    let Some(data_dir) = bs_core::dirs::data_dir() else {
        return 1;
    };
    // The installer starts this program with special arguments. These calls do not return then.
    velopack::VelopackApp::build()
        .set_app_user_model_id(registry::APP_ID)
        .set_auto_apply_on_startup(false)
        .on_after_install_fast_callback(|_| _ = setup::install(true, true))
        .on_before_uninstall_fast_callback(|_| _ = setup::uninstall(&data_dir))
        .run();
    if asked("--install") {
        return setup::install(!asked("--no-autostart"), !asked("--no-menu"));
    }
    if asked("--uninstall") {
        return setup::uninstall(&data_dir);
    }
    let updated = asked("--updated");
    let show = if updated { Show::Update } else { Show::Home };
    let open = Command::Open(show, Place::Centre);
    let quiet = asked("--background");
    if !quiet && let Ok(_) = bs_ipc::send(&data_dir, open.clone()) {
        return 0;
    }
    let news = (updated && quiet).then(|| Note {
        id: "updated".into(),
        title: format!("BulkShare {} is installed", bs_core::VERSION),
        body: "The update is done, and everything works as before".into(),
        buttons: crate::Buttons::None,
    });
    let first = [(!quiet).then_some(open), updated.then_some(Command::LookForUpdate)];
    match start(data_dir, first.into_iter().flatten().collect(), news) {
        Ok(()) => 0,
        Err(problem) => {
            say(&problem, MB_ICONERROR);
            1
        }
    }
}

/// A plain message, for the rare moments without a window.
fn say(words: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // SAFETY: only strings go in.
    unsafe { MessageBoxW(None, &HSTRING::from(words), w!("BulkShare"), kind | MB_SETFOREGROUND) }
}

/// What the message loop and the agent's thread share.
#[derive(Default)]
struct Shared {
    /// Handle of the hidden window, as a number.
    window: OnceLock<isize>,
    view: Mutex<View>,
}

impl Shared {
    fn post(&self, message: u32) {
        if let Some(window) = self.window.get() {
            // SAFETY: a window that is gone only gives an error.
            _ = unsafe { PostMessageW(Some(HWND(*window as _)), message, WPARAM(0), LPARAM(0)) };
        }
    }
}

fn start(data_dir: PathBuf, first: Vec<Command>, news: Option<Note>) -> Result<(), String> {
    // SAFETY: called once, before anything else uses COM on this thread.
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(registry::APP_ID));
    }
    let shared = Arc::new(Shared::default());
    let window = hidden_window().map_err(|error| error.to_string())?;
    _ = shared.window.set(window.0 as isize);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(1 << 20)
        .enable_all()
        .on_thread_start(|| {
            // SAFETY: the threads belong to this program and live as long as it does.
            _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        })
        .build()
        .map_err(|error| error.to_string())?;
    registry::name_app(&data_dir);
    let handle = Arc::new(OnceLock::<Handle>::new());
    let notes = notify::Notes::new(handle.clone());
    news.iter().for_each(|note| notes.show(note));
    let host = Windows {
        shared: shared.clone(),
        notes,
        agent: handle.clone(),
        autostart: registry::autostart(),
        menu: registry::menu(),
        folder: data_dir.clone(),
    };
    let options = Options {
        data_dir,
        listen: Listen::Everywhere,
        discovery: true,
        updates: update::Updater::new().map(|updater| Arc::new(updater) as _),
    };
    let agent = match runtime.block_on(crate::start(options, host)) {
        Ok(agent) => agent,
        // Two starts at the same moment. The other one won.
        Err(Problem::AlreadyRunning) => return Ok(()),
        Err(Problem::Other(problem)) => return Err(format!("BulkShare cannot start. {problem}")),
    };
    _ = handle.set(agent.clone());
    first.into_iter().for_each(|command| agent.send(command));
    let mut tray = Tray::new(agent.clone()).map_err(|error| format!("The tray icon does not work ({error})"))?;
    tray.show(&shared.view.lock().unwrap());

    let mut message = MSG::default();
    // SAFETY: the normal message loop of this thread.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            if message.hwnd == window {
                match message.message {
                    NEWS => tray.show(&shared.view.lock().unwrap()),
                    END => break,
                    WM_HOTKEY => agent.send(Command::Open(copied::show(window), Place::Centre)),
                    _ => {}
                }
            }
            _ = TranslateMessage(&message);
            DispatchMessageW(&message);
            tray.events();
        }
    }
    drop(tray);
    runtime.shutdown_background();
    Ok(())
}

/// Windows sends this to everybody when the taskbar is new, also after a crash of the Explorer.
static TASKBAR: LazyLock<u32> = LazyLock::new(|| {
    // SAFETY: only a constant text goes in.
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
});

/// Not only for messages, because Windows reports a new theme only to normal windows.
fn hidden_window() -> windows::core::Result<HWND> {
    unsafe extern "system" fn handle(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
        // SAFETY: passes on what Windows sent.
        unsafe {
            if message == SHORTCUT {
                return LRESULT(use_keys(window, first.0 as u32).into());
            }
            if message == WM_SETTINGCHANGE || message == *TASKBAR {
                _ = PostMessageW(Some(window), NEWS, WPARAM(0), LPARAM(0));
            }
            DefWindowProcW(window, message, first, second)
        }
    }
    // SAFETY: the class name and the function live as long as the program.
    unsafe {
        let program = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: program,
            lpszClassName: w!("BulkShareAgent"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            Default::default(),
            class.lpszClassName,
            w!("BulkShare"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(program),
            None,
        )
    }
}

/// `keys` holds the modifiers in the upper half and the key in the lower one. 0 only removes the old shortcut.
fn use_keys(window: HWND, keys: u32) -> bool {
    // SAFETY: the window belongs to this thread.
    unsafe {
        _ = UnregisterHotKey(Some(window), 1);
        let modifiers = HOT_KEY_MODIFIERS(keys >> 16) | MOD_NOREPEAT;
        keys == 0 || RegisterHotKey(Some(window), 1, modifiers, keys & 0xFFFF).is_ok()
    }
}

struct Windows {
    shared: Arc<Shared>,
    notes: notify::Notes,
    agent: Arc<OnceLock<Handle>>,
    autostart: bool,
    menu: bool,
    folder: PathBuf,
}

impl Host for Windows {
    fn open_window(&mut self, front: bool) -> Result<(), String> {
        if !setup::runtime_is_there() {
            let agent = self.agent.clone();
            std::thread::spawn(move || {
                if setup::offer_runtime()
                    && let Some(agent) = agent.get()
                {
                    agent.send(Command::Open(Show::Home, Place::Centre));
                }
            });
            return Ok(());
        }
        let own = std::env::current_exe().map_err(|error| error.to_string())?;
        let program = own.with_file_name("bulkshare-ui.exe");
        let child = std::process::Command::new(&program)
            .env("BULKSHARE_HOME", &self.folder)
            .env(bs_ipc::OPENED, "1")
            .spawn()
            .map_err(|error| {
                format!(
                    "{} cannot be started ({error}). Install BulkShare again",
                    program.display()
                )
            })?;
        if front {
            self.hand_over(child.id());
        }
        Ok(())
    }

    fn hand_over(&mut self, process: u32) {
        // SAFETY: only a number goes in. It fails if this program has no right to do it, and then the window flashes.
        _ = unsafe { AllowSetForegroundWindow(process) };
    }

    fn changed(&mut self, state: &State) {
        let view = View::new(state);
        let mut shown = self.shared.view.lock().unwrap();
        if *shown != view {
            *shown = view;
            drop(shown);
            self.shared.post(NEWS);
        }
    }

    fn notify(&mut self, note: Note) {
        self.notes.show(&note);
    }

    fn withdraw(&mut self, id: &str) {
        self.notes.remove(id);
    }

    fn play(&mut self, what: Happening, volume: u8) {
        sound::play(what, volume);
    }

    fn busy(&self) -> bool {
        // SAFETY: only reads a state.
        let state = unsafe { SHQueryUserNotificationState() };
        matches!(
            state,
            Ok(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
        )
    }

    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        let path = HSTRING::from(path);
        // The Explorer can take a moment, so this gets its own thread.
        std::thread::spawn(move || {
            // SAFETY: the list belongs to this block and is freed once.
            unsafe {
                _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let list = ILCreateFromPathW(&path);
                if !list.is_null() {
                    _ = SHOpenFolderAndSelectItems(list, None, 0);
                    ILFree(Some(list));
                }
                CoUninitialize();
            }
        });
        Ok(())
    }

    fn autostart(&self) -> bool {
        self.autostart
    }

    fn set_autostart(&mut self, on: bool) -> Result<(), String> {
        let result = registry::set_autostart(on);
        self.autostart = registry::autostart();
        result.map_err(|error| format!("Windows does not allow this change ({error})"))
    }

    fn menu(&self) -> bool {
        self.menu
    }

    fn set_menu(&mut self, on: bool) -> Result<(), String> {
        let result = registry::set_menu(on);
        self.menu = registry::menu();
        result.map_err(|error| format!("Windows does not allow this change ({error})"))
    }

    fn set_shortcut(&mut self, keys: Option<Shortcut>) -> Result<(), String> {
        let packed = keys.map_or(0, |keys| {
            let on = |on: bool, modifier: HOT_KEY_MODIFIERS| if on { modifier.0 } else { 0 };
            let modifiers = on(keys.control, MOD_CONTROL) | on(keys.alt, MOD_ALT) | on(keys.shift, MOD_SHIFT);
            modifiers << 16 | u32::from(keys.key)
        });
        let window = HWND(self.shared.window.get().copied().unwrap_or_default() as _);
        let mut done = 0;
        // SAFETY: only numbers go in, and `done` lives until the call returns.
        unsafe {
            let (keys, none) = (WPARAM(packed as usize), LPARAM(0));
            SendMessageTimeoutW(window, SHORTCUT, keys, none, SMTO_NORMAL, 5000, Some(&mut done));
        }
        if done == 1 {
            return Ok(());
        }
        let name = keys.map(|keys| keys.to_string()).unwrap_or_default();
        Err(format!("Another program uses {name} already"))
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        let window = HWND(self.shared.window.get().copied().unwrap_or_default() as _);
        copied::put(window, text).map_err(|_| "Another program blocks the clipboard. Try again".into())
    }

    fn secret(&self, name: &str) -> Option<String> {
        secret::read(name)
    }

    fn set_secret(&mut self, name: &str, secret: Option<&str>) -> Result<(), String> {
        secret::write(name, secret).map_err(|error| format!("Windows cannot keep the key of the server ({error})"))
    }

    fn quit(&mut self) {
        self.shared.post(END);
    }
}
