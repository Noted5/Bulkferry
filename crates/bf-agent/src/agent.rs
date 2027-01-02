//! One task owns everything and handles one thing after the other.

mod online;

use self::online::{Kept, Online, Shelf};
use crate::server::{self, Window};
use crate::transfers::{Job, Running, Source, file};
use crate::waiting::{self, Waiting};
use crate::{Buttons, Host, Note, Updates};
use bf_core::devices::{DeviceId, Trust};
use bf_core::settings::{self, Existing, Happening, Settings};
use bf_core::sources::{self, Selection};
use bf_core::text::{files, reason};
use bf_ipc::{Check, Command, Guest, Known, Link, MAX_SHOWN, Medium, Offer, Person, Place, Push, Reply, Show};
use bf_ipc::{Speed, Stage, State, Text, Update};
use bf_lan::discovery::{Change, Discovery};
use bf_lan::{Answer, Config, Error, Event, Invitation, Listen, Node, Offered, OfferedFile, Peer};
use bf_lan::{Report, Target, What};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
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
/// How often it looks whether a game or film is over.
const QUIET_STEP: Duration = Duration::from_secs(3);
/// Between two tries to reach a device that files wait for. The first ones come faster.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// The first look for a new version, when the computer has calmed down after the start, and the ones after it.
const FIRST_LOOK: Duration = Duration::from_secs(120);
const EVERY_DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Options {
    pub data_dir: PathBuf,
    /// Where to listen while online.
    pub listen: Listen,
    /// Find other devices, and be found.
    pub discovery: bool,
    /// The port for devices with LocalSend. `None` leaves them out.
    pub localsend: Option<u16>,
    /// Where new versions come from, if this copy can update itself.
    pub updates: Option<Arc<dyn Updates>>,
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
    /// A device does not answer at these addresses any more.
    Away(String, Vec<SocketAddr>),
    /// The answer to [`Command::Find`].
    Asked(Result<Peer, String>, oneshot::Sender<Reply>),
    /// The files of a transfer are listed. The number tells whether it was asked again meanwhile.
    Collected(String, u32, Selection),
    /// The files for a guest are listed.
    Invited(Vec<PathBuf>, Selection, oneshot::Sender<Reply>),
    Checked(String, Result<bf_lan::Check, Error>),
    Sent(String, Result<Report, Error>),
    /// Whether somebody asked for it, and the newer version.
    Looked(bool, Result<Option<String>, String>),
    /// Percent of the new version that are here.
    Loading(u8),
    Loaded(Result<(), String>),
    /// The answer to [`Command::Connect`], with the server that it takes the place of.
    Paired(
        Result<(bf_client::Access, String), String>,
        Option<String>,
        oneshot::Sender<Reply>,
    ),
    /// These begin with the ID of the server.
    News(String, bf_client::News),
    ServerAway(String, bf_client::Fail),
    Links(String, Shelf),
    /// A link was changed or made.
    Changed(Result<Option<String>, String>, oneshot::Sender<Reply>),
    /// A link for receiving was made, with this title.
    Opened(String, String, Result<String, String>, oneshot::Sender<Reply>),
    /// The link of an upload is there, with a fingerprint of its files.
    Uploading(String, bf_client::Reserved, String, Arc<bf_client::Monitor>),
    Shared(String, Result<bf_client::Done, bf_client::Fail>),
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

/// Something to say as soon as it is not quiet any more.
struct Held {
    what: Happening,
    note: Note,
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
    /// The list on the disk, so waiting files survive a restart.
    waiting: Vec<Waiting>,
    next_try: tokio::time::Instant,
    pause: Duration,
    /// A game or film is running.
    hushed: bool,
    /// When to look whether it is over.
    listen_at: tokio::time::Instant,
    held: Vec<Held>,
    guest: Option<(Invitation, Guest)>,
    check: Option<Check>,
    shortcut_problem: Option<String>,
    localsend_problem: Option<String>,
    update: Update,
    look_at: tokio::time::Instant,
    servers: Vec<Online>,
    /// Somebody looks at the links.
    looks_at_links: bool,
    links_at: tokio::time::Instant,
    /// What the servers have answered, by their ID
    shelves: BTreeMap<String, Shelf>,
    /// The transfer that all others wait for
    first: Option<String>,
    /// The list on the disk, so uploads survive a restart.
    kept: Vec<Kept>,
    /// The last version that the person was told about.
    announced: Option<String>,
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
    let listener = bf_ipc::listener(&options.data_dir)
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
        waiting: Vec::new(),
        next_try: tokio::time::Instant::now(),
        pause: LONGEST_PAUSE,
        hushed: false,
        listen_at: tokio::time::Instant::now(),
        held: Vec::new(),
        guest: None,
        check: None,
        shortcut_problem: None,
        localsend_problem: None,
        update: Update::None,
        look_at: tokio::time::Instant::now() + FIRST_LOOK,
        servers: Vec::new(),
        looks_at_links: false,
        links_at: tokio::time::Instant::now(),
        shelves: BTreeMap::new(),
        first: None,
        kept: Vec::new(),
        announced: None,
        count: 0,
        last: State::default(),
        inputs: inputs.clone(),
        server: server.abort_handle(),
    };
    if agent.options.updates.is_some() {
        agent.update = Update::Unknown;
    }
    agent.load_picture();
    agent.go().await;
    tokio::spawn(agent.run(receiver, events));
    Ok(Handle(inputs))
}

impl<H: Host> Agent<H> {
    async fn run(mut self, mut inputs: mpsc::UnboundedReceiver<Input>, mut events: mpsc::UnboundedReceiver<Event>) {
        // Not in `start`: on Windows this needs the message loop, which begins after it.
        self.shortcut_problem = self.host.set_shortcut(self.settings.shortcut).err();
        self.restore_waiting();
        self.restore_servers();
        loop {
            self.tidy();
            self.publish();
            if self.starts_installer() {
                break;
            }
            let links = self.looks_at_links && !self.windows.is_empty();
            let looks = self.settings.updates && self.options.updates.is_some();
            let still = |stage: &Stage| stage.is_over() || *stage == Stage::Waiting;
            let running = self.transfers.iter().any(|transfer| !still(&transfer.shown.stage));
            tokio::select! {
                Some(input) = inputs.recv() => {
                    if !self.input(input).await {
                        break;
                    }
                }
                Some(event) = events.recv() => self.event(event),
                () = tokio::time::sleep(TICK), if running => {}
                () = tokio::time::sleep_until(self.next_try), if !self.waiting.is_empty() => self.try_waiting(),
                // Not a pause from now on: a running transfer comes by here all the time.
                () = tokio::time::sleep_until(self.listen_at), if self.hushed => self.listen_again(),
                () = tokio::time::sleep_until(self.look_at), if looks => self.look_for_update(false),
                () = tokio::time::sleep_until(self.links_at), if links => self.fetch_links(),
            }
        }
        self.server.abort();
        self.servers.drain(..).for_each(Online::rest);
        // What has to do with the server goes on after the next start. Until then, nothing may touch the links.
        for task in self.transfers.iter().filter_map(|transfer| transfer.task.as_ref()) {
            task.abort();
        }
        let ends = |transfer: &&Running| transfer.share.is_none() && transfer.shown.other.server.is_none();
        for transfer in self.transfers.iter().filter(ends) {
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
            Input::Do(Command::Text { to, body }, reply) => self.send_text(&to, body, reply),
            Input::Do(Command::Invite(Some(paths)), reply) => {
                let inputs = self.inputs.clone();
                tokio::task::spawn_blocking(move || {
                    let selection = sources::collect(&paths);
                    _ = inputs.send(Input::Invited(paths, selection, reply));
                });
            }
            Input::Invited(paths, selection, reply) => {
                let result = self.invite(paths, selection).map(|()| None);
                _ = reply.send(answer(result));
            }
            Input::Checked(device, result) => {
                let result = Some(result.map(|check| speed(&check)).map_err(text));
                self.check = Some(Check { device, result });
            }
            Input::Do(Command::Connect { address, code, instead }, reply) => {
                self.connect(address, code, instead, reply);
            }
            Input::Paired(result, instead, reply) => self.paired(result, instead, reply),
            Input::News(server, news) => self.news(&server, news),
            Input::ServerAway(server, fail) => self.away(&server, &fail),
            Input::Do(Command::Change { server, link, what }, reply) => {
                self.with_server(&server, reply, |server| async move {
                    match what {
                        bf_ipc::Change::Extend(lifetime) => server.extend(&link, lifetime).await?,
                        bf_ipc::Change::Withdraw => server.take_back(&link).await?,
                        bf_ipc::Change::Restore => server.bring_back(&link).await?,
                    }
                    Ok(None)
                });
            }
            Input::Do(
                Command::OpenInbox {
                    server,
                    title,
                    lifetime,
                },
                reply,
            ) => self.open_inbox(server, title, lifetime, reply),
            Input::Opened(server, title, result, reply) => self.opened(&server, &title, result, reply),
            Input::Do(Command::CloseInbox { server, inbox }, reply) => {
                self.forget_inbox(&server, &inbox);
                self.with_server(&server, reply, |server| async move {
                    server.close_inbox(&inbox).await.map(|()| None)
                });
            }
            Input::Changed(result, reply) => {
                self.fetch_links_again();
                _ = reply.send(answer(result));
            }
            Input::Links(server, mut shelf) => {
                if self.looks_at_links {
                    self.complete(&mut shelf);
                    self.shelves.insert(server, shelf);
                }
            }
            Input::Uploading(id, reserved, made, monitor) => self.uploading(&id, reserved, made, monitor),
            Input::Shared(id, result) => self.shared(&id, result),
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
                if self.windows.is_empty() {
                    self.who_is_still_there();
                }
                self.windows.insert(id, window);
                self.started = None;
                self.look_around();
                self.greet_servers();
            }
            Input::Gone(id) => {
                self.windows.remove(&id);
                if self.windows.is_empty() {
                    (self.viewing, self.looks_at_links) = (None, false);
                    self.shelves.clear();
                    self.look_around();
                    if let Some((show, place, tries @ 1..)) = self.pending.take() {
                        self.pending = Some((show, place, tries - 1));
                        self.start_window(place);
                    }
                }
            }
            Input::Nearby(change) => self.near(change),
            Input::Met(peer) => _ = self.met(&peer),
            // It may have been found somewhere else in the meantime.
            Input::Away(id, addresses) => {
                if self
                    .nearby
                    .get(&id)
                    .is_some_and(|near| near.target.addresses == addresses)
                {
                    self.nearby.remove(&id);
                }
            }
            Input::Collected(id, round, selection) => self.collected(&id, round, selection),
            Input::Sent(id, result) => self.sent(&id, result),
            Input::Looked(asked, result) => self.looked(asked, result),
            Input::Loading(percent) => {
                if let Update::Loading(_, shown) = &mut self.update {
                    *shown = percent;
                }
            }
            Input::Loaded(result) => {
                if let Update::Loading(version, _) = &self.update {
                    self.update = result.map_or_else(Update::Failed, |()| Update::Ready(version.clone()));
                }
            }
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
            Command::Send { to, paths, zip } => return self.send(&to, &paths, zip),
            Command::Share {
                server,
                paths,
                zip,
                encrypt,
                password,
                lifetime,
            } => {
                let wish = bf_client::Wish {
                    zip,
                    password: password.filter(|password| !password.is_empty()),
                    lifetime,
                    sender: None,
                    encrypt,
                };
                return self.share(&server, paths, wish);
            }
            Command::Copy(text) => self.host.copy(&text)?,
            Command::CopyLink(id) => self.copy_link(&id)?,
            Command::Disconnect(server) => self.disconnect(&server)?,
            Command::Links(on) => {
                self.looks_at_links = on;
                self.links_at = tokio::time::Instant::now();
                if !on {
                    self.shelves.clear();
                }
            }
            Command::Pause(id) => {
                let transfer = self.transfer(&id)?;
                if !transfer.can_wait() {
                    return Err("Only something that is being sent can be paused".into());
                }
                transfer.paused = true;
            }
            Command::Resume(id) => {
                self.transfer(&id)?.paused = false;
                // Whoever goes on with one that waits does not want it to wait.
                self.first.take_if(|first| *first != id);
            }
            Command::First(id) => {
                let transfer = self.transfer(&id)?;
                if !transfer.can_wait() {
                    return Err("Only something that is being sent can go first".into());
                }
                transfer.paused = false;
                self.first = Some(id);
            }
            Command::Wait(id) => {
                self.host.withdraw(&id);
                let transfer = self.transfer(&id)?;
                let job = transfer.job.as_mut().ok_or("Ask the sender to send again")?;
                (job.waits, job.made) = (true, None);
                let paths = job.paths.clone();
                (transfer.shown.stage, transfer.shown.bytes) = (Stage::Waiting, 0);
                transfer.shown.failed.clear();
                self.collect(id, paths);
            }
            Command::Check(device) => {
                let target = self
                    .nearby
                    .get(&device)
                    .ok_or("This device is not there any more")?
                    .target
                    .clone();
                self.check = Some(Check {
                    device: device.clone(),
                    result: None,
                });
                if target.localsend {
                    self.check = None;
                    return Err("This works only between two devices with Bulkferry".into());
                }
                let (check, inputs) = (self.node.check(target), self.inputs.clone());
                tokio::spawn(async move { inputs.send(Input::Checked(device, check.await)) });
            }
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
                shown.elsewhere = 0;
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
                let transfer = self.transfer(&id)?;
                if transfer.share.is_some() {
                    return self.share_again(&id);
                }
                let job = transfer.job.as_mut().ok_or("Ask the sender to send again")?;
                // Whatever the files look like now, somebody wants them sent.
                job.made = None;
                let job = job.clone();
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
                self.reveal(&path)?;
                self.host.withdraw(&id);
            }
            Command::Locate(path) => self.reveal(&path)?,
            Command::ClearHistory => {
                let cleared = self.node.history(|history| history.clear());
                cleared.map_err(|error| format!("The history cannot be deleted ({})", reason(&error)))?;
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
                if trust == Trust::Blocked {
                    self.stop_waiting(&device);
                }
            }
            Command::Rename { device, name } => {
                self.known(&device, |devices, id| devices.rename(id, &name))?;
            }
            Command::Keep { device, folder } => {
                self.known(&device, |devices, id| devices.set_folder(id, folder))?;
            }
            Command::Forget(device) => {
                self.known(&device, |devices, id| devices.forget(id))?;
                self.stop_waiting(&device);
            }
            Command::Play(what) => self.host.play(what, self.settings.volume),
            Command::Autostart(on) => self.host.set_autostart(on)?,
            Command::Menu(on) => self.host.set_menu(on)?,
            Command::Invite(_) => self.guest = None,
            Command::LookForUpdate => self.look_for_update(true),
            Command::InstallUpdate => self.load_update()?,
            // Handled before.
            Command::Quit | Command::Find(_) | Command::Text { .. } | Command::Connect { .. } => {}
            Command::Change { .. } | Command::OpenInbox { .. } | Command::CloseInbox { .. } => {}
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
        match self.host.open_window(place != Place::Quiet) {
            Ok(comes) => self.started = comes.then(Instant::now),
            Err(problem) => {
                (self.pending, self.started) = (None, None);
                self.host.notify(Note {
                    id: "window".into(),
                    title: "The Bulkferry window does not open".into(),
                    body: problem,
                    buttons: Buttons::None,
                });
            }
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
        self.go_localsend(online).await;
    }

    async fn go_localsend(&mut self, online: bool) {
        let wanted = online && self.settings.localsend;
        let (listen, port) = match self.options.localsend {
            Some(port) if wanted => (self.options.listen, port),
            _ => (Listen::Off, 0),
        };
        let started = self.node.localsend(listen, port, self.options.discovery).await;
        self.localsend_problem = started.err().map(text);
        // They come back by themselves.
        self.nearby.retain(|_, near| !near.target.localsend);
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

    /// Searches for devices, but only while a window can show them or files wait for one.
    fn look_around(&mut self) {
        let wanted = !self.windows.is_empty() || !self.waiting.is_empty();
        self.node.search(wanted);
        if !wanted {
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

    /// Nobody watched while there was no window, so some people may have left.
    fn who_is_still_there(&self) {
        for (id, near) in &self.nearby {
            let (look, inputs) = (self.node.finder(), self.inputs.clone());
            let (id, target) = (id.clone(), near.target.clone());
            tokio::spawn(async move {
                // One lost packet does not mean that somebody has left.
                if look(target.clone()).await.is_err() && look(target.clone()).await.is_err() {
                    _ = inputs.send(Input::Away(id, target.addresses));
                }
            });
        }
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
            self.start_waiting(&id);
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
            guest: peer.guest,
            server: peer.server,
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
            return Err("Enter a name, or use Bulkferry anonymously".into());
        }
        if new.shortcut != self.settings.shortcut {
            if new.shortcut.is_some_and(|keys| !keys.is_allowed()) {
                return Err("Use Ctrl or Alt together with a letter, a digit, or F1 to F11".into());
            }
            if let Err(problem) = self.host.set_shortcut(new.shortcut) {
                self.shortcut_problem = self.host.set_shortcut(self.settings.shortcut).err();
                return Err(problem);
            }
            self.shortcut_problem = None;
        }
        settings::save(&self.data_dir, &new)
            .map_err(|error| format!("The settings cannot be saved ({})", reason(&error)))?;
        let old = std::mem::replace(&mut self.settings, new.clone());
        let network = |settings: &Settings| (settings.online, settings.welcomed, settings.port);
        let changed = network(&old) != network(&new);
        let localsend = old.localsend != new.localsend;
        self.node.set_settings(new);
        if changed {
            self.go().await;
            self.look_around();
        } else if localsend {
            self.go_localsend(self.settings.online && self.settings.welcomed).await;
        }
        self.greet_servers();
        Ok(())
    }

    /// Finds a known device by its short ID and changes it.
    fn known(
        &mut self,
        short: &str,
        change: impl FnOnce(&mut bf_core::devices::Devices, DeviceId) -> std::io::Result<bool>,
    ) -> Result<(), String> {
        let found = self.node.devices(|devices| {
            let id = devices.iter().map(|(id, _)| id).find(|id| id.short() == short);
            id.map(|id| change(devices, id))
        });
        match found {
            Some(Ok(true)) => {}
            Some(Err(error)) => return Err(reason(&error)),
            _ => return Err("This device is not in the list any more".into()),
        }
        self.refresh();
        Ok(())
    }

    /// Brings names and marks in the list in line with the known devices.
    fn refresh(&mut self) {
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

    /// One transfer per person. They run at the same time and do not wait for each other.
    fn send(&mut self, to: &[String], paths: &[PathBuf], zip: bool) -> Result<Option<String>, String> {
        if paths.is_empty() {
            return Err("Choose files first".into());
        }
        // Either everybody can be reached somehow, or nothing starts.
        let found = to.iter().map(|to| self.receiver(to));
        let found = found.collect::<Result<Vec<_>, _>>()?;
        let mut first = None;
        for (person, target, waits) in found {
            self.count += 1;
            let id = format!("sent-{}", self.count);
            let mut transfer = Running::new(id.clone(), false, person);
            if waits {
                transfer.shown.stage = Stage::Waiting;
            }
            transfer.job = Some(Job {
                target,
                paths: paths.to_vec(),
                zip,
                waits,
                made: None,
            });
            self.add(transfer);
            self.collect(id.clone(), paths.to_vec());
            first.get_or_insert(id);
        }
        Ok(first)
    }

    /// A device by its short ID, and whether files have to wait for it.
    fn receiver(&self, short: &str) -> Result<(Person, Target, bool), String> {
        if let Some(near) = self.nearby.get(short) {
            return Ok((near.person.clone(), near.target.clone(), false));
        }
        let known = self.node.devices(|devices| {
            let known = devices.iter().find(|(id, _)| id.short() == short);
            known.map(|(id, device)| (id, device.clone()))
        });
        let (id, device) = known.ok_or("This device is not there any more")?;
        if device.trust == Trust::Blocked {
            return Err("You have blocked this device".into());
        }
        let person = Person {
            id: short.to_owned(),
            name: device.shown_name().to_owned(),
            known: true,
            trusted: device.trust == Trust::Trusted,
            ..Person::default()
        };
        let target = Target {
            addresses: device.addresses,
            id: Some(id.to_string()),
            localsend: device.localsend,
        };
        Ok((person, target, true))
    }

    fn send_text(&mut self, to: &[String], body: String, reply: oneshot::Sender<Reply>) {
        let mut running = Vec::new();
        for to in to {
            let Some(near) = self.nearby.get(to) else {
                _ = reply.send(answer(Err("This device is not there any more".into())));
                return;
            };
            running.push((near.person.name.clone(), near.target.clone()));
        }
        let running: Vec<_> = running
            .into_iter()
            .map(|(name, target)| (name, self.node.send(target, What::Text(body.clone()), Vec::new())))
            .collect();
        tokio::spawn(async move {
            let mut problems = Vec::new();
            for (name, outgoing) in running {
                match outgoing.result.await {
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => problems.push(format!("Not sent to {name}. {error}")),
                    Err(error) => problems.push(error.to_string()),
                }
            }
            let result = if problems.is_empty() {
                Ok(None)
            } else {
                Err(problems.join("\n"))
            };
            _ = reply.send(answer(result));
        });
    }

    fn invite(&mut self, paths: Vec<PathBuf>, selection: Selection) -> Result<(), String> {
        let files = selection.files.iter().filter(|file| !file.dir).count();
        if files == 0 && !paths.is_empty() {
            return Err("None of these files can be read".into());
        }
        // The old page closes first, so the new one can have its port.
        self.guest = None;
        let at = match self.options.listen {
            Listen::Only(address) => Some(address),
            _ => None,
        };
        let invitation = self.node.invite(at, selection.files, paths).map_err(text)?;
        let guest = Guest {
            address: invitation.address.clone(),
            files,
            ..Guest::default()
        };
        self.guest = Some((invitation, guest));
        Ok(())
    }

    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        // The person may have moved the files. The folder is the next best thing.
        let there = path.ancestors().find(|path| path.exists());
        self.host.reveal(there.ok_or("This folder is gone")?)
    }

    // New versions

    fn look_for_update(&mut self, asked: bool) {
        self.look_at = tokio::time::Instant::now() + EVERY_DAY;
        let Some(updates) = self.options.updates.clone() else {
            return;
        };
        // One that is found already stays, and one on its way is not disturbed.
        if matches!(self.update, Update::Looking | Update::Loading(..) | Update::Ready(_)) {
            return;
        }
        if asked {
            self.update = Update::Looking;
        }
        let inputs = self.inputs.clone();
        tokio::task::spawn_blocking(move || _ = inputs.send(Input::Looked(asked, updates.check())));
    }

    fn looked(&mut self, asked: bool, result: Result<Option<String>, String>) {
        if matches!(self.update, Update::Loading(..) | Update::Ready(_)) {
            return;
        }
        match result {
            Ok(Some(version)) => {
                self.update = Update::Found(version.clone());
                // Somebody who asked sees the answer. Others are told once, and not during a game.
                if asked || self.announced.as_ref() == Some(&version) {
                    return;
                }
                if self.settings.quiet && self.host.busy() {
                    self.look_at = tokio::time::Instant::now() + Duration::from_secs(60 * 60);
                    return;
                }
                self.host.notify(Note {
                    id: "update".into(),
                    title: format!("Bulkferry {version} is available"),
                    body: "It is installed when you say so, and takes a few seconds".into(),
                    buttons: Buttons::Update,
                });
                self.announced = Some(version);
            }
            Ok(None) => self.update = Update::Newest,
            Err(problem) if asked => self.update = Update::Failed(problem),
            // Without a connection, tomorrow is another day.
            Err(_) => {}
        }
    }

    fn load_update(&mut self) -> Result<(), String> {
        let updates = self.options.updates.clone().ok_or("This copy cannot update itself")?;
        let Update::Found(version) = &self.update else {
            return Err("Look for updates first".into());
        };
        self.host.withdraw("update");
        self.update = Update::Loading(version.clone(), 0);
        let inputs = self.inputs.clone();
        tokio::task::spawn_blocking(move || {
            let result = updates.download(&mut |percent| _ = inputs.send(Input::Loading(percent)));
            _ = inputs.send(Input::Loaded(result));
        });
        Ok(())
    }

    /// The new version is here and nothing is running. Returns `true` if this program has to end for it.
    fn starts_installer(&mut self) -> bool {
        let busy = |transfer: &Running| !transfer.shown.stage.is_over() && transfer.shown.stage != Stage::Waiting;
        let guest = self.guest.as_ref().is_some_and(|(_, guest)| guest.busy);
        if !matches!(self.update, Update::Ready(_)) || guest || self.transfers.iter().any(busy) {
            return false;
        }
        let Some(updates) = &self.options.updates else {
            return false;
        };
        match updates.install(!self.windows.is_empty()) {
            Ok(()) => true,
            Err(problem) => {
                self.update = Update::Failed(problem);
                self.publish();
                false
            }
        }
    }

    // Files that wait for a device

    fn restore_waiting(&mut self) {
        for waiting in waiting::load(&self.data_dir) {
            let Ok((person, target, _)) = self.receiver(waiting.short()) else {
                continue;
            };
            self.count += 1;
            let mut transfer = Running::new(format!("sent-{}", self.count), false, person);
            transfer.shown.stage = Stage::Waiting;
            transfer.job = Some(waiting.job(target));
            self.add(transfer);
        }
    }

    /// Keeps the list on the disk, the search and the page for guests in line with everything else.
    fn tidy(&mut self) {
        let jobs = self.transfers.iter().filter(|transfer| !transfer.shown.stage.is_over());
        let now: Vec<_> = jobs
            .filter_map(|transfer| Waiting::new(transfer.job.as_ref()?))
            .collect();
        if now != self.waiting {
            let more = now.len() > self.waiting.len();
            waiting::save(&self.data_dir, &now);
            self.waiting = now;
            if more {
                (self.next_try, self.pause) = (tokio::time::Instant::now(), Duration::from_secs(5));
            }
            self.look_around();
        }
        self.keep_uploads();
        self.order();
        let guest = |person: &Person| person.guest && person.server.is_none();
        let from_guest = |transfer: &Running| guest(&transfer.shown.other) && !transfer.shown.stage.is_over();
        let busy = self.guest.as_ref().is_some_and(|(_, guest)| guest.busy)
            || self.offers.iter().any(|(offer, _)| guest(&offer.from))
            || self.transfers.iter().any(from_guest);
        // Without a window, nobody can see that the page is open.
        if self.windows.is_empty() && !busy {
            self.guest = None;
        }
    }

    /// Who may send and who waits. As soon as the first one is through or paused, all others go on.
    fn order(&mut self) {
        let goes = |id: &String| {
            let found = self.transfers.iter().find(|transfer| transfer.shown.id == *id);
            found.is_some_and(|transfer| transfer.can_wait() && !transfer.paused)
        };
        if !self.first.as_ref().is_some_and(goes) {
            self.first = None;
        }
        for transfer in &mut self.transfers {
            let other = self.first.as_ref().is_some_and(|first| *first != transfer.shown.id);
            transfer.queued = other && transfer.can_wait();
            transfer.hold();
        }
    }

    /// Wakes the devices and knocks at the addresses where they were last. Discovery finds them too,
    /// but not in every network.
    fn try_waiting(&mut self) {
        self.next_try = tokio::time::Instant::now() + self.pause;
        self.pause = (self.pause * 2).min(LONGEST_PAUSE);
        let waits = |transfer: &&Running| transfer.shown.stage == Stage::Waiting;
        let ids: std::collections::BTreeSet<_> = self
            .transfers
            .iter()
            .filter(waits)
            .map(|transfer| transfer.shown.other.id.clone())
            .collect();
        for id in ids {
            let device = self.node.devices(|devices| {
                let found = devices.iter().find(|(device, _)| device.short() == id);
                found.map(|(_, device)| device.clone())
            });
            if let Some(device) = &device {
                self.node.wake(&device.wake);
            }
            let Ok((_, target, _)) = self.receiver(&id) else {
                continue;
            };
            let (look, inputs) = (self.node.finder(), self.inputs.clone());
            tokio::spawn(async move {
                if let Ok(peer) = look(target).await {
                    _ = inputs.send(Input::Met(peer));
                }
            });
        }
    }

    /// The device is there. The files are listed again, because they may have changed.
    fn start_waiting(&mut self, device: &str) {
        let Some(near) = self.nearby.get(device) else { return };
        let mut ready = Vec::new();
        for transfer in &mut self.transfers {
            let Running {
                shown, job: Some(job), ..
            } = transfer
            else {
                continue;
            };
            if shown.stage == Stage::Waiting && shown.other.id == device && job.made.is_some() {
                shown.stage = Stage::Connecting;
                shown.other = near.person.clone();
                job.target = near.target.clone();
                ready.push((shown.id.clone(), job.paths.clone()));
            }
        }
        for (id, paths) in ready {
            self.collect(id, paths);
        }
    }

    /// Nobody is there any more who could get these files.
    fn stop_waiting(&mut self, device: &str) {
        let waits =
            |transfer: &&mut Running| transfer.shown.stage == Stage::Waiting && transfer.shown.other.id == device;
        self.transfers
            .iter_mut()
            .filter(waits)
            .for_each(|transfer| transfer.end(Stage::Cancelled));
    }

    /// Lists the files on another thread, because a large folder takes a while.
    fn collect(&mut self, id: String, paths: Vec<PathBuf>) {
        let Ok(transfer) = self.transfer(&id) else { return };
        transfer.round += 1;
        let (round, inputs) = (transfer.round, self.inputs.clone());
        tokio::task::spawn_blocking(move || {
            _ = inputs.send(Input::Collected(id, round, sources::collect(&paths)));
        });
    }

    fn collected(&mut self, id: &str, round: u32, selection: Selection) {
        let total = selection.total();
        let Ok(transfer) = self.transfer(id) else { return };
        // Cancelled and started again while a large folder was listed. Only the last list counts.
        if transfer.round != round {
            return;
        }
        if transfer.share.is_some() {
            if !transfer.shown.stage.is_over() {
                self.upload(id, selection);
            }
            return;
        }
        let Some(job) = transfer.job.clone().filter(|_| !transfer.shown.stage.is_over()) else {
            return;
        };
        if job.waits && !selection.files.is_empty() {
            let now = waiting::fingerprint(&selection);
            if transfer.shown.stage == Stage::Waiting {
                transfer.shown.total = total;
                if let Some(job) = &mut transfer.job {
                    job.made = Some(now);
                }
                // Perhaps it is there after all.
                self.next_try = tokio::time::Instant::now();
                return;
            }
            if job.made.is_some_and(|made| made != now) {
                let reason = "The files were changed or moved since you chose them. \
                              Try again to send what is there now";
                transfer.end(Stage::Failed(reason.into()));
                let title = format!("Not sent to {}", transfer.shown.other.name);
                return self.tell(Happening::Failed, id, title, reason.into(), Buttons::Retry);
            }
        }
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
            let result = result.unwrap_or_else(|error| Err(Error::Local(format!("Bulkferry has a problem: {error}"))));
            inputs.send(Input::Sent(id, result))
        });
    }

    fn sent(&mut self, id: &str, result: Result<Report, Error>) {
        self.refresh();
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
            Err(Error::Lost(_) | Error::Unreachable(_)) if transfer.job.as_ref().is_some_and(|job| job.waits) => {
                transfer.end(Stage::Waiting);
                let device = transfer.shown.other.id.clone();
                self.nearby.remove(&device);
                return;
            }
            Err(error) => {
                let gone = matches!(error, Error::Unreachable(_));
                let reason = text(error);
                transfer.end(Stage::Failed(reason.clone()));
                let (other, title) = (
                    &transfer.shown.other,
                    format!("Not sent to {}", transfer.shown.other.name),
                );
                let device = (gone && other.known).then(|| other.id.clone());
                // A known one moves to the devices that files can wait for.
                device.map(|device| self.nearby.remove(&device));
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
                    elsewhere: offered.elsewhere,
                };
                let title = format!("{} wants to send you {}", offer.from.name, files(offer.count));
                let id = offer.id.clone();
                self.offers.retain(|(other, _)| other.id != id);
                self.offers.push((offer, offered));
                self.tell(Happening::Incoming, &id, title, String::new(), Buttons::Offer);
                if !self.hushed {
                    self.open(Show::Offer(id), Place::Quiet);
                }
            }
            Event::Near(peer) => _ = self.met(&peer),
            Event::Gone(id) => _ = self.nearby.remove(&id.short()),
            Event::OfferGone { transfer } => {
                let id = transfer.to_string();
                self.host.withdraw(&id);
                // Nobody has heard of it yet, so it must not disappear without a word.
                for held in self.held.iter_mut().filter(|held| held.note.id == id) {
                    held.note.body = "The offer is gone. Ask them to send it again".into();
                    held.note.buttons = Buttons::None;
                }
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
                // From the website, the files first go to the server.
                running.shown.stage = match peer.server {
                    Some(_) => Stage::Connecting,
                    None => Stage::Running,
                };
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
                self.refresh();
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
            Event::NotStarted { transfer, peer, reason } => {
                let id = transfer.to_string();
                let mut running = Running::new(id.clone(), true, self.person(&peer));
                running.end(Stage::Failed(reason.clone()));
                let title = format!("Not received from {}", running.shown.other.name);
                self.transfers.retain(|transfer| transfer.shown.id != id);
                self.add(running);
                self.tell(Happening::Failed, &id, title, reason, Buttons::None);
            }
            Event::Guest(news) => {
                if let Some((_, guest)) = &mut self.guest {
                    (guest.browser, guest.downloaded, guest.busy) = (news.browser, news.downloaded, news.busy);
                }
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
    /// During games, films and presentations everything waits until they are over.
    fn tell(&mut self, what: Happening, id: &str, title: String, body: String, buttons: Buttons) {
        let note = Note {
            id: id.to_owned(),
            title,
            body,
            buttons,
        };
        if self.settings.quiet && self.host.busy() {
            if !self.hushed {
                self.listen_at = tokio::time::Instant::now() + QUIET_STEP;
            }
            self.hushed = true;
            self.node.set_quiet(true);
            self.held.push(Held { what, note });
            let extra = self.held.len().saturating_sub(KEEP_FINISHED);
            self.held.drain(..extra);
            return;
        }
        self.sound(what);
        self.note(what, note);
    }

    fn sound(&mut self, what: Happening) {
        // Downloads can happen all day.
        if what != Happening::Downloaded && self.settings.sound && self.settings.sounds.get(what) {
            self.host.play(what, self.settings.volume);
        }
    }

    fn note(&mut self, what: Happening, note: Note) {
        // What is on screen already needs no second message.
        if self.settings.notifications.get(what) && self.viewing.as_deref() != Some(&note.id) {
            self.host.notify(note);
        }
    }

    /// The game or film may be over.
    fn listen_again(&mut self) {
        if self.settings.quiet && self.host.busy() {
            self.listen_at = tokio::time::Instant::now() + QUIET_STEP;
            return;
        }
        self.hushed = false;
        self.node.set_quiet(false);
        let held = std::mem::take(&mut self.held);
        // One sound is enough for everything.
        if let Some(last) = held.last() {
            self.sound(last.what);
        }
        for Held { what, note } in held {
            // Something may have been answered in the open window meanwhile.
            let answered = note.buttons == Buttons::Offer && !self.offers.iter().any(|(offer, _)| offer.id == note.id);
            if !answered {
                self.note(what, note);
            }
        }
        if let Some((offer, _)) = self.offers.first() {
            self.open(Show::Offer(offer.id.clone()), Place::Quiet);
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
                folder: device.folder.clone(),
                near: self.nearby.contains_key(&id.short()),
                wakes: !device.wake.is_empty(),
            });
            known.collect::<Vec<_>>()
        });
        devices.sort_by_key(|device| std::cmp::Reverse(device.last_seen));
        let mut nearby: Vec<_> = self.nearby.values().map(|near| near.person.clone()).collect();
        nearby.sort_by_key(|person| (!person.known, person.name.to_lowercase(), person.id.clone()));
        let online = self.node.port() != 0;
        State {
            version: bf_core::VERSION.into(),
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
            shortcut_problem: self.shortcut_problem.clone(),
            localsend_problem: self.localsend_problem.clone(),
            guest: self.guest.as_ref().map(|(_, guest)| guest.clone()),
            check: self.check.clone(),
            update: self.update.clone(),
            servers: self.servers.iter().map(|online| online.shown.clone()).collect(),
            links: self.shown_links(),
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
    if let Ok(line) = bf_ipc::line(&Push::State(Box::new(state.clone()))) {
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

fn speed(check: &bf_lan::Check) -> Speed {
    let link = |link: bf_lan::Link| Link {
        medium: match link.medium {
            bf_lan::Medium::Cable => Medium::Cable,
            bf_lan::Medium::Wifi => Medium::Wifi,
            bf_lan::Medium::Other => Medium::Other,
        },
        speed: link.speed,
    };
    Speed {
        there: check.there,
        back: check.back,
        here: link(check.here),
        other: link(check.other),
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
