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
    #[cfg(windows)]
    if let Some(folder) = windows_downloads() {
        return Some(folder);
    }
    Some(std::env::home_dir()?.join("Downloads"))
}

/// Many people move this folder to another disk.
#[cfg(windows)]
#[allow(unsafe_code)]
fn windows_downloads() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
    let mut path = std::ptr::null_mut();
    // SAFETY: Windows gives a text that ends with a zero, or nothing. It is freed once, also after an error.
    unsafe {
        let result = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut path);
        let folder = (result == 0 && !path.is_null()).then(|| {
            let length = (0..).take_while(|&at| *path.add(at) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, length)).into()
        });
        CoTaskMemFree(path.cast());
        folder
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn windows_knows_the_download_folder() {
        assert!(super::windows_downloads().is_some_and(|folder| folder.is_absolute()));
    }
}
