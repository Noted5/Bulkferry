//! The icon in the panel and its menu.

use crate::agent::Handle;
use crate::view::{View, logo};
use crate::{Buttons, Note};
use bf_ipc::{Command, Place, Show, Update};
use futures_util::StreamExt as _;
use ksni::menu::{CheckmarkItem, StandardItem, Submenu};
use ksni::{Icon, MenuItem, ToolTip, TrayMethods as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::watch;
use zbus::{Connection, OwnedVariant, Proxy};

/// Panels take the one that fits best.
const SIZES: [u32; 4] = [22, 24, 32, 48];
/// The desktop may still be starting.
const PATIENCE: Duration = Duration::from_secs(20);

struct Tray {
    agent: Handle,
    view: View,
    /// How bright the panel is
    light: bool,
    missing: Arc<AtomicBool>,
}

impl Tray {
    fn open(&self, show: Show) {
        self.agent.send(Command::Open(show, Place::Tray));
    }
}

fn item(label: String, enabled: bool, press: impl Fn(&mut Tray) + Send + 'static) -> MenuItem<Tray> {
    StandardItem {
        label,
        enabled,
        activate: Box::new(move |tray, _token| press(tray)),
        ..Default::default()
    }
    .into()
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "bulkferry".into()
    }

    fn title(&self) -> String {
        bf_core::PRODUCT_NAME.into()
    }

    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        self.open(Show::Home);
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let mark = self.view.mark(self.light);
        let picture = |size: u32| {
            let mut data = logo::draw(size, &mark);
            // The opacity comes first here.
            data.as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|pixel| pixel.rotate_right(1));
            Icon {
                width: size as i32,
                height: size as i32,
                data,
            }
        };
        SIZES.map(picture).into()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.view.words(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let running = !self.view.running.is_empty();
        let update = match &self.view.update {
            Update::Found(version) => format!("Update to {version}"),
            _ => "Check for updates".into(),
        };
        let mut items = vec![
            CheckmarkItem {
                label: "Online".into(),
                checked: self.view.wants_online,
                activate: Box::new(|tray: &mut Self, _token| {
                    // Shows the choice at once. The agent confirms it.
                    tray.view.wants_online = !tray.view.wants_online;
                    tray.agent.send(Command::Online(tray.view.wants_online));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            item("Send files...".into(), true, |tray| tray.open(Show::Home)),
            item("Active transfers".into(), running, |tray| {
                tray.open(Show::Transfer(match tray.view.running.as_slice() {
                    [one] => Some(one.clone()),
                    _ => None,
                }));
            }),
            item("Settings".into(), true, |tray| tray.open(Show::Settings)),
        ];
        if self.view.update != Update::None {
            items.push(item(update, true, |tray| {
                if !matches!(tray.view.update, Update::Found(_)) {
                    tray.agent.send(Command::LookForUpdate);
                }
                tray.open(Show::Update);
            }));
        }
        items.push(MenuItem::Separator);
        let quit = |label: &str| item(label.into(), true, |tray| tray.agent.send(Command::Quit));
        items.push(if running {
            Submenu {
                label: "Quit Bulkferry".into(),
                submenu: vec![
                    item("Files are still on their way".into(), false, |_| {}),
                    quit("Quit anyway"),
                ],
                ..Default::default()
            }
            .into()
        } else {
            quit("Quit Bulkferry")
        });
        items
    }

    fn tray_unavailable(&self, _reason: ksni::Error) -> bool {
        self.missing.store(true, Ordering::Relaxed);
        // It waits for a panel that comes later.
        true
    }

    fn tray_available(&self) {
        self.missing.store(false, Ordering::Relaxed);
    }
}

/// Shows the icon for as long as the program runs. Returns early whether this desktop has no place for it.
pub async fn run(agent: Handle, mut views: watch::Receiver<View>, bus: Option<Connection>) -> bool {
    let missing = Arc::new(AtomicBool::new(false));
    let (looks, mut look) = watch::channel(false);
    tokio::spawn(watch_look(bus, looks));
    let view = views.borrow_and_update().clone();
    let light = *look.borrow_and_update();
    let tray = Tray {
        agent,
        view,
        light,
        missing: missing.clone(),
    };
    let Ok(tray) = tray.assume_sni_available(true).spawn().await else {
        return true;
    };
    tokio::spawn(async move {
        loop {
            tokio::select! {
                Ok(()) = views.changed() => {}
                Ok(()) = look.changed() => {}
                else => break,
            }
            let (view, light) = (views.borrow_and_update().clone(), *look.borrow_and_update());
            tray.update(|tray| (tray.view, tray.light) = (view, light)).await;
        }
    });
    tokio::time::sleep(PATIENCE).await;
    missing.load(Ordering::Relaxed)
}

/// Finds out how bright the panel is, now and after every change.
async fn watch_look(bus: Option<Connection>, light: watch::Sender<bool>) -> Option<()> {
    // Their panels are dark in every theme.
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if ["GNOME", "Unity", "Cinnamon"].iter().any(|dark| desktop.contains(dark)) {
        return None;
    }
    let (name, path) = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
    let settings = Proxy::new(&bus?, name, path, "org.freedesktop.portal.Settings")
        .await
        .ok()?;
    let mut changes = settings.receive_signal("SettingChanged").await.ok()?;
    let key = ("org.freedesktop.appearance", "color-scheme");
    loop {
        // 1 is dark, 2 is light, and 0 means that nobody has decided.
        if let Ok(scheme) = settings.call::<_, _, OwnedVariant>("ReadOne", &key).await {
            _ = light.send(u32::try_from(scheme).is_ok_and(|scheme| scheme != 1));
        }
        changes.next().await?;
    }
}

pub fn explain() -> Note {
    Note {
        id: "no-icon".into(),
        title: "Bulkferry is running without an icon".into(),
        body: "This desktop shows no icons of running apps. Open Bulkferry from the list of apps, or right-click a \
               file. GNOME shows the icon with the extension AppIndicator Support"
            .into(),
        buttons: Buttons::None,
    }
}
