//! Where BulkShare keeps its own files.

use std::path::PathBuf;

/// Folder for settings, keys and history. `BULKSHARE_HOME` moves it, which tests use.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("BULKSHARE_HOME") {
        return Some(home.into());
    }
    if cfg!(windows) {
        return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("BulkShare Data"));
    }
    let home = std::env::home_dir()?;
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support/BulkShare"));
    }
    match std::env::var_os("XDG_DATA_HOME") {
        Some(data) => Some(PathBuf::from(data).join("bulkshare")),
        None => Some(home.join(".local/share/bulkshare")),
    }
}

/// Default folder for received files.
pub fn download_dir() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Downloads"))
}
