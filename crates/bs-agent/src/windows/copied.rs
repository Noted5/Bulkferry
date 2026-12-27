//! The clipboard: files or a text that somebody copied, and links that BulkShare puts there.

use bs_ipc::Show;
use std::path::PathBuf;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{HSTRING, Result};

/// Longer texts are cut off. They could not be sent anyway.
const MAX_TEXT: usize = 128 << 10;

/// Something to open the window with. Without anything useful, it is the first screen.
pub fn show(window: HWND) -> Show {
    let found = open(window, || files().map(Show::Send).or_else(|| text().map(Show::Text)));
    found.ok().flatten().unwrap_or(Show::Home)
}

/// Does something while the clipboard is open.
fn open<T>(window: HWND, work: impl FnOnce() -> T) -> Result<T> {
    let mut tries = 0;
    // SAFETY: every successful call is followed by `CloseClipboard`.
    while let Err(error) = unsafe { OpenClipboard(Some(window)) } {
        // Another program can have the clipboard open for a moment.
        tries += 1;
        if tries == 10 {
            return Err(error);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let result = work();
    // SAFETY: as above.
    _ = unsafe { CloseClipboard() };
    Ok(result)
}

pub fn put(window: HWND, text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the memory is large enough, and it belongs to Windows after `SetClipboardData`.
    open(window, || unsafe {
        EmptyClipboard()?;
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
        std::ptr::copy_nonoverlapping(wide.as_ptr(), GlobalLock(memory).cast(), wide.len());
        _ = GlobalUnlock(memory);
        SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(memory.0)))?;
        Ok(())
    })?
}

fn files() -> Option<Vec<PathBuf>> {
    // SAFETY: the clipboard is open, so the handle stays valid. The buffer has the length that Windows asked for.
    unsafe {
        let drop = HDROP(GetClipboardData(CF_HDROP.0.into()).ok()?.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let files = (0..count).map(|index| {
            let mut path = vec![0; DragQueryFileW(drop, index, None) as usize + 1];
            let length = DragQueryFileW(drop, index, Some(&mut path)) as usize;
            HSTRING::from_wide(&path[..length]).to_os_string().into()
        });
        Some(files.collect()).filter(|files: &Vec<_>| !files.is_empty())
    }
}

fn text() -> Option<String> {
    // SAFETY: the clipboard is open, and nothing is read beyond the size of the memory.
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT.0.into()).ok()?;
        let memory = windows::Win32::Foundation::HGLOBAL(handle.0);
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return None;
        }
        let letters = std::slice::from_raw_parts(start, (GlobalSize(memory) / 2).min(MAX_TEXT));
        let end = letters.iter().position(|letter| *letter == 0).unwrap_or(letters.len());
        let text = String::from_utf16_lossy(&letters[..end]);
        _ = GlobalUnlock(memory);
        Some(text).filter(|text| !text.trim().is_empty())
    }
}
