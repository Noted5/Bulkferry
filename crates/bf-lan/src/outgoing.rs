//! Sending: from a selection to blocks on the wire.

use crate::blocks::{self, BLOCK};
use crate::control::Control;
use crate::data::{self, HEADER, Header};
use crate::limiter::{Limiter, PIECE};
use crate::message::{
    Accept, File, Have, Hex, LARGE, MAX_FILES, MAX_TEXT, Message, Offer, Range, SMALL, Token, TransferId,
};
use crate::node::{Inner, Peer, Target};
use crate::tls::Stream;
use crate::{Error, localsend, platform};
use bf_core::devices::DeviceId;
use bf_core::history::{Direction, Entry};
use bf_core::sources::Source;
use bf_core::zip_stream;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;

const MAX_CONNECTIONS: usize = 8;
/// Below this size, looking for a better path takes longer than it saves.
const PROBE_FROM: u64 = 64 << 20;
const PROBE_TIME: Duration = Duration::from_millis(200);
const PROBE_BLOCKS: usize = 4;
/// The other side gives up a connection after a minute without a word.
const STILL_HERE: Duration = Duration::from_secs(15);

/// What a person wants to send.
pub enum What {
    Files(Vec<Source>),
    /// The same files as one zip with this name.
    Zip(String, Vec<Source>),
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Connecting,
    /// The other person has to accept.
    Asking,
    Sending,
    Reconnecting,
}

#[derive(Debug, Clone)]
pub struct Progress {
    pub phase: Phase,
    pub peer: Option<Peer>,
    /// Bytes that the other side has written.
    pub bytes: u64,
    pub total: u64,
    pub connections: usize,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub peer: Peer,
    pub files: usize,
    pub bytes: u64,
    /// Part of `bytes` that was there already, from an attempt before this one.
    pub resumed: u64,
    /// Path and reason of every file that did not arrive.
    pub failed: Vec<(String, String)>,
    /// Time since the other person accepted.
    pub time: Duration,
}

/// A running transfer.
pub struct Outgoing {
    pub progress: watch::Receiver<Progress>,
    /// Position in the list of the file that is being read.
    pub current: Arc<AtomicU32>,
    pub cancel: CancellationToken,
    /// `true` pauses it. The connection stays, and the other side sees that nothing arrives.
    pub hold: watch::Sender<bool>,
    pub result: JoinHandle<Result<Report, Error>>,
}

impl Outgoing {
    pub(crate) fn start(node: Arc<Inner>, target: Target, what: What, selected: Vec<PathBuf>) -> Self {
        let cancel = CancellationToken::new();
        let first = Progress {
            phase: Phase::Connecting,
            peer: None,
            bytes: 0,
            total: 0,
            connections: 0,
        };
        let (progress, watch) = watch::channel(first);
        let stop = cancel.clone();
        let (hold, held) = watch::channel(false);
        let current = Arc::<AtomicU32>::default();
        let reading = current.clone();
        let result = tokio::spawn(async move {
            match what {
                What::Text(text) => send_text(&node, &target, text, &progress, &stop).await,
                What::Files(files) => {
                    let job = Job::new(node, target, files, None, selected, progress, stop, reading, held)?;
                    job.run().await
                }
                What::Zip(name, files) => {
                    let job = Job::new(node, target, files, Some(name), selected, progress, stop, reading, held)?;
                    job.run().await
                }
            }
        });
        Self {
            progress: watch,
            current,
            cancel,
            hold,
            result,
        }
    }
}

async fn send_text(
    node: &Arc<Inner>,
    target: &Target,
    body: String,
    progress: &watch::Sender<Progress>,
    cancel: &CancellationToken,
) -> Result<Report, Error> {
    if body.len() > MAX_TEXT {
        return Err(Error::Local(
            "The text is longer than 64 KB. Send it as a file instead".into(),
        ));
    }
    let started = Instant::now();
    let work = async {
        let peer = if target.localsend {
            localsend::send::text(node, target, body.clone(), progress).await?
        } else {
            let (mut control, peer, _) = node.open_control(target).await?;
            progress.send_modify(|p| (p.phase, p.peer) = (Phase::Asking, Some(peer.clone())));
            control.send(Message::Text { body: body.clone() }).await?;
            match control.receive().await? {
                Message::Complete { .. } => {}
                other => return Err(unexpected(other)),
            }
            control.close().await;
            node.remember(&peer);
            peer
        };
        Ok(Report {
            peer,
            files: 0,
            bytes: body.len() as u64,
            resumed: 0,
            failed: Vec::new(),
            time: started.elapsed(),
        })
    };
    tokio::select! {
        result = work => result,
        () = cancel.cancelled() => Err(Error::Cancelled { by_other: false }),
    }
}

/// Meaning of a message that ends the transfer.
fn unexpected(message: Message) -> Error {
    match message {
        Message::Decline { reason } => Error::Declined(reason),
        Message::Cancel => Error::Cancelled { by_other: true },
        Message::Error { message, code } => {
            let text = bf_core::filename::local_name(&message);
            Error::Remote(if message.is_empty() { code.text().into() } else { text })
        }
        _ => Error::protocol("a message at the wrong time"),
    }
}

pub(crate) struct Job {
    pub node: Arc<Inner>,
    pub target: Target,
    pub files: Arc<Files>,
    selected: Vec<PathBuf>,
    pub progress: watch::Sender<Progress>,
    pub cancel: CancellationToken,
    pub held: watch::Receiver<bool>,
}

/// The files as they are offered.
pub(crate) struct Files {
    pub sources: Vec<Source>,
    pub zip: bool,
    pub offered: Vec<File>,
    pub current: Arc<AtomicU32>,
}

impl Files {
    fn total(&self) -> u64 {
        self.offered.iter().map(File::expected).sum()
    }
}

/// Removes the note about a running transfer, however it ends.
pub(crate) struct Running<'a>(pub &'a Inner, pub TransferId);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.sending.lock().unwrap().remove(&self.1);
    }
}

impl Job {
    #[allow(clippy::too_many_arguments)]
    fn new(
        node: Arc<Inner>,
        target: Target,
        sources: Vec<Source>,
        zip: Option<String>,
        selected: Vec<PathBuf>,
        progress: watch::Sender<Progress>,
        cancel: CancellationToken,
        current: Arc<AtomicU32>,
        held: watch::Receiver<bool>,
    ) -> Result<Self, Error> {
        if sources.is_empty() {
            return Err(Error::Local("There is nothing to send".into()));
        }
        let offered = match &zip {
            Some(name) => {
                let estimate = Some(zip_stream::upper_limit(&sources));
                vec![File {
                    path: name.clone(),
                    estimate,
                    modified: Some(bf_core::now_ms()),
                    ..File::default()
                }]
            }
            None => {
                let file = |s: &Source| File {
                    path: s.path.clone(),
                    size: (!s.dir).then_some(s.size),
                    modified: s.modified,
                    dir: s.dir,
                    estimate: None,
                };
                sources.iter().map(file).collect()
            }
        };
        if offered.len() > MAX_FILES {
            return Err(Error::Local(
                "These are more than 100,000 files. Send them as a zip instead".into(),
            ));
        }
        // The same check as on the other side, so the message can name the file.
        for file in &offered {
            if let Err(why) = bf_core::filename::SafePath::parse(&file.path) {
                return Err(Error::Local(format!("\"{}\" cannot be sent: {why}", file.path)));
            }
        }
        let files = Arc::new(Files {
            sources,
            zip: zip.is_some(),
            offered,
            current,
        });
        progress.send_modify(|p| p.total = files.total());
        Ok(Self {
            node,
            target,
            files,
            selected,
            progress,
            cancel,
            held,
        })
    }

    /// Connects, and connects again after a break, until the transfer ends one way or another.
    async fn run(self) -> Result<Report, Error> {
        if self.target.localsend {
            let (peer, result) = localsend::send::run(&self).await;
            if let Some(peer) = peer {
                self.write_history(&peer, &result);
            }
            return result;
        }
        let mut state = Attempt {
            peer: None,
            accepted: None,
            resumed: 0,
            best: 0,
            lost: None,
        };
        let mut pause = 1;
        let result = loop {
            let before = state.best;
            let error = match self.session(&mut state).await {
                Ok(report) => break Ok(report),
                Err(error) => error,
            };
            let lost = matches!(error, Error::Lost(_) | Error::Unreachable(_));
            // Before the first yes, a break simply ends the attempt. Asking twice would be confusing.
            // Counted from the first break without progress since then. A computer that was asleep gets the whole time.
            let since = *state.lost.get_or_insert_with(Instant::now);
            if !lost || state.accepted.is_none() || since.elapsed() > self.node.retry_for {
                break Err(error);
            }
            if state.best > before {
                pause = 1;
            }
            self.progress
                .send_modify(|p| (p.phase, p.connections) = (Phase::Reconnecting, 0));
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(pause)) => pause = (pause * 2).min(8),
                () = self.cancel.cancelled() => break Err(Error::Cancelled { by_other: false }),
            }
        };
        if let Some(peer) = state.peer {
            self.write_history(&peer, &result);
        }
        result
    }

    fn write_history(&self, peer: &Peer, result: &Result<Report, Error>) {
        let problem = match result {
            Ok(report) if report.failed.is_empty() => None,
            Ok(report) => Some(format!("{} did not arrive", bf_core::text::files(report.failed.len()))),
            Err(error) => Some(error.to_string()),
        };
        self.node.write_history(Entry {
            time: bf_core::now_ms(),
            direction: Direction::Sent,
            device: peer.id.to_string(),
            device_name: peer.name.clone(),
            names: self
                .files
                .offered
                .iter()
                .take(bf_core::history::MAX_NAMES)
                .map(|f| f.path.clone())
                .collect(),
            files: result
                .as_ref()
                .map_or(self.files.offered.len(), |report| report.files + report.failed.len()),
            bytes: result
                .as_ref()
                .map_or(self.progress.borrow().bytes, |report| report.bytes),
            sources: self.selected.clone(),
            zip: self.files.zip,
            folder: None,
            link: None,
            problem,
        });
    }

    async fn session(&self, state: &mut Attempt) -> Result<Report, Error> {
        let mut target = self.target.clone();
        if let Some(peer) = &state.peer {
            // From now on it must be exactly this device, at any of its addresses.
            target.id = Some(peer.id.to_string());
            target.addresses.extend(peer.addresses.iter().copied());
        }
        let opened = tokio::select! {
            opened = self.node.open_control(&target) => opened?,
            () = self.cancel.cancelled() => return Err(Error::Cancelled { by_other: false }),
        };
        let (mut control, peer, address) = opened;
        let transfer = self.transfer_id(peer.id);
        if !self.node.sending.lock().unwrap().insert(transfer) {
            return Err(Error::AlreadyRunning);
        }
        let _running = Running(&self.node, transfer);
        self.progress.send_modify(|p| {
            p.peer = Some(peer.clone());
            if state.accepted.is_none() {
                p.phase = Phase::Asking;
            }
        });
        let result = tokio::select! {
            result = self.talk(&mut control, &peer, address, transfer, state) => result,
            () = self.cancel.cancelled() => {
                _ = control.send(Message::Cancel).await;
                Err(Error::Cancelled { by_other: false })
            }
        };
        control.close().await;
        result
    }

    /// The same files for the same device always have the same ID. See section 8 of the protocol.
    pub(crate) fn transfer_id(&self, receiver: DeviceId) -> TransferId {
        let mut hash = blake3::Hasher::new_derive_key("Bulkferry 2026 LAN transfer ID");
        hash.update(&receiver.0);
        let sources = self.files.sources.iter();
        for (path, size, modified, dir) in sources.map(|s| (&s.path, s.size, s.modified, s.dir)) {
            hash.update(&(path.len() as u64).to_be_bytes())
                .update(path.as_bytes())
                .update(&size.to_be_bytes());
            hash.update(&modified.unwrap_or(i64::MIN).to_be_bytes())
                .update(&[dir as u8]);
        }
        if self.files.zip {
            let zip = &self.files.offered[0];
            hash.update(zip.path.as_bytes())
                .update(&zip.modified.unwrap_or(0).to_be_bytes());
        }
        let mut id = [0; 16];
        hash.finalize_xof().fill(&mut id);
        Hex(id)
    }

    async fn talk(
        &self,
        control: &mut Control,
        peer: &Peer,
        address: SocketAddr,
        transfer: TransferId,
        state: &mut Attempt,
    ) -> Result<Report, Error> {
        state.peer = Some(peer.clone());
        control.allow(LARGE);
        control
            .send(Message::Offer(Offer {
                transfer,
                files: self.files.offered.clone(),
            }))
            .await?;
        let accept = match control.receive().await? {
            Message::Accept(accept) => accept,
            other => return Err(unexpected(other)),
        };
        control.allow(SMALL);
        let first = state.accepted.is_none();
        if first {
            state.accepted = Some(Instant::now());
            self.node.remember(peer);
        }
        let Accept {
            token,
            files: accepted,
            have,
        } = accept;
        let wanted: Vec<u32> = crate::incoming::ids(&accepted, self.files.offered.len()).collect();
        let total: u64 = wanted
            .iter()
            .map(|&id| self.files.offered[id as usize].expected())
            .sum();
        let queue = Arc::new(Queue::default());
        queue.fill(&self.files, &wanted, &have);
        if first {
            state.resumed = total.saturating_sub(queue.bytes(&self.files));
            state.best = state.resumed;
        }
        self.progress
            .send_modify(|p| (p.phase, p.total, p.bytes) = (Phase::Sending, total, p.bytes.max(state.best)));

        let road = Road {
            node: self.node.clone(),
            id: peer.id,
            transfer,
            token,
            held: self.held.clone(),
        };
        let address = if queue.bytes(&self.files) >= PROBE_FROM {
            road.best(address, &peer.addresses).await
        } else {
            address
        };

        let mut useless = 0;
        loop {
            let before = state.best;
            if !queue.is_empty() {
                self.round(control, &queue, &road, address, state).await?;
            }
            control.allow(LARGE);
            control.send(Message::Finish).await?;
            let have = loop {
                match control.receive().await? {
                    Message::Progress { bytes } => self.note(bytes, state),
                    Message::Missing { have } => break have,
                    Message::Complete { failed } => return Ok(self.report(peer, &wanted, failed, state)),
                    other => return Err(unexpected(other)),
                }
            };
            control.allow(SMALL);
            // Something got lost on a broken data connection. Try again, but not forever.
            useless = if state.best > before { 0 } else { useless + 1 };
            if useless > 5 {
                return Err(Error::lost("the same data gets lost again and again"));
            }
            queue.fill(&self.files, &wanted, &have);
        }
    }

    fn report(&self, peer: &Peer, wanted: &[u32], failed: Vec<crate::message::Failure>, state: &Attempt) -> Report {
        let name = |id: u32| {
            self.files
                .offered
                .get(id as usize)
                .map_or_else(String::new, |file| file.path.clone())
        };
        let failed: Vec<_> = failed
            .into_iter()
            .map(|f| (name(f.file), bf_core::filename::local_name(&f.reason)))
            .collect();
        self.progress
            .send_modify(|p| (p.bytes, p.connections) = (p.bytes.max(state.best), 0));
        Report {
            peer: peer.clone(),
            files: wanted.len() - failed.len().min(wanted.len()),
            bytes: state.best,
            resumed: state.resumed,
            failed,
            time: state.accepted.map_or(Duration::ZERO, |accepted| accepted.elapsed()),
        }
    }

    fn note(&self, bytes: u64, state: &mut Attempt) {
        if bytes > state.best {
            state.best = bytes;
            state.lost = None;
        }
        self.progress.send_modify(|p| p.bytes = bytes);
    }

    /// Empties the queue with as many connections as are useful.
    async fn round(
        &self,
        control: &mut Control,
        queue: &Arc<Queue>,
        road: &Road,
        address: SocketAddr,
        state: &mut Attempt,
    ) -> Result<(), Error> {
        let (skip, mut skipped) = mpsc::unbounded_channel();
        let sent = Arc::new(AtomicU64::new(0));
        let mut workers = JoinSet::new();
        let add = |workers: &mut JoinSet<_>| {
            let (road, files, queue) = (road.clone(), self.files.clone(), queue.clone());
            workers.spawn(road.send(address, files, queue, skip.clone(), sent.clone()));
            let count = workers.len();
            self.progress.send_modify(|p| p.connections = count);
        };
        add(&mut workers);
        let mut pace = Pace::default();
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        let mut broken = 0;
        loop {
            tokio::select! {
                // Skips go first, so the other side hears about them before the round ends.
                biased;
                Some((file, reason)) = skipped.recv() => control.send(Message::Skip { file, reason }).await?,
                message = control.receive() => match message? {
                    Message::Progress { bytes } => self.note(bytes, state),
                    other => return Err(unexpected(other)),
                },
                Some(result) = workers.join_next() => {
                    if let Err(error) = result.unwrap_or_else(|_| Err(Error::lost("a task stopped"))) {
                        broken += 1;
                        if broken > 3 {
                            return Err(error);
                        }
                    }
                    if workers.is_empty() {
                        if queue.is_empty() {
                            while let Ok((file, reason)) = skipped.try_recv() {
                                control.send(Message::Skip { file, reason }).await?;
                            }
                            return Ok(());
                        }
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        add(&mut workers);
                    }
                }
                _ = tick.tick() => {
                    let more = pace.wants_more(sent.load(Ordering::Relaxed));
                    if more && workers.len() < MAX_CONNECTIONS && !queue.is_empty() && !self.node.limiter.is_on() {
                        add(&mut workers);
                    }
                }
            }
        }
    }
}

struct Attempt {
    peer: Option<Peer>,
    accepted: Option<Instant>,
    resumed: u64,
    /// Most bytes the other side has confirmed.
    best: u64,
    /// When the connection broke, until something new arrives.
    lost: Option<Instant>,
}

/// Decides when another connection is worth it.
#[derive(Default)]
struct Pace {
    last: Option<(Instant, u64)>,
    best: f64,
    settling: bool,
    done: bool,
}

impl Pace {
    fn wants_more(&mut self, sent: u64) -> bool {
        self.sample(Instant::now(), sent)
    }

    fn sample(&mut self, now: Instant, sent: u64) -> bool {
        let Some((time, before)) = self.last.replace((now, sent)) else {
            // Filling the buffers at the start looks faster than it is.
            self.settling = true;
            return false;
        };
        let rate = (sent - before) as f64 / (now - time).as_secs_f64().max(0.001);
        if std::mem::take(&mut self.settling) || self.done {
            return false;
        }
        let better = rate > self.best * 1.1;
        self.best = self.best.max(rate);
        self.settling = better;
        self.done = !better;
        better
    }
}

/// Blocks that still have to be sent.
#[derive(Default)]
struct Queue {
    waiting: Mutex<VecDeque<(u32, Range)>>,
    /// Files that cannot be sent any more.
    dead: Mutex<HashSet<u32>>,
}

impl Queue {
    fn fill(&self, files: &Files, wanted: &[u32], have: &Have) {
        let have: HashMap<u32, &[Range]> = have.iter().map(|(file, ranges)| (*file, ranges.as_slice())).collect();
        let mut waiting = self.waiting.lock().unwrap();
        waiting.clear();
        for &id in wanted {
            let file = &files.offered[id as usize];
            // A file without a size counts as a single block.
            let total = if file.dir {
                0
            } else {
                file.size.map_or(Some(1), blocks::count).unwrap_or(0)
            };
            let missing = blocks::missing(total, have.get(&id).copied().unwrap_or_default());
            waiting.extend(missing.into_iter().map(|range| (id, range)));
        }
    }

    fn next(&self) -> Option<(u32, u32)> {
        let mut waiting = self.waiting.lock().unwrap();
        loop {
            let (file, (from, to)) = waiting.pop_front()?;
            if self.dead.lock().unwrap().contains(&file) {
                continue;
            }
            if from + 1 < to {
                waiting.push_front((file, (from + 1, to)));
            }
            return Some((file, from));
        }
    }

    fn give_up(&self, file: u32) -> bool {
        self.dead.lock().unwrap().insert(file)
    }

    fn is_empty(&self) -> bool {
        self.waiting.lock().unwrap().is_empty()
    }

    fn bytes(&self, files: &Files) -> u64 {
        let waiting = self.waiting.lock().unwrap();
        let bytes = |&(file, (from, to)): &(u32, Range)| match files.offered[file as usize].size {
            Some(size) => size.min(u64::from(to) * BLOCK as u64) - (u64::from(from) * BLOCK as u64).min(size),
            None => files.offered[file as usize].expected(),
        };
        waiting.iter().map(bytes).sum()
    }
}

type Skip = mpsc::UnboundedSender<(u32, String)>;

/// Everything needed to open data connections for one session.
#[derive(Clone)]
struct Road {
    node: Arc<Inner>,
    id: DeviceId,
    transfer: TransferId,
    token: Token,
    held: watch::Receiver<bool>,
}

impl Road {
    async fn connect(&self, address: SocketAddr) -> Result<Stream, Error> {
        let work = async {
            let (mut stream, id) = self.node.dial(address).await?;
            if id != self.id {
                return Err(Error::WrongDevice);
            }
            let mut start = vec![data::KIND_DATA];
            start.extend(self.transfer.0);
            start.extend(self.token.0);
            stream.write_all(&start).await.map_err(Error::lost)?;
            stream.flush().await.map_err(Error::lost)?;
            expect(&mut stream, data::ANSWER_OK).await?;
            Ok(stream)
        };
        timeout(Duration::from_secs(10), work)
            .await
            .map_err(|_| Error::lost("no answer"))?
    }

    /// Tries all addresses at the same time and returns the fastest one.
    async fn best(&self, current: SocketAddr, others: &[SocketAddr]) -> SocketAddr {
        let mut tests = JoinSet::new();
        let others = others.iter().filter(|other| **other != current);
        for address in std::iter::once(&current).chain(others).copied() {
            let road = self.clone();
            tests.spawn(async move { (address, road.measure(address).await.unwrap_or(0.0)) });
        }
        if tests.len() == 1 {
            return current;
        }
        let mut speeds = Vec::new();
        // All tests take the same time. An address that needs longer cannot be reached from here.
        let mut patience = Duration::from_secs(2);
        while let Ok(Some(test)) = timeout(patience, tests.join_next()).await {
            let Ok((address, speed)) = test else { continue };
            speeds.push((address, speed));
            if address == current {
                patience = PROBE_TIME;
            }
        }
        fastest(current, &speeds)
    }

    /// Bytes per second on one path.
    async fn measure(&self, address: SocketAddr) -> Result<f64, Error> {
        let work = async {
            let mut stream = self.connect(address).await?;
            let mut block = vec![0; HEADER + BLOCK];
            Header::marker(data::PROBE, BLOCK as u32).write(block.first_chunk_mut().expect("longer than a header"));
            let (start, mut sent) = (Instant::now(), 0);
            while start.elapsed() < PROBE_TIME {
                for _ in 0..PROBE_BLOCKS {
                    stream.write_all(&block).await.map_err(Error::lost)?;
                }
                stream.flush().await.map_err(Error::lost)?;
                for _ in 0..PROBE_BLOCKS {
                    expect(&mut stream, data::ANSWER_PROBE).await?;
                }
                sent += PROBE_BLOCKS * BLOCK;
            }
            Ok(sent as f64 / start.elapsed().as_secs_f64())
        };
        timeout(Duration::from_secs(2), work)
            .await
            .map_err(|_| Error::lost("too slow"))?
    }

    /// Waits as long as the transfer is paused. Now and then a test without content tells the other side that this
    /// connection is still alive. Every version answers those.
    async fn rest(&self, stream: &mut Stream) -> Result<(), Error> {
        let mut held = self.held.clone();
        while *held.borrow_and_update() {
            tokio::select! {
                // Without anybody who could end the pause, it is over.
                changed = held.changed() => if changed.is_err() { return Ok(()) },
                () = tokio::time::sleep(STILL_HERE) => {
                    let mut test = [0; HEADER];
                    Header::marker(data::PROBE, 0).write(&mut test);
                    stream.write_all(&test).await.map_err(Error::lost)?;
                    stream.flush().await.map_err(Error::lost)?;
                    timeout(Duration::from_secs(20), expect(stream, data::ANSWER_PROBE))
                        .await
                        .map_err(|_| Error::lost("no answer"))??;
                }
            }
        }
        Ok(())
    }

    /// One data connection, from the first block to the confirmed end.
    async fn send(
        self,
        address: SocketAddr,
        files: Arc<Files>,
        queue: Arc<Queue>,
        skip: Skip,
        sent: Arc<AtomicU64>,
    ) -> Result<(), Error> {
        let mut stream = self.connect(address).await?;
        let (ready, mut blocks) = mpsc::channel::<Vec<u8>>(2);
        let (give_back, spare) = mpsc::unbounded_channel();
        // Reading and hashing happen while the previous block is on its way.
        let reader = tokio::task::spawn_blocking(move || {
            Reader {
                files: &files,
                queue: &queue,
                skip,
                ready,
                spare,
                open: None,
            }
            .run();
        });
        let limiter: &Limiter = &self.node.limiter;
        while let Some(block) = blocks.recv().await {
            self.rest(&mut stream).await?;
            let pieces = if limiter.is_on() { PIECE } else { block.len() };
            for piece in block.chunks(pieces) {
                limiter.take(piece.len()).await;
                timeout(Duration::from_secs(20), stream.write_all(piece))
                    .await
                    .map_err(|_| Error::lost("the other device takes no data"))?
                    .map_err(Error::lost)?;
                sent.fetch_add(piece.len() as u64, Ordering::Relaxed);
            }
            _ = give_back.send(block);
        }
        _ = reader.await;
        let mut end = [0; HEADER];
        Header::marker(data::END, 0).write(&mut end);
        stream.write_all(&end).await.map_err(Error::lost)?;
        stream.flush().await.map_err(Error::lost)?;
        // Slow disks can take a while until everything is written.
        timeout(Duration::from_secs(120), expect(&mut stream, data::ANSWER_OK))
            .await
            .map_err(|_| Error::lost("the other device does not finish"))??;
        _ = timeout(Duration::from_secs(1), stream.shutdown()).await;
        Ok(())
    }
}

async fn expect(stream: &mut Stream, answer: u8) -> Result<(), Error> {
    match stream.read_u8().await {
        Ok(byte) if byte == answer => Ok(()),
        Ok(_) => Err(Error::protocol("a wrong answer on a data connection")),
        Err(error) => Err(Error::lost(error)),
    }
}

/// The current path stays unless another one is clearly faster.
fn fastest(current: SocketAddr, speeds: &[(SocketAddr, f64)]) -> SocketAddr {
    let now = speeds
        .iter()
        .find(|(address, _)| *address == current)
        .map_or(0.0, |(_, speed)| *speed);
    let best = speeds.iter().max_by(|a, b| a.1.total_cmp(&b.1));
    best.filter(|(_, speed)| *speed > now * 1.15)
        .map_or(current, |(address, _)| *address)
}

/// Runs on its own thread and fills blocks for one connection.
struct Reader<'a> {
    files: &'a Files,
    queue: &'a Queue,
    skip: Skip,
    ready: mpsc::Sender<Vec<u8>>,
    spare: mpsc::UnboundedReceiver<Vec<u8>>,
    open: Option<(u32, std::fs::File)>,
}

impl Reader<'_> {
    fn run(&mut self) {
        while let Some((id, block)) = self.queue.next() {
            self.files.current.store(id, Ordering::Relaxed);
            let result = if self.files.zip {
                self.zip(id)
            } else {
                self.block(id, block)
            };
            match result {
                Ok(true) => {}
                // The connection is gone.
                Ok(false) => return,
                Err(error) => {
                    if self.queue.give_up(id) {
                        _ = self.skip.send((id, bf_core::text::reason(&error)));
                    }
                }
            }
        }
    }

    fn buffer(&mut self) -> Vec<u8> {
        self.spare
            .try_recv()
            .unwrap_or_else(|_| Vec::with_capacity(HEADER + BLOCK))
    }

    /// Returns `false` if nobody wants the block any more.
    fn block(&mut self, id: u32, block: u32) -> std::io::Result<bool> {
        let source = &self.files.sources[id as usize];
        if self.open.as_ref().is_none_or(|(open, _)| *open != id) {
            let file = std::fs::File::open(&source.disk)?;
            unchanged(source, &file)?;
            self.open = Some((id, file));
        }
        let mut buffer = self.buffer();
        buffer.resize(HEADER + blocks::length(source.size, block), 0);
        let offset = u64::from(block) * BLOCK as u64;
        let (_, file) = self.open.as_ref().expect("just opened");
        platform::read_at(file, &mut buffer[HEADER..], offset)?;
        // Look again before the last block, so a file that changed meanwhile never counts as complete.
        if offset + BLOCK as u64 >= source.size {
            unchanged(source, file)?;
        }
        Ok(send(&self.ready, id, offset, buffer))
    }

    fn zip(&mut self, id: u32) -> std::io::Result<bool> {
        let files = self.files;
        let mut cutter = Cutter {
            id,
            offset: 0,
            buffer: Vec::new(),
            reader: self,
        };
        cutter.buffer = cutter.reader.buffer();
        cutter.buffer.resize(HEADER, 0);
        let result = zip_stream::write(&files.sources, &mut cutter).and_then(|()| {
            cutter.cut()?;
            // An empty block ends the file.
            cutter.cut()
        });
        match result {
            Ok(()) => Ok(true),
            Err(_) if self.ready.is_closed() => Ok(false),
            Err(error) => Err(error),
        }
    }
}

pub(crate) fn unchanged(source: &Source, file: &std::fs::File) -> std::io::Result<()> {
    let meta = file.metadata()?;
    if meta.len() == source.size && meta.modified().ok().map(bf_core::to_ms) == source.modified {
        return Ok(());
    }
    Err(std::io::Error::other("The file changed while it was being sent"))
}

fn send(ready: &mpsc::Sender<Vec<u8>>, file: u32, offset: u64, mut buffer: Vec<u8>) -> bool {
    let (header, data) = buffer.split_first_chunk_mut::<HEADER>().expect("longer than a header");
    Header {
        file,
        offset,
        length: data.len() as u32,
        hash: blake3::hash(data).into(),
    }
    .write(header);
    ready.blocking_send(buffer).is_ok()
}

/// Cuts a stream into blocks.
struct Cutter<'a, 'b> {
    id: u32,
    offset: u64,
    buffer: Vec<u8>,
    reader: &'a mut Reader<'b>,
}

impl Cutter<'_, '_> {
    fn cut(&mut self) -> std::io::Result<()> {
        let mut next = self.reader.buffer();
        next.clear();
        next.resize(HEADER, 0);
        let full = std::mem::replace(&mut self.buffer, next);
        let length = (full.len() - HEADER) as u64;
        if !send(&self.reader.ready, self.id, self.offset, full) {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        self.offset += length;
        Ok(())
    }
}

impl std::io::Write for Cutter<'_, '_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let count = data.len().min(HEADER + BLOCK - self.buffer.len());
        self.buffer.extend_from_slice(&data[..count]);
        if self.buffer.len() == HEADER + BLOCK {
            self.cut()?;
        }
        Ok(count)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_are_added_only_while_they_help() {
        let start = Instant::now();
        let mut pace = Pace::default();
        // MB sent per step. The first step after a new connection never counts.
        let steps = [0, 90, 50, 80, 100, 100, 104, 200];
        let (mut sent, mut asked) = (0, Vec::new());
        for (step, megabytes) in (0u32..).zip(steps) {
            sent += megabytes * 1_000_000;
            if pace.sample(start + step * Duration::from_millis(250), sent) {
                asked.push(step);
            }
        }
        assert_eq!(
            asked,
            [2, 4],
            "50 is better than nothing, 100 is better than 50, 104 is not"
        );
    }

    #[test]
    fn a_faster_path_must_be_clearly_faster() {
        let address = |last: u8| SocketAddr::from(([203, 0, 113, last], 16979));
        let (cable, wifi) = (address(1), address(2));
        assert_eq!(fastest(wifi, &[(wifi, 60.0), (cable, 1100.0)]), cable);
        assert_eq!(fastest(wifi, &[(wifi, 100.0), (cable, 110.0)]), wifi);
        assert_eq!(fastest(wifi, &[(wifi, 0.0), (cable, 0.0)]), wifi);
    }
}
