//! The real program on Linux, with an own D-Bus and a stand-in for the desktop. Needs `dbus-daemon`.
#![cfg(target_os = "linux")]

mod common;

use common::*;
use std::collections::HashMap;
use std::io::{BufRead as _, BufReader};
use std::os::unix::fs::PermissionsExt as _;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use zbus::object_server::SignalEmitter;
use zbus::{OwnedVariant, Variant, interface};

/// What the program asked the desktop for
#[derive(Debug)]
enum Asked {
    /// ID, title, and the names and labels of the buttons
    Note(u32, String, Vec<String>),
    Closed(u32),
    /// The name on the bus of the icon
    Icon(String),
    Folder(Vec<String>),
}

struct Notifications(Sender<Asked>, u32);

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &mut self,
        _app: String,
        _replaces: u32,
        _icon: String,
        title: String,
        _body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        _time: i32,
    ) -> u32 {
        assert!(hints.contains_key("desktop-entry"));
        self.1 += 1;
        _ = self.0.send(Asked::Note(self.1, title, actions));
        self.1
    }

    fn close_notification(&self, id: u32) {
        _ = self.0.send(Asked::Closed(id));
    }

    fn get_capabilities(&self) -> Vec<String> {
        vec!["actions".into(), "body-markup".into()]
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
}

struct Panel(Sender<Asked>);

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Panel {
    fn register_status_notifier_item(&self, service: String) {
        _ = self.0.send(Asked::Icon(service));
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Files(Sender<Asked>);

#[interface(name = "org.freedesktop.FileManager1")]
impl Files {
    fn show_items(&self, items: Vec<String>, _token: String) {
        _ = self.0.send(Asked::Folder(items));
    }
}

/// Ends the programs also when a test fails
struct Ends(Child);

impl Drop for Ends {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn wait<T>(asked: &Receiver<Asked>, mut wanted: impl FnMut(&Asked) -> Option<T>) -> T {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let left = end.saturating_duration_since(std::time::Instant::now());
        let next = asked.recv_timeout(left).expect("the program asks for it");
        if let Some(found) = wanted(&next) {
            return found;
        }
    }
}

fn button(asked: &Receiver<Asked>, name: &str) -> (u32, String) {
    wait(asked, |asked| match asked {
        Asked::Note(id, title, actions) if actions.iter().any(|action| action == name) => Some((*id, title.clone())),
        _ => None,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_click_on_the_notification_is_enough() {
    let dir = tempfile::tempdir().unwrap();
    let (home, data, tools) = (
        dir.path().join("home"),
        dir.path().join("sam"),
        dir.path().join("tools"),
    );
    for folder in [&home, &data, &tools] {
        std::fs::create_dir(folder).unwrap();
    }
    // File managers that this computer seems to have
    for name in ["dolphin", "nemo", "thunar"] {
        std::fs::write(tools.join(name), "").unwrap();
        std::fs::set_permissions(tools.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let mut bus = std::process::Command::new("dbus-daemon");
    let bus = bus
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped());
    let mut bus = Ends(bus.spawn().expect("dbus-daemon is installed"));
    let mut address = String::new();
    BufReader::new(bus.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let address = address.trim();
    let (asks, asked) = std::sync::mpsc::channel();
    let desktop = zbus::connection::Builder::address(address)
        .name("org.freedesktop.Notifications")
        .name("org.kde.StatusNotifierWatcher")
        .name("org.freedesktop.FileManager1")
        .serve_at("/org/freedesktop/Notifications", Notifications(asks.clone(), 0))
        .serve_at("/StatusNotifierWatcher", Panel(asks.clone()))
        .serve_at("/org/freedesktop/FileManager1", Files(asks))
        .build()
        .await
        .unwrap();
    let emitter = SignalEmitter::new(&desktop, "/org/freedesktop/Notifications").unwrap();

    let settings = Settings {
        name: "Sam".into(),
        welcomed: true,
        port: 0,
        download_dir: Some(home.join("Down loads")),
        ..Settings::default()
    };
    bf_core::settings::save(&data, &settings).unwrap();
    let program = |argument: &str| {
        let mut program = std::process::Command::new(env!("CARGO_BIN_EXE_bulkferry-agent"));
        for variable in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "DISPLAY", "WAYLAND_DISPLAY"] {
            program.env_remove(variable);
        }
        program
            .arg(argument)
            .env("HOME", &home)
            .env("BULKFERRY_HOME", &data)
            .env("PATH", &tools)
            .env("XDG_CURRENT_DESKTOP", "KDE")
            // As if somebody started it from another program that is an AppImage
            .env("APPIMAGE", "/somewhere/Other.AppImage")
            .env("APPDIR", "/usr")
            .env("DBUS_SESSION_BUS_ADDRESS", address);
        program
    };
    let mut sam = Ends(program("--background").spawn().unwrap());

    let icon = wait(&asked, |asked| match asked {
        Asked::Icon(name) => Some(name.clone()),
        _ => None,
    });
    // The first start puts Bulkferry into the file managers and the list of apps, and lets it start with the system.
    let entries = [
        ".local/share/kio/servicemenus/bulkferry.desktop",
        ".local/share/nemo/actions/bulkferry.nemo_action",
        ".local/share/applications/bulkferry.desktop",
        ".local/share/icons/hicolor/scalable/apps/bulkferry.svg",
        ".config/autostart/bulkferry.desktop",
        ".config/Thunar/uca.xml",
    ];
    for entry in entries {
        assert!(home.join(entry).exists(), "{entry}");
    }
    let start = std::fs::read_to_string(home.join(".config/autostart/bulkferry.desktop")).unwrap();
    assert!(start.contains("bulkferry-agent") && !start.contains("Other"), "{start}");

    let alex = Agent::start(dir.path().join("alex"), "Alex").await;
    let file = write(&dir.path().join("summer & sun.jpg"), 3_000_000);
    let port = format!("127.0.0.1:{}", port(&data));
    let to = alex.ask(Command::Find(port)).await.unwrap().unwrap();
    let send = Command::Send {
        to: vec![to],
        paths: vec![file],
        zip: false,
    };
    alex.ask(send).await.unwrap();

    let (id, title) = button(&asked, "accept");
    assert_eq!(title, "Alex wants to send you 1 file");
    Notifications::action_invoked(&emitter, id, "accept").await.unwrap();
    Notifications::notification_closed(&emitter, id, 2).await.unwrap();
    let (id, title) = button(&asked, "folder");
    assert_eq!(title, "Received from Alex");
    let got = home.join("Down loads/summer & sun.jpg");
    assert_eq!(std::fs::metadata(&got).unwrap().len(), 3_000_000);
    Notifications::action_invoked(&emitter, id, "folder").await.unwrap();
    // Both happen side by side: the folder opens, and the notification has done its work.
    let (mut shown, mut closed) = (None, false);
    wait(&asked, |asked| {
        match asked {
            Asked::Folder(items) => shown = Some(items.clone()),
            Asked::Closed(old) => closed |= *old == id,
            _ => {}
        }
        (closed && shown.is_some()).then_some(())
    });
    let shown = shown.unwrap();
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0].ends_with("/home/Down%20loads/summer%20%26%20sun.jpg"),
        "{shown:?}"
    );

    // The menu of the icon can end it.
    let menu = zbus::Proxy::new(&desktop, icon.as_str(), "/MenuBar", "com.canonical.dbusmenu");
    let menu = menu.await.unwrap();
    type Layout = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);
    let all: (u32, Layout) = menu.call("GetLayout", &(0, -1, Vec::<&str>::new())).await.unwrap();
    let items = all
        .1
        .2
        .iter()
        .map(|item| Layout::try_from(item.try_clone().unwrap()).unwrap());
    let label = |item: &Layout| {
        let label = item.1.get("label").map(|label| label.try_clone().unwrap());
        label.and_then(|label| String::try_from(label).ok()).unwrap_or_default()
    };
    let items: Vec<(i32, String)> = items.map(|item| (item.0, label(&item))).collect();
    let labels: Vec<&str> = items.iter().map(|(_, label)| label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Online",
            "",
            "Send files...",
            "Active transfers",
            "Settings",
            "",
            "Quit Bulkferry"
        ]
    );
    let quit = items.last().unwrap().0;
    let click = (quit, "clicked", Variant::from(0), 0_u32);
    menu.call::<_, _, ()>("Event", &click).await.unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let ended = loop {
        if let Some(status) = sam.0.try_wait().unwrap() {
            break status;
        }
        assert!(std::time::Instant::now() < end, "it does not end");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert!(ended.success());
    // A window that opens only now must not bring it back.
    let window = Path::new(env!("CARGO_BIN_EXE_bulkferry-agent")).with_file_name("bulkferry-window");
    if window.exists() {
        let mut window = std::process::Command::new(window);
        window.env("BULKFERRY_HOME", &data).env(bf_ipc::OPENED, "1");
        assert!(window.status().unwrap().success());
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    assert!(bf_ipc::watch(&data).is_err());

    assert!(program("--uninstall").status().unwrap().success());
    for entry in &entries[..5] {
        assert!(!home.join(entry).exists(), "{entry}");
    }
    // This one could hold actions of others.
    assert!(
        !std::fs::read_to_string(home.join(entries[5]))
            .unwrap()
            .contains("bulkferry")
    );
}
