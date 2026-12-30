//! Receiving: from an accepted offer to finished files.

use crate::blocks::{self, BLOCK, Blocks};
use crate::data::{self, HEADER, Header};
use crate::journal::{Journal, Note, Plan};
use crate::limiter::PIECE;
use crate::message::{Failure, Have, MAX_FILES, Offer, Range, Reason, Token, TransferId, to_ranges};
use crate::tls::Stream;
use crate::{Error, platform};
use bf_core::devices::DeviceId;
use bf_core::filename::{self, SafePath};
use bf_core::kind::Kind;
use bf_core::text::reason;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

/// Checks an offer from another device. Nothing else looks at raw paths.
pub fn check_offer(offer: &Offer) -> Result<Vec<SafePath>, Reason> {
    if offer.files.is_empty() || offer.files.len() > MAX_FILES {
        return Err(Reason::Invalid);
    }
    let mut total = 0u64;
    let mut paths = Vec::with_capacity(offer.files.len());
    for file in &offer.files {
        let ok = match (file.dir, file.size, file.estimate) {
            (true, size, None) => size.unwrap_or(0) == 0,
            (false, Some(size), None) => blocks::count(size).is_some(),
            (false, None, Some(_)) => true,
            _ => false,
        };
        total = total.checked_add(file.expected()).ok_or(Reason::Invalid)?;
        if !ok {
            return Err(Reason::Invalid);
        }
        paths.push(SafePath::parse(&file.path).map_err(|_| Reason::Invalid)?);
    }
    Ok(paths)
}

enum State {
    /// Waiting for blocks.
    Open,
    Done,
    Failed(String),
    NotWanted,
}

struct Slot {
    state: State,
    /// Open while blocks arrive.
    part: Option<Arc<File>>,
    /// Blocks that are written or being written right now.
    claimed: Blocks,
    stored: Blocks,
    /// Only for a file without a known size.
    position: u64,
}

struct Target {
    /// Folder of the finished file.
    folder: PathBuf,
    name: String,
    part: PathBuf,
}

/// Where accepted files go.
#[derive(Debug, Clone)]
pub struct Place {
    pub folder: PathBuf,
    /// Single files of these kinds go somewhere else.
    pub kinds: BTreeMap<Kind, PathBuf>,
    pub replace: bool,
}

impl Place {
    /// The folder of a single file, if its kind has one.
    fn own(&self, path: &SafePath) -> Option<&PathBuf> {
        let single = path.parts().len() == 1;
        self.kinds.get(&Kind::of(path.file_name())).filter(|_| single)
    }

    /// How many files do not go to the main folder.
    pub fn elsewhere(&self, paths: &[SafePath]) -> usize {
        let outside = |path| self.own(path).is_some_and(|own| !own.starts_with(&self.folder));
        paths.iter().filter(|path| outside(path)).count()
    }

    /// How many items at the top of the offer have a name that is taken there.
    pub fn taken(&self, paths: &[SafePath]) -> usize {
        let mut tops = BTreeSet::new();
        for path in paths {
            let top = &path.parts()[0];
            tops.insert(self.own(path).unwrap_or(&self.folder).join(top));
        }
        tops.iter().filter(|path| path.exists()).count()
    }
}

/// One accepted transfer. It outlives connections.
pub struct Incoming {
    pub peer: DeviceId,
    pub peer_name: String,
    pub offer: Offer,
    pub folder: PathBuf,
    /// The first item at the top, to show it when everything is done.
    saved: OnceLock<PathBuf>,
    replace: bool,
    /// The file that got data last.
    pub current: Arc<AtomicU32>,
    pub received: watch::Sender<u64>,
    /// Bytes that are expected for the accepted files.
    pub total: u64,
    /// Set when the person here cancels.
    pub cancel: CancellationToken,
    /// Set when nothing more can be written, for example on a full disk.
    pub broken: OnceLock<Error>,
    pub broke: CancellationToken,
    accepted: Vec<Range>,
    targets: Vec<Target>,
    slots: Vec<Mutex<Slot>>,
    journal: Mutex<Journal>,
    /// Replaced for every new control connection.
    session: Mutex<Session>,
    bytes: AtomicU64,
}

#[derive(Clone)]
struct Session {
    token: Token,
    /// Ends the data connections and the control connection of this session.
    end: CancellationToken,
}

impl Incoming {
    /// Prepares folders and empty files after somebody said yes.
    pub fn create(
        peer: DeviceId,
        peer_name: String,
        offer: Offer,
        accepted: Vec<Range>,
        place: Place,
        notes: &Path,
    ) -> Result<Self, Error> {
        let Place { folder, kinds, replace } = place;
        let problem = |error: std::io::Error| {
            Error::Local(format!(
                "Files cannot be saved in {}. {}. Choose another folder",
                folder.display(),
                reason(&error)
            ))
        };
        let paths = check_offer(&offer).map_err(Error::Declined)?;
        std::fs::create_dir_all(&folder).map_err(problem)?;
        let mut tops = BTreeMap::new();
        for id in ids(&accepted, offer.files.len()) {
            let path = &paths[id as usize];
            if path.parts().len() > 1 || offer.files[id as usize].dir {
                let top = &path.parts()[0];
                if !tops.contains_key(top) {
                    let existing = folder.join(top);
                    let new = if replace && existing.is_dir() {
                        existing
                    } else {
                        filename::create_unique_folder(&folder, top).map_err(problem)?
                    };
                    tops.insert(top.clone(), new);
                }
            }
        }
        let plan = Plan {
            device: peer.to_string(),
            device_name: peer_name,
            offer: Some(offer),
            accepted,
            folder: folder.clone(),
            tops,
            kinds,
            replace,
            created: bf_core::now_ms(),
        };
        let transfer = plan.offer.as_ref().expect("just set").transfer;
        let mut journal = Journal::new(notes, transfer);
        journal.start(&plan).map_err(problem)?;
        let incoming = Self::from_plan(plan, journal).map_err(Error::Declined)?;
        incoming.finish_empty();
        Ok(incoming)
    }

    /// Continues a transfer from its notes. Every noted block is read again and compared with
    /// its hash, because a crash can lose data that was thought to be on the disk.
    pub fn restore(plan: Plan, notes: &Path) -> Option<Self> {
        let journal = Journal::new(notes, plan.offer.as_ref()?.transfer);
        let entries = journal.notes();
        let incoming = Self::from_plan(plan, journal).ok()?;
        let mut open: Option<(u32, File)> = None;
        let mut buffer = vec![0; BLOCK];
        for note in entries {
            match note {
                Note::Done { file } => {
                    let Some(slot) = incoming.slots.get(file as usize) else {
                        continue;
                    };
                    let mut slot = slot.lock().unwrap();
                    if matches!(slot.state, State::Open) {
                        let earlier = slot.stored_bytes(incoming.offer.files[file as usize].size);
                        slot.state = State::Done;
                        incoming.add(incoming.offer.files[file as usize].expected() - earlier);
                    }
                }
                Note::Block { file, block, hash } => {
                    let Some(size) = incoming.offer.files.get(file as usize).and_then(|f| f.size) else {
                        continue;
                    };
                    let length = blocks::length(size, block);
                    if open.as_ref().is_none_or(|(id, _)| *id != file) {
                        open = File::open(&incoming.targets[file as usize].part)
                            .ok()
                            .map(|part| (file, part));
                    }
                    let Some((_, part)) = &open else { continue };
                    let data = &mut buffer[..length];
                    let same = length > 0
                        && platform::read_at(part, data, u64::from(block) * BLOCK as u64).is_ok()
                        && blake3::hash(data) == hash;
                    let mut slot = incoming.slots[file as usize].lock().unwrap();
                    if same && matches!(slot.state, State::Open) && slot.stored.insert(block) {
                        slot.claimed.insert(block);
                        incoming.add(length as u64);
                    }
                }
            }
        }
        incoming.finish_empty();
        // A crash right before the last step leaves a full part file.
        for file in 0..incoming.slots.len() as u32 {
            let mut slot = incoming.slots[file as usize].lock().unwrap();
            if incoming.offer.files[file as usize].size.is_some_and(|size| size > 0)
                && matches!(slot.state, State::Open)
                && slot.stored.is_full()
            {
                incoming.finish(file, &mut slot);
            }
        }
        Some(incoming)
    }

    fn from_plan(plan: Plan, journal: Journal) -> Result<Self, Reason> {
        let offer = plan.offer.ok_or(Reason::Invalid)?;
        let paths = check_offer(&offer)?;
        let mut wanted = vec![false; paths.len()];
        ids(&plan.accepted, paths.len()).for_each(|id| wanted[id as usize] = true);
        let prefix = offer.transfer.to_string()[..8].to_owned();
        let mut targets = Vec::with_capacity(paths.len());
        let mut slots = Vec::with_capacity(paths.len());
        for (id, (path, file)) in paths.iter().zip(&offer.files).enumerate() {
            let (name, folders) = path.parts().split_last().ok_or(Reason::Invalid)?;
            let mut folder = plan.folder.clone();
            if folders.is_empty()
                && !file.dir
                && let Some(own) = plan.kinds.get(&Kind::of(name))
            {
                folder.clone_from(own);
            }
            for (depth, part) in folders.iter().enumerate() {
                match plan.tops.get(part) {
                    Some(top) if depth == 0 => folder = top.clone(),
                    _ => folder.push(part),
                }
            }
            let part = folder.join(format!(".{prefix}-{id}.bspart"));
            targets.push(Target {
                folder,
                name: name.clone(),
                part,
            });
            // Only what somebody wants. The other side can claim any size.
            let size = file.size.filter(|_| wanted[id]);
            let blocks = Blocks::new(size.and_then(blocks::count).unwrap_or(0));
            slots.push(Mutex::new(Slot {
                state: if wanted[id] { State::Open } else { State::NotWanted },
                part: None,
                claimed: blocks.clone(),
                stored: blocks,
                position: 0,
            }));
        }
        let total = offer
            .files
            .iter()
            .zip(&wanted)
            .filter(|(_, wanted)| **wanted)
            .map(|(f, _)| f.expected())
            .sum();
        Ok(Self {
            peer: plan.device.parse().map_err(|_| Reason::Invalid)?,
            peer_name: plan.device_name,
            folder: plan.folder,
            saved: plan.tops.into_values().next().map(OnceLock::from).unwrap_or_default(),
            replace: plan.replace,
            current: Arc::default(),
            received: watch::Sender::new(0),
            total,
            cancel: CancellationToken::new(),
            broken: OnceLock::new(),
            broke: CancellationToken::new(),
            accepted: plan.accepted,
            targets,
            slots,
            journal: Mutex::new(journal),
            session: Mutex::new(Session {
                token: random_token(),
                end: CancellationToken::new(),
            }),
            bytes: AtomicU64::new(0),
            offer,
        })
    }

    pub fn transfer(&self) -> TransferId {
        self.offer.transfer
    }

    /// Something to point at when all is done: a folder or file at the top, or the folder around it.
    pub fn saved(&self) -> PathBuf {
        self.saved.get().unwrap_or(&self.folder).clone()
    }

    pub fn accepted(&self) -> &[Range] {
        &self.accepted
    }

    pub fn accepted_ids(&self) -> Vec<u32> {
        ids(&self.accepted, self.offer.files.len()).collect()
    }

    pub fn accepted_files(&self) -> impl Iterator<Item = &crate::message::File> {
        ids(&self.accepted, self.offer.files.len()).map(|id| &self.offer.files[id as usize])
    }

    pub fn shown_files(&self) -> Vec<crate::OfferedFile> {
        let files = ids(&self.accepted, self.offer.files.len()).filter_map(|id| {
            let file = &self.offer.files[id as usize];
            Some(crate::OfferedFile::new(id, file, &SafePath::parse(&file.path).ok()?))
        });
        files.collect()
    }

    /// Replaces the previous session. Its connections end, which also covers a sender
    /// that comes back before the old connection was noticed as dead.
    pub fn new_session(&self) -> (Token, CancellationToken) {
        let mut session = self.session.lock().unwrap();
        session.end.cancel();
        *session = Session {
            token: random_token(),
            end: CancellationToken::new(),
        };
        (session.token, session.end.clone())
    }

    /// Whether the sender is there right now.
    pub fn is_connected(&self) -> bool {
        !self.session.lock().unwrap().end.is_cancelled()
    }

    pub fn have(&self) -> Have {
        let mut have = Vec::new();
        for (id, slot) in (0..).zip(&self.slots) {
            let slot = slot.lock().unwrap();
            let total = self.offer.files[id as usize]
                .size
                .map_or(Some(1), blocks::count)
                .unwrap_or(0);
            let ranges = match slot.state {
                State::NotWanted => continue,
                State::Done | State::Failed(_) => vec![(0, total)],
                State::Open => slot.stored.ranges(),
            };
            if total > 0 && !ranges.is_empty() {
                have.push((id, ranges));
            }
        }
        have
    }

    /// `None` while something is still missing.
    pub fn result(&self) -> Option<Vec<Failure>> {
        let mut failed = Vec::new();
        for (file, slot) in (0..).zip(&self.slots) {
            match &slot.lock().unwrap().state {
                State::Open => return None,
                State::Failed(reason) => failed.push(Failure {
                    file,
                    reason: reason.clone(),
                }),
                State::Done | State::NotWanted => {}
            }
        }
        Some(failed)
    }

    pub fn flush_notes(&self) {
        self.journal.lock().unwrap().flush();
    }

    /// Forgets the notes. Finished files stay.
    pub fn close(&self) {
        self.journal.lock().unwrap().delete();
    }

    /// Removes everything unfinished.
    pub fn discard(&self) {
        for file in 0..self.slots.len() as u32 {
            self.fail(file, "Cancelled");
        }
        // Folders that stayed empty were made by us, and removing only works while they are empty.
        let mut folders: Vec<&Path> = self.targets.iter().map(|target| target.folder.as_path()).collect();
        folders.sort_unstable_by_key(|folder| std::cmp::Reverse(folder.as_os_str().len()));
        folders.dedup();
        for folder in folders {
            for folder in folder
                .ancestors()
                .take_while(|f| f.starts_with(&self.folder) && *f != self.folder)
            {
                _ = std::fs::remove_dir(folder);
            }
        }
        self.journal.lock().unwrap().delete();
    }

    /// Gives up on one file. The others go on.
    pub fn fail(&self, file: u32, reason: &str) {
        let Some(slot) = self.slots.get(file as usize) else {
            return;
        };
        let mut slot = slot.lock().unwrap();
        if matches!(slot.state, State::Open) {
            self.fail_slot(file, &mut slot, reason);
        }
    }

    fn fail_slot(&self, file: u32, slot: &mut Slot, reason: &str) {
        slot.state = State::Failed(reason.to_owned());
        slot.part = None;
        _ = std::fs::remove_file(&self.targets[file as usize].part);
    }

    fn add(&self, bytes: u64) {
        let now = self.bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
        self.received.send_if_modified(|shown| {
            let newer = now > *shown;
            *shown = now.max(*shown);
            newer
        });
    }

    /// Creates folders and files without content.
    fn finish_empty(&self) {
        for (id, file) in (0..).zip(&self.offer.files) {
            let mut slot = self.slots[id as usize].lock().unwrap();
            if !matches!(slot.state, State::Open) || !(file.dir || file.size == Some(0)) {
                continue;
            }
            let target = &self.targets[id as usize];
            if file.dir {
                // A folder at the top of the offer has its new place already.
                let folder = if target.folder == self.folder {
                    None
                } else {
                    Some(target.folder.join(&target.name))
                };
                match folder.map_or(Ok(()), std::fs::create_dir_all) {
                    Ok(()) => slot.state = State::Done,
                    Err(error) => slot.state = State::Failed(reason(&error)),
                }
            } else if let Err(error) = self.open(id, &mut slot) {
                self.fail_slot(id, &mut slot, &reason(&error));
            } else {
                self.finish(id, &mut slot);
            }
        }
    }

    fn open(&self, id: u32, slot: &mut Slot) -> std::io::Result<Arc<File>> {
        if let Some(part) = &slot.part {
            return Ok(part.clone());
        }
        let target = &self.targets[id as usize];
        std::fs::create_dir_all(&target.folder)?;
        let part = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&target.part)?;
        platform::set_hidden(&target.part, true);
        let size = self.offer.files[id as usize].size;
        // Reserve the space, so a full disk shows early. Small files are written at once anyway.
        if let Some(size) = size.filter(|&size| size > BLOCK as u64) {
            part.set_len(size)?;
        }
        let part = Arc::new(part);
        slot.part = Some(part.clone());
        Ok(part)
    }

    /// The last step: all blocks are there and were checked.
    fn finish(&self, id: u32, slot: &mut Slot) {
        let (file, target) = (&self.offer.files[id as usize], &self.targets[id as usize]);
        let part = slot.part.take();
        let result = (|| {
            if let Some(part) = &part {
                // Without this, a power failure could leave a complete name with missing content.
                // Small files skip it, because it would take most of their time.
                if file.expected() > BLOCK as u64 {
                    part.sync_data()?;
                }
            }
            platform::mark_as_foreign(&target.part);
            if let Some(time) = file.modified.and_then(bf_core::from_ms) {
                let part = part.map_or_else(|| File::options().write(true).open(&target.part).map(Arc::new), Ok)?;
                // Some times cannot be stored everywhere, which is no reason to fail.
                _ = part.set_modified(time);
            }
            let existing = target.folder.join(&target.name);
            let path = if self.replace && existing.is_file() {
                std::fs::rename(&target.part, &existing)?;
                existing
            } else {
                filename::move_to_unique(&target.part, &target.folder, &target.name)?
            };
            platform::set_hidden(&path, false);
            _ = self.saved.set(path);
            Ok::<_, std::io::Error>(())
        })();
        match result {
            Ok(()) => {
                slot.state = State::Done;
                self.journal.lock().unwrap().write(&Note::Done { file: id });
            }
            Err(error) => self.fail_slot(id, slot, &reason(&error)),
        }
    }

    /// Checks one block and writes it. An error here means that the sender breaks the rules.
    pub fn store(&self, header: &Header, data: &[u8]) -> Result<(), Error> {
        let id = header.file;
        let (Some(file), Some(slot)) = (self.offer.files.get(id as usize), self.slots.get(id as usize)) else {
            return Err(Error::protocol("a block of an unknown file"));
        };
        if file.dir {
            return Err(Error::protocol("data for a folder"));
        }
        self.current.store(id, Ordering::Relaxed);
        let mut slot = slot.lock().unwrap();
        match slot.state {
            State::Open => {}
            State::NotWanted => return Err(Error::protocol("a file that was not accepted")),
            // Late blocks of a failed or finished file do no harm.
            State::Done | State::Failed(_) => return Ok(()),
        }
        let Some(size) = file.size else {
            return self.store_next(id, &mut slot, header, data);
        };
        let block = u32::try_from(header.offset / BLOCK as u64).unwrap_or(u32::MAX);
        if !header.offset.is_multiple_of(BLOCK as u64) || data.is_empty() || data.len() != blocks::length(size, block) {
            return Err(Error::protocol("a block with a wrong size or place"));
        }
        if !slot.claimed.insert(block) {
            return Ok(());
        }
        let part = match self.open(id, &mut slot) {
            Ok(part) => part,
            Err(error) => {
                self.write_failed(id, &mut slot, &error);
                return Ok(());
            }
        };
        drop(slot);

        // Only this part runs without the lock, so several connections can fill one file.
        let intact = blake3::hash(data) == header.hash;
        let written = if intact {
            platform::write_at(&part, data, header.offset)
        } else {
            Ok(())
        };
        drop(part);

        let mut slot = self.slots[id as usize].lock().unwrap();
        if !matches!(slot.state, State::Open) {
            return Ok(());
        }
        if let Err(error) = written {
            self.write_failed(id, &mut slot, &error);
        } else if !intact {
            // It stays missing, so the sender sends it again.
            slot.claimed.remove(block);
        } else {
            slot.stored.insert(block);
            self.journal.lock().unwrap().write(&Note::Block {
                file: id,
                block,
                hash: header.hash,
            });
            self.add(data.len() as u64);
            if slot.stored.is_full() {
                self.finish(id, &mut slot);
            }
        }
        Ok(())
    }

    /// The next piece of a file whose size is not known yet.
    fn store_next(&self, id: u32, slot: &mut Slot, header: &Header, data: &[u8]) -> Result<(), Error> {
        if header.offset == 0 && slot.position > 0 {
            // The sender starts again. The progress shown so far simply waits until it is passed.
            self.bytes.fetch_sub(slot.position, Ordering::Relaxed);
            slot.position = 0;
        }
        if header.offset != slot.position {
            return Err(Error::protocol("a zip with a gap"));
        }
        let limit = self.offer.files[id as usize].estimate.unwrap_or(0);
        if slot.position + data.len() as u64 > limit {
            return Err(Error::protocol("a zip that is larger than announced"));
        }
        let result = self.open(id, slot).and_then(|part| {
            if data.is_empty() {
                return part.set_len(slot.position);
            }
            if blake3::hash(data) != header.hash {
                return Err(std::io::Error::other("The data was damaged on the way"));
            }
            platform::write_at(&part, data, slot.position)
        });
        if let Err(error) = result {
            self.write_failed(id, slot, &error);
        } else if data.is_empty() {
            self.finish(id, slot);
        } else {
            slot.position += data.len() as u64;
            self.add(data.len() as u64);
        }
        Ok(())
    }

    fn write_failed(&self, id: u32, slot: &mut Slot, error: &std::io::Error) {
        use std::io::ErrorKind::{QuotaExceeded, StorageFull};
        if matches!(error.kind(), StorageFull | QuotaExceeded) {
            let text = "The disk is full. Free some space or choose another folder, then send again";
            _ = self.broken.set(Error::Local(text.into()));
            self.broke.cancel();
        }
        self.fail_slot(id, slot, &reason(error));
    }

    /// Serves one data connection after its kind byte. The caller has checked the device.
    pub async fn serve_data(self: Arc<Self>, mut stream: Stream, token: Token) -> Result<(), Error> {
        let session = self.session.lock().unwrap().clone();
        // Comparing hashes takes the same time for every wrong token.
        if blake3::hash(&token.0) != blake3::hash(&session.token.0) || session.end.is_cancelled() {
            return Err(Error::protocol("a wrong token"));
        }
        stream.write_u8(data::ANSWER_OK).await.map_err(Error::lost)?;
        stream.flush().await.map_err(Error::lost)?;
        tokio::select! {
            result = self.receive_blocks(&mut stream) => result,
            () = session.end.cancelled() => Err(Error::lost("the session ended")),
        }
    }

    async fn receive_blocks(self: &Arc<Self>, stream: &mut Stream) -> Result<(), Error> {
        enum Job {
            Block(Header, Vec<u8>),
            Flush(oneshot::Sender<()>),
        }
        let (jobs, mut work) = mpsc::channel::<Job>(2);
        let (give_back, mut spare) = mpsc::unbounded_channel::<Vec<u8>>();
        let this = self.clone();
        // Hashing and writing happen while the next block arrives.
        let mut writer = tokio::task::spawn_blocking(move || {
            while let Some(job) = work.blocking_recv() {
                match job {
                    Job::Block(header, data) => {
                        this.store(&header, &data[..header.length as usize])?;
                        _ = give_back.send(data);
                    }
                    Job::Flush(done) => _ = done.send(()),
                }
            }
            Ok::<_, Error>(())
        });
        let read = async {
            let mut bytes = [0; HEADER];
            loop {
                // A sender without anything to say keeps the control connection alive, not this one.
                within(stream.read_exact(&mut bytes)).await?;
                let header = Header::read(&bytes).ok_or_else(|| Error::protocol("a block that is too large"))?;
                if header.file == data::END {
                    let (done, finished) = oneshot::channel();
                    if jobs.send(Job::Flush(done)).await.is_ok() && finished.await.is_ok() {
                        within(stream.write_u8(data::ANSWER_OK)).await?;
                        within(stream.shutdown()).await?;
                    }
                    return Ok(());
                }
                let mut data = spare.try_recv().unwrap_or_default();
                data.resize(data.len().max(header.length as usize), 0);
                // Piece by piece, because with a low speed limit a whole block can take longer than the patience.
                for piece in data[..header.length as usize].chunks_mut(PIECE) {
                    within(stream.read_exact(piece)).await?;
                }
                if header.file == data::PROBE {
                    within(stream.write_u8(data::ANSWER_PROBE)).await?;
                    within(stream.flush()).await?;
                } else if jobs.send(Job::Block(header, data)).await.is_err() {
                    return Ok(());
                }
            }
        };
        let read: Result<(), Error> = tokio::select! {
            read = read => read,
            // It only ends this early if a block breaks the rules. Then nothing more is read.
            written = &mut writer => {
                return written.unwrap_or_else(|_| Err(Error::Local("Writing a file failed unexpectedly".into())));
            }
        };
        drop(jobs);
        match writer.await {
            Ok(Ok(())) => read,
            Ok(Err(error)) => Err(error),
            Err(_) => Err(Error::Local("Writing a file failed unexpectedly".into())),
        }
    }
}

impl Slot {
    fn stored_bytes(&self, size: Option<u64>) -> u64 {
        let blocks = self.stored.ranges().into_iter().flat_map(|(from, to)| from..to);
        size.map_or(0, |size| blocks.map(|block| blocks::length(size, block) as u64).sum())
    }
}

/// Data connections have no pings, so a silent one is given up. Slow speed limits still fit.
async fn within<T>(work: impl Future<Output = std::io::Result<T>>) -> Result<T, Error> {
    match timeout(Duration::from_secs(60), work).await {
        Ok(result) => result.map_err(Error::lost),
        Err(_) => Err(Error::lost("no data for a minute")),
    }
}

/// Valid file IDs in some ranges. They come in order, and the other side cannot make us count anything twice.
pub fn ids(ranges: &[Range], files: usize) -> impl Iterator<Item = u32> {
    let (mut next, end) = (0, u32::try_from(files).unwrap_or(u32::MAX));
    ranges.iter().flat_map(move |&(from, to)| {
        let ids = from.max(next)..to.min(end);
        next = next.max(ids.end);
        ids
    })
}

/// Brings a choice of files into order.
pub fn choose(mut files: Vec<u32>, total: usize) -> Vec<Range> {
    files.retain(|&id| (id as usize) < total);
    files.sort_unstable();
    files.dedup();
    to_ranges(files)
}

pub fn random_token() -> Token {
    let mut bytes = [0; 32];
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    provider
        .secure_random
        .fill(&mut bytes)
        .expect("the system has random numbers");
    crate::message::Hex(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Hex;

    #[test]
    fn repeated_ranges_count_only_once() {
        let all = |ranges: &[Range], files| ids(ranges, files).collect::<Vec<_>>();
        assert_eq!(all(&[(0, 2), (3, 9)], 5), [0, 1, 3, 4]);
        assert_eq!(all(&[(0, 3), (0, 3), (1, 2), (2, 5)], 9), [0, 1, 2, 3, 4]);
        // An answer that is full of them would otherwise fill the memory of whoever sends.
        assert_eq!(ids(&vec![(0, 1000); 1000], 1000).count(), 1000);
    }

    #[test]
    fn files_that_nobody_wants_need_no_memory() {
        let folder = tempfile::tempdir().unwrap();
        let file = |path: &str, size| crate::message::File {
            path: path.into(),
            size: Some(size),
            ..Default::default()
        };
        let offer = Offer {
            transfer: Hex([3; 16]),
            files: vec![file("huge", 1 << 40), file("small", 5)],
        };
        let place = Place {
            folder: folder.path().join("files"),
            kinds: BTreeMap::new(),
            replace: false,
        };
        let notes = folder.path().join("notes");
        let incoming = Incoming::create(DeviceId([1; 32]), "Evil".into(), offer, vec![(1, 2)], place, &notes).unwrap();
        // Nothing to wait for, and one block to wait for
        let full = |id: usize| incoming.slots[id].lock().unwrap().stored.is_full();
        assert_eq!((full(0), full(1)), (true, false));
    }
}
