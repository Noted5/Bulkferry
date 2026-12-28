//! The real program on macOS, without its app folder. Notifications and start at login need that, everything else not.
#![cfg(target_os = "macos")]

use bf_ipc::{Command, Place, Push, Show};
use std::path::Path;
use std::process::{Child, Command as Program, Stdio};
use std::time::Duration;

/// Ends with the test, also when that fails.
struct Agent(Child);

impl Drop for Agent {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn start(home: &Path, arguments: &[&str]) -> Child {
    Program::new(env!("CARGO_BIN_EXE_bulkferry-agent"))
        .args(arguments)
        .env("BULKFERRY_HOME", home)
        .env("BULKFERRY_KEYCHAIN", "BulkferryTest")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

fn soon<T>(mut look: impl FnMut() -> Option<T>) -> T {
    for _ in 0..200 {
        if let Some(found) = look() {
            return found;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("this never happened");
}

#[test]
fn one_agent_for_everything() {
    let home = tempfile::tempdir().unwrap();
    // Nobody looks for this computer while a test runs, and no port is taken.
    let settings = r#"{ "welcomed": true, "online": false, "port": 0 }"#;
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let mut agent = Agent(start(home.path(), &["--background"]));
    let mut watch = soon(|| bf_ipc::watch(home.path()).ok());
    let state = watch.find_map(|push| match push {
        Push::State(state) => Some(state),
        Push::Show(..) => None,
    });
    let state = state.unwrap();
    assert!(state.settings.welcomed && !state.online);
    // Outside of the app folder there is no entry in the Finder.
    assert!(!state.menu && !state.autostart);

    // A second start only hands over what it was asked for.
    let file = home.path().join("a file.txt");
    std::fs::write(&file, "x").unwrap();
    let second = start(home.path(), &["--send", file.to_str().unwrap()]).wait().unwrap();
    assert!(second.success());
    // Every window hears first what it should begin with.
    let shown = watch.find_map(|push| match push {
        Push::Show(show, place) if show != Show::Home => Some((show, place)),
        _ => None,
    });
    assert_eq!(shown, Some((Show::Send(vec![file]), Place::Centre)));

    // The clipboard belongs to whoever runs this, so it only gets its own text back.
    let before = Program::new("/usr/bin/pbpaste").output().unwrap().stdout;
    let before = String::from_utf8_lossy(&before).into_owned();
    if !before.is_empty() {
        bf_ipc::send(home.path(), Command::Copy(before.clone())).unwrap();
        let after = Program::new("/usr/bin/pbpaste").output().unwrap().stdout;
        assert_eq!(String::from_utf8_lossy(&after), before);
    }

    assert!(start(home.path(), &["--quit"]).wait().unwrap().success());
    assert!(soon(|| agent.0.try_wait().unwrap()).success());
    assert_eq!(watch.next(), None);
}
