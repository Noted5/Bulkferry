//! The part of Bulkferry that always runs. It works the same on every system.
//! Everything that a system does in its own way goes through [`Host`].

mod agent;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod buttons;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod release;
mod server;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod sounds;
mod transfers;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod update;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod view;
mod waiting;
#[cfg(windows)]
pub mod windows;

pub use agent::{Handle, Options, Problem, start};

use bf_core::settings::{Happening, Shortcut};
use bf_ipc::State;
use std::path::Path;

/// What the agent needs from the system around it. The calls come from one thread and must be quick.
pub trait Host: Send + 'static {
    /// Starts the window program. It connects back by itself.
    /// `front` allows it to take the keyboard, because the person asked for it.
    /// Returns `false` if something is missing first. Then the host sends [`bf_ipc::Command::Open`] when it is there.
    fn open_window(&mut self, _front: bool) -> Result<bool, String> {
        Ok(true)
    }
    /// Allows the window program to come to the front.
    fn hand_over(&mut self, _process: u32) {}
    /// Something changed, for the tray icon.
    fn changed(&mut self, _state: &State) {}
    fn notify(&mut self, _note: Note) {}
    /// Takes a notification back.
    fn withdraw(&mut self, _id: &str) {}
    /// `volume` is 0 to 100.
    fn play(&mut self, _what: Happening, _volume: u8) {}
    /// A full-screen program or a presentation must not be disturbed.
    fn busy(&self) -> bool {
        false
    }
    /// Shows a file or folder in the file manager.
    fn reveal(&mut self, _path: &Path) -> Result<(), String> {
        Err("This does not work on this system yet".into())
    }
    fn autostart(&self) -> bool {
        false
    }
    fn set_autostart(&mut self, _on: bool) -> Result<(), String> {
        Err("This does not work on this system yet".into())
    }
    /// Whether the right-click entry is there and complete.
    fn menu(&self) -> bool {
        false
    }
    fn set_menu(&mut self, _on: bool) -> Result<(), String> {
        Err("This does not work on this system yet".into())
    }
    /// Keys that open the window with what was copied. Nothing if they are switched off.
    fn set_shortcut(&mut self, _keys: Option<Shortcut>) -> Result<(), String> {
        Ok(())
    }
    /// Puts text into the clipboard.
    fn copy(&mut self, _text: &str) -> Result<(), String> {
        Err("This does not work on this system yet".into())
    }
    /// A key from the safe of the system.
    fn secret(&self, _name: &str) -> Option<String> {
        None
    }
    /// Keeps a key there, or removes it.
    fn set_secret(&mut self, _name: &str, _secret: Option<&str>) -> Result<(), String> {
        Err("This does not work on this system yet".into())
    }
    /// Everything has stopped.
    fn quit(&mut self) {}
}

/// Gets new versions. The calls can take minutes, so they run on their own thread.
pub trait Updates: Send + Sync + 'static {
    /// The version that is newer than this one.
    fn check(&self) -> Result<Option<String>, String>;
    /// Loads what [`Updates::check`] has found. `progress` gets percent.
    fn download(&self, progress: &mut dyn FnMut(u8)) -> Result<(), String>;
    /// Starts the installer. It waits until this program has ended, and starts the new one, with a window or without.
    fn install(&self, window: bool) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// ID of the offer, transfer or text.
    pub id: String,
    pub title: String,
    pub body: String,
    pub buttons: Buttons,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Buttons {
    None,
    /// Accept, Decline and Show.
    Offer,
    OpenFolder,
    Retry,
    CopyLink,
    Update,
    /// No button, but a click leads to the own links.
    Links,
}
