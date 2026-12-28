//! Notifications with buttons, and the file manager.

use crate::agent::Handle;
use crate::{Note, buttons};
use futures_util::{FutureExt as _, StreamExt as _};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;
use zbus::{Connection, Proxy, Variant};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

pub enum Ask {
    Show(Note),
    Remove(String),
    Reveal(PathBuf),
    /// Take back everything and stop.
    End,
}

pub struct Desktop {
    bus: Option<Connection>,
    agent: Arc<OnceLock<Handle>>,
    quiet: Arc<AtomicBool>,
    /// What is shown: the ID of the notification, the note's own ID, and what a click next to the buttons does.
    shown: HashMap<u32, (String, &'static str)>,
    /// The text may have markup, so everything that looks like it has to be escaped.
    markup: bool,
}

impl Desktop {
    pub fn new(bus: Option<Connection>, agent: Arc<OnceLock<Handle>>, quiet: Arc<AtomicBool>) -> Self {
        Self {
            bus,
            agent,
            quiet,
            shown: HashMap::new(),
            markup: true,
        }
    }

    pub async fn run(mut self, mut asked: mpsc::UnboundedReceiver<Ask>) {
        let Some(bus) = self.bus.clone() else {
            return without_bus(asked).await;
        };
        let Ok(server) = Proxy::new(&bus, NAME, PATH, NAME).await else {
            return without_bus(asked).await;
        };
        let (Ok(mut pressed), Ok(mut closed)) = (
            server.receive_signal("ActionInvoked").await,
            server.receive_signal("NotificationClosed").await,
        ) else {
            return without_bus(asked).await;
        };
        if let Ok(can) = server.call::<_, _, Vec<String>>("GetCapabilities", &()).await {
            self.markup = can.iter().any(|can| can == "body-markup");
        }
        // Only KDE has this.
        let mut inhibited = server.receive_property_changed::<bool>("Inhibited").await;
        loop {
            tokio::select! {
                ask = asked.recv() => match ask {
                    Some(Ask::Show(note)) => self.show(&server, &note).await,
                    Some(Ask::Remove(id)) => self.remove(&server, &id).await,
                    Some(Ask::Reveal(path)) => _ = tokio::spawn(reveal(bus.clone(), path)),
                    Some(Ask::End) | None => break,
                },
                Some(signal) = pressed.next() => {
                    if let Ok((id, action)) = signal.body().deserialize::<(u32, String)>() {
                        self.press(id, &action);
                    }
                }
                Some(signal) = closed.next() => {
                    // A press on a button closes it too. The press may be the second message to arrive.
                    while let Some(Some(signal)) = pressed.next().now_or_never() {
                        if let Ok((id, action)) = signal.body().deserialize::<(u32, String)>() {
                            self.press(id, &action);
                        }
                    }
                    if let Ok((id, _)) = signal.body().deserialize::<(u32, u32)>() {
                        self.shown.remove(&id);
                    }
                }
                Some(change) = inhibited.next() => {
                    self.quiet.store(change.get().await.unwrap_or_default(), Ordering::Relaxed);
                }
            }
        }
        for id in self.shown.keys() {
            _ = server.call::<_, _, ()>("CloseNotification", id).await;
        }
    }

    fn press(&self, id: u32, action: &str) {
        let Some((note, click)) = self.shown.get(&id) else {
            return;
        };
        let action = if action == "default" { click } else { action };
        if let Some(agent) = self.agent.get() {
            agent.send(buttons::command(action, note.clone()));
        }
    }

    async fn show(&mut self, server: &Proxy<'_>, note: &Note) {
        let old = self.shown.iter().find(|(_, (shown, _))| *shown == note.id);
        let old = old.map_or(0, |(id, _)| *id);
        let mut actions = vec!["default", "Show"];
        for (label, argument) in buttons::of(note) {
            actions.extend([*argument, *label]);
        }
        let hints = HashMap::from([
            ("desktop-entry", Variant::from("bulkferry")),
            // The app plays its own sounds.
            ("suppress-sound", Variant::from(true)),
        ]);
        let title = plain(&note.title);
        let body = plain(&note.body);
        let body = if self.markup { escaped(&body) } else { body };
        let message = (
            bf_core::PRODUCT_NAME,
            old,
            "bulkferry",
            title,
            body,
            actions,
            hints,
            -1_i32,
        );
        // Without a program that shows notifications there are none, which is fine.
        if let Ok(id) = server.call::<_, _, u32>("Notify", &message).await {
            self.shown.remove(&old);
            self.shown.insert(id, (note.id.clone(), buttons::press(note)));
        }
    }

    async fn remove(&mut self, server: &Proxy<'_>, note: &str) {
        let found = self.shown.iter().find(|(_, (shown, _))| shown == note);
        if let Some(id) = found.map(|(id, _)| *id) {
            self.shown.remove(&id);
            _ = server.call::<_, _, ()>("CloseNotification", &id).await;
        }
    }
}

/// Folders can still be opened.
async fn without_bus(mut asked: mpsc::UnboundedReceiver<Ask>) {
    while let Some(ask) = asked.recv().await {
        match ask {
            Ask::Reveal(path) => open(&path),
            Ask::End => break,
            Ask::Show(_) | Ask::Remove(_) => {}
        }
    }
}

/// Names and texts come from other devices. No line breaks and nothing that turns the direction around.
fn plain(text: &str) -> String {
    let letters = text
        .chars()
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter });
    letters.filter(|letter| !letter.is_control()).collect()
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

async fn reveal(bus: Connection, path: PathBuf) {
    let name = "org.freedesktop.FileManager1";
    let items = (vec![address(&path)], "");
    let call = bus.call_method(
        Some(name),
        "/org/freedesktop/FileManager1",
        Some(name),
        "ShowItems",
        &items,
    );
    let answer = tokio::time::timeout(std::time::Duration::from_secs(10), call).await;
    // Small file managers do not have this.
    if let Ok(Err(_)) = answer {
        open(&path);
    }
}

/// Shows the folder of a file.
fn open(path: &Path) {
    let folder = path.parent().unwrap_or(path);
    if let Ok(mut child) = std::process::Command::new("xdg-open").arg(folder).spawn() {
        std::thread::spawn(move || _ = child.wait());
    }
}

fn address(path: &Path) -> String {
    let mut address = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'/' | b'-' | b'_' | b'.' | b'~' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' => {
                address.push(char::from(*byte));
            }
            _ => _ = write!(address, "%{byte:02X}"),
        }
    }
    address
}

/// The switch "Do not disturb" of GNOME
pub fn gnome_is_quiet() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    desktop.contains("GNOME") && {
        let mut ask = std::process::Command::new("gsettings");
        let answer = ask
            .args(["get", "org.gnome.desktop.notifications", "show-banners"])
            .output();
        answer.is_ok_and(|answer| answer.stdout.starts_with(b"false"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_others_is_only_text() {
        let evil = "<b>Hi</b>\n&amp;\u{1b}[0m";
        assert_eq!(escaped(&plain(evil)), "&lt;b&gt;Hi&lt;/b&gt; &amp;amp;[0m");
    }

    #[test]
    fn paths_become_addresses() {
        assert_eq!(address(Path::new("/a b/ü#?%.txt")), "file:///a%20b/%C3%BC%23%3F%25.txt");
    }
}
