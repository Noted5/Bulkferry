//! Settings of the app. New fields need a default, so old files keep working.

use crate::kind::Kind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Port for local transfers. It lies below the ranges that systems hand out by themselves.
pub const DEFAULT_PORT: u16 = 16979;

/// Name of everybody who does not want to show one.
pub const ANONYMOUS: &str = "Anonymous";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Name that others see.
    pub name: String,
    /// Hides name and picture without forgetting them.
    pub anonymous: bool,
    /// The person has seen the first screen. Before that, nothing listens.
    pub welcomed: bool,
    /// Whether others can send to this device.
    pub online: bool,
    pub port: u16,
    /// `None` means the Downloads folder.
    pub download_dir: Option<PathBuf>,
    pub sort: Sort,
    /// Single files of these kinds go to a folder of their own.
    pub kind_folders: BTreeMap<Kind, PathBuf>,
    pub existing: Existing,
    /// Bytes per second for sending. `None` means no limit.
    pub speed_limit: Option<u64>,
    pub theme: Theme,
    pub sound: bool,
    /// 0 to 100.
    pub volume: u8,
    pub sounds: Events,
    pub notifications: Events,
    /// No windows and no sounds during games, films and presentations.
    pub quiet: bool,
    /// Opens the window with what was copied. `None` switches it off.
    pub shortcut: Option<Shortcut>,
    /// Phones and computers with the LocalSend app can send to this device, and get files from it.
    pub localsend: bool,
    /// Looks for a new version once a day.
    pub updates: bool,
    /// The ID of this computer on the server that got the last link. The next one goes there too.
    pub link_server: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: ANONYMOUS.into(),
            anonymous: false,
            welcomed: false,
            online: true,
            port: DEFAULT_PORT,
            download_dir: None,
            sort: Sort::Off,
            kind_folders: BTreeMap::new(),
            existing: Existing::KeepBoth,
            speed_limit: None,
            theme: Theme::System,
            sound: true,
            volume: 70,
            sounds: Events::default(),
            notifications: Events::default(),
            quiet: true,
            shortcut: Some(Shortcut::default()),
            localsend: true,
            updates: true,
            link_server: String::new(),
        }
    }
}

impl Settings {
    pub fn shown_name(&self) -> &str {
        if self.anonymous || self.name.trim().is_empty() {
            ANONYMOUS
        } else {
            &self.name
        }
    }

    /// Folder for received files, before sorting.
    pub fn folder(&self) -> PathBuf {
        self.download_dir
            .clone()
            .or_else(crate::dirs::download_dir)
            .unwrap_or_else(|| "Downloads".into())
    }

    /// Folder for files that arrive right now.
    pub fn folder_now(&self) -> PathBuf {
        match self.sort {
            Sort::Date => {
                let today = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
                self.folder().join(today)
            }
            Sort::Off | Sort::Type => self.folder(),
        }
    }
}

/// Reads a speed in megabytes per second, such as `7.5` or `7,5`, and gives bytes per second.
pub fn parse_limit(text: &str) -> Option<u64> {
    let megabytes: f64 = text.trim().replace(',', ".").parse().ok()?;
    // Slower would look like a broken connection, and faster is no limit any more.
    (0.1..=10_000.0)
        .contains(&megabytes)
        .then_some((megabytes * 1e6).round() as u64)
}

/// The opposite of [`parse_limit`], without needless digits.
pub fn show_limit(limit: u64) -> String {
    format!("{}", (limit as f64 / 1e4).round() / 100.0)
}

/// Keys of Windows and macOS: digits, letters, and F1 to F11
const MAC_CODES: [(u16, u16); 47] = [
    (0x30, 29),
    (0x31, 18),
    (0x32, 19),
    (0x33, 20),
    (0x34, 21),
    (0x35, 23),
    (0x36, 22),
    (0x37, 26),
    (0x38, 28),
    (0x39, 25),
    (0x41, 0),
    (0x42, 11),
    (0x43, 8),
    (0x44, 2),
    (0x45, 14),
    (0x46, 3),
    (0x47, 5),
    (0x48, 4),
    (0x49, 34),
    (0x4A, 38),
    (0x4B, 40),
    (0x4C, 37),
    (0x4D, 46),
    (0x4E, 45),
    (0x4F, 31),
    (0x50, 35),
    (0x51, 12),
    (0x52, 15),
    (0x53, 1),
    (0x54, 17),
    (0x55, 32),
    (0x56, 9),
    (0x57, 13),
    (0x58, 7),
    (0x59, 16),
    (0x5A, 6),
    (0x70, 122),
    (0x71, 120),
    (0x72, 99),
    (0x73, 118),
    (0x74, 96),
    (0x75, 97),
    (0x76, 98),
    (0x77, 100),
    (0x78, 101),
    (0x79, 109),
    (0x7A, 103),
];

/// Keys that work in every program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// The number that Windows gives the key.
    pub key: u16,
}

impl Default for Shortcut {
    /// Ctrl+Shift+F9. Hardly any program uses it.
    fn default() -> Self {
        Self {
            control: true,
            alt: false,
            shift: true,
            key: 0x78,
        }
    }
}

impl Shortcut {
    /// Letters, digits and function keys, together with Ctrl or Alt. Anything else would block normal typing,
    /// and F12 belongs to debuggers.
    pub fn is_allowed(self) -> bool {
        (self.control || self.alt) && self.key_name().is_some()
    }

    /// The settings have the numbers of Windows. macOS counts the places on the keyboard.
    pub fn mac_code(self) -> Option<u16> {
        MAC_CODES
            .iter()
            .find(|(key, _)| *key == self.key)
            .map(|(_, code)| *code)
    }

    /// The number for the settings
    pub fn from_mac(code: u16) -> Option<u16> {
        MAC_CODES.iter().find(|(_, own)| *own == code).map(|(key, _)| *key)
    }

    fn key_name(self) -> Option<String> {
        match self.key {
            0x30..=0x39 | 0x41..=0x5A => char::from_u32(self.key.into()).map(String::from),
            0x70..=0x7A => Some(format!("F{}", self.key - 0x6F)),
            _ => None,
        }
    }
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (control, alt) = if cfg!(target_os = "macos") {
            ("Control", "Option")
        } else {
            ("Ctrl", "Alt")
        };
        for (on, name) in [(self.control, control), (self.alt, alt), (self.shift, "Shift")] {
            if on {
                write!(f, "{name} + ")?;
            }
        }
        f.write_str(self.key_name().as_deref().unwrap_or("?"))
    }
}

/// Where received files go inside the chosen folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Off,
    Type,
    Date,
}

/// What happens if a file with the same name is there already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Existing {
    #[default]
    KeepBoth,
    Replace,
    Ask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// One switch for everything the app can tell the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Events {
    pub incoming: bool,
    pub received: bool,
    pub sent: bool,
    pub link_ready: bool,
    pub failed: bool,
    /// Somebody downloads from a link. It has no sound.
    pub downloaded: bool,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            incoming: true,
            received: true,
            sent: true,
            link_ready: true,
            failed: true,
            downloaded: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Happening {
    Incoming,
    Received,
    Sent,
    LinkReady,
    Failed,
    Downloaded,
}

impl Events {
    pub fn get(&self, what: Happening) -> bool {
        match what {
            Happening::Incoming => self.incoming,
            Happening::Received => self.received,
            Happening::Sent => self.sent,
            Happening::LinkReady => self.link_ready,
            Happening::Failed => self.failed,
            Happening::Downloaded => self.downloaded,
        }
    }
}

/// Reads the settings from the data folder.
pub fn load(data_dir: &Path) -> std::io::Result<Settings> {
    crate::store::load(&data_dir.join("settings.json"))
}

pub fn save(data_dir: &Path, settings: &Settings) -> std::io::Result<()> {
    crate::store::save(&data_dir.join("settings.json"), settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_can_be_typed() {
        assert_eq!(parse_limit(" 7,5 "), Some(7_500_000));
        assert_eq!(parse_limit("0.25").map(show_limit).as_deref(), Some("0.25"));
        assert_eq!(show_limit(20_000_000), "20");
        for bad in ["", "0", "-1", "abc", "NaN", "inf", "0.01", "99999"] {
            assert_eq!(parse_limit(bad), None, "{bad}");
        }
    }

    #[test]
    fn old_files_keep_working_and_names_can_be_hidden() {
        let mut settings: Settings = serde_json::from_str(r#"{"name":"Alex","sounds":{"sent":false}}"#).unwrap();
        assert_eq!((settings.shown_name(), settings.port), ("Alex", DEFAULT_PORT));
        assert!(!settings.sounds.get(Happening::Sent) && settings.sounds.get(Happening::Failed));
        settings.anonymous = true;
        assert_eq!(settings.shown_name(), ANONYMOUS);
        let keys = settings.shortcut.unwrap();
        let control = if cfg!(target_os = "macos") { "Control" } else { "Ctrl" };
        assert_eq!(keys.to_string(), format!("{control} + Shift + F9"));
        assert_eq!((keys.mac_code(), Shortcut::from_mac(101)), (Some(101), Some(keys.key)));
        for (key, code) in MAC_CODES {
            assert!(Shortcut { key, ..keys }.is_allowed() && Shortcut::from_mac(code) == Some(key));
        }
        let bad = |change: fn(&mut Shortcut)| {
            let mut shortcut = Shortcut::default();
            change(&mut shortcut);
            !shortcut.is_allowed()
        };
        assert!(!bad(|_| {}) && bad(|s| s.control = false) && bad(|s| s.key = 0x7B) && bad(|s| s.key = 0x0D));
        settings.sort = Sort::Date;
        let today = settings.folder_now();
        assert_eq!(today.file_name().unwrap().len(), "2026-12-24".len());
    }
}
