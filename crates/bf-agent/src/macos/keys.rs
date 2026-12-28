//! Keys that work in every program. AppKit has nothing for this, so it is the older Carbon, which needs no permission.

use super::{copied, send};
use bf_core::settings::Shortcut;
use bf_ipc::{Command, Place};
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::null_mut;

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: usize,
        types: *const EventType,
        data: *mut c_void,
        installed: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        registered: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
}

thread_local! {
    static CURRENT: Cell<*mut c_void> = const { Cell::new(null_mut()) };
    static LISTENS: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn pressed(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    send(Command::Open(copied(), Place::Centre));
    0
}

/// Takes new keys, or none. Only from the first thread. Returns false if another program has them.
pub fn set(keys: Option<Shortcut>) -> bool {
    // SAFETY: the structures live until the calls return. A key is only released once.
    unsafe {
        let old = CURRENT.replace(null_mut());
        if !old.is_null() {
            UnregisterEventHotKey(old);
        }
        let Some(keys) = keys else { return true };
        let Some(code) = keys.mac_code() else { return false };
        let target = GetApplicationEventTarget();
        if !LISTENS.replace(true) {
            // "keyb", and a hot key that was pressed
            let kind = EventType {
                class: u32::from_be_bytes(*b"keyb"),
                kind: 5,
            };
            InstallEventHandler(target, pressed, 1, &kind, null_mut(), null_mut());
        }
        let on = |on: bool, modifier: u32| if on { modifier } else { 0 };
        let modifiers = on(keys.shift, 1 << 9) | on(keys.alt, 1 << 11) | on(keys.control, 1 << 12);
        let id = HotKeyId {
            signature: u32::from_be_bytes(*b"BkSh"),
            id: 1,
        };
        let mut new = null_mut();
        let done = RegisterEventHotKey(code.into(), modifiers, id, target, 0, &mut new) == 0;
        CURRENT.set(new);
        done
    }
}
