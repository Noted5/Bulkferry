//! What the page in `web/apps/linux` cannot do itself: talk to the agent, and reach files, the clipboard and the desktop.

use bf_core::history::{Entry, History};
use bf_core::kind::Kind;
use bf_ipc::{Command, Place, Push, Show, State, Watch};
use gtk::prelude::*;
use serde::Serialize;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use tauri::ipc::{Channel, InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter as _, LogicalSize, Manager as _, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const WIDTH: f64 = 440.0;
const HEIGHT: f64 = 600.0;
const MIN_HEIGHT: f64 = 480.0;
const MAX_HEIGHT: f64 = 760.0;
/// A picture that somebody chooses for themselves. The page makes it small.
const MAX_PICTURE: u64 = 40 << 20;

/// What the page begins with
#[derive(Clone, Serialize)]
struct Start {
    state: Box<State>,
    show: Show,
    place: Place,
    program: String,
}

/// The connection to the agent, until the page has asked for it
struct Agent(Mutex<Option<Watch>>, Start);

pub fn run() {
    let Some(mut watch) = data_dir().ok().and_then(|dir| bf_ipc::watch(&dir).ok()) else {
        return start_agent();
    };
    // The first news come at once, so the window opens with the right screen.
    let mut state = Box::<State>::default();
    let start = loop {
        match watch.next() {
            Some(Push::State(new)) => state = new,
            Some(Push::Show(show, place)) => {
                let program = program();
                break Start {
                    state,
                    show,
                    place,
                    program,
                };
            }
            None => return,
        }
    };
    // The desktop finds the name and the icon of the window by this.
    gtk::glib::set_prgname(Some("bulkferry"));
    gtk::glib::set_application_name("Bulkferry");
    let result = tauri::Builder::default()
        .manage(Agent(Mutex::new(Some(watch)), start.clone()))
        .invoke_handler(tauri::generate_handler![
            ask,
            browse,
            face,
            look,
            measure,
            on_top,
            painted,
            past,
            pasted,
            pick,
            pick_picture,
            remove_picture,
            save_picture,
            start_page,
            theme
        ])
        .setup(move |app| {
            adapt();
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("Bulkferry")
                .inner_size(WIDTH, HEIGHT)
                .min_inner_size(WIDTH, MIN_HEIGHT)
                .max_inner_size(WIDTH, MAX_HEIGHT)
                .maximizable(false)
                .center()
                .visible(false)
                .always_on_top(start.place == Place::Quiet)
                // It takes the keyboard only if somebody asked for it.
                .focused(start.place != Place::Quiet)
                // The agent keeps everything, so the page leaves nothing behind.
                .incognito(true)
                .on_navigation(|address| address.scheme() == "tauri")
                // See `take_drops`.
                .disable_drag_drop_handler()
                .build()?;
            fit(&window)?;
            take_drops(&window)?;
            let frame = window.gtk_window()?;
            // The desktop opens it while the page loads, which saves time. Nobody sees it before there is something
            // in it.
            if WidgetExt::screen(&frame).is_some_and(|screen| screen.is_composited()) {
                frame.set_opacity(0.0);
                window.show()?;
            }
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("The Bulkferry window does not start ({error}). It needs WebKitGTK 4.1");
        std::process::exit(1);
    }
}

/// Tells the page about files that are held over the window, and about those that are dropped.
#[derive(Clone, Serialize)]
#[serde(rename_all = "lowercase")]
enum Dragged {
    Over(bool),
    Paths(Vec<PathBuf>),
}

/// Without this, WebKit does not take files, and the desktop calls the drop off.
fn take_drops(window: &WebviewWindow) -> tauri::Result<()> {
    let page = window.clone();
    window.with_webview(move |view| {
        let view = view.inner();
        let held = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
        let tell = move |dragged| _ = page.emit("dragged", dragged);
        let kind = gtk::gdk::Atom::intern("text/uri-list");
        view.connect_drag_motion(move |view, drag, _, _, time| {
            let files = drag.list_targets().contains(&kind);
            if files {
                // Always a copy: the files of others stay where they are.
                drag.drag_status(gtk::gdk::DragAction::COPY, time);
                view.drag_get_data(drag, &kind, time);
            }
            files
        });
        {
            let (held, tell) = (held.clone(), tell.clone());
            view.connect_drag_data_received(move |_, _, _, _, data, _, _| {
                let addresses = data.uris();
                let files = addresses
                    .iter()
                    .filter_map(|address| gtk::gio::File::for_uri(address).path());
                *held.borrow_mut() = files.collect();
                tell(Dragged::Over(!held.borrow().is_empty()));
            });
        }
        {
            let tell = tell.clone();
            view.connect_drag_leave(move |_, _, _| tell(Dragged::Over(false)));
        }
        view.connect_drag_drop(move |_, drag, _, _, time| {
            let files = std::mem::take(&mut *held.borrow_mut());
            drag.drop_finish(!files.is_empty(), time);
            tell(Dragged::Paths(files));
            true
        });
    })
}

/// What this window has to have in its own way. Everything else stays as the desktop wants it.
fn adapt() {
    let Some(settings) = gtk::Settings::default() else {
        return;
    };
    // The page has one width, so there is nothing to maximise.
    if let Some(layout) = settings.gtk_decoration_layout() {
        settings.set_gtk_decoration_layout(Some(&layout.replace("maximize", "")));
    }
    // With coloured edges, WebKit draws some letters twice, and they look too thick.
    settings.set_gtk_xft_rgba(Some("none"));
}

/// On Wayland the program draws the frame itself, and the shadow around it counts as a part of the window.
/// Without this, the page would get only what is left.
fn fit(window: &WebviewWindow) -> tauri::Result<()> {
    let page = window.default_vbox()?;
    let window = window.clone();
    let shadow = std::cell::Cell::new(0);
    page.connect_size_allocate(move |_, place| {
        let missing = WIDTH as i32 - place.width();
        if missing <= 0 || shadow.get() > 0 {
            return;
        }
        shadow.set(missing);
        let size = |height: f64| {
            Some(LogicalSize::new(
                WIDTH + f64::from(missing),
                height + f64::from(missing),
            ))
        };
        _ = window.set_max_size(size(MAX_HEIGHT));
        _ = window.set_min_size(size(MIN_HEIGHT));
    });
    Ok(())
}

fn data_dir() -> Result<PathBuf, String> {
    bf_core::dirs::data_dir().ok_or_else(|| "This system does not say where settings belong".into())
}

/// Somebody started the window itself. The agent does everything else.
fn start_agent() {
    if std::env::var_os(bf_ipc::OPENED).is_none()
        && let Ok(own) = std::env::current_exe()
    {
        _ = std::process::Command::new(own.with_file_name("bulkferry-agent")).spawn();
    }
}

/// How others start Bulkferry
fn program() -> String {
    if let Some(image) = bf_ipc::app_image() {
        return image.display().to_string();
    }
    let own = std::env::current_exe().unwrap_or_default();
    if own.starts_with("/usr") {
        return "bulkferry".into();
    }
    own.with_file_name("bulkferry-agent").display().to_string()
}

/// Some work would stop the window for a moment, so it gets a thread of its own.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let work = tauri::async_runtime::spawn_blocking(work).await;
    work.map_err(|error| error.to_string())
}

#[tauri::command(rename = "start")]
fn start_page(window: WebviewWindow, agent: tauri::State<'_, Agent>, channel: Channel<Option<Push>>) -> Start {
    let watch = agent.0.lock().unwrap().take();
    std::thread::spawn(move || {
        for push in watch.into_iter().flatten() {
            let place = match &push {
                Push::Show(_, place) => Some(*place),
                Push::State(_) => None,
            };
            if channel.send(Some(push)).is_err() {
                break;
            }
            if place.is_some_and(|place| place != Place::Quiet) {
                to_front(&window);
            }
        }
        // The agent has ended.
        window.app_handle().exit(0);
    });
    agent.1.clone()
}

fn to_front(window: &WebviewWindow) {
    // Wayland lets no program bring its window to the front. One that has just opened is there.
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && !window.is_focused().unwrap_or(true) {
        _ = window.hide();
    }
    _ = window.unminimize();
    _ = window.show();
    _ = window.set_focus();
}

#[tauri::command]
fn painted(window: WebviewWindow) -> tauri::Result<()> {
    let shown = window.clone();
    window.show()?;
    window.run_on_main_thread(move || _ = shown.gtk_window().map(|window| window.set_opacity(1.0)))
}

#[tauri::command]
fn on_top(window: WebviewWindow, on: bool) {
    _ = window.set_always_on_top(on);
}

#[tauri::command]
fn theme(window: WebviewWindow, dark: Option<bool>) {
    let theme = dark.map(|dark| if dark { tauri::Theme::Dark } else { tauri::Theme::Light });
    _ = window.set_theme(theme);
}

#[tauri::command]
async fn ask(command: Command) -> Result<Option<String>, String> {
    let reply = aside(move || bf_ipc::send(&data_dir()?, command).map_err(|problem| problem.to_string()));
    Ok(reply.await??.id)
}

/// Something that was chosen
#[derive(Serialize)]
struct Item {
    path: PathBuf,
    name: String,
    kind: Kind,
    /// Of a folder, it is only known after [`measure`].
    size: Option<u64>,
    files: usize,
}

#[derive(Default, Serialize)]
struct Found {
    items: Vec<Item>,
    problems: Vec<String>,
}

#[tauri::command]
async fn look(paths: Vec<PathBuf>) -> Result<Found, String> {
    aside(move || {
        let mut found = Found::default();
        for path in paths {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
            let Ok(info) = std::fs::metadata(&path) else {
                found.problems.push(format!("{name} cannot be read"));
                continue;
            };
            let folder = info.is_dir();
            found.items.push(Item {
                kind: if folder { Kind::Folder } else { Kind::of(&name) },
                size: (!folder).then_some(info.len()),
                files: 1,
                name,
                path,
            });
        }
        found
    })
    .await
}

/// Bytes and files in a folder
#[tauri::command]
async fn measure(path: PathBuf) -> Result<(u64, usize), String> {
    aside(move || {
        let found = bf_core::sources::collect(&[path]);
        let files = found.files.iter().filter(|file| !file.dir).count();
        (found.total(), files)
    })
    .await
}

#[tauri::command]
async fn pick(window: WebviewWindow, what: String) -> Vec<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new().set_parent(&window);
    let picked = match what.as_str() {
        "files" => dialog.set_title("Choose files").pick_files().await,
        "folders" => dialog.set_title("Choose folders").pick_folders().await,
        _ => dialog
            .set_title("Choose a folder")
            .pick_folder()
            .await
            .map(|folder| vec![folder]),
    };
    let picked = picked.unwrap_or_default();
    picked.iter().map(|file| file.path().to_owned()).collect()
}

/// Reads the picture that somebody chooses. Nothing, if they close the dialog.
#[tauri::command]
async fn pick_picture(window: WebviewWindow) -> Result<Response, String> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Choose a picture");
    let dialog = dialog.add_filter("Pictures", &["jpg", "jpeg", "png", "webp", "gif", "bmp", "avif"]);
    let Some(file) = dialog.pick_file().await else {
        return Ok(Response::new(Vec::new()));
    };
    let path = file.path().to_owned();
    let bytes = aside(move || {
        let size = std::fs::metadata(&path).ok()?.len();
        // One byte is not a picture, and the page says so.
        if size > MAX_PICTURE {
            Some(vec![0])
        } else {
            std::fs::read(path).ok()
        }
    });
    Ok(Response::new(bytes.await?.unwrap_or(vec![0])))
}

#[tauri::command]
fn save_picture(request: Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(jpeg) = request.body() else {
        return Err("This is not a picture".into());
    };
    let to = data_dir()?.join("picture.jpg");
    let new = to.with_extension("new");
    let saved = std::fs::write(&new, jpeg).and_then(|()| std::fs::rename(new, to));
    saved.map_err(|error| bf_core::text::reason(&error))
}

#[tauri::command]
fn remove_picture() -> Result<(), String> {
    _ = std::fs::remove_file(data_dir()?.join("picture.jpg"));
    Ok(())
}

/// The own picture, or one that the agent got from somebody nearby. The page cannot read anything else with this.
#[tauri::command]
fn face(path: Option<PathBuf>) -> Result<Response, String> {
    let dir = data_dir()?;
    let picture = match path {
        None => Some(dir.join("picture.jpg")),
        Some(path) => inside(&dir.join("pictures"), &path),
    };
    let bytes = picture.and_then(|picture| std::fs::read(picture).ok());
    Ok(Response::new(bytes.unwrap_or_default()))
}

fn inside(folder: &Path, path: &Path) -> Option<PathBuf> {
    let (folder, path) = (folder.canonicalize().ok()?, path.canonicalize().ok()?);
    path.starts_with(folder).then_some(path)
}

/// The history, the oldest first
#[tauri::command]
async fn past() -> Result<Vec<Entry>, String> {
    let entries = aside(|| {
        History::new(data_dir()?.join("history.json"))
            .entries()
            .map_err(|error| error.to_string())
    });
    entries.await?
}

/// The text that was copied last, if it was a text
#[tauri::command]
async fn pasted(app: AppHandle) -> Result<Option<String>, String> {
    let (send, receive) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
        clipboard.request_text(move |_, text| _ = send.send(text.map(String::from)));
    })
    .map_err(|error| error.to_string())?;
    aside(move || receive.recv_timeout(std::time::Duration::from_secs(5)).ok().flatten()).await
}

/// Opens a website in the browser. Nothing else can be started with this.
#[tauri::command]
fn browse(address: String) -> Result<(), String> {
    if !address.starts_with("https://") && !address.starts_with("http://") {
        return Err("This is not a website".into());
    }
    let child = std::process::Command::new("xdg-open").arg(address).spawn();
    let mut child = child.map_err(|error| format!("The browser does not open ({error})"))?;
    std::thread::spawn(move || _ = child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_from_the_agent_can_be_read() {
        let dir = std::env::temp_dir().join(format!("bulkferry-faces-{}", std::process::id()));
        let pictures = dir.join("pictures");
        std::fs::create_dir_all(&pictures).unwrap();
        std::fs::write(pictures.join("a.jpg"), "a").unwrap();
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        assert!(inside(&pictures, &pictures.join("a.jpg")).is_some());
        assert!(inside(&pictures, &pictures.join("../settings.json")).is_none());
        assert!(inside(&pictures, Path::new("/etc/passwd")).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
