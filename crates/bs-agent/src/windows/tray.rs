//! The icon next to the clock and its menu.

use crate::agent::Handle;
use bs_ipc::{Command, Place, Show, Stage, State, Update};
use logo::{BLUE, Mark};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, IDYES, MB_ICONWARNING, MB_YESNO, SM_CXSMICON};

#[path = "../../../../assets/logo.rs"]
pub mod logo;

/// The part of the state that the tray shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    online: bool,
    wants_online: bool,
    problem: Option<String>,
    waiting: usize,
    /// IDs of the transfers that are not over.
    running: Vec<String>,
    /// How many of them wait for a device that is not there.
    asleep: usize,
    /// Nothing, if this copy cannot update itself.
    update: Update,
}

impl View {
    pub fn new(state: &State) -> Self {
        let open = state.transfers.iter().filter(|transfer| !transfer.stage.is_over());
        let (asleep, running): (Vec<_>, Vec<_>) = open.partition(|transfer| transfer.stage == Stage::Waiting);
        Self {
            online: state.online,
            wants_online: state.settings.online,
            problem: state.problem.clone(),
            waiting: state.offers.len(),
            running: running.into_iter().map(|transfer| transfer.id.clone()).collect(),
            asleep: asleep.len(),
            update: match &state.update {
                // Not a new icon for every percent.
                Update::Loading(version, _) => Update::Ready(version.clone()),
                update => update.clone(),
            },
        }
    }

    fn words(&self) -> String {
        let state = match self {
            Self { waiting: 1.., .. } => "Somebody wants to send you files".to_owned(),
            Self { running, .. } if running.len() == 1 => "1 transfer is running".into(),
            Self { running, .. } if !running.is_empty() => format!("{} transfers are running", running.len()),
            Self {
                problem: Some(problem), ..
            } => problem.clone(),
            Self { asleep: 1.., .. } => "Files wait for another device".into(),
            Self { online: true, .. } => "Online".into(),
            _ => "Offline".into(),
        };
        // Windows cuts longer texts off.
        format!("BulkShare: {state}").chars().take(120).collect()
    }

    fn mark(&self, light: bool) -> Mark {
        let plain = if light { [20, 20, 20, 255] } else { [255, 255, 255, 255] };
        let slabs = if self.online || !self.running.is_empty() {
            plain
        } else {
            [plain[0], plain[1], plain[2], 110]
        };
        let attention = self.waiting > 0 || self.problem.is_some();
        Mark {
            back: None,
            slabs,
            middle: if self.running.is_empty() { slabs } else { BLUE },
            dot: attention.then_some([0xF5, 0x9E, 0x0B, 255]),
        }
    }
}

pub struct Tray {
    agent: Handle,
    icon: TrayIcon,
    view: View,
    /// What the icon shows now, on which colour, and how large.
    drawn: Option<(View, bool, u32)>,
    online: CheckMenuItem,
    send: MenuItem,
    active: MenuItem,
    settings: MenuItem,
    update: MenuItem,
    quit: MenuItem,
}

/// The taskbar has its own setting, separate from the one for apps.
fn light() -> bool {
    windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_u32("SystemUsesLightTheme"))
        .is_ok_and(|light| light == 1)
}

impl Tray {
    pub fn new(agent: Handle) -> Result<Self, Box<dyn std::error::Error>> {
        let online = CheckMenuItem::new("Online", true, true, None);
        let send = MenuItem::new("Send files...", true, None);
        let active = MenuItem::new("Active transfers", true, None);
        let settings = MenuItem::new("Settings", true, None);
        let update = MenuItem::new("Check for updates", true, None);
        let quit = MenuItem::new("Quit BulkShare", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &online,
            &PredefinedMenuItem::separator(),
            &send,
            &active,
            &settings,
            &update,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            agent,
            icon,
            view: View::default(),
            drawn: None,
            online,
            send,
            active,
            settings,
            update,
            quit,
        })
    }

    pub fn show(&mut self, view: &View) {
        // SAFETY: only reads a number.
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
        let now = (view.clone(), light(), size);
        if self.drawn.as_ref() == Some(&now) {
            return;
        }
        let icon = Icon::from_rgba(logo::draw(size, &view.mark(now.1)), size, size);
        // Right after signing in, the taskbar may not be there yet. It gets the icon when it says that it is.
        let there = self.icon.set_icon(icon.ok()).is_ok() && self.icon.set_tooltip(Some(view.words())).is_ok();
        self.online.set_checked(view.wants_online);
        self.active.set_enabled(!view.running.is_empty());
        self.update.set_enabled(view.update != Update::None);
        self.update.set_text(match &view.update {
            Update::Found(version) => format!("Update to {version}"),
            _ => "Check for updates".into(),
        });
        self.view = view.clone();
        self.drawn = there.then_some(now);
    }

    /// Clicks since the last call.
    pub fn events(&mut self) {
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                self.agent.send(Command::Open(Show::Home, Place::Tray));
            }
        }
        while let Ok(MenuEvent { id }) = MenuEvent::receiver().try_recv() {
            let open = |show| Command::Open(show, Place::Tray);
            let command = if id == *self.online.id() {
                Command::Online(!self.view.wants_online)
            } else if id == *self.send.id() {
                open(Show::Home)
            } else if id == *self.active.id() {
                open(Show::Transfer(match self.view.running.as_slice() {
                    [one] => Some(one.clone()),
                    _ => None,
                }))
            } else if id == *self.settings.id() {
                open(Show::Settings)
            } else if id == *self.update.id() {
                if !matches!(self.view.update, Update::Found(_)) {
                    self.agent.send(Command::LookForUpdate);
                }
                open(Show::Update)
            } else if id == *self.quit.id() && self.may_quit() {
                Command::Quit
            } else {
                continue;
            };
            self.agent.send(command);
        }
    }

    fn may_quit(&self) -> bool {
        let question = "Files are still on their way. Quit anyway?\n\nIf both sides start BulkShare again \
                        within a day, sending the same files again continues where it stopped.";
        self.view.running.is_empty() || super::say(question, MB_YESNO | MB_ICONWARNING) == IDYES
    }
}
