//! Lets the window start on Windows 10.
//!
//! `windows-reactor` loads the Windows App Runtime with two functions that Windows has since version 11. They are
//! linked with a delay (see `build.rs`), so the program starts without them. If one is missing, the linker's helper
//! asks [`missing`], which offers the way that Microsoft documents for older versions: its small loader library.
//! The agent has fetched it before it opens the window.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{Error, HRESULT, HSTRING, PCWSTR, Result, s, w};

/// Major version 2, which stands for all of 2.x.
const RELEASE: u32 = 0x0002_0000;
/// `windows-reactor` needs at least 2.6.4, with 16 bits per part.
const RUNTIME: u64 = 2 << 48 | 6 << 32 | 4 << 16;

/// `DelayLoadInfo` from Microsoft's `delayimp.h`.
#[repr(C)]
struct Info {
    size: u32,
    descriptor: *const c_void,
    slot: *const c_void,
    library: *const c_char,
    by_name: i32,
    name: *const c_char,
    module: *mut c_void,
    function: *mut c_void,
    error: u32,
}

const NO_LIBRARY: u32 = 3;
const NO_FUNCTION: u32 = 4;

/// The linker's helper looks for this name.
// SAFETY: nothing else in the program has this name, and the type is the one from `delayimp.h`.
#[used]
#[unsafe(no_mangle)]
static __pfnDliFailureHook2: unsafe extern "system" fn(u32, *const Info) -> *mut c_void = missing;

unsafe extern "system" fn missing(what: u32, info: *const Info) -> *mut c_void {
    // SAFETY: the helper passes a filled structure, and the name counts only if `by_name` is set.
    unsafe {
        match what {
            // Any library without the function leads to the next question.
            NO_LIBRARY => GetModuleHandleW(None).map_or(null_mut(), |module| module.0),
            NO_FUNCTION if (*info).by_name != 0 => match CStr::from_ptr((*info).name).to_bytes() {
                b"TryCreatePackageDependency" => create as *const () as *mut c_void,
                b"AddPackageDependency" => add as *const () as *mut c_void,
                _ => null_mut(),
            },
            _ => null_mut(),
        }
    }
}

/// In place of `TryCreatePackageDependency`: there is nothing to prepare.
unsafe extern "system" fn create(
    _user: *const c_void,
    _family: PCWSTR,
    _version: u64,
    _architectures: i32,
    _lifetime: i32,
    _artifact: PCWSTR,
    _options: i32,
    id: *mut *mut u16,
) -> HRESULT {
    // SAFETY: the caller passes a place for the answer. It frees the answer, which is fine with nothing in it.
    unsafe { *id = null_mut() };
    HRESULT(0)
}

/// In place of `AddPackageDependency`.
unsafe extern "system" fn add(
    _id: PCWSTR,
    _rank: i32,
    _options: i32,
    context: *mut *mut c_void,
    name: *mut *mut u16,
) -> HRESULT {
    // SAFETY: as above.
    unsafe { (*context, *name) = (null_mut(), null_mut()) };
    load().map_or_else(|error| error.code(), |()| HRESULT(0))
}

fn load() -> Result<()> {
    type Initialize = unsafe extern "system" fn(u32, PCWSTR, u64, i32) -> HRESULT;
    let folder = bs_core::dirs::data_dir().ok_or_else(Error::empty)?;
    let path = HSTRING::from(bs_ipc::loader(&folder).as_path());
    // SAFETY: the library has its full path, the signature is the one from `MddBootstrap.h`,
    // and it stays loaded until the program ends. The loader needs COM, which the window starts anyway.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let library = LoadLibraryExW(
            &path,
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )?;
        let initialize = GetProcAddress(library, s!("MddBootstrapInitialize2")).ok_or_else(Error::from_thread)?;
        let initialize = std::mem::transmute::<unsafe extern "system" fn() -> isize, Initialize>(initialize);
        initialize(RELEASE, w!(""), RUNTIME, 0).ok()
    }
}
