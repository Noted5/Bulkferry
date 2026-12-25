//! Command line for development and tests. `send`, `receive` and `bench` arrive in milestone 1.

use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => {
            println!("{} {}", bs_core::PRODUCT_NAME, bs_core::VERSION);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("Nothing to do yet. Try: bs-cli --version");
            ExitCode::FAILURE
        }
    }
}
