//! The few things that Windows has to do for the window.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::Win32::Foundation::{
    GENERIC_READ, GENERIC_WRITE, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface as _, Result};

/// Background, text, border, selection and selected text, if a contrast theme is on.
pub fn contrast() -> Option<[[u8; 3]; 5]> {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let color = |index| {
        // SAFETY: only reads a number.
        let [r, g, b, _] = unsafe { GetSysColor(index) }.to_le_bytes();
        [r, g, b]
    };
    // SAFETY: the structure has the size that it names.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            Default::default(),
        )
    }
    .ok()?;
    info.dwFlags.contains(HCF_HIGHCONTRASTON).then(|| {
        [
            COLOR_WINDOW,
            COLOR_WINDOWTEXT,
            COLOR_WINDOWTEXT,
            COLOR_HIGHLIGHT,
            COLOR_HIGHLIGHTTEXT,
        ]
        .map(color)
    })
}

/// A plain message of Windows, for when there is no window.
pub fn say(text: &str) {
    // SAFETY: both strings live until the message is closed.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            windows::core::w!("Bulkferry"),
            MB_OK | MB_ICONERROR,
        )
    };
}

/// Whether apps are dark, from the Windows settings.
pub fn dark() -> bool {
    let (mut light, mut size) = (1_u32, 4_u32);
    let key = windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = windows::core::w!("AppsUseLightTheme");
    // SAFETY: the value is exactly one number of 4 bytes.
    let result = unsafe {
        let value = Some((&raw mut light).cast());
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            value,
            Some(&mut size),
        )
    };
    result.is_ok() && light == 0
}

/// Whether the person wants things to move.
pub fn animations() -> bool {
    let mut on = windows::core::BOOL(1);
    // SAFETY: this setting is exactly one BOOL.
    _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            Default::default(),
        )
    };
    on.as_bool()
}

/// Top left corner for a window of this size, in pixels: in the middle of the screen
/// with the mouse, or above the tray. The last number is the height that fits there: on a small screen
/// with large letters, the buttons at the bottom would be cut off.
pub fn position(width: f64, height: f64, tray: bool) -> Option<(i32, i32, f64)> {
    let mut mouse = POINT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: all pointers belong to local variables of the right type.
    unsafe {
        GetCursorPos(&mut mouse).ok()?;
        let monitor = MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    let scale = f64::from(dpi) / 96.0;
    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.rcWork;
    let fits = height.min(f64::from(bottom - top) / scale - 24.0);
    let (width, height, gap) = ((width * scale) as i32, (fits * scale) as i32, (12.0 * scale) as i32);
    let (x, y) = if tray {
        (right - width - gap, bottom - height - gap)
    } else {
        ((left + right - width) / 2, (top + bottom - height) / 2)
    };
    Some((x.max(left), y.max(top), fits))
}

pub fn move_to(window: isize, (x, y): (i32, i32)) {
    let window = HWND(window as _);
    // SAFETY: a window that is gone only gives an error.
    _ = unsafe { SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// Windows of this thread do not take the keyboard until this value goes away.
///
/// The person did not ask for the window and may be typing somewhere else.
pub struct StayBehind(HHOOK, Arc<AtomicBool>);

impl StayBehind {
    pub fn new() -> Option<Self> {
        unsafe extern "system" fn hook(code: i32, first: WPARAM, second: LPARAM) -> LRESULT {
            if code == HCBT_ACTIVATE as i32 || code == HCBT_SETFOCUS as i32 {
                return LRESULT(1);
            }
            // SAFETY: passes on what Windows sent.
            unsafe { CallNextHookEx(None, code, first, second) }
        }
        // SAFETY: the function lives as long as the program, and the hook covers only this thread.
        let hook = unsafe { SetWindowsHookExW(WH_CBT, Some(hook), None, GetCurrentThreadId()) }.ok()?;
        let opening = Arc::new(AtomicBool::new(true));
        let going_on = opening.clone();
        // The hook alone is not enough: Windows has taken the keyboard away from the other
        // program by then. This gives it back within a few milliseconds.
        std::thread::spawn(move || {
            let mut other = HWND::default();
            while going_on.load(Relaxed) {
                // SAFETY: only reads numbers, and a window that is gone only gives an error.
                unsafe {
                    let front = GetForegroundWindow();
                    let mut process = 0;
                    GetWindowThreadProcessId(front, Some(&mut process));
                    if process != 0 && process != GetCurrentProcessId() {
                        other = front;
                    } else if !other.is_invalid() {
                        _ = SetForegroundWindow(other);
                    }
                }
                std::thread::sleep(Duration::from_millis(4));
            }
        });
        Some(Self(hook, opening))
    }
}

impl Drop for StayBehind {
    fn drop(&mut self) {
        self.1.store(false, Relaxed);
        // SAFETY: the hook belongs to this value.
        _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

/// Works only after the agent has handed over the foreground.
pub fn to_front(window: isize) {
    let window = HWND(window as _);
    // SAFETY: as above.
    unsafe {
        if IsIconic(window).as_bool() {
            _ = ShowWindow(window, SW_RESTORE);
        }
        _ = SetForegroundWindow(window);
    }
}

/// Lets the Explorer come to the front, which only the program in use can allow.
pub fn let_others_to_front() {
    // SAFETY: only a number goes in.
    _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Runs work on a new thread that is set up for dialogs and other COM objects.
fn with_com<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let thread = std::thread::spawn(move || {
        // SAFETY: every COM object lives and dies inside `work`, on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let result = work();
            CoUninitialize();
            result
        }
    });
    thread
        .join()
        .unwrap_or_else(|_| Err(windows::Win32::Foundation::E_UNEXPECTED.into()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    Files,
    Folders,
    /// One folder for received files.
    Target,
    /// One folder for some of them.
    Own,
    Picture,
}

/// Shows the normal Windows dialog. An empty list means that the person closed it.
pub fn pick(owner: isize, what: Pick) -> Vec<PathBuf> {
    let dialog = move || -> Result<Vec<PathBuf>> {
        // SAFETY: normal COM calls. Every string that Windows allocates is freed once.
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
            if matches!(what, Pick::Files | Pick::Folders) {
                options |= FOS_ALLOWMULTISELECT;
            }
            if matches!(what, Pick::Folders | Pick::Target | Pick::Own) {
                options |= FOS_PICKFOLDERS;
            }
            dialog.SetOptions(options)?;
            let kinds = (
                HSTRING::from("Pictures"),
                HSTRING::from("*.jpg;*.jpeg;*.png;*.webp;*.heic;*.bmp"),
            );
            if what == Pick::Picture {
                dialog.SetFileTypes(&[Common::COMDLG_FILTERSPEC {
                    pszName: windows::core::PCWSTR(kinds.0.as_ptr()),
                    pszSpec: windows::core::PCWSTR(kinds.1.as_ptr()),
                }])?;
            }
            dialog.Show(Some(HWND(owner as _)))?;
            let items = dialog.GetResults()?;
            let mut paths = Vec::new();
            for index in 0..items.GetCount()? {
                let name = items.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                paths.push(PathBuf::from(std::ffi::OsString::from(name.to_hstring())));
                CoTaskMemFree(Some(name.as_ptr().cast()));
            }
            Ok(paths)
        }
    };
    with_com(dialog).unwrap_or_default()
}

/// Cuts the middle square out of a picture and saves it as a small JPEG.
pub fn save_picture(from: PathBuf, to: PathBuf) -> std::result::Result<(), String> {
    const LIMIT: u64 = 64 << 10;
    let work = move || -> Result<bool> {
        let new = to.with_extension("new");
        for side in [256, 192, 128, 96] {
            write_square(&from, &new, side)?;
            if std::fs::metadata(&new)?.len() <= LIMIT {
                std::fs::rename(&new, &to)?;
                return Ok(true);
            }
        }
        Ok(false)
    };
    match with_com(work) {
        Ok(true) => Ok(()),
        _ => Err("This picture cannot be used. Choose another one".into()),
    }
}

fn write_square(from: &Path, to: &Path, side: u32) -> Result<()> {
    // SAFETY: normal COM calls with local variables.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            &HSTRING::from(from),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let square = width.min(height);
        let clipper = factory.CreateBitmapClipper()?;
        let middle = WICRect {
            X: ((width - square) / 2) as i32,
            Y: ((height - square) / 2) as i32,
            Width: square as i32,
            Height: square as i32,
        };
        clipper.Initialize(&frame, &middle)?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, side, side, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat24bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(to), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut target = None;
        encoder.CreateNewFrame(&mut target, std::ptr::null_mut())?;
        let target = target.ok_or(windows::Win32::Foundation::E_POINTER)?;
        target.Initialize(None)?;
        target.SetSize(side, side)?;
        target.WriteSource(&converter.cast::<IWICBitmapSource>()?, std::ptr::null())?;
        target.Commit()?;
        encoder.Commit()
    }
}

pub fn copy_text(owner: isize, text: &str) -> bool {
    let copy = || -> Result<()> {
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        // SAFETY: the memory is large enough, and it belongs to Windows after SetClipboardData.
        unsafe {
            OpenClipboard(Some(HWND(owner as _)))?;
            let result = (|| {
                EmptyClipboard()?;
                let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
                std::ptr::copy_nonoverlapping(wide.as_ptr(), GlobalLock(memory).cast(), wide.len());
                _ = GlobalUnlock(memory);
                SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0)))?;
                Ok(())
            })();
            _ = CloseClipboard();
            result
        }
    };
    copy().is_ok()
}

/// A password for a link. Without letters that look alike, because people read it out to others.
pub fn password() -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0; 15];
    // SAFETY: Windows fills exactly this buffer.
    let done = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if done.is_err() {
        // Better none than one that can be guessed.
        return String::new();
    }
    let letters: Vec<char> = bytes
        .iter()
        .map(|byte| LETTERS[usize::from(byte % 32)] as char)
        .collect();
    let groups: Vec<String> = letters.chunks(5).map(|group| group.iter().collect()).collect();
    groups.join("-")
}

/// The text that was copied last, if it was a text.
pub fn copied_text(owner: isize) -> Option<String> {
    // SAFETY: the clipboard is open while its memory is read, and nothing is read beyond the size of it.
    unsafe {
        OpenClipboard(Some(HWND(owner as _))).ok()?;
        let read = || {
            let memory = HGLOBAL(GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?.0);
            let start = GlobalLock(memory).cast::<u16>();
            if start.is_null() {
                return None;
            }
            let letters = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
            let end = letters.iter().position(|letter| *letter == 0).unwrap_or(letters.len());
            let text = String::from_utf16_lossy(&letters[..end]);
            _ = GlobalUnlock(memory);
            Some(text)
        };
        let text = read();
        _ = CloseClipboard();
        text
    }
}

/// Only websites. Windows would start programs with this too.
pub fn open_link(link: &str) {
    if !["https://", "http://"].iter().any(|start| link.starts_with(start)) {
        return;
    }
    // SAFETY: only strings go in.
    unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            &HSTRING::from(link),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}
