//! Starts the agent, or hands over to the one that is running already.
#![windows_subsystem = "windows"]

fn main() {
    #[cfg(windows)]
    std::process::exit(bs_agent::windows::run());
    #[cfg(target_os = "linux")]
    std::process::exit(bs_agent::linux::run());
    #[cfg(target_os = "macos")]
    std::process::exit(bs_agent::macos::run());
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    eprintln!("The app for this system comes later. Use the command line for now");
}
