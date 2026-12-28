//! What the window shows about transfers, and how fast they are.

use bf_client::{Monitor, Reserved, Wish};
use bf_ipc::{File, MAX_SHOWN, Person, ShareLink, Stage, Transfer};
use bf_lan::{OfferedFile, Outgoing, Phase, Progress};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Speed is measured over this time, so it does not jump.
const SPEED_OVER: Duration = Duration::from_secs(4);

/// What was asked for, to do it again.
#[derive(Clone)]
pub struct Job {
    pub target: bf_lan::Target,
    pub paths: Vec<PathBuf>,
    pub zip: bool,
    /// It goes back to waiting when the device disappears.
    pub waits: bool,
    /// What the files looked like when they were chosen, only while they wait.
    pub made: Option<String>,
}

/// A link that was asked for
#[derive(Clone)]
pub struct Share {
    /// The ID of the server
    pub server: String,
    pub paths: Vec<PathBuf>,
    pub wish: Wish,
    /// Set as soon as the server has made the link, with a fingerprint of the files
    pub reserved: Option<(Reserved, String)>,
}

/// Where the numbers come from.
pub enum Source {
    /// Not started yet, or over.
    None,
    Sending(watch::Receiver<Progress>, Arc<AtomicU32>),
    Receiving(watch::Receiver<u64>, Arc<AtomicU32>),
    Uploading(Arc<Monitor>),
}

pub struct Running {
    pub shown: Transfer,
    pub source: Source,
    pub cancel: Option<CancellationToken>,
    /// An upload to a server. It ends with the program, and goes on after the next start.
    pub task: Option<tokio::task::AbortHandle>,
    /// Paths of all files by ID, to name the current one.
    pub paths: Vec<(u32, String)>,
    /// Only for sending.
    pub job: Option<Job>,
    /// Only for links.
    pub share: Option<Share>,
    /// A received file or folder.
    pub saved: Option<PathBuf>,
    /// Counts how often its files were listed.
    pub round: u32,
    /// Pauses what goes to another computer.
    hold: Option<watch::Sender<bool>>,
    /// Somebody paused it, or another one goes first.
    pub paused: bool,
    pub queued: bool,
    samples: VecDeque<(Instant, u64)>,
}

impl Running {
    pub fn new(id: String, receiving: bool, other: Person) -> Self {
        Self {
            shown: Transfer {
                id,
                receiving,
                other,
                files: Vec::new(),
                count: 0,
                bytes: 0,
                total: 0,
                speed: 0,
                left: None,
                current: None,
                stage: Stage::Connecting,
                failed: Vec::new(),
                link: None,
            },
            source: Source::None,
            cancel: None,
            task: None,
            paths: Vec::new(),
            job: None,
            share: None,
            saved: None,
            round: 0,
            hold: None,
            paused: false,
            queued: false,
            samples: VecDeque::new(),
        }
    }

    pub fn sharing(id: String, server: String, share: Share) -> Self {
        let person = Person {
            name: server,
            ..Person::default()
        };
        let mut running = Self::new(id, false, person);
        let url = share.reserved.as_ref().map(|(reserved, _)| reserved.url.clone());
        running.shown.link = Some(ShareLink {
            url: url.unwrap_or_default(),
            password: share.wish.password.is_some(),
            expires: None,
        });
        running.share = Some(share);
        running
    }

    pub fn set_files(&mut self, files: Vec<OfferedFile>) {
        self.shown.count = files.len();
        self.shown.files = files.iter().take(MAX_SHOWN).map(file).collect();
        self.paths = files.into_iter().map(|file| (file.id, file.path)).collect();
    }

    /// Only what leaves this computer can wait. The other side of a transfer decides about its own part.
    pub fn can_wait(&self) -> bool {
        !self.shown.receiving && !self.shown.stage.is_over() && self.shown.stage != Stage::Waiting
    }

    /// Tells the transfer whether it has to wait.
    pub fn hold(&self) {
        let held = self.paused || self.queued;
        let hold = match (&self.source, &self.hold) {
            (Source::Uploading(monitor), _) => &monitor.hold,
            (_, Some(hold)) => hold,
            _ => return,
        };
        hold.send_if_modified(|now| std::mem::replace(now, held) != held);
    }

    pub fn follow(&mut self, outgoing: &Outgoing) {
        self.source = Source::Sending(outgoing.progress.clone(), outgoing.current.clone());
        self.cancel = Some(outgoing.cancel.clone());
        self.hold = Some(outgoing.hold.clone());
        self.samples.clear();
    }

    /// Reads the newest numbers.
    pub fn update(&mut self, now: Instant) {
        let current = match &self.source {
            Source::None => return,
            Source::Sending(progress, current) => {
                let progress = progress.borrow();
                self.shown.stage = match progress.phase {
                    Phase::Connecting => Stage::Connecting,
                    Phase::Asking => Stage::Asking,
                    Phase::Sending => Stage::Running,
                    Phase::Reconnecting => Stage::Paused,
                };
                self.shown.bytes = progress.bytes;
                if progress.total > 0 {
                    self.shown.total = progress.total;
                }
                current
            }
            Source::Receiving(received, current) => {
                let bytes = *received.borrow();
                if bytes > self.shown.bytes {
                    self.shown.stage = Stage::Running;
                }
                self.shown.bytes = bytes;
                current
            }
            Source::Uploading(monitor) => {
                let offline = monitor.offline.load(Ordering::Relaxed);
                self.shown.stage = if offline { Stage::Paused } else { Stage::Running };
                // Encrypted files are a little larger on their way.
                self.shown.bytes = monitor.bytes().min(self.shown.total);
                &monitor.current
            }
        };
        let id = current.load(Ordering::Relaxed);
        // Before the other person has said yes, there is nothing to pause.
        if matches!(self.shown.stage, Stage::Running | Stage::Paused) {
            if self.paused {
                self.shown.stage = Stage::Held;
            } else if self.queued {
                self.shown.stage = Stage::Queued;
            }
        }
        let running = self.shown.stage == Stage::Running;
        let place = self.paths.binary_search_by_key(&id, |(id, _)| *id);
        self.shown.current = place.ok().filter(|_| running).map(|at| self.paths[at].1.clone());
        self.measure(now);
    }

    fn measure(&mut self, now: Instant) {
        let bytes = self.shown.bytes;
        if self.shown.stage != Stage::Running {
            self.samples.clear();
            (self.shown.speed, self.shown.left) = (0, None);
            return;
        }
        self.samples.push_back((now, bytes));
        // One sample older than the limit stays, so the time in between is always long enough.
        while self.samples.get(1).is_some_and(|(at, _)| now - *at >= SPEED_OVER) {
            self.samples.pop_front();
        }
        let (at, before) = self.samples[0];
        let time = (now - at).as_secs_f64();
        if time < 0.5 {
            return;
        }
        self.shown.speed = (bytes.saturating_sub(before) as f64 / time) as u64;
        let rest = self.shown.total.saturating_sub(bytes);
        self.shown.left = (self.shown.speed > 0).then(|| rest.div_ceil(self.shown.speed));
    }

    pub fn end(&mut self, stage: Stage) {
        self.update(Instant::now());
        self.source = Source::None;
        (self.cancel, self.hold) = (None, None);
        (self.paused, self.queued) = (false, false);
        self.paths = Vec::new();
        self.samples.clear();
        (self.shown.speed, self.shown.left, self.shown.current) = (0, None, None);
        self.shown.stage = stage;
    }
}

pub fn file(file: &OfferedFile) -> File {
    File {
        id: file.id,
        path: file.path.clone(),
        size: file.size,
        dir: file.dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_and_time_left_follow_the_last_seconds() {
        let (send, receive) = watch::channel(0);
        let mut running = Running::new("1".into(), true, Person::default());
        running.shown.total = 100_000;
        running.source = Source::Receiving(receive, Arc::default());
        let start = Instant::now();
        // Fast for ten seconds, then slow.
        for step in 0..=80_u64 {
            let bytes = if step <= 40 {
                step * 1000
            } else {
                40_000 + (step - 40) * 100
            };
            _ = send.send(bytes);
            running.update(start + Duration::from_millis(250 * step));
            match step {
                1 => assert_eq!((running.shown.speed, running.shown.left), (0, None)),
                40 => assert_eq!((running.shown.speed, running.shown.left), (4000, Some(15))),
                _ => {}
            }
        }
        assert_eq!((running.shown.speed, running.shown.left), (400, Some(140)));
    }
}
