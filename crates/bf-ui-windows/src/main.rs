//! The window. The agent starts it when there is something to show, and it ends when it is closed.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod links;
#[cfg(windows)]
mod look;
#[cfg(windows)]
mod motion;
#[cfg(windows)]
mod older;
#[cfg(windows)]
mod online;
#[cfg(windows)]
mod screens;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod tree;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    window::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This window is only for Windows");
}
