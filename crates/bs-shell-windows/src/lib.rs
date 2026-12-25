//! The entry in the right-click menu.
//!
//! This code runs inside the Explorer. So building the menu reads and writes nothing,
//! a click only collects the paths, and no panic leaves this library.
#![cfg(windows)]
#![allow(unsafe_code)]

use bs_ipc::{Command, Place, Problem, Show};
use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows_core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, Interface as _, PCWSTR, PWSTR, Ref, Result, implement, w};

/// Computers have this number in their registry, so it must never change.
const CLASS: GUID = GUID::from_u128(0x7b0f4c52_9d1e_4c7a_8a53_2f6e1c0b5d11);

fn guard<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(E_FAIL.into()))
}

/// The agent lies next to this library.
fn agent() -> Result<PathBuf> {
    let mut module = HMODULE::default();
    let mut buffer = vec![0_u16; 32_768];
    // SAFETY: the address is a function in this library, and the buffer knows its length.
    let length = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(agent as *const u16),
            &mut module,
        )?;
        GetModuleFileNameW(Some(module), &mut buffer)
    };
    let own = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length as usize]));
    Ok(own.with_file_name("bulkshare-agent.exe"))
}

fn paths(items: &IShellItemArray) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    // SAFETY: the Explorer gives a valid list, and every name is freed once.
    unsafe {
        for index in 0..items.GetCount()? {
            // Things without a path, such as "This PC", are left out.
            let Ok(name) = items.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            paths.push(std::ffi::OsString::from_wide(name.as_wide()).into());
            CoTaskMemFree(Some(name.0 as *const c_void));
        }
    }
    Ok(paths)
}

/// Gives the selection to the agent, and starts it first if necessary.
fn hand_over(paths: Vec<PathBuf>, agent: PathBuf) {
    let Some(data_dir) = bs_core::dirs::data_dir() else {
        return;
    };
    let command = Command::Open(Show::Send(paths), Place::Centre);
    for attempt in 0..100 {
        match bs_ipc::send(&data_dir, command.clone()) {
            Err(Problem::NotRunning(_)) => {}
            _ => return,
        }
        if attempt == 0 && std::process::Command::new(&agent).arg("--background").spawn().is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[implement(IExplorerCommand)]
struct Entry;

impl IExplorerCommand_Impl for Entry_Impl {
    fn GetTitle(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        // SAFETY: copies a constant text.
        unsafe { SHStrDupW(w!("BulkShare")) }
    }

    fn GetIcon(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        // SAFETY: copies a text that lives until the end of the call.
        guard(|| unsafe { SHStrDupW(&HSTRING::from(agent()?.as_path())) })
    }

    fn GetToolTip(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLASS)
    }

    fn GetState(&self, _: Ref<IShellItemArray>, _: BOOL) -> Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _: Ref<IBindCtx>) -> Result<()> {
        guard(|| {
            let (paths, agent) = (paths(items.ok()?)?, agent()?);
            if paths.is_empty() {
                return Ok(());
            }
            // The person clicked in the Explorer, so BulkShare may come to the front.
            // SAFETY: only a number goes in.
            _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            // The Explorer must never wait for BulkShare. This library stays loaded, see below.
            std::thread::spawn(move || _ = catch_unwind(|| hand_over(paths, agent)));
            Ok(())
        })
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let entry: IUnknown = Entry.into();
        // SAFETY: the pointers come from Windows and are valid for this call.
        unsafe { entry.query(iid, object).ok() }
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllGetClassObject(class: *const GUID, iid: *const GUID, object: *mut *mut c_void) -> HRESULT {
    // SAFETY: the pointers come from Windows and are valid for this call.
    unsafe {
        if *class != CLASS {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IUnknown = Factory.into();
        factory.query(iid, object)
    }
}

/// "No": a thread of this library may still be running.
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}
