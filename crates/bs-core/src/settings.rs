//! Settings of the app. New fields need a default, so old files keep working.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Port for local transfers. It lies below the ranges that systems hand out by themselves.
pub const DEFAULT_PORT: u16 = 16979;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Name that others see.
    pub name: String,
    pub port: u16,
    /// `None` means the Downloads folder.
    pub download_dir: Option<PathBuf>,
    /// Bytes per second for sending. `None` means no limit.
    pub speed_limit: Option<u64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: "Anonymous".into(),
            port: DEFAULT_PORT,
            download_dir: None,
            speed_limit: None,
        }
    }
}
