//! Everything BulkShare writes to the registry. All of it belongs to the current user,
//! needs no administrator, and is removed again by [`remove_all`].

use std::path::{Path, PathBuf};
use windows_registry::{CURRENT_USER, Result};

/// Name under which Windows shows notifications.
pub const APP_ID: &str = "Noted5.BulkShare";
/// The class in `bs-shell-windows`. It must never change.
const MENU_CLASS: &str = r"Software\Classes\CLSID\{7b0f4c52-9d1e-4c7a-8a53-2f6e1c0b5d11}";
/// For files and folders alike.
const MENU_ENTRY: &str = r"Software\Classes\AllFilesystemObjects\shell\BulkShare";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "BulkShare";

fn beside(name: &str) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(name)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn app_key() -> String {
    format!(r"Software\Classes\AppUserModelId\{APP_ID}")
}

/// Notifications need a name and a picture. The picture is drawn here, so it always fits this version.
pub fn name_app(data_dir: &Path) {
    let icon = data_dir.join("icon.ico");
    _ = std::fs::write(&icon, super::tray::logo::ico(&super::tray::logo::PROGRAM));
    if let Ok(key) = CURRENT_USER.create(app_key()) {
        _ = key.set_string("DisplayName", bs_core::PRODUCT_NAME);
        _ = key.set_string("IconUri", text(&icon));
    }
}

fn start_line() -> String {
    format!("\"{}\" --background", text(&beside("bulkshare-agent.exe")))
}

pub fn autostart() -> bool {
    let line = CURRENT_USER.open(RUN).and_then(|key| key.get_string(RUN_NAME));
    line.is_ok_and(|line| line == start_line())
}

pub fn set_autostart(on: bool) -> Result<()> {
    let key = CURRENT_USER.create(RUN)?;
    if on {
        return key.set_string(RUN_NAME, start_line());
    }
    // Nothing to remove is fine too.
    _ = key.remove_value(RUN_NAME);
    Ok(())
}

/// The entry is there and leads to this copy of BulkShare.
pub fn menu() -> bool {
    let read = |key: &str, name: &str| CURRENT_USER.open(key).and_then(|key| key.get_string(name));
    let library = read(&format!(r"{MENU_CLASS}\InprocServer32"), "");
    let dll = beside("bulkshare_menu.dll");
    library.is_ok_and(|library| library == text(&dll))
        && dll.exists()
        && read(MENU_ENTRY, "ExplorerCommandHandler").is_ok()
}

pub fn set_menu(on: bool) -> Result<()> {
    if !on {
        _ = CURRENT_USER.remove_tree(MENU_ENTRY);
        _ = CURRENT_USER.remove_tree(MENU_CLASS);
        return Ok(());
    }
    let key = CURRENT_USER.create(format!(r"{MENU_CLASS}\InprocServer32"))?;
    key.set_string("", text(&beside("bulkshare_menu.dll")))?;
    key.set_string("ThreadingModel", "Apartment")?;
    let key = CURRENT_USER.create(MENU_ENTRY)?;
    key.set_string("MUIVerb", bs_core::PRODUCT_NAME)?;
    key.set_string("Icon", text(&beside("bulkshare-agent.exe")))?;
    let class = MENU_CLASS.rsplit('\\').next().unwrap_or_default();
    key.set_string("ExplorerCommandHandler", class)?;
    // Any number of files, all in one call.
    key.set_string("MultiSelectModel", "Player")
}

/// Leaves nothing of BulkShare in the registry.
pub fn remove_all() {
    _ = set_menu(false);
    _ = set_autostart(false);
    _ = CURRENT_USER.remove_tree(app_key());
}
