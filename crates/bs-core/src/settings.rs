//! Settings of the app. New fields need a default, so old files keep working.

use serde::{Deserialize, Serialize};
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
    pub existing: Existing,
    /// Bytes per second for sending. `None` means no limit.
    pub speed_limit: Option<u64>,
    pub theme: Theme,
    pub sound: bool,
    /// 0 to 100.
    pub volume: u8,
    pub sounds: Events,
    pub notifications: Events,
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
            existing: Existing::KeepBoth,
            speed_limit: None,
            theme: Theme::System,
            sound: true,
            volume: 70,
            sounds: Events::default(),
            notifications: Events::default(),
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
}

impl Default for Events {
    fn default() -> Self {
        Self {
            incoming: true,
            received: true,
            sent: true,
            link_ready: true,
            failed: true,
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
}

impl Events {
    pub fn get(&self, what: Happening) -> bool {
        match what {
            Happening::Incoming => self.incoming,
            Happening::Received => self.received,
            Happening::Sent => self.sent,
            Happening::LinkReady => self.link_ready,
            Happening::Failed => self.failed,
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
    fn old_files_keep_working_and_names_can_be_hidden() {
        let mut settings: Settings = serde_json::from_str(r#"{"name":"Alex","sounds":{"sent":false}}"#).unwrap();
        assert_eq!((settings.shown_name(), settings.port), ("Alex", DEFAULT_PORT));
        assert!(!settings.sounds.get(Happening::Sent) && settings.sounds.get(Happening::Failed));
        settings.anonymous = true;
        assert_eq!(settings.shown_name(), ANONYMOUS);
        settings.sort = Sort::Date;
        let today = settings.folder_now();
        assert_eq!(today.file_name().unwrap().len(), "2026-12-24".len());
    }
}
