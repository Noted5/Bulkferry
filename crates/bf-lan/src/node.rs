//! This device on the network: it listens, asks the person, and keeps track of transfers.

use crate::control::Control;
use crate::identity::Identity;
use crate::incoming::{self, Incoming, Place};
use crate::journal;
use crate::limiter::Limiter;
use crate::message::{Accept, Hello, Hex, LARGE, MAX_TEXT, Message, Offer, Reason, SMALL, TransferId};
use crate::tls::{Stream, Tls};
use crate::{Check, Error, GuestNews, Invitation, Outgoing, What, adapters, check, data, guest, localsend, platform};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use bf_core::devices::{DeviceId, Devices, Standing, Trust};
use bf_core::filename::SafePath;
use bf_core::history::{Direction, Entry, History};
use bf_core::kind::Kind;
use bf_core::settings::{Existing, Settings, Sort};
use bf_core::sources::Source;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

const FIRST_WORDS: Duration = Duration::from_secs(10);
/// The longest game or film. After that the clock runs again.
const QUIET_TIME: Duration = Duration::from_secs(3 * 60 * 60);
const KEEP_UNFINISHED: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_UNFINISHED_CONNECTIONS: usize = 64;
const MAX_CONTROLS_PER_DEVICE: usize = 8;
const MAX_DATA_PER_DEVICE: usize = 40;
const MAX_CHECKS_PER_DEVICE: usize = 24;
const MAX_OFFERS_PER_DEVICE: usize = 3;
const MAX_OFFERS: usize = 20;
const MAX_TEXTS_PER_DEVICE: usize = 10;
const MAX_TEXTS: usize = 30;
const MAX_ADDRESSES: usize = 16;

pub struct Config {
    /// Folder for the identity, known devices, history and notes about unfinished transfers.
    pub data_dir: PathBuf,
    pub settings: Settings,
    pub listen: Listen,
    /// How long a broken transfer is tried again without progress.
    pub retry_for: Duration,
    /// How long an offer waits for an answer.
    pub answer_for: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listen {
    /// "Offline": nobody can send to this device, but it can send.
    Off,
    Everywhere,
    /// Only at one address of this device.
    Only(IpAddr),
}

impl Listen {
    fn open(self, port: u16) -> Result<Option<TcpListener>, Error> {
        match self {
            Self::Off => Ok(None),
            Self::Everywhere => bind(&[Ipv6Addr::UNSPECIFIED.into(), Ipv4Addr::UNSPECIFIED.into()], port).map(Some),
            Self::Only(address) => bind(&[address], port).map(Some),
        }
    }
}

impl Config {
    pub fn new(data_dir: PathBuf, settings: Settings) -> Self {
        Self {
            data_dir,
            settings,
            listen: Listen::Everywhere,
            retry_for: Duration::from_secs(600),
            answer_for: Duration::from_secs(120),
        }
    }
}

/// Another device, as far as we know it.
#[derive(Debug, Clone)]
pub struct Peer {
    pub id: DeviceId,
    pub name: String,
    pub os: String,
    pub standing: Standing,
    /// JPEG or PNG of up to 64 KB. A claim, like the name.
    pub picture: Option<Arc<[u8]>>,
    /// A browser. Its ID only lasts as long as the page, so nobody can trust or remember it.
    pub guest: bool,
    /// Through a server, and whether they are in the same network as the server
    pub server: Option<bool>,
    /// It has the LocalSend app instead of Bulkferry.
    pub(crate) localsend: bool,
    /// Its ID is made up, so nobody can trust or remember it.
    pub(crate) nameless: bool,
    pub(crate) addresses: Vec<SocketAddr>,
    /// Hardware addresses, if this device may wake it.
    pub(crate) wake: Vec<String>,
    /// Where its files go, if that was decided before
    pub(crate) folder: Option<PathBuf>,
}

impl Peer {
    /// Where to reach exactly this device again.
    pub fn target(&self) -> Target {
        Target {
            addresses: self.addresses.clone(),
            id: Some(self.id.to_string()),
            localsend: self.localsend,
        }
    }
}

/// Where to send. The ID can be the short one from discovery.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub addresses: Vec<SocketAddr>,
    pub id: Option<String>,
    /// It has the LocalSend app instead of Bulkferry.
    pub localsend: bool,
}

impl Target {
    /// Understands what a person types: an IP address or a computer name, with or without a port.
    pub async fn from_address(text: &str) -> Result<Self, Error> {
        let port = bf_core::settings::DEFAULT_PORT;
        let text = text.trim();
        let addresses = if let Ok(address) = text.parse::<SocketAddr>() {
            vec![address]
        } else if let Ok(address) = text.parse::<IpAddr>() {
            vec![(address, port).into()]
        } else {
            let named = if text.contains(':') {
                text.to_owned()
            } else {
                format!("{text}:{port}")
            };
            let found = tokio::net::lookup_host(named).await;
            found
                .map_err(|_| Error::Local(format!("There is no device called {text}")))?
                .collect()
        };
        Ok(Self {
            addresses,
            ..Self::default()
        })
    }
}

#[derive(Debug, Clone)]
pub struct OfferedFile {
    pub id: u32,
    /// Safe to show, exactly as it will be saved.
    pub path: String,
    /// `None` for folders and for a zip that is still being created.
    pub size: Option<u64>,
    pub dir: bool,
}

impl OfferedFile {
    pub(crate) fn new(id: u32, file: &crate::message::File, path: &SafePath) -> Self {
        Self {
            id,
            path: path.parts().join("/"),
            size: file.size,
            dir: file.dir,
        }
    }
}

/// Somebody wants to send files. Dropping it declines.
pub struct Offered {
    pub transfer: TransferId,
    pub peer: Peer,
    pub files: Vec<OfferedFile>,
    pub total: u64,
    /// Default folder and the free space there.
    pub folder: PathBuf,
    pub free: Option<u64>,
    /// How many items at the top have a name that is taken in that folder.
    pub taken: usize,
    /// How many files go to a folder of their own, because of their kind.
    pub elsewhere: usize,
    pub answer: oneshot::Sender<Answer>,
    paths: Vec<SafePath>,
}

impl Offered {
    /// Looks at another folder that the person chose. Files are not sorted there.
    pub fn choose_folder(&mut self, folder: PathBuf) {
        self.free = existing(&folder).and_then(platform::free_space);
        let place = Place {
            folder,
            kinds: BTreeMap::new(),
            replace: false,
        };
        self.taken = place.taken(&self.paths);
        self.elsewhere = 0;
        self.folder = place.folder;
    }
}

pub enum Answer {
    Accept {
        /// `None` for all files.
        files: Option<Vec<u32>>,
        /// `None` for the default folder.
        folder: Option<PathBuf>,
        /// Replace files with the same name instead of keeping both.
        replace: bool,
    },
    Decline,
}

/// The result of an accepted transfer.
#[derive(Debug, Clone)]
pub struct Received {
    pub transfer: TransferId,
    pub peer_name: String,
    pub files: usize,
    pub bytes: u64,
    pub folder: PathBuf,
    /// A file or folder at the top of the transfer, to show it to the person.
    pub saved: PathBuf,
    /// Path and reason of every file that did not arrive.
    pub failed: Vec<(String, String)>,
}

pub enum Event {
    Offer(Offered),
    /// The offer is not open any more: too late, or taken back.
    OfferGone {
        transfer: TransferId,
    },
    /// Accepted, by the person or because the device is trusted.
    Started {
        transfer: TransferId,
        peer: Peer,
        total: u64,
        files: Vec<OfferedFile>,
        /// ID of the file that got data last.
        current: Arc<AtomicU32>,
        received: watch::Receiver<u64>,
        cancel: CancellationToken,
    },
    /// The connection broke. The transfer continues when the sender comes back.
    Paused {
        transfer: TransferId,
    },
    Received(Received),
    Failed {
        transfer: TransferId,
        reason: String,
    },
    /// Accepted, but nothing could be saved, so it ended before [`Event::Started`].
    NotStarted {
        transfer: TransferId,
        peer: Peer,
        reason: String,
    },
    Text {
        peer: Peer,
        body: String,
    },
    /// Something changed for the browser that was invited.
    Guest(GuestNews),
    /// A device with LocalSend is there, or still there.
    Near(Peer),
    /// It does not answer any more.
    Gone(DeviceId),
}

pub(crate) struct Inner {
    identity: Identity,
    tls: Tls,
    pub(crate) localsend: localsend::Shared,
    settings: Mutex<Settings>,
    devices: Mutex<Devices>,
    history: Mutex<History>,
    notes: PathBuf,
    picture: Mutex<Option<String>>,
    port: AtomicU16,
    events: mpsc::UnboundedSender<Event>,
    receiving: Mutex<HashMap<TransferId, Arc<Incoming>>>,
    /// Cancelled here while the other side was away. It hears about it when it comes back.
    refused: Mutex<HashSet<TransferId>>,
    offers: Mutex<HashMap<DeviceId, usize>>,
    /// Texts of the last minute.
    texts: Mutex<Vec<(DeviceId, Instant)>>,
    connections: Mutex<HashMap<(DeviceId, u8), usize>>,
    pub(crate) sending: Mutex<HashSet<TransferId>>,
    pub(crate) limiter: Limiter,
    /// The person cannot answer right now, so offers wait longer.
    quiet: AtomicBool,
    answer_for: Duration,
    pub(crate) retry_for: Duration,
}

pub type BoxFuture<T> = std::pin::Pin<Box<dyn Future<Output = T> + Send>>;

/// This device. Dropping it stops listening and ends all transfers that it receives.
pub struct Node {
    inner: Arc<Inner>,
    /// Ends the current listener.
    stop: Mutex<CancellationToken>,
    localsend: Mutex<Option<localsend::Service>>,
    searching: AtomicBool,
}

impl Drop for Node {
    fn drop(&mut self) {
        self.stop.lock().unwrap().cancel();
        for incoming in self.inner.receiving.lock().unwrap().values() {
            incoming.flush_notes();
        }
    }
}

impl Node {
    pub async fn start(config: Config) -> Result<(Self, mpsc::UnboundedReceiver<Event>), Error> {
        let Config {
            data_dir,
            settings,
            listen,
            retry_for,
            answer_for,
        } = config;
        let local = |error: std::io::Error| Error::Local(bf_core::text::reason(&error));
        let identity = Identity::load_or_create(&data_dir).map_err(local)?;
        let broken = |error: rustls::Error| Error::Local(error.to_string());
        let tls = Tls::new(&identity).map_err(broken)?;
        let localsend = localsend::Shared::new(Tls::web(&identity).map_err(broken)?);
        let listener = listen.open(settings.port)?;
        let (events, receiver) = mpsc::unbounded_channel();
        let limiter = Limiter::default();
        limiter.set(settings.speed_limit);
        let inner = Arc::new(Inner {
            tls,
            localsend,
            identity,
            settings: Mutex::new(settings),
            devices: Mutex::new(Devices::load(data_dir.join("devices.json")).map_err(local)?),
            history: Mutex::new(History::new(data_dir.join("history.json"))),
            notes: data_dir.join("unfinished"),
            picture: Mutex::default(),
            port: AtomicU16::new(0),
            events,
            receiving: Mutex::default(),
            refused: Mutex::default(),
            offers: Mutex::default(),
            texts: Mutex::default(),
            connections: Mutex::default(),
            sending: Mutex::default(),
            limiter,
            quiet: AtomicBool::new(false),
            answer_for,
            retry_for,
        });
        let node = Self {
            inner,
            stop: Mutex::default(),
            localsend: Mutex::default(),
            searching: AtomicBool::new(false),
        };
        let old = node.inner.clone();
        // Also while offline, or half files of a forgotten transfer would stay for ever.
        tokio::task::spawn_blocking(move || old.remove_old_notes());
        listener.into_iter().for_each(|listener| node.serve(listener));
        Ok((node, receiver))
    }

    fn serve(&self, listener: TcpListener) {
        let port = listener.local_addr().map_or(0, |address| address.port());
        self.inner.port.store(port, Ordering::Relaxed);
        let stop = self.stop.lock().unwrap().clone();
        tokio::spawn(self.inner.clone().listen(listener, stop));
    }

    /// Goes online or offline, or changes the port. Files that are arriving stop here and
    /// continue when the sender finds this device again. Sending is not affected.
    pub async fn listen(&self, listen: Listen) -> Result<(), Error> {
        std::mem::take(&mut *self.stop.lock().unwrap()).cancel();
        self.inner.port.store(0, Ordering::Relaxed);
        let port = self.inner.settings.lock().unwrap().port;
        let listener = open_soon(listen, port).await?;
        listener.into_iter().for_each(|listener| self.serve(listener));
        Ok(())
    }

    /// Lets devices with the LocalSend app send to this one, or stops that. `find` also looks for them.
    pub async fn localsend(&self, listen: Listen, port: u16, find: bool) -> Result<(), Error> {
        *self.localsend.lock().unwrap() = None;
        let listener = open_soon(listen, port).await.map_err(|_| {
            Error::Local(format!(
                "Port {port} is in use, probably by the LocalSend app on this computer. Close it and switch this on again"
            ))
        })?;
        let searching = self.searching.load(Ordering::Relaxed);
        let start = |listener| localsend::Service::start(self.inner.clone(), listener, find, searching);
        *self.localsend.lock().unwrap() = listener.map(start);
        Ok(())
    }

    /// Whether somebody looks at the list of devices. Only then does it matter who comes and goes.
    pub fn search(&self, on: bool) {
        self.searching.store(on, Ordering::Relaxed);
        if let Some(service) = &*self.localsend.lock().unwrap() {
            service.search(on);
        }
    }

    /// Takes over new settings. A new port counts from the next [`Node::listen`].
    pub fn set_settings(&self, settings: Settings) {
        self.inner.limiter.set(settings.speed_limit);
        *self.inner.settings.lock().unwrap() = settings;
    }

    /// The picture others see. Anything that is not a small JPEG or PNG is ignored.
    pub fn set_picture(&self, picture: Option<&[u8]>) {
        let text = picture
            .filter(|bytes| crate::message::is_picture(bytes))
            .map(|bytes| BASE64_STANDARD.encode(bytes));
        *self.inner.picture.lock().unwrap() = text;
    }

    pub fn id(&self) -> DeviceId {
        self.inner.identity.id
    }

    /// The port in use, 0 while offline.
    pub fn port(&self) -> u16 {
        self.inner.port.load(Ordering::Relaxed)
    }

    /// Where others can reach this device, for people who have to type it.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        let port = self.port();
        let mut addresses = own_addresses();
        // Addresses that a device gives itself without a router help nobody.
        addresses.retain(|ip| !matches!(ip, IpAddr::V4(ip) if ip.is_link_local()));
        // First the one that leads to the internet. The rest is often a virtual network.
        // Nothing is sent here. The system only looks up the way.
        let main = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|socket| {
            socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
            socket.local_addr()
        });
        addresses.sort_by_key(|ip| main.as_ref().map_or(true, |main| main.ip() != *ip));
        addresses.into_iter().map(|ip| (ip, port).into()).collect()
    }

    /// Starts a transfer. `selected` is what the person chose, for the history.
    pub fn send(&self, target: Target, what: What, selected: Vec<PathBuf>) -> Outgoing {
        Outgoing::start(self.inner.clone(), target, what, selected)
    }

    /// Asks a device for its name.
    pub async fn look(&self, target: &Target) -> Result<Peer, Error> {
        self.inner.look(target).await
    }

    /// The same as [`Node::look`], for tasks in the background.
    pub fn finder(&self) -> impl Fn(Target) -> BoxFuture<Result<Peer, Error>> + Send + Sync + 'static {
        let inner = self.inner.clone();
        move |target| {
            let inner = inner.clone();
            Box::pin(async move { inner.look(&target).await })
        }
    }

    /// Measures the speed to a device and back. Only devices that know each other do this.
    pub fn check(&self, target: Target) -> BoxFuture<Result<Check, Error>> {
        let inner = self.inner.clone();
        Box::pin(async move { check::run(&inner, &target).await })
    }

    /// Sends a wake-up signal to network cards on the same network.
    pub fn wake(&self, hardware: &[String]) {
        adapters::wake(hardware);
    }

    /// While quiet, the time to answer an offer stands still.
    pub fn set_quiet(&self, quiet: bool) {
        self.inner.quiet.store(quiet, Ordering::Relaxed);
    }

    /// Opens a page for one browser, with files for it to load. `at` is the address to use, or the best one.
    pub fn invite(&self, at: Option<IpAddr>, files: Vec<Source>, selected: Vec<PathBuf>) -> Result<Invitation, Error> {
        let best = || {
            self.addresses()
                .into_iter()
                .map(|address| address.ip())
                .find(IpAddr::is_ipv4)
        };
        let at = at
            .or_else(best)
            .ok_or_else(|| Error::Local("This computer is not connected to a network".into()))?;
        guest::invite(self.inner.clone(), at, files, selected)
    }

    /// Waits until so many bytes may leave, so everything together stays below the speed limit.
    pub fn pace(&self) -> impl Fn(usize) -> BoxFuture<()> + Send + Sync + 'static {
        let inner = self.inner.clone();
        move |bytes| {
            let inner = inner.clone();
            Box::pin(async move { inner.limiter.take(bytes).await })
        }
    }

    /// Writes down something that did not go through this node.
    pub fn note(&self, entry: Entry) {
        self.inner.write_history(entry);
    }

    pub(crate) fn shared(&self) -> Arc<Inner> {
        self.inner.clone()
    }

    pub fn set_speed_limit(&self, limit: Option<u64>) {
        self.inner.limiter.set(limit);
    }

    /// Works on the list of known devices.
    pub fn devices<T>(&self, work: impl FnOnce(&mut Devices) -> T) -> T {
        work(&mut self.inner.devices())
    }

    pub fn history<T>(&self, work: impl FnOnce(&History) -> T) -> T {
        work(&self.inner.history.lock().unwrap())
    }
}

/// The old listener needs a moment to let go of the port.
async fn open_soon(listen: Listen, port: u16) -> Result<Option<TcpListener>, Error> {
    let mut tries = 0;
    loop {
        match listen.open(port) {
            Err(_) if tries < 20 => tries += 1,
            result => return result,
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Listens at the first address that works. An open IPv6 address also covers IPv4,
/// so the second one is only needed on systems without IPv6.
pub(crate) fn bind(addresses: &[IpAddr], port: u16) -> Result<TcpListener, Error> {
    use socket2::{Domain, Protocol, Socket, Type};
    let open = |address: SocketAddr| -> std::io::Result<TcpListener> {
        let socket = Socket::new(Domain::for_address(address), Type::STREAM, Some(Protocol::TCP))?;
        if address.is_ipv6() {
            socket.set_only_v6(false)?;
        }
        // On Windows this option would let another program take over the port.
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.set_nonblocking(true)?;
        socket.bind(&address.into())?;
        socket.listen(128)?;
        TcpListener::from_std(socket.into())
    };
    let mut problem = String::new();
    for address in addresses {
        match open(SocketAddr::new(*address, port)) {
            Ok(listener) => return Ok(listener),
            Err(error) => problem = bf_core::text::reason(&error),
        }
    }
    Err(Error::Local(format!(
        "Port {port} cannot be used ({problem}). Another program may use it, so choose another port"
    )))
}

/// Counts something per key and counts down again when dropped.
struct Counted<'a, K: std::hash::Hash + Eq + Copy>(&'a Mutex<HashMap<K, usize>>, K);

impl<'a, K: std::hash::Hash + Eq + Copy> Counted<'a, K> {
    fn new(counts: &'a Mutex<HashMap<K, usize>>, key: K, limit: usize, limit_for_all: usize) -> Option<Self> {
        let mut map = counts.lock().unwrap();
        if map.values().sum::<usize>() >= limit_for_all {
            return None;
        }
        let count = map.entry(key).or_default();
        if *count >= limit {
            return None;
        }
        *count += 1;
        drop(map);
        Some(Self(counts, key))
    }
}

impl<K: std::hash::Hash + Eq + Copy> Drop for Counted<'_, K> {
    fn drop(&mut self) {
        let mut map = self.0.lock().unwrap();
        if let Some(count) = map.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                map.remove(&self.1);
            }
        }
    }
}

impl Inner {
    async fn look(self: &Arc<Self>, target: &Target) -> Result<Peer, Error> {
        if target.localsend {
            return localsend::send::register(self, target).await;
        }
        let error = match self.open_control(target).await {
            Ok((control, peer, _)) => {
                control.close().await;
                return Ok(peer);
            }
            Err(error) => error,
        };
        // Somebody typed an address, and it can be that of a phone.
        if target.id.is_none() && matches!(error, Error::Unreachable(_)) {
            let mut other = target.clone();
            other.localsend = true;
            for address in &mut other.addresses {
                if address.port() == bf_core::settings::DEFAULT_PORT {
                    address.set_port(localsend::PORT);
                }
            }
            if let Ok(peer) = localsend::send::register(self, &other).await {
                return Ok(peer);
            }
        }
        Err(error)
    }

    pub(crate) fn id(&self) -> DeviceId {
        self.identity.id
    }

    pub(crate) fn standing(&self, id: DeviceId, name: &str) -> Standing {
        self.devices().standing(id, name)
    }

    fn devices(&self) -> MutexGuard<'_, Devices> {
        let mut devices = self.devices.lock().unwrap();
        // An unreadable file keeps the list from before, so a blocked device stays blocked.
        _ = devices.reload();
        devices
    }

    pub(crate) fn shown_name(&self) -> String {
        self.settings.lock().unwrap().shown_name().to_owned()
    }

    pub(crate) fn emit(&self, event: Event) {
        // Nobody listens while the program ends.
        _ = self.events.send(event);
    }

    pub(crate) fn remember(&self, peer: &Peer) {
        if peer.nameless {
            return;
        }
        // The list is a convenience here, so a full disk must not stop the transfer.
        _ = self.devices().remember(peer.id, &peer.name);
        self.note_place(peer);
    }

    /// How to reach a known device when it does not show up by itself.
    fn note_place(&self, peer: &Peer) {
        if !peer.addresses.is_empty() {
            _ = self.devices().met(peer.id, &peer.addresses, &peer.wake, peer.localsend);
        }
    }

    pub(crate) fn notes(&self) -> &std::path::Path {
        &self.notes
    }

    pub(crate) fn keep(&self, incoming: Arc<Incoming>) {
        self.receiving.lock().unwrap().insert(incoming.transfer(), incoming);
    }

    pub(crate) fn write_history(&self, entry: Entry) {
        _ = self.history.lock().unwrap().add(entry);
    }

    fn trust(&self, id: DeviceId) -> Trust {
        self.devices().get(id).map_or(Trust::Ask, |device| device.trust)
    }

    // Outgoing connections

    pub(crate) async fn dial(&self, address: SocketAddr) -> Result<(Stream, DeviceId), Error> {
        let work = async {
            let socket = TcpStream::connect(address).await.map_err(Error::lost)?;
            socket.set_nodelay(true).map_err(Error::lost)?;
            self.tls.connect(socket).await
        };
        timeout(Duration::from_secs(5), work)
            .await
            .map_err(|_| Error::lost("no answer within 5 seconds"))?
    }

    /// Connects to whichever address answers first and says hello.
    pub(crate) async fn open_control(self: &Arc<Self>, target: &Target) -> Result<(Control, Peer, SocketAddr), Error> {
        let mut attempts = JoinSet::new();
        let addresses: HashSet<SocketAddr> = target.addresses.iter().copied().collect();
        for address in addresses {
            let this = self.clone();
            attempts.spawn(async move { this.dial(address).await.map(|(stream, id)| (stream, id, address)) });
        }
        let mut problem = Error::Unreachable("no address is known".into());
        let (mut stream, id, address) = loop {
            match attempts.join_next().await {
                None => return Err(problem),
                Some(Ok(Ok(found))) => {
                    if target
                        .id
                        .as_ref()
                        .is_none_or(|expected| found.1.to_string().starts_with(expected.as_str()))
                    {
                        break found;
                    }
                    problem = Error::WrongDevice;
                }
                Some(Ok(Err(Error::Lost(why)))) => {
                    if !matches!(problem, Error::WrongDevice) {
                        problem = Error::Unreachable(why);
                    }
                }
                Some(Ok(Err(error))) => problem = error,
                Some(Err(_)) => {}
            }
        };
        if id == self.identity.id {
            return Err(Error::Local("This is your own device".into()));
        }
        stream.write_u8(data::KIND_CONTROL).await.map_err(Error::lost)?;
        let (control, peer) = self.greet(stream, id, address, SMALL).await?;
        Ok((control, peer, address))
    }

    // Both directions

    /// Both sides send `hello` at the same time. `limit` is for the messages after it.
    async fn greet(
        &self,
        stream: Stream,
        id: DeviceId,
        address: SocketAddr,
        limit: usize,
    ) -> Result<(Control, Peer), Error> {
        let mut control = Control::new(stream, limit);
        let (name, anonymous) = {
            let settings = self.settings.lock().unwrap();
            (settings.shown_name().to_owned(), settings.anonymous)
        };
        let picture = self.picture.lock().unwrap().clone().filter(|_| !anonymous);
        let hello = Hello {
            name,
            picture,
            os: std::env::consts::OS.into(),
            app: bf_core::VERSION.into(),
            port: self.port.load(Ordering::Relaxed),
            addresses: own_addresses(),
            wake: if self.trust(id) == Trust::Trusted {
                adapters::hardware()
            } else {
                Vec::new()
            },
        };
        control.send(Message::Hello(hello)).await?;
        let hello = match timeout(FIRST_WORDS, control.receive()).await {
            Ok(Ok(Message::Hello(hello))) => hello,
            Ok(Ok(Message::Error { code, .. })) => return Err(Error::Declined(code)),
            Ok(Ok(_)) => return Err(Error::protocol("a message before hello")),
            Ok(Err(Error::Declined(code))) => {
                _ = control
                    .send(Message::Error {
                        code,
                        message: String::new(),
                    })
                    .await;
                control.close().await;
                return Err(Error::Declined(code));
            }
            Ok(Err(error)) => return Err(error),
            Err(_) => return Err(Error::lost("no hello")),
        };
        let name = hello.shown_name();
        // The port of an incoming connection is not the one where the other device listens.
        let port = match hello.port {
            port @ 1.. if limit == LARGE => port,
            _ => address.port(),
        };
        // An offline device cannot be reached at any port.
        let offline = limit == LARGE && hello.port == 0;
        let mut addresses = vec![SocketAddr::new(address.ip(), port)];
        for ip in hello.addresses.iter().take(MAX_ADDRESSES).filter(|ip| is_useful(ip)) {
            let other = SocketAddr::new(*ip, port);
            if !addresses.contains(&other) {
                addresses.push(other);
            }
        }
        let peer = Peer {
            id,
            guest: false,
            server: None,
            localsend: false,
            nameless: false,
            standing: self.devices().standing(id, &name),
            picture: hello.shown_picture().map(Arc::from),
            name,
            os: bf_core::filename::local_name(&hello.os).chars().take(16).collect(),
            addresses: if offline { Vec::new() } else { addresses },
            wake: adapters::clean(&hello.wake),
            folder: None,
        };
        self.note_place(&peer);
        Ok((control, peer))
    }

    // Incoming connections

    async fn listen(self: Arc<Self>, listener: TcpListener, stop: CancellationToken) {
        let unfinished = Arc::new(Semaphore::new(MAX_UNFINISHED_CONNECTIONS));
        let mut connections = JoinSet::new();
        loop {
            let accepted = tokio::select! {
                () = stop.cancelled() => break,
                Some(_) = connections.join_next() => continue,
                accepted = listener.accept() => accepted,
            };
            let Ok((socket, address)) = accepted else {
                // Too many open files, for example. Wait instead of spinning.
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            // Too many strangers at the door: the newest one has to come back later.
            let Ok(permit) = unfinished.clone().try_acquire_owned() else {
                continue;
            };
            let this = self.clone();
            connections.spawn(async move {
                let start = async {
                    socket.set_nodelay(true).map_err(Error::lost)?;
                    let (mut stream, id) = this.tls.accept(socket).await?;
                    let kind = stream.read_u8().await.map_err(Error::lost)?;
                    let mut head = [0; 48];
                    if kind == data::KIND_DATA {
                        stream.read_exact(&mut head).await.map_err(Error::lost)?;
                    }
                    Ok::<_, Error>((stream, id, kind, head))
                };
                let Ok(Ok((stream, id, kind, head))) = timeout(FIRST_WORDS, start).await else {
                    return;
                };
                drop(permit);
                let limit = match kind {
                    data::KIND_DATA => MAX_DATA_PER_DEVICE,
                    data::KIND_SPEED => MAX_CHECKS_PER_DEVICE,
                    _ => MAX_CONTROLS_PER_DEVICE,
                };
                let Some(_counted) = Counted::new(&this.connections, (id, kind), limit, 1024) else {
                    return;
                };
                // Errors here belong to the sender. What matters to the person arrives as an event.
                _ = match kind {
                    data::KIND_CONTROL => this.serve_control(stream, id, address).await,
                    data::KIND_DATA => this.serve_data(stream, id, &head).await,
                    data::KIND_SPEED => this.serve_check(stream, id).await,
                    _ => Ok(()),
                };
            });
        }
    }

    /// Strangers cannot use this to keep the network busy.
    async fn serve_check(&self, stream: Stream, id: DeviceId) -> Result<(), Error> {
        let known = self
            .devices()
            .get(id)
            .is_some_and(|device| device.trust != Trust::Blocked);
        if !known {
            return Err(Error::Declined(Reason::Declined));
        }
        timeout(Duration::from_secs(15), check::serve(stream))
            .await
            .map_err(Error::lost)?
            .map_err(Error::lost)
    }

    async fn serve_data(&self, stream: Stream, id: DeviceId, head: &[u8; 48]) -> Result<(), Error> {
        let (transfer, token) = head.split_at(16);
        let transfer = Hex(transfer.try_into().expect("16 bytes"));
        let token = Hex(token.try_into().expect("32 bytes"));
        let incoming = self.receiving.lock().unwrap().get(&transfer).cloned();
        match incoming.filter(|incoming| incoming.peer == id) {
            Some(incoming) => incoming.serve_data(stream, token).await,
            None => Err(Error::protocol("an unknown transfer")),
        }
    }

    async fn serve_control(self: &Arc<Self>, stream: Stream, id: DeviceId, address: SocketAddr) -> Result<(), Error> {
        let address = SocketAddr::new(address.ip().to_canonical(), address.port());
        let (mut control, peer) = self.greet(stream, id, address, LARGE).await?;
        let result = match control.receive().await {
            Ok(Message::Offer(offer)) => self.serve_offer(&mut control, peer, offer).await,
            Ok(Message::Text { body }) => {
                let answer = if peer.standing.trust == Trust::Blocked {
                    Message::Decline {
                        reason: Reason::Declined,
                    }
                } else if body.len() > MAX_TEXT {
                    Message::Decline {
                        reason: Reason::Invalid,
                    }
                } else if !self.may_send_text(peer.id) {
                    Message::Decline { reason: Reason::Busy }
                } else {
                    self.emit(Event::Text { peer, body });
                    Message::Complete { failed: Vec::new() }
                };
                control.send(answer).await
            }
            // Somebody only wanted to know the name.
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(Error::Declined(code)) = &result {
            _ = control
                .send(Message::Error {
                    code: *code,
                    message: String::new(),
                })
                .await;
        }
        control.close().await;
        result
    }

    /// Nobody can bury the owner in texts.
    pub(crate) fn may_send_text(&self, id: DeviceId) -> bool {
        let mut texts = self.texts.lock().unwrap();
        texts.retain(|(_, time)| time.elapsed() < Duration::from_secs(60));
        let same = texts.iter().filter(|(other, _)| *other == id).count();
        let fine = same < MAX_TEXTS_PER_DEVICE && texts.len() < MAX_TEXTS;
        if fine {
            texts.push((id, Instant::now()));
        }
        fine
    }

    async fn serve_offer(self: &Arc<Self>, control: &mut Control, peer: Peer, offer: Offer) -> Result<(), Error> {
        control.allow(SMALL);
        let transfer = offer.transfer;
        if peer.standing.trust == Trust::Blocked {
            return control
                .send(Message::Decline {
                    reason: Reason::Declined,
                })
                .await;
        }
        if self.refused.lock().unwrap().remove(&transfer) {
            return control.send(Message::Cancel).await;
        }
        let incoming = match self.find(&peer, &offer).await {
            Some(incoming) => incoming,
            None => {
                let left = async {
                    match control.receive().await {
                        Ok(_) => Error::Cancelled { by_other: true },
                        Err(error) => error,
                    }
                };
                match self.ask(&peer, offer, left).await? {
                    Ok(incoming) => incoming,
                    Err(reason) => return control.send(Message::Decline { reason }).await,
                }
            }
        };
        // The newest connection wins, see `Incoming::new_session`.
        let (token, end) = incoming.new_session();
        let accept = Accept {
            token,
            files: incoming.accepted().to_vec(),
            have: incoming.have(),
        };
        control.send(Message::Accept(accept)).await?;
        self.emit(Event::Started {
            transfer,
            peer,
            total: incoming.total,
            files: incoming.shown_files(),
            current: incoming.current.clone(),
            received: incoming.received.subscribe(),
            cancel: incoming.cancel.clone(),
        });
        let result = tokio::select! {
            result = self.receive(control, &incoming, &end) => result,
            () = end.cancelled() => Ok(()),
        };
        // Data connections of this session have nothing left to do.
        end.cancel();
        result
    }

    /// An accepted transfer that was interrupted. The offer must be exactly the same.
    async fn find(self: &Arc<Self>, peer: &Peer, offer: &Offer) -> Option<Arc<Incoming>> {
        let same = |incoming: &Incoming| incoming.peer == peer.id && incoming.offer == *offer;
        if let Some(incoming) = self.receiving.lock().unwrap().get(&offer.transfer) {
            return same(incoming).then(|| incoming.clone());
        }
        let (this, transfer) = (self.clone(), offer.transfer);
        let restored = tokio::task::spawn_blocking(move || {
            let plans = journal::plans(&this.notes);
            let plan = plans
                .into_iter()
                .find(|plan| plan.offer.as_ref().is_some_and(|o| o.transfer == transfer))?;
            Incoming::restore(plan, &this.notes)
        });
        let incoming = Arc::new(restored.await.ok()??);
        if !same(&incoming) {
            return None;
        }
        Some(
            self.receiving
                .lock()
                .unwrap()
                .entry(transfer)
                .or_insert(incoming)
                .clone(),
        )
    }

    /// Asks the person, or decides alone for trusted devices. `left` ends when the other side is gone.
    pub(crate) async fn ask(
        self: &Arc<Self>,
        peer: &Peer,
        offer: Offer,
        left: impl Future<Output = Error>,
    ) -> Result<Result<Arc<Incoming>, Reason>, Error> {
        let transfer = offer.transfer;
        let paths = match incoming::check_offer(&offer) {
            Ok(paths) => paths,
            Err(reason) => return Ok(Err(reason)),
        };
        // Another device cannot take over a running transfer by guessing its ID.
        if self.receiving.lock().unwrap().contains_key(&transfer) {
            return Ok(Err(Reason::Invalid));
        }
        let counted = Counted::new(&self.offers, peer.id, MAX_OFFERS_PER_DEVICE, MAX_OFFERS);
        // Files that somebody here has asked for wait for no answer, so they cannot fill the screen.
        if counted.is_none() && peer.folder.is_none() {
            return Ok(Err(Reason::Busy));
        }
        let mut place = {
            let settings = self.settings.lock().unwrap();
            let own = self.devices().get(peer.id).and_then(|device| device.folder.clone());
            let own = peer.folder.clone().or(own);
            let folder = settings.folder_now();
            let mut kinds = BTreeMap::new();
            // Everything from a device with its own folder goes there.
            if own.is_none() {
                if settings.sort == Sort::Type {
                    let sorted = Kind::SORTED.into_iter().chain([Kind::Other]);
                    kinds = sorted.map(|kind| (kind, folder.join(kind.folder()))).collect();
                }
                kinds.extend(settings.kind_folders.clone());
            }
            Place {
                folder: own.unwrap_or(folder),
                kinds,
                replace: settings.existing == Existing::Replace,
            }
        };
        let answer = if peer.standing.trust == Trust::Trusted {
            Answer::Accept {
                files: None,
                folder: None,
                replace: place.replace,
            }
        } else {
            let files = (0..)
                .zip(&offer.files)
                .zip(&paths)
                .map(|((id, file), path)| OfferedFile::new(id, file, path));
            let (answer, decision) = oneshot::channel();
            self.emit(Event::Offer(Offered {
                transfer,
                peer: peer.clone(),
                files: files.collect(),
                total: offer.files.iter().map(crate::message::File::expected).sum(),
                free: existing(&place.folder).and_then(platform::free_space),
                taken: place.taken(&paths),
                elsewhere: place.elsewhere(&paths),
                folder: place.folder.clone(),
                answer,
                paths,
            }));
            let decision = tokio::select! {
                decision = decision => Ok(decision.unwrap_or(Answer::Decline)),
                () = self.patience() => Err(Ok(Reason::Expired)),
                error = left => Err(Err(error)),
            };
            match decision {
                Ok(answer) => answer,
                Err(gone) => {
                    self.emit(Event::OfferGone { transfer });
                    return gone.map(Err);
                }
            }
        };
        let Answer::Accept { files, folder, replace } = answer else {
            return Ok(Err(Reason::Declined));
        };
        place.replace = replace;
        if let Some(folder) = folder.filter(|folder| *folder != place.folder) {
            (place.folder, place.kinds) = (folder, BTreeMap::new());
        }
        let everything = || (0..offer.files.len() as u32).collect();
        let accepted = incoming::choose(files.unwrap_or_else(everything), offer.files.len());
        let needed: u64 = incoming::ids(&accepted, offer.files.len())
            .map(|id| offer.files[id as usize].expected())
            .sum();
        if existing(&place.folder)
            .and_then(platform::free_space)
            .is_some_and(|free| free < needed)
        {
            let reason = format!("There is not enough free space in {}", place.folder.display());
            let peer = peer.clone();
            self.emit(Event::NotStarted { transfer, peer, reason });
            return Ok(Err(Reason::NoSpace));
        }
        self.remember(peer);
        let (id, name, notes) = (peer.id, peer.name.clone(), self.notes.clone());
        let created = tokio::task::spawn_blocking(move || Incoming::create(id, name, offer, accepted, place, &notes));
        match created.await {
            Ok(Ok(incoming)) => {
                let incoming = Arc::new(incoming);
                self.receiving.lock().unwrap().insert(transfer, incoming.clone());
                Ok(Ok(incoming))
            }
            Ok(Err(error)) => {
                self.emit(Event::NotStarted {
                    transfer,
                    peer: peer.clone(),
                    reason: error.to_string(),
                });
                Ok(Err(Reason::Failed))
            }
            Err(_) => Ok(Err(Reason::Failed)),
        }
    }

    /// Ends when nobody will answer any more.
    async fn patience(&self) {
        const STEP: Duration = Duration::from_secs(1);
        let (mut left, mut quiet) = (self.answer_for, QUIET_TIME);
        while !left.is_zero() {
            tokio::time::sleep(STEP).await;
            let counts = if self.quiet.load(Ordering::Relaxed) && !quiet.is_zero() {
                &mut quiet
            } else {
                &mut left
            };
            *counts = counts.saturating_sub(STEP);
        }
    }

    /// Follows an accepted transfer on the control connection.
    async fn receive(
        self: &Arc<Self>,
        control: &mut Control,
        incoming: &Arc<Incoming>,
        end: &CancellationToken,
    ) -> Result<(), Error> {
        let mut progress = incoming.received.subscribe();
        // After a break the sender wants to know at once how much is there.
        progress.mark_changed();
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                message = control.receive() => match message {
                    Ok(Message::Finish) => match incoming.result() {
                        None => control.send(Message::Missing { have: incoming.have() }).await?,
                        Some(failed) => {
                            let bytes = *progress.borrow_and_update();
                            self.finished(incoming, &failed, bytes);
                            control.send(Message::Progress { bytes }).await?;
                            return control.send(Message::Complete { failed }).await;
                        }
                    },
                    Ok(Message::Skip { file, reason }) => {
                        incoming.fail(file, &bf_core::filename::local_name(&reason));
                    }
                    Ok(Message::Cancel) => {
                        self.gave_up(incoming, &Error::Cancelled { by_other: true }).await;
                        return Ok(());
                    }
                    Ok(_) => {
                        let error = Error::protocol("a message at the wrong time");
                        self.gave_up(incoming, &error).await;
                        return Err(error);
                    }
                    Err(error) => {
                        end.cancel();
                        incoming.flush_notes();
                        self.emit(Event::Paused { transfer: incoming.transfer() });
                        self.forget_later(incoming);
                        return Err(error);
                    }
                },
                _ = tick.tick() => {
                    if progress.has_changed().unwrap_or(false) {
                        incoming.flush_notes();
                        let bytes = *progress.borrow_and_update();
                        control.send(Message::Progress { bytes }).await?;
                    }
                }
                () = incoming.cancel.cancelled() => {
                    control.send(Message::Cancel).await?;
                    self.gave_up(incoming, &Error::Cancelled { by_other: false }).await;
                    return Ok(());
                }
                () = incoming.broke.cancelled() => {
                    let error = incoming.broken.get().expect("set before");
                    let message = Message::Error { code: Reason::NoSpace, message: "The disk there is full".into() };
                    _ = control.send(message).await;
                    self.gave_up(incoming, error).await;
                    return Ok(());
                }
            }
        }
    }

    pub(crate) fn finished(&self, incoming: &Incoming, failed: &[crate::message::Failure], bytes: u64) {
        self.receiving.lock().unwrap().remove(&incoming.transfer());
        let failed: Vec<_> = failed
            .iter()
            .map(|f| (incoming.offer.files[f.file as usize].path.clone(), f.reason.clone()))
            .map(|(path, reason)| {
                (
                    bf_core::filename::SafePath::parse(&path).map_or(path, |p| p.parts().join("/")),
                    reason,
                )
            })
            .collect();
        let files = incoming.accepted_files().count() - failed.len();
        let problem = (!failed.is_empty()).then(|| format!("{} did not arrive", bf_core::text::files(failed.len())));
        self.record(incoming, bytes, problem);
        incoming.close();
        self.emit(Event::Received(Received {
            transfer: incoming.transfer(),
            peer_name: incoming.peer_name.clone(),
            files,
            bytes,
            folder: incoming.folder.clone(),
            saved: incoming.saved(),
            failed,
        }));
    }

    pub(crate) async fn gave_up(&self, incoming: &Arc<Incoming>, error: &Error) {
        // Several tasks can notice the same end.
        if self.receiving.lock().unwrap().remove(&incoming.transfer()).is_none() {
            return;
        }
        let bytes = *incoming.received.borrow();
        self.record(incoming, bytes, Some(error.to_string()));
        let cleaned = incoming.clone();
        _ = tokio::task::spawn_blocking(move || cleaned.discard()).await;
        self.emit(Event::Failed {
            transfer: incoming.transfer(),
            reason: error.to_string(),
        });
    }

    fn record(&self, incoming: &Incoming, bytes: u64, problem: Option<String>) {
        let names = incoming
            .accepted_files()
            .take(bf_core::history::MAX_NAMES)
            .map(|file| file.path.clone());
        self.write_history(Entry {
            time: bf_core::now_ms(),
            direction: Direction::Received,
            device: incoming.peer.to_string(),
            device_name: incoming.peer_name.clone(),
            names: names.collect(),
            files: incoming.accepted_files().count(),
            bytes,
            sources: Vec::new(),
            zip: false,
            folder: Some(incoming.saved()),
            link: None,
            problem,
        });
    }

    /// Deletes unfinished data if the sender does not come back within a day, or as soon as the person here cancels.
    fn forget_later(self: &Arc<Self>, incoming: &Arc<Incoming>) {
        let cancel = incoming.cancel.clone();
        let (this, incoming) = (Arc::downgrade(self), Arc::downgrade(incoming));
        tokio::spawn(async move {
            let Some(before) = incoming.upgrade().map(|incoming| *incoming.received.borrow()) else {
                return;
            };
            let cancelled = tokio::select! {
                () = tokio::time::sleep(KEEP_UNFINISHED) => false,
                () = cancel.cancelled() => true,
            };
            let (Some(this), Some(incoming)) = (this.upgrade(), incoming.upgrade()) else {
                return;
            };
            if cancelled {
                // While the sender is connected, that session takes care of it.
                if !incoming.is_connected() {
                    this.refused.lock().unwrap().insert(incoming.transfer());
                    this.gave_up(&incoming, &Error::Cancelled { by_other: false }).await;
                }
                return;
            }
            if *incoming.received.borrow() == before {
                this.gave_up(&incoming, &Error::lost("the sender did not come back"))
                    .await;
            }
        });
    }

    fn remove_old_notes(&self) {
        let oldest = bf_core::now_ms() - KEEP_UNFINISHED.as_millis() as i64;
        // A large transfer can take longer than that, so the last sign of life counts.
        let last = |plan: &journal::Plan| {
            let transfer = plan.offer.as_ref().map(|offer| offer.transfer);
            let touched = transfer.map_or(0, |transfer| journal::Journal::new(&self.notes, transfer).touched());
            plan.created.max(touched)
        };
        for plan in journal::plans(&self.notes)
            .into_iter()
            .filter(|plan| last(plan) < oldest)
        {
            if let Some(incoming) = Incoming::restore(plan, &self.notes) {
                incoming.discard();
            }
        }
    }
}

/// The folder, or the closest one above it that exists already.
fn existing(folder: &std::path::Path) -> Option<&std::path::Path> {
    folder.ancestors().find(|folder| folder.is_dir())
}

fn is_useful(ip: &IpAddr) -> bool {
    let link_local = matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local());
    !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || link_local)
}

/// Addresses of this device on its networks.
fn own_addresses() -> Vec<IpAddr> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    let mut addresses: Vec<IpAddr> = interfaces.iter().map(|i| i.ip()).filter(is_useful).collect();
    addresses.sort_unstable();
    addresses.dedup();
    addresses.truncate(MAX_ADDRESSES);
    addresses
}
