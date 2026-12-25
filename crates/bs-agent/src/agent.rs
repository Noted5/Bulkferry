//! One task owns everything and handles one thing after the other.

use crate::server::{self, Window};
use crate::transfers::{Job, Running, Source, file};
use crate::{Buttons, Host, Note};
use bs_core::devices::{DeviceId, Trust};
use bs_core::settings::{self, Existing, Happening, Settings};
use bs_core::sources::{self, Selection};
use bs_core::text::files;
use bs_ipc::{Command, Known, MAX_SHOWN, Offer, Person, Place, Push, Reply, Show, Stage, State, Text};
use bs_lan::discovery::{Change, Discovery};
use bs_lan::{Answer, Config, Error, Event, Listen, Node, Offered, OfferedFile, Peer, Report, Target, What};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// How often the numbers of running transfers change. Nothing ticks while there are none.
const TICK: Duration = Duration::from_millis(250);
/// Finished transfers and texts that stay in the list.
const KEEP_FINISHED: usize = 10;
const KEEP_TEXTS: usize = 20;
/// The window closed before it showed something. It is started again this often.
const TRIES: u8 = 2;
/// A window that has not connected after this time does not come any more.
const START_TIME: Duration = Duration::from_secs(8);
const MAX_NAME: usize = 64;

pub struct Options {
    pub data_dir: PathBuf,
    /// Where to listen while online.
    pub listen: Listen,
    /// Find other devices, and be found.
    pub discovery: bool,
}

#[derive(Debug)]
pub enum Problem {
    /// Another agent of this user is there already.
    AlreadyRunning,
    Other(String),
}

pub(crate) enum Input {
    Do(Command, oneshot::Sender<Reply>),
    Watch(u64, Window),
    Gone(u64),
    Nearby(Change),
    /// A device answered with its name.
    Met(Peer),
    /// The answer to [`Command::Find`].
    Asked(Result<Peer, String>, oneshot::Sender<Reply>),
    Collected(String, Selection),
    Sent(String, Result<Report, Error>),
}

/// Talks to the running agent from inside the same program.
#[derive(Clone)]
pub struct Handle(mpsc::UnboundedSender<Input>);

impl Handle {
    pub fn send(&self, command: Command) {
        _ = self.0.send(Input::Do(command, oneshot::channel().0));
    }
}

struct Near {
    person: Person,
    target: Target,
}

struct Agent<H> {
    host: H,
    data_dir: PathBuf,
    options: Options,
    node: Node,
    discovery: Option<Discovery>,
    settings: Settings,
    problem: Option<String>,
    windows: HashMap<u64, Window>,
    /// What the window still has to show, and how often it may be started for it.
    pending: Option<(Show, Place, u8)>,
    /// When the window program was started, until it connects.
    started: Option<Instant>,
    viewing: Option<String>,
    nearby: BTreeMap<String, Near>,
    /// Ends the search for devices.
    search: Option<oneshot::Sender<()>>,
    offers: Vec<(Offer, Offered)>,
    transfers: Vec<Running>,
    texts: Vec<Text>,
    /// Counts sent transfers and texts, for their IDs.
    count: u64,
    last: State,
    inputs: mpsc::UnboundedSender<Input>,
    /// Accepts windows and commands.
    server: tokio::task::AbortHandle,
}

/// Starts the agent. It runs until [`Command::Quit`].
pub async fn start(options: Options, host: impl Host) -> Result<Handle, Problem> {
    let other = |error: String| Problem::Other(error);
    let listener = bs_ipc::listener(&options.data_dir)
        .and_then(|listener| listener.create_tokio())
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied => Problem::AlreadyRunning,
            _ => Problem::Other(error.to_string()),
        })?;
    let settings = settings::load(&options.data_dir).map_err(|error| other(error.to_string()))?;
    let mut config = Config::new(options.data_dir.clone(), settings.clone());
    config.listen = Listen::Off;
    let (node, events) = Node::start(config).await.map_err(|error| other(error.to_string()))?;
    let (inputs, receiver) = mpsc::unbounded_channel();
    let server = tokio::spawn(server::listen(listener, inputs.clone()));
    // Pictures of other people are only needed while the window shows them.
    _ = std::fs::remove_dir_all(options.data_dir.join("pictures"));
    let mut agent = Agent {
        host,
        data_dir: options.data_dir.clone(),
        options,
        node,
        discovery: None,
        settings,
        problem: None,
        windows: HashMap::new(),
        pending: None,
        started: None,
        viewing: None,
        nearby: BTreeMap::new(),
        search: None,
        offers: Vec::new(),
        transfers: Vec::new(),
        texts: Vec::new(),
        count: 0,
        last: State::default(),
        inputs: inputs.clone(),
        server: server.abort_handle(),
    };
    agent.load_picture();
    agent.go().await;
    tokio::spawn(agent.run(receiver, events));
    Ok(Handle(inputs))
}

impl<H: Host> Agent<H> {
    async fn run(mut self, mut inputs: mpsc::UnboundedReceiver<Input>, mut events: mpsc::UnboundedReceiver<Event>) {
        loop {
            self.publish();
            let running = self.transfers.iter().any(|transfer| !transfer.shown.stage.is_over());
            tokio::select! {
                Some(input) = inputs.recv() => {
                    if !self.input(input).await {
                        break;
                    }
                }
                Some(event) = events.recv() => self.event(event),
                () = tokio::time::sleep(TICK), if running => {}
            }
        }
        self.server.abort();
        for transfer in &self.transfers {
            transfer.cancel.iter().for_each(|cancel| cancel.cancel());
        }
        // The other sides should hear about it.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let Self {
            mut host,
            node,
            discovery,
            ..
        } = self;
        drop((node, discovery));
        host.quit();
    }

    /// Returns `false` when it is time to stop.
    async fn input(&mut self, input: Input) -> bool {
        match input {
            Input::Do(Command::Quit, reply) => {
                _ = reply.send(Reply::default());
                return false;
            }
            // This can take a while, and everything else has to go on.
            Input::Do(Command::Find(address), reply) => {
                let inputs = self.inputs.clone();
                let node = self.node.finder();
                tokio::spawn(async move {
                    let look = async { node(Target::from_address(&address).await?).await };
                    let result = match tokio::time::timeout(Duration::from_secs(8), look).await {
                        Ok(result) => result.map_err(text),
                        Err(_) => Err("Nobody answers at this address".into()),
                    };
                    _ = inputs.send(Input::Asked(result, reply));
                });
            }
            Input::Asked(result, reply) => {
                let result = result.map(|peer| Some(self.met(&peer)));
                _ = reply.send(answer(result));
            }
            Input::Do(command, reply) => {
                let result = self.act(command).await;
                _ = reply.send(answer(result));
            }
            Input::Watch(id, window) => {
                // The first news must be there before the window hears what to show.
                self.last = self.state();
                send_state(&window, &self.last);
                let (show, place, _) = self.pending.clone().unwrap_or((Show::Home, Place::Centre, 0));
                _ = window.push.send(Push::Show(show, place));
                self.windows.insert(id, window);
                self.started = None;
                self.look_around();
            }
            Input::Gone(id) => {
                self.windows.remove(&id);
                if self.windows.is_empty() {
                    self.viewing = None;
                    self.look_around();
                    if let Some((show, place, tries @ 1..)) = self.pending.take() {
                        self.pending = Some((show, place, tries - 1));
                        self.start_window(place);
                    }
                }
            }
            Input::Nearby(change) => self.near(change),
            Input::Met(peer) => _ = self.met(&peer),
            Input::Collected(id, selection) => self.collected(&id, selection),
            Input::Sent(id, result) => self.sent(&id, result),
        }
        true
    }

    async fn act(&mut self, command: Command) -> Result<Option<String>, String> {
        match command {
            Command::Open(show, place) => self.open(show, place),
            Command::Shown => self.pending = None,
            Command::Viewing(id) => {
                if let Some(id) = &id {
                    self.host.withdraw(id);
                }
                self.viewing = id;
            }
            Command::Send { to, paths, zip } => return self.send(&to, paths, zip).map(Some),
            Command::Accept { offer, files, replace } => {
                let (shown, offered) = self.take_offer(&offer)?;
                let standard = self.settings.existing == Existing::Replace;
                _ = offered.answer.send(Answer::Accept {
                    files,
                    folder: Some(shown.folder),
                    replace: replace.unwrap_or(standard),
                });
            }
            Command::Decline(offer) => _ = self.take_offer(&offer)?.1.answer.send(Answer::Decline),
            Command::Folder { offer, folder } => {
                let (shown, offered) = self
                    .offers
                    .iter_mut()
                    .find(|(shown, _)| shown.id == offer)
                    .ok_or("This offer is gone")?;
                offered.choose_folder(folder);
                (shown.folder, shown.free, shown.taken) = (offered.folder.clone(), offered.free, offered.taken);
            }
            Command::Cancel(id) => {
                let transfer = self.transfer(&id)?;
                match &transfer.cancel {
                    Some(cancel) => cancel.cancel(),
                    // Still looking at the files.
                    None => transfer.end(Stage::Cancelled),
                }
            }
            Command::Retry(id) => {
                let job = self.transfer(&id)?.job.clone().ok_or("Ask the sender to send again")?;
                self.host.withdraw(&id);
                if self.transfer(&id)?.shown.stage.is_over() {
                    let shown = &mut self.transfer(&id)?.shown;
                    (shown.stage, shown.bytes) = (Stage::Connecting, 0);
                    shown.failed.clear();
                    self.collect(id, job.paths);
                }
            }
            Command::Dismiss(id) => {
                self.host.withdraw(&id);
                self.texts.retain(|text| text.id != id);
                self.transfers
                    .retain(|transfer| transfer.shown.id != id || !transfer.shown.stage.is_over());
            }
            Command::Reveal(id) => {
                let path = self
                    .transfer(&id)?
                    .saved
                    .clone()
                    .ok_or("These files were sent, not received")?;
                // The person may have moved the files. The folder is the next best thing.
                let there = path.ancestors().find(|path| path.exists());
                self.host.reveal(there.ok_or("This folder is gone")?)?;
                self.host.withdraw(&id);
            }
            Command::Save(settings) => self.save(*settings).await?,
            Command::Online(online) => {
                let settings = Settings {
                    online,
                    ..self.settings.clone()
                };
                self.save(settings).await?;
            }
            Command::Picture => self.load_picture(),
            Command::Trust { device, trust } => {
                self.known(&device, |devices, id| devices.set_trust(id, trust))?;
            }
            Command::Rename { device, name } => {
                self.known(&device, |devices, id| devices.rename(id, &name))?;
            }
            Command::Forget(device) => self.known(&device, |devices, id| devices.forget(id))?,
            Command::Play(what) => self.host.play(what, self.settings.volume),
            Command::Autostart(on) => self.host.set_autostart(on)?,
            Command::Menu(on) => self.host.set_menu(on)?,
            // Handled before.
            Command::Quit | Command::Find(_) => {}
        }
        Ok(None)
    }

    fn open(&mut self, show: Show, place: Place) {
        if self.windows.is_empty() {
            self.pending = Some((show, place, TRIES));
            // Several clicks in a row still open only one window.
            if self.started.is_none_or(|at| at.elapsed() > START_TIME) {
                self.start_window(place);
            }
            return;
        }
        for window in self.windows.values() {
            if place != Place::Quiet {
                self.host.hand_over(window.process);
            }
            _ = window.push.send(Push::Show(show.clone(), place));
        }
    }

    fn start_window(&mut self, place: Place) {
        self.started = Some(Instant::now());
        if let Err(problem) = self.host.open_window(place != Place::Quiet) {
            (self.pending, self.started) = (None, None);
            self.host.notify(Note {
                id: "window".into(),
                title: "The BulkShare window does not open".into(),
                body: problem,
                buttons: Buttons::None,
            });
        }
    }

    /// Listens and announces, or stops both, as the settings say.
    async fn go(&mut self) {
        let online = self.settings.online && self.settings.welcomed;
        let listen = if online { self.options.listen } else { Listen::Off };
        self.problem = self.node.listen(listen).await.err().map(text);
        if online && self.problem.is_none() {
            let port = self.node.port();
            if let Some(discovery) = self.discovery() {
                self.problem = discovery.announce(port).err().map(text);
            }
        } else if let Some(discovery) = &self.discovery {
            discovery.silence();
        }
    }

    /// Before the first screen was seen, nothing may touch the network: Windows would ask about its firewall.
    fn discovery(&mut self) -> Option<&Discovery> {
        if !self.options.discovery || !self.settings.welcomed {
            return None;
        }
        if self.discovery.is_none() {
            match Discovery::new(self.node.id()) {
                Ok(discovery) => self.discovery = Some(discovery),
                Err(error) => self.problem = Some(text(error)),
            }
        }
        self.discovery.as_ref()
    }

    /// Searches for devices, but only while a window can show them.
    fn look_around(&mut self) {
        if self.windows.is_empty() {
            self.search = None;
            return;
        }
        if self.search.is_some() {
            return;
        }
        let Some(discovery) = self.discovery() else { return };
        let search = match discovery.search() {
            Ok(search) => search,
            Err(error) => return self.problem = Some(text(error)),
        };
        let (stop, mut stopped) = oneshot::channel();
        let inputs = self.inputs.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut stopped => return,
                    change = search.next() => match change {
                        Some(change) => _ = inputs.send(Input::Nearby(change)),
                        None => return,
                    }
                }
            }
        });
        self.search = Some(stop);
    }

    fn near(&mut self, change: Change) {
        match change {
            Change::Found { target, .. } => {
                // A device that just woke up can need a moment.
                let (look, inputs) = (self.node.finder(), self.inputs.clone());
                tokio::spawn(async move {
                    for wait in [0, 1, 3] {
                        tokio::time::sleep(Duration::from_secs(wait)).await;
                        if let Ok(peer) = look(target.clone()).await {
                            _ = inputs.send(Input::Met(peer));
                            return;
                        }
                    }
                });
            }
            Change::Lost { id } => _ = self.nearby.remove(&id),
        }
    }

    fn met(&mut self, peer: &Peer) -> String {
        let person = self.person(peer);
        let id = person.id.clone();
        if peer.standing.trust == Trust::Blocked {
            self.nearby.remove(&id);
        } else {
            self.nearby.insert(
                id.clone(),
                Near {
                    person,
                    target: peer.target(),
                },
            );
        }
        id
    }

    fn person(&self, peer: &Peer) -> Person {
        let own_name = self.node.devices(|devices| {
            let device = devices.iter().find(|(id, _)| *id == peer.id);
            device.and_then(|(_, device)| device.own_name.clone())
        });
        Person {
            id: peer.id.short(),
            name: own_name.unwrap_or_else(|| peer.name.clone()),
            os: peer.os.clone(),
            known: peer.standing.known,
            trusted: peer.standing.trust == Trust::Trusted,
            name_taken: peer.standing.name_taken,
            picture: peer.picture.as_deref().and_then(|picture| self.keep_picture(picture)),
        }
    }

    /// The window loads pictures from files. The name comes from the content, so a new picture gets a new file.
    fn keep_picture(&self, picture: &[u8]) -> Option<PathBuf> {
        let kind = if picture.starts_with(b"\x89PNG") { "png" } else { "jpg" };
        let folder = self.data_dir.join("pictures");
        let path = folder.join(format!("{}.{kind}", &blake3::hash(picture).to_hex()[..16]));
        if !path.exists() {
            std::fs::create_dir_all(&folder).ok()?;
            // Somebody could change their picture all the time to fill the disk.
            if std::fs::read_dir(&folder).ok()?.count() >= 200 {
                return None;
            }
            std::fs::write(&path, picture).ok()?;
        }
        Some(path)
    }

    fn load_picture(&mut self) {
        let picture = std::fs::read(self.data_dir.join("picture.jpg")).ok();
        self.node.set_picture(picture.as_deref());
    }

    async fn save(&mut self, mut new: Settings) -> Result<(), String> {
        new.name = new.name.trim().chars().take(MAX_NAME).collect();
        new.volume = new.volume.min(100);
        if new.name.is_empty() {
            return Err("Enter a name, or use BulkShare anonymously".into());
        }
        settings::save(&self.data_dir, &new).map_err(|error| format!("The settings cannot be saved ({error})"))?;
        let old = std::mem::replace(&mut self.settings, new.clone());
        let network = |settings: &Settings| (settings.online, settings.welcomed, settings.port);
        let changed = network(&old) != network(&new);
        self.node.set_settings(new);
        if changed {
            self.go().await;
            self.look_around();
        }
        Ok(())
    }

    /// Finds a known device by its short ID and changes it.
    fn known(
        &mut self,
        short: &str,
        change: impl FnOnce(&mut bs_core::devices::Devices, DeviceId) -> std::io::Result<bool>,
    ) -> Result<(), String> {
        let found = self.node.devices(|devices| {
            let id = devices.iter().map(|(id, _)| id).find(|id| id.short() == short);
            id.map(|id| change(devices, id))
        });
        match found {
            Some(Ok(true)) => {}
            Some(Err(error)) => return Err(error.to_string()),
            _ => return Err("This device is not in the list any more".into()),
        }
        // Names and marks in the list come from the change that was just made.
        let devices = self.node.devices(|devices| {
            devices
                .iter()
                .map(|(id, device)| (id.short(), device.clone()))
                .collect::<HashMap<_, _>>()
        });
        for near in self.nearby.values_mut() {
            let device = devices.get(&near.person.id);
            near.person.known = device.is_some();
            near.person.trusted = device.is_some_and(|device| device.trust == Trust::Trusted);
            if let Some(device) = device {
                near.person.name = device.shown_name().to_owned();
            }
        }
        let blocked = |id: &str| devices.get(id).is_some_and(|device| device.trust == Trust::Blocked);
        self.nearby.retain(|id, _| !blocked(id));
        Ok(())
    }

    fn transfer(&mut self, id: &str) -> Result<&mut Running, String> {
        let found = self.transfers.iter_mut().find(|transfer| transfer.shown.id == id);
        found.ok_or_else(|| "This transfer is not in the list any more".into())
    }

    fn take_offer(&mut self, id: &str) -> Result<(Offer, Offered), String> {
        let at = self.offers.iter().position(|(offer, _)| offer.id == id);
        self.host.withdraw(id);
        Ok(self.offers.remove(at.ok_or("This offer is gone")?))
    }

    fn send(&mut self, to: &str, paths: Vec<PathBuf>, zip: bool) -> Result<String, String> {
        let near = self.nearby.get(to).ok_or("This device is not there any more")?;
        if paths.is_empty() {
            return Err("Choose files first".into());
        }
        self.count += 1;
        let id = format!("sent-{}", self.count);
        let mut transfer = Running::new(id.clone(), false, near.person.clone());
        transfer.job = Some(Job {
            target: near.target.clone(),
            paths: paths.clone(),
            zip,
        });
        self.add(transfer);
        self.collect(id.clone(), paths);
        Ok(id)
    }

    /// Lists the files on another thread, because a large folder takes a while.
    fn collect(&self, id: String, paths: Vec<PathBuf>) {
        let inputs = self.inputs.clone();
        tokio::task::spawn_blocking(move || {
            _ = inputs.send(Input::Collected(id, sources::collect(&paths)));
        });
    }

    fn collected(&mut self, id: &str, selection: Selection) {
        let total = selection.total();
        let Ok(transfer) = self.transfer(id) else { return };
        let Some(job) = transfer.job.clone().filter(|_| !transfer.shown.stage.is_over()) else {
            return;
        };
        let skipped = selection.skipped.iter();
        transfer.shown.failed = skipped
            .map(|(path, reason)| (path.display().to_string(), reason.clone()))
            .collect();
        if selection.files.is_empty() {
            transfer.end(Stage::Failed("None of these files can be read".into()));
            return;
        }
        let mut files: Vec<_> = (0..)
            .zip(&selection.files)
            .map(|(id, file)| OfferedFile {
                id,
                path: file.path.clone(),
                size: (!file.dir).then_some(file.size),
                dir: file.dir,
            })
            .collect();
        let what = if job.zip {
            let name = zip_name(&job.paths);
            files = vec![OfferedFile {
                id: 0,
                path: name.clone(),
                size: None,
                dir: false,
            }];
            What::Zip(name, selection.files)
        } else {
            What::Files(selection.files)
        };
        transfer.set_files(files);
        transfer.shown.total = total;
        let outgoing = self.node.send(job.target, what, job.paths);
        let Ok(transfer) = self.transfer(id) else { return };
        transfer.follow(&outgoing);
        let (inputs, id) = (self.inputs.clone(), id.to_owned());
        tokio::spawn(async move {
            let result = outgoing.result.await;
            let result = result.unwrap_or_else(|error| Err(Error::Local(format!("BulkShare has a problem: {error}"))));
            inputs.send(Input::Sent(id, result))
        });
    }

    fn sent(&mut self, id: &str, result: Result<Report, Error>) {
        let Ok(transfer) = self.transfer(id) else { return };
        let (what, title, body, buttons) = match result {
            Ok(report) => {
                transfer.end(Stage::Done);
                transfer.shown.failed.extend(report.failed);
                (transfer.shown.bytes, transfer.shown.total) = (report.bytes, report.bytes);
                let (name, failed) = (&transfer.shown.other.name, transfer.shown.failed.len());
                let count = files(report.files);
                if failed == 0 {
                    (Happening::Sent, format!("Sent to {name}"), count, Buttons::None)
                } else {
                    let title = format!("Not everything reached {name}");
                    (
                        Happening::Failed,
                        title,
                        format!("{} missing", files(failed)),
                        Buttons::None,
                    )
                }
            }
            Err(Error::Cancelled { by_other: false }) => return transfer.end(Stage::Cancelled),
            Err(error) => {
                let reason = text(error);
                transfer.end(Stage::Failed(reason.clone()));
                let title = format!("Not sent to {}", transfer.shown.other.name);
                (Happening::Failed, title, reason, Buttons::Retry)
            }
        };
        self.tell(what, id, title, body, buttons);
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Offer(offered) => {
                let offer = Offer {
                    id: offered.transfer.to_string(),
                    from: self.person(&offered.peer),
                    files: offered.files.iter().take(MAX_SHOWN).map(file).collect(),
                    count: offered.files.len(),
                    total: offered.total,
                    folder: offered.folder.clone(),
                    free: offered.free,
                    taken: offered.taken,
                };
                let title = format!("{} wants to send you {}", offer.from.name, files(offer.count));
                let id = offer.id.clone();
                self.offers.retain(|(other, _)| other.id != id);
                self.offers.push((offer, offered));
                self.tell(Happening::Incoming, &id, title, String::new(), Buttons::Offer);
                if !self.host.busy() {
                    self.open(Show::Offer(id), Place::Quiet);
                }
            }
            Event::OfferGone { transfer } => {
                let id = transfer.to_string();
                self.host.withdraw(&id);
                self.offers.retain(|(offer, _)| offer.id != id);
                self.pending.take_if(|(show, ..)| *show == Show::Offer(id));
            }
            Event::Started {
                transfer,
                peer,
                total,
                files,
                current,
                received,
                cancel,
            } => {
                let id = transfer.to_string();
                let mut running = Running::new(id.clone(), true, self.person(&peer));
                running.set_files(files);
                running.shown.total = total;
                running.shown.stage = Stage::Running;
                running.source = Source::Receiving(received, current);
                running.cancel = Some(cancel);
                self.transfers.retain(|transfer| transfer.shown.id != id);
                self.add(running);
            }
            Event::Paused { transfer } => {
                if let Ok(transfer) = self.transfer(&transfer.to_string()) {
                    transfer.update(Instant::now());
                    transfer.shown.stage = Stage::Paused;
                }
            }
            Event::Received(received) => {
                let id = received.transfer.to_string();
                if let Ok(transfer) = self.transfer(&id) {
                    transfer.end(Stage::Done);
                    transfer.shown.bytes = received.bytes;
                    transfer.saved = Some(received.saved);
                    transfer.shown.failed = received.failed.clone();
                }
                let (title, body) = if received.failed.is_empty() {
                    (format!("Received from {}", received.peer_name), files(received.files))
                } else {
                    let title = format!("Not everything arrived from {}", received.peer_name);
                    (title, format!("{} missing", files(received.failed.len())))
                };
                self.tell(Happening::Received, &id, title, body, Buttons::OpenFolder);
            }
            Event::Failed { transfer, reason } => {
                let id = transfer.to_string();
                let Ok(transfer) = self.transfer(&id) else { return };
                // The engine reports it the same way when the person here cancelled.
                if transfer.cancel.as_ref().is_some_and(|cancel| cancel.is_cancelled()) {
                    return transfer.end(Stage::Cancelled);
                }
                transfer.end(Stage::Failed(reason.clone()));
                let title = format!("Not received from {}", transfer.shown.other.name);
                self.tell(Happening::Failed, &id, title, reason, Buttons::None);
            }
            Event::Text { peer, body } => {
                self.count += 1;
                let from = self.person(&peer);
                let (id, title) = (format!("text-{}", self.count), format!("Text from {}", from.name));
                let start = body.chars().take(200).collect();
                self.texts.push(Text {
                    id: id.clone(),
                    from,
                    body,
                });
                let extra = self.texts.len().saturating_sub(KEEP_TEXTS);
                self.texts.drain(..extra);
                self.tell(Happening::Incoming, &id, title, start, Buttons::None);
            }
        }
    }

    /// Sound and notification, as far as the person wants them.
    fn tell(&mut self, what: Happening, id: &str, title: String, body: String, buttons: Buttons) {
        if self.settings.sound && self.settings.sounds.get(what) && !self.host.busy() {
            self.host.play(what, self.settings.volume);
        }
        // What is on screen already needs no second message.
        if self.settings.notifications.get(what) && self.viewing.as_deref() != Some(id) {
            self.host.notify(Note {
                id: id.to_owned(),
                title,
                body,
                buttons,
            });
        }
    }

    fn add(&mut self, transfer: Running) {
        self.transfers.push(transfer);
        let over = self.transfers.iter().filter(|transfer| transfer.shown.stage.is_over());
        if over.count() > KEEP_FINISHED {
            let oldest = self
                .transfers
                .iter()
                .position(|transfer| transfer.shown.stage.is_over());
            oldest.map(|at| self.transfers.remove(at));
        }
    }

    fn state(&mut self) -> State {
        let now = Instant::now();
        for transfer in &mut self.transfers {
            transfer.update(now);
        }
        let mut devices = self.node.devices(|devices| {
            let known = devices.iter().map(|(id, device)| Known {
                id: id.short(),
                name: device.shown_name().to_owned(),
                trust: device.trust,
                last_seen: device.last_seen,
            });
            known.collect::<Vec<_>>()
        });
        devices.sort_by_key(|device| std::cmp::Reverse(device.last_seen));
        let mut nearby: Vec<_> = self.nearby.values().map(|near| near.person.clone()).collect();
        nearby.sort_by_key(|person| (!person.known, person.name.to_lowercase(), person.id.clone()));
        let online = self.node.port() != 0;
        State {
            version: bs_core::VERSION.into(),
            settings: self.settings.clone(),
            online,
            port: self.node.port(),
            problem: self.problem.clone(),
            addresses: if online { self.addresses() } else { Vec::new() },
            nearby,
            offers: self.offers.iter().map(|(offer, _)| offer.clone()).collect(),
            transfers: self.transfers.iter().map(|transfer| transfer.shown.clone()).collect(),
            texts: self.texts.clone(),
            devices,
            autostart: self.host.autostart(),
            menu: self.host.menu(),
        }
    }

    /// Only IPv4 is short enough to type.
    fn addresses(&self) -> Vec<String> {
        let port = self.node.port();
        let addresses = self.node.addresses().into_iter().filter(|address| address.is_ipv4());
        let show = |address: std::net::SocketAddr| match port {
            settings::DEFAULT_PORT => address.ip().to_string(),
            _ => address.to_string(),
        };
        addresses.map(show).collect()
    }

    fn publish(&mut self) {
        let state = self.state();
        if state == self.last {
            return;
        }
        for window in self.windows.values() {
            send_state(window, &state);
        }
        self.host.changed(&state);
        self.last = state;
    }
}

fn send_state(window: &Window, state: &State) {
    if let Ok(line) = bs_ipc::line(&Push::State(Box::new(state.clone()))) {
        window.state.send_replace(Arc::new(line));
    }
}

fn answer(result: Result<Option<String>, String>) -> Reply {
    match result {
        Ok(id) => Reply { problem: None, id },
        Err(problem) => Reply {
            problem: Some(problem),
            id: None,
        },
    }
}

fn text(error: Error) -> String {
    error.to_string()
}

/// One selected item gives the zip its name, several do not agree on one.
fn zip_name(paths: &[PathBuf]) -> String {
    let name = match paths {
        [one] => one.file_name().map(|name| name.to_string_lossy().into_owned()),
        [first, ..] => first
            .parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned()),
        [] => None,
    };
    format!("{}.zip", name.unwrap_or_else(|| "Files".into()))
}
