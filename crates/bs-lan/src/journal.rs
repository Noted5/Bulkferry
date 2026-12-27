//! Notes about an unfinished transfer, so it can continue after a restart.
//!
//! `<transfer>.json` holds the offer and where it goes. `<transfer>.log` gets 40 bytes for
//! every stored block: file, block and hash. A cut-off last note is ignored.

use crate::message::{Offer, TransferId};
use bs_core::kind::Kind;
use bs_core::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};

const NOTE: usize = 40;
/// Stands in the block field if the file is finished and has its real name.
const DONE: u32 = u32::MAX;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Plan {
    pub device: String,
    pub device_name: String,
    pub offer: Option<Offer>,
    pub accepted: Vec<crate::message::Range>,
    pub folder: PathBuf,
    /// Where each folder at the top of the offer went.
    pub tops: BTreeMap<String, PathBuf>,
    /// Where single files of some kinds go.
    #[serde(default)]
    pub kinds: BTreeMap<Kind, PathBuf>,
    /// Existing files are replaced instead of getting a number.
    #[serde(default)]
    pub replace: bool,
    pub created: i64,
}

pub enum Note {
    Block { file: u32, block: u32, hash: [u8; 32] },
    Done { file: u32 },
}

pub struct Journal {
    plan: PathBuf,
    log: PathBuf,
    writer: Option<BufWriter<std::fs::File>>,
}

impl Journal {
    pub fn new(folder: &Path, transfer: TransferId) -> Self {
        let plan = folder.join(format!("{transfer}.json"));
        Self {
            log: plan.with_extension("log"),
            plan,
            writer: None,
        }
    }

    pub fn start(&mut self, plan: &Plan) -> std::io::Result<()> {
        store::save(&self.plan, plan)?;
        std::fs::File::create(&self.log)?;
        self.writer = None;
        Ok(())
    }

    fn open(&self) -> std::io::Result<std::fs::File> {
        let file = std::fs::OpenOptions::new().append(true).open(&self.log)?;
        // A crash can cut off the last note. New ones must not start in the middle of it.
        let length = file.metadata()?.len();
        if !length.is_multiple_of(NOTE as u64) {
            std::fs::OpenOptions::new()
                .write(true)
                .open(&self.log)?
                .set_len(length - length % NOTE as u64)?;
        }
        Ok(file)
    }

    /// Failing to write a note only means that a block is sent again after a restart.
    pub fn write(&mut self, note: &Note) {
        if self.writer.is_none() {
            self.writer = self.open().ok().map(BufWriter::new);
        }
        let mut bytes = [0; NOTE];
        let (file, block) = match note {
            Note::Block { file, block, hash } => {
                bytes[8..].copy_from_slice(hash);
                (file, block)
            }
            Note::Done { file } => (file, &DONE),
        };
        bytes[..4].copy_from_slice(&file.to_be_bytes());
        bytes[4..8].copy_from_slice(&block.to_be_bytes());
        if let Some(writer) = &mut self.writer {
            _ = writer.write_all(&bytes);
        }
    }

    pub fn flush(&mut self) {
        if let Some(writer) = &mut self.writer {
            _ = writer.flush();
        }
    }

    pub fn notes(&self) -> Vec<Note> {
        let bytes = std::fs::read(&self.log).unwrap_or_default();
        let number = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().expect("4 bytes"));
        let read = |note: &[u8; NOTE]| {
            let (file, block) = (number(&note[..4]), number(&note[4..8]));
            let hash = note[8..].try_into().expect("32 bytes");
            if block == DONE {
                Note::Done { file }
            } else {
                Note::Block { file, block, hash }
            }
        };
        bytes.as_chunks::<NOTE>().0.iter().map(read).collect()
    }

    /// When something last arrived, in milliseconds. 0 if there are no notes.
    pub fn touched(&self) -> i64 {
        let changed = std::fs::metadata(&self.log).and_then(|log| log.modified());
        changed.map_or(0, bs_core::to_ms)
    }

    pub fn delete(&mut self) {
        self.writer = None;
        _ = std::fs::remove_file(&self.log);
        _ = std::fs::remove_file(&self.plan);
    }
}

/// All plans in a folder.
pub fn plans(folder: &Path) -> Vec<Plan> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let paths = entries.flatten().map(|entry| entry.path());
    let plans = paths.filter(|path| path.extension().is_some_and(|extension| extension == "json"));
    plans
        .filter_map(|path| store::load::<Plan>(&path).ok())
        .filter(|plan| plan.offer.is_some())
        .collect()
}
