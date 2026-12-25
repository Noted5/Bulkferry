//! The agent on Windows: a hidden window with a message loop, and the tray icon.
#![allow(unsafe_code)]

mod notify;
mod registry;
mod setup;
mod sound;
mod tray;

use crate::agent::Handle;
use crate::{Host, Note, Options, Problem};
use bs_core::settings::Happening;
use bs_ipc::{Command, Place, Show, State};
use bs_lan::Listen;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tray::{Tray, View};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

/// Something new for the tray icon.
const NEWS: u32 = WM_APP + 1;
const END: u32 = WM_APP + 2;

pub fn run() -> i32 {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let asked = |name: &str| arguments.iter().any(|argument| argument == name);
    let Some(data_dir) = bs_core::dirs::data_dir() else {
        return 1;
    };
    if asked("--install") {
        return setup::install();
    }
    if asked("--uninstall") {
        return setup::uninstall(&data_dir);
    }
    let open = Command::Open(Show::Home, Place::Centre);
    let quiet = asked("--background");
    if !quiet && let Ok(_) = bs_ipc::send(&data_dir, open.clone()) {
        return 0;
    }
    match start(data_dir, (!quiet).then_some(open)) {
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

fn start(data_dir: PathBuf, first: Option<Command>) -> Result<(), String> {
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
    let host = Windows {
        shared: shared.clone(),
        notes: notify::Notes::new(handle.clone()),
        agent: handle.clone(),
        autostart: registry::autostart(),
        menu: registry::menu(),
        folder: data_dir.clone(),
    };
    let options = Options {
        data_dir,
        listen: Listen::Everywhere,
        discovery: true,
    };
    let agent = match runtime.block_on(crate::start(options, host)) {
        Ok(agent) => agent,
        // Two starts at the same moment. The other one won.
        Err(Problem::AlreadyRunning) => return Ok(()),
        Err(Problem::Other(problem)) => return Err(format!("BulkShare cannot start. {problem}")),
    };
    _ = handle.set(agent.clone());
    first.into_iter().for_each(|command| agent.send(command));
    let mut tray = Tray::new(agent).map_err(|error| format!("The tray icon does not work ({error})"))?;
    tray.show(&shared.view.lock().unwrap());

    let mut message = MSG::default();
    // SAFETY: the normal message loop of this thread.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            if message.hwnd == window {
                match message.message {
                    NEWS => tray.show(&shared.view.lock().unwrap()),
                    END => break,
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

/// Not only for messages, because Windows reports a new theme only to normal windows.
fn hidden_window() -> windows::core::Result<HWND> {
    unsafe extern "system" fn handle(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
        // SAFETY: passes on what Windows sent.
        unsafe {
            if message == WM_SETTINGCHANGE {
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

    fn quit(&mut self) {
        self.shared.post(END);
    }
}
