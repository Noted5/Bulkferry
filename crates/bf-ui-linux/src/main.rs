//! The window on Linux. The agent starts it when there is something to show, and it ends when it is closed.

#[cfg(target_os = "linux")]
mod window;

#[cfg(target_os = "linux")]
fn main() {
    window::run();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This window is only for Linux");
}
