//! What was sent and received. It stays on this device.

use crate::store;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Older entries are dropped.
pub const MAX_ENTRIES: usize = 500;
/// Names kept per entry, so one huge folder does not fill the file.
pub const MAX_NAMES: usize = 20;

/// The problem of an entry that the person here ended. It is nothing to worry about.
pub const CANCELLED: &str = "Cancelled";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Sent,
    Received,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub time: i64,
    pub direction: Direction,
    pub device: String,
    pub device_name: String,
    /// The first names, see [`MAX_NAMES`].
    pub names: Vec<String>,
    pub files: usize,
    pub bytes: u64,
    /// What was selected on this device, for "Send again". Empty for received files.
    #[serde(default)]
    pub sources: Vec<PathBuf>,
    /// Whether they went as one zip.
    #[serde(default)]
    pub zip: bool,
    /// A received file or folder, or the folder around it, to show it again.
    #[serde(default)]
    pub folder: Option<PathBuf>,
    /// The link, if the files went to a server.
    #[serde(default)]
    pub link: Option<String>,
    /// `None` if everything worked.
    #[serde(default)]
    pub problem: Option<String>,
}

pub struct History {
    path: PathBuf,
}

impl History {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Oldest first.
    pub fn entries(&self) -> std::io::Result<Vec<Entry>> {
        store::load(&self.path)
    }

    pub fn add(&self, mut entry: Entry) -> std::io::Result<()> {
        entry.names.truncate(MAX_NAMES);
        let mut entries = self.entries()?;
        entries.push(entry);
        let extra = entries.len().saturating_sub(MAX_ENTRIES);
        entries.drain(..extra);
        store::save(&self.path, &entries)
    }

    pub fn clear(&self) -> std::io::Result<()> {
        store::save(&self.path, &Vec::<Entry>::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_has_a_limit_and_can_be_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path().join("history.json"));
        let entry = |time| Entry {
            time,
            direction: Direction::Sent,
            device: String::new(),
            device_name: "Mac".into(),
            names: vec!["a".into(); 50],
            files: 50,
            bytes: 1,
            sources: vec![],
            zip: false,
            folder: None,
            link: None,
            problem: None,
        };
        store::save(&history.path, &(0..MAX_ENTRIES as i64).map(entry).collect::<Vec<_>>()).unwrap();
        history.add(entry(1000)).unwrap();
        let entries = history.entries().unwrap();
        assert_eq!((entries.len(), entries[0].time), (MAX_ENTRIES, 1));
        assert_eq!(entries.last().unwrap().names.len(), MAX_NAMES);
        history.clear().unwrap();
        assert!(history.entries().unwrap().is_empty());
    }
}
