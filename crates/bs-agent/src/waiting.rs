//! Files that wait for a device. They stay where they are, and only this list is written down.

use crate::transfers::Job;
use bs_core::sources::Selection;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// The whole device ID.
    device: String,
    paths: Vec<PathBuf>,
    zip: bool,
    made: String,
}

impl Waiting {
    /// `None` for a transfer that does not wait, or whose files are still being listed.
    pub fn new(job: &Job) -> Option<Self> {
        Some(Self {
            device: job.target.id.clone().filter(|_| job.waits)?,
            paths: job.paths.clone(),
            zip: job.zip,
            made: job.made.clone()?,
        })
    }

    pub fn short(&self) -> &str {
        self.device.get(..16).unwrap_or_default()
    }

    pub fn job(self, target: bs_lan::Target) -> Job {
        Job {
            target,
            paths: self.paths,
            zip: self.zip,
            waits: true,
            made: Some(self.made),
        }
    }
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("waiting.json")
}

pub fn load(data_dir: &Path) -> Vec<Waiting> {
    bs_core::store::load(&file(data_dir)).unwrap_or_default()
}

pub fn save(data_dir: &Path, list: &[Waiting]) {
    // Without the list, the files only stop waiting after a restart.
    _ = bs_core::store::save(&file(data_dir), &list);
}

/// Changes when a file is added, removed, moved or written.
pub fn fingerprint(selection: &Selection) -> String {
    let mut hash = blake3::Hasher::new();
    for file in &selection.files {
        hash.update(file.path.as_bytes());
        hash.update(&[0]);
        hash.update(&file.size.to_be_bytes());
        hash.update(&file.modified.unwrap_or(0).to_be_bytes());
    }
    hash.update(&(selection.skipped.len() as u64).to_be_bytes());
    hash.finalize().to_hex().to_string()
}
