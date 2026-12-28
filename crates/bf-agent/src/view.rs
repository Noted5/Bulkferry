//! What the tray shows, on every system.

use bf_ipc::{Stage, State, Update};
use logo::{BLUE, Mark};

#[path = "../../../assets/logo.rs"]
pub mod logo;

/// The part of the state that the tray shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub online: bool,
    pub wants_online: bool,
    pub problem: Option<String>,
    pub waiting: usize,
    /// IDs of the transfers that are not over.
    pub running: Vec<String>,
    /// How many of them wait for a device that is not there.
    pub asleep: usize,
    /// Nothing, if this copy cannot update itself.
    pub update: Update,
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

    pub fn words(&self) -> String {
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
        format!("Bulkferry: {state}").chars().take(120).collect()
    }

    /// `light`: how bright the bar behind it is
    pub fn mark(&self, light: bool) -> Mark {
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
