//! The few things that need the operating system directly.

use std::fs::File;
use std::io;
use std::path::Path;

/// Writes at a position without moving a shared cursor.
pub fn write_at(file: &File, mut data: &[u8], mut offset: u64) -> io::Result<()> {
    while !data.is_empty() {
        #[cfg(windows)]
        let written = std::os::windows::fs::FileExt::seek_write(file, data, offset);
        #[cfg(unix)]
        let written = std::os::unix::fs::FileExt::write_at(file, data, offset);
        match written {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => {
                data = &data[count..];
                offset += count as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Fills `data` from a position. Fails if the file is shorter.
pub fn read_at(file: &File, mut data: &mut [u8], mut offset: u64) -> io::Result<()> {
    while !data.is_empty() {
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(file, data, offset);
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(file, data, offset);
        match read {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => {
                data = &mut data[count..];
                offset += count as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Hides or shows a file. Unix hides names that start with a dot, so there is nothing to do.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn set_hidden(path: &Path, hidden: bool) {
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, SetFileAttributesW};
    let path = wide(path);
    let attributes = if hidden {
        FILE_ATTRIBUTE_HIDDEN
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    // SAFETY: `path` ends with a zero and lives until the call returns. A failure only leaves the file visible.
    unsafe { SetFileAttributesW(path.as_ptr(), attributes) };
}

#[cfg(unix)]
pub fn set_hidden(_: &Path, _: bool) {}

/// Marks a file as coming from another computer, so the system's own checks still apply.
pub fn mark_as_foreign(path: &Path) {
    // File systems without support, such as FAT, refuse this. The file is still fine.
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(target_os = "macos")]
    {
        let seconds = bs_core::now_ms() / 1000;
        _ = xattr::set(
            path,
            "com.apple.quarantine",
            format!("0081;{seconds:x};BulkShare;").as_bytes(),
        );
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

/// Free bytes for this user. `None` if the system does not tell.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn free_space(folder: &Path) -> Option<u64> {
    let folder = wide(folder);
    let mut free = 0;
    // SAFETY: `folder` ends with a zero, `free` is a valid target, and the other two may be null.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            folder.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(unix)]
pub fn free_space(folder: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(folder).ok()?;
    Some(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(windows)]
fn wide(path: &Path) -> Vec<u16> {
    // An absolute path with the long prefix works beyond 260 characters.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut wide: Vec<u16> = Vec::new();
    if path.as_os_str().len() > 240 && !path.as_os_str().to_string_lossy().starts_with(r"\\") {
        wide.extend(r"\\?\".encode_utf16());
    }
    wide.extend(std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str()));
    wide.push(0);
    wide
}
