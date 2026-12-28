//! The window. The agent starts it, and it ends when somebody closes it.

fn main() {
    #[cfg(target_os = "macos")]
    bulkshare_macos::appkit::run();
    #[cfg(not(target_os = "macos"))]
    eprintln!("This window is for macOS");
}
