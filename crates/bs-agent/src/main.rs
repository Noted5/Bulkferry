//! Starts the agent, or hands over to the one that is running already.
#![windows_subsystem = "windows"]

fn main() {
    #[cfg(windows)]
    std::process::exit(bs_agent::windows::run());
    #[cfg(not(windows))]
    eprintln!("The app for this system comes later. Use the command line for now");
}
