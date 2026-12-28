//! Keys of servers, in the keychain of macOS.
//!
//! `security`, a part of macOS, reads and writes them. The keychain remembers which program made an entry by its
//! signature. Bulkferry has a new one with every version, so macOS would ask for the password after every update.

use std::io::Write as _;
use std::process::{Command, Stdio};

const PROGRAM: &str = "/usr/bin/security";
/// Tests with an own folder must not touch the keys of the real app.
fn service() -> String {
    match std::env::var("BULKFERRY_KEYCHAIN") {
        Ok(name) => name,
        Err(_) => bf_core::PRODUCT_NAME.into(),
    }
}

pub fn read(name: &str) -> Option<String> {
    let answer = Command::new(PROGRAM)
        .args(["find-generic-password", "-s", &service(), "-a", name, "-w"])
        .output()
        .ok()?;
    let secret = String::from_utf8(answer.stdout).ok()?;
    let secret = secret.trim_end_matches('\n');
    (answer.status.success() && !secret.is_empty()).then(|| secret.to_owned())
}

pub fn write(name: &str, secret: Option<&str>) -> Result<(), String> {
    let service = service();
    let Some(secret) = secret else {
        // If there is none, that is fine too.
        _ = Command::new(PROGRAM)
            .args(["delete-generic-password", "-s", &service, "-a", name])
            .output();
        return Ok(());
    };
    // Other programs can see the arguments of a program, but not what it reads.
    let run = || {
        let mut tool = Command::new(PROGRAM)
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let hex: String = secret.bytes().map(|byte| format!("{byte:02x}")).collect();
        let order = format!(
            "add-generic-password -U -s {} -a {} -X {hex}\n",
            quoted(&service),
            quoted(name)
        );
        tool.stdin
            .take()
            .expect("it was asked for")
            .write_all(order.as_bytes())?;
        tool.wait()
    };
    run().map_err(|error: std::io::Error| error.to_string())?;
    // The tool does not always say when something went wrong.
    if read(name).as_deref() == Some(secret) {
        Ok(())
    } else {
        Err("it did not take the key".into())
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keychain_keeps_a_key() {
        let open = Command::new(PROGRAM).arg("show-keychain-info").output();
        if !open.is_ok_and(|answer| answer.status.success()) {
            // So it is over SSH, where nobody can enter the password.
            return eprintln!("The keychain is locked, so this was not tested");
        }
        // Not the entry of the app that somebody may use here
        // SAFETY: no other test of this program reads the environment.
        unsafe { std::env::set_var("BULKFERRY_KEYCHAIN", "Bulkferry \"test\"") };
        let name = format!("test {}", std::process::id());
        for secret in ["first-Key_1", "with \"quotes\" and $signs"] {
            assert_eq!(write(&name, Some(secret)), Ok(()));
            assert_eq!(read(&name).as_deref(), Some(secret));
        }
        assert_eq!(write(&name, None), Ok(()));
        assert_eq!(read(&name), None);
    }
}
