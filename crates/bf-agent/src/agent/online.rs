//! The server: the connection to it, links, and files that come from its website.

use super::{Agent, Input, answer};
use crate::transfers::{Running, Share, Source};
use crate::{Buttons, Host, waiting};
use bf_client::{About, Access, Done, Fail, Http, Inbox, Line, Monitor, MyLink, News, Offer, Pace, Pickup};
use bf_client::{Reserved, Server, Upload, Wish};
use bf_core::history::{CANCELLED, Direction, Entry, MAX_NAMES};
use bf_core::settings::Happening;
use bf_core::sources::Selection;
use bf_core::store;
use bf_core::text::files;
use bf_ipc::{Life, Reply, Stage, Way};
use bf_lan::{BoxFuture, Error, OfferedFile, Outside, Parcel, Reason};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const FIRST_PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// The server does not know this computer any more. That will hardly change by itself.
const HOPELESS_PAUSE: Duration = Duration::from_secs(600);
const LANES: usize = 4;
/// Between two looks at the links, while somebody has them open
const EVERY_LOOK: Duration = Duration::from_secs(5);
const STILL_RUNNING: &str = "An upload to this server is still running. Cancel it first";

/// An upload that goes on after a restart. The password is not in here, the server knows it already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// Empty until 0.1, when there was only one
    #[serde(default)]
    server: String,
    #[serde(default)]
    paused: bool,
    reserved: Reserved,
    paths: Vec<PathBuf>,
    zip: bool,
    password: bool,
    lifetime: Option<i64>,
    made: String,
}

pub struct Online {
    server: Arc<Server>,
    /// Without it, the server is only in the list to connect it again.
    has_key: bool,
    pub shown: bf_ipc::Server,
    /// The last download that the person has heard of
    heard: Option<i64>,
    /// The links for receiving that this computer has made, by their ID, with their title. Only what comes through
    /// one of them is saved without a question. A server alone cannot decide that.
    inboxes: BTreeMap<String, String>,
    /// Name, and whether others may send files here
    hello: watch::Sender<(String, bool)>,
    /// Ends a break between two tries
    hurry: Arc<Notify>,
    task: tokio::task::AbortHandle,
    /// Asks for the links.
    looks: Option<tokio::task::AbortHandle>,
    /// Offers that somebody takes care of
    offers: HashMap<String, Care>,
}

/// One offer: whether it is gone, and whether the server has all its files
struct Care {
    left: CancellationToken,
    ready: watch::Sender<bool>,
    task: Option<tokio::task::AbortHandle>,
}

impl Online {
    /// Downloads that are news. `None` if there is nothing to remember either.
    fn not_heard(&mut self, downloads: &[Pickup]) -> Option<Vec<Pickup>> {
        let newest = downloads.first().map(|pickup| pickup.id);
        let before = self.heard;
        if newest.is_none_or(|newest| before == Some(newest)) && before.is_some() {
            return None;
        }
        self.heard = Some(newest.unwrap_or(0));
        let fresh = downloads
            .iter()
            .filter(|pickup| before.is_some_and(|before| pickup.id > before));
        Some(fresh.cloned().collect())
    }

    /// The program ends, and what was accepted goes on after the next start.
    pub fn rest(mut self) {
        for (_, care) in self.offers.drain() {
            care.task.iter().for_each(|task| task.abort());
            // A task that is at work right now ends only after this step. It must not hear that its offer is gone,
            // because then it would throw away what it has.
            std::mem::forget(care);
        }
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        self.task.abort();
        self.offers.values().for_each(|care| care.left.cancel());
    }
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("servers.json")
}

fn uploads(data_dir: &Path) -> PathBuf {
    data_dir.join("uploads.json")
}

/// What a server says about the links: the links, and where others send files to this computer
pub type Shelf = Result<(Vec<MyLink>, Vec<Inbox>), String>;

/// A server in the list on the disk
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    #[serde(flatten)]
    access: Access,
    /// The last download that the person has heard of
    heard: Option<i64>,
    inboxes: BTreeMap<String, String>,
}

impl<H: Host> Agent<H> {
    /// Uses the servers from the last time.
    pub(super) fn restore_servers(&mut self) {
        // Until 0.1 there was only one.
        let old = self.data_dir.join("server.json");
        let before: Access = store::load(&old).unwrap_or_default();
        let mut servers: Vec<Saved> = store::load(&file(&self.data_dir)).unwrap_or_default();
        let moves = !before.device.is_empty() && servers.is_empty();
        if moves {
            servers.push(Saved {
                access: before,
                ..Saved::default()
            });
        }
        for saved in servers {
            let key = self.host.secret(&saved.access.device);
            if let Err(problem) = self.use_server(saved, key, None) {
                self.problem = Some(problem);
                return;
            }
        }
        if moves && self.save_servers().is_ok() {
            _ = std::fs::remove_file(old);
        }
        for kept in store::load::<Vec<Kept>>(&uploads(&self.data_dir)).unwrap_or_default() {
            let first = self.servers.first().map(|online| online.shown.id.clone());
            let server = Some(kept.server).filter(|server| !server.is_empty()).or(first);
            let Some(server) = server.filter(|server| self.online(server).is_ok_and(|online| online.has_key)) else {
                continue;
            };
            self.count += 1;
            let id = format!("link-{}", self.count);
            let name = self.server_name(&server);
            let share = Share {
                server,
                paths: kept.paths.clone(),
                wish: Wish {
                    zip: kept.zip,
                    // Only says that there is one.
                    password: kept.password.then(String::new),
                    lifetime: kept.lifetime,
                    encrypt: kept.reserved.secret.is_some(),
                    ..Wish::default()
                },
                reserved: Some((kept.reserved, kept.made)),
            };
            let mut running = Running::sharing(id.clone(), name, share);
            running.paused = kept.paused;
            self.add(running);
            self.collect(id, kept.paths);
        }
    }

    fn online(&mut self, server: &str) -> Result<&mut Online, String> {
        let problem = match self.servers.is_empty() {
            true => "Connect a server first",
            false => "This server is not connected any more",
        };
        let mut servers = self.servers.iter_mut();
        servers.find(|online| online.shown.id == server).ok_or(problem.into())
    }

    fn server_name(&mut self, server: &str) -> String {
        let online = self.online(server);
        online.map(|online| online.shown.name.clone()).unwrap_or_default()
    }

    fn save_servers(&self) -> Result<(), String> {
        let servers = self.servers.iter().map(|online| Saved {
            access: online.server.access(),
            heard: online.heard,
            inboxes: online.inboxes.clone(),
        });
        store::save(&file(&self.data_dir), &servers.collect::<Vec<_>>())
            .map_err(|error| format!("The connection cannot be saved ({})", bf_core::text::reason(&error)))
    }

    /// Without a key it only stays in the list. `place`: where it goes there, otherwise to the end
    fn use_server(&mut self, saved: Saved, key: Option<String>, place: Option<usize>) -> Result<(), String> {
        let http = Http::new().map_err(|fail| fail.to_string())?;
        let mut shown = bf_ipc::Server {
            id: saved.access.device.clone(),
            name: saved.access.name.clone(),
            address: saved.access.address.clone(),
            ..bf_ipc::Server::default()
        };
        let has_key = key.is_some();
        let server = Arc::new(Server::new(http, saved.access, key.unwrap_or_default()));
        let (hello, heard) = watch::channel(self.hello());
        let hurry = Arc::new(Notify::new());
        let task = if has_key {
            let id = shown.id.clone();
            tokio::spawn(listen(id, server.clone(), heard, hurry.clone(), self.inputs.clone()))
        } else {
            shown.way = Way::Lost("The key for this server is missing on this computer. Connect again".into());
            tokio::spawn(async {})
        };
        let online = Online {
            server,
            has_key,
            shown,
            heard: saved.heard,
            inboxes: saved.inboxes,
            hello,
            hurry,
            task: task.abort_handle(),
            looks: None,
            offers: HashMap::new(),
        };
        let place = place.unwrap_or(self.servers.len()).min(self.servers.len());
        self.servers.insert(place, online);
        Ok(())
    }

    fn hello(&self) -> (String, bool) {
        let settings = &self.settings;
        (settings.shown_name().to_owned(), settings.online && settings.welcomed)
    }

    /// After a change of the settings, or when somebody looks.
    pub(super) fn greet_servers(&mut self) {
        let hello = self.hello();
        for online in &self.servers {
            online.hello.send_if_modified(|before| {
                let new = *before != hello;
                before.clone_from(&hello);
                new
            });
            online.hurry.notify_one();
        }
    }

    pub(super) fn connect(
        &mut self,
        address: String,
        code: String,
        instead: Option<String>,
        reply: oneshot::Sender<Reply>,
    ) {
        if instead.as_ref().is_some_and(|server| self.is_sharing(server)) {
            _ = reply.send(answer(Err(STILL_RUNNING.into())));
            return;
        }
        let (name, inputs) = (self.settings.shown_name().to_owned(), self.inputs.clone());
        tokio::spawn(async move {
            let work = async { bf_client::pair(&Http::new()?, &address, &code, &name).await };
            let result = work.await.map_err(|fail| fail.to_string());
            _ = inputs.send(Input::Paired(result, instead, reply));
        });
    }

    pub(super) fn paired(
        &mut self,
        result: Result<(Access, String), String>,
        instead: Option<String>,
        reply: oneshot::Sender<Reply>,
    ) {
        let result = result.and_then(|(access, key)| {
            // The same server twice would only be confusing.
            let same = |online: &&Online| {
                instead.as_ref() == Some(&online.shown.id) || online.server.access().address == access.address
            };
            let old = self.servers.iter().find(same).map(|online| online.shown.id.clone());
            let old = old.filter(|old| !self.is_sharing(old));
            let place = old.and_then(|old| self.forget_server(&old));
            let id = access.device.clone();
            self.host.set_secret(&id, Some(&key))?;
            let saved = Saved {
                access,
                ..Saved::default()
            };
            self.use_server(saved, Some(key), place)?;
            self.save_servers()?;
            Ok(Some(id))
        });
        _ = reply.send(answer(result));
    }

    pub(super) fn disconnect(&mut self, server: &str) -> Result<(), String> {
        if self.is_sharing(server) {
            return Err(STILL_RUNNING.into());
        }
        self.forget_server(server);
        self.save_servers()
    }

    fn is_sharing(&self, server: &str) -> bool {
        self.transfers.iter().any(|transfer| {
            let share = transfer.share.as_ref();
            share.is_some_and(|share| share.server == server) && !transfer.shown.stage.is_over()
        })
    }

    /// Returns its place in the list.
    fn forget_server(&mut self, server: &str) -> Option<usize> {
        let place = self.servers.iter().position(|online| online.shown.id == server)?;
        let online = self.servers.remove(place);
        self.shelves.remove(server);
        _ = self.host.set_secret(server, None);
        if online.has_key {
            let server = online.server.clone();
            // The server may be away. Then somebody can remove this computer on its website.
            tokio::spawn(async move {
                _ = tokio::time::timeout(Duration::from_secs(20), server.leave()).await;
            });
        }
        Some(place)
    }

    pub(super) fn away(&mut self, server: &str, fail: &Fail) {
        if let Ok(online) = self.online(server) {
            online.shown.way = Way::Lost(if fail.is_unknown_device() {
                "It does not know this computer any more. Connect again".into()
            } else {
                fail.to_string()
            });
        }
    }

    pub(super) fn news(&mut self, server: &str, news: News) {
        let folder = self.settings.folder_now();
        let Some(online) = self.servers.iter_mut().find(|online| online.shown.id == server) else {
            return;
        };
        let mut save = false;
        let shown = &mut online.shown;
        shown.room = news.room;
        if let Some(about) = &news.server {
            describe(shown, about);
            save = online.server.learn(about);
        }
        shown.way = if online.server.is_at_home() {
            Way::Home
        } else {
            Way::Internet
        };
        shown.address = online.server.address().unwrap_or_default();
        // Nothing has changed.
        if news.offers.is_none() {
            if save {
                _ = self.save_servers();
            }
            return;
        }
        let fresh = online.not_heard(&news.downloads);
        save |= fresh.is_some();
        let offers = news.offers.unwrap_or_default();
        online.offers.retain(|id, care| {
            let offer = offers.iter().find(|offer| offer.id == *id);
            match offer {
                Some(offer) => _ = care.ready.send_replace(offer.ready),
                None => care.left.cancel(),
            }
            offer.is_some()
        });
        for offer in offers {
            if online.offers.contains_key(&offer.id) {
                continue;
            }
            let mut care = Care {
                left: CancellationToken::new(),
                ready: watch::Sender::new(offer.ready),
                task: None,
            };
            let from = Outside {
                id: offer.id.clone(),
                from: offer.from.clone(),
                near: offer.near,
                files: offer
                    .files
                    .iter()
                    .map(|f| (f.path.clone(), f.size, f.modified))
                    .collect(),
                expected: (offer.expected && online.inboxes.values().any(|title| *title == offer.title)).then(|| {
                    // Everything that comes through one link stays together.
                    match offer.title.trim() {
                        "" => folder.clone(),
                        title => folder.join(bf_core::filename::local_name(title)),
                    }
                }),
            };
            let start = if offer.expected {
                let asked = self.node.ask_about(from.clone(), care.left.clone());
                Start::Expected(self.node.continue_with(from), asked)
            } else if offer.accepted {
                Start::Known(self.node.continue_with(from))
            } else {
                Start::New(self.node.ask_about(from, care.left.clone()))
            };
            let (left, ready, id) = (care.left.clone(), care.ready.subscribe(), offer.id.clone());
            let task = tokio::spawn(carry(online.server.clone(), offer, start, left, ready));
            care.task = Some(task.abort_handle());
            online.offers.insert(id, care);
        }
        if save {
            _ = self.save_servers();
        }
        if let Some(fresh) = fresh {
            self.tell_downloads(server, &fresh);
        }
    }

    fn tell_downloads(&mut self, server: &str, fresh: &[Pickup]) {
        let name = |pickup: &Pickup| link_name(&pickup.title, pickup.first.as_deref(), pickup.files);
        let mut names: Vec<_> = fresh.iter().map(name).collect();
        names.dedup();
        let (title, body) = match names.as_slice() {
            [] => return,
            [name] => (format!("Somebody downloads {name}"), "From your link".to_owned()),
            names => ("Somebody downloads from your links".to_owned(), names.join(", ")),
        };
        // The next one takes the place of this one.
        let id = format!("links-{server}");
        self.tell(Happening::Downloaded, &id, title, body, Buttons::Links);
    }

    /// Asks all servers for the links, unless they still think about the last question.
    pub(super) fn fetch_links(&mut self) {
        self.links_at = tokio::time::Instant::now() + EVERY_LOOK;
        for online in self.servers.iter_mut().filter(|online| online.has_key) {
            if online.looks.as_ref().is_some_and(|task| !task.is_finished()) {
                continue;
            }
            let (server, id, inputs) = (online.server.clone(), online.shown.id.clone(), self.inputs.clone());
            let task = tokio::spawn(async move {
                let shelf = match tokio::try_join!(server.links(), server.inboxes()) {
                    Ok((links, inboxes)) => {
                        let mine = |inbox: &Inbox| inbox.device.as_ref() == Some(&id);
                        Ok((links, inboxes.into_iter().filter(mine).collect()))
                    }
                    Err(fail) => Err(fail.to_string()),
                };
                _ = inputs.send(Input::Links(id, shelf));
            });
            online.looks = Some(task.abort_handle());
        }
    }

    /// The server knows neither the key nor the names of an encrypted link. The history of this computer does.
    pub(super) fn complete(&self, shelf: &mut Shelf) {
        let Ok((links, _)) = shelf else { return };
        if !links.iter().any(|link| link.encrypted) {
            return;
        }
        let history = bf_core::history::History::new(self.data_dir.join("history.json"));
        let entries = history.entries().unwrap_or_default();
        for link in links.iter_mut().filter(|link| link.encrypted) {
            let mine = entries.iter().find_map(|entry| {
                let whole = entry.link.as_ref()?;
                (whole.split_once('#')?.0 == link.url).then_some((whole, entry))
            });
            match mine {
                Some((whole, entry)) => {
                    link.url.clone_from(whole);
                    link.title = link_name("", entry.names.first().map(String::as_str), entry.files);
                }
                None => link.title = "Encrypted link".into(),
            }
        }
    }

    /// After a change, an answer that is on its way may be from before it.
    pub(super) fn fetch_links_again(&mut self) {
        for task in self.servers.iter_mut().filter_map(|online| online.looks.take()) {
            task.abort();
        }
        self.fetch_links();
    }

    pub(super) fn shown_links(&self) -> Option<bf_ipc::Links> {
        if self.shelves.is_empty() && !self.servers.is_empty() || !self.looks_at_links {
            return None;
        }
        let mut shown = bf_ipc::Links::default();
        for online in &self.servers {
            let server = &online.shown.id;
            match self.shelves.get(server) {
                Some(Ok((links, inboxes))) => {
                    shown.links.extend(links.iter().map(|link| show_link(server, link)));
                    shown.inboxes.extend(inboxes.iter().map(|inbox| bf_ipc::Inbox {
                        server: server.clone(),
                        id: inbox.id.clone(),
                        url: inbox.url.clone(),
                        title: inbox.title.clone(),
                        uploads: inbox.uploads,
                        expires: inbox.expires,
                    }));
                }
                Some(Err(problem)) => shown.problems.push((online.shown.name.clone(), problem.clone())),
                None => {}
            }
        }
        shown.links.sort_by_key(|link| std::cmp::Reverse(link.created));
        Some(shown)
    }

    /// Does something on a server, and answers when it is done.
    pub(super) fn with_server<F: Future<Output = Result<Option<String>, Fail>> + Send + 'static>(
        &mut self,
        server: &str,
        reply: oneshot::Sender<Reply>,
        work: impl FnOnce(Arc<Server>) -> F,
    ) {
        let work = match self.online(server) {
            Ok(online) => work(online.server.clone()),
            Err(problem) => {
                _ = reply.send(answer(Err(problem)));
                return;
            }
        };
        let inputs = self.inputs.clone();
        tokio::spawn(async move {
            let result = work.await.map_err(|fail| fail.to_string());
            _ = inputs.send(Input::Changed(result, reply));
        });
    }

    /// A link where others send files to this computer
    pub(super) fn open_inbox(
        &mut self,
        server: String,
        title: String,
        lifetime: Option<i64>,
        reply: oneshot::Sender<Reply>,
    ) {
        let access = match self.online(&server) {
            Ok(online) => online.server.clone(),
            Err(problem) => {
                _ = reply.send(answer(Err(problem)));
                return;
            }
        };
        let inputs = self.inputs.clone();
        tokio::spawn(async move {
            let result = access.open_inbox(&title, lifetime).await;
            let result = result.map_err(|fail| fail.to_string());
            _ = inputs.send(Input::Opened(server, title, result, reply));
        });
    }

    pub(super) fn opened(
        &mut self,
        server: &str,
        title: &str,
        result: Result<String, String>,
        reply: oneshot::Sender<Reply>,
    ) {
        if let (Ok(id), Ok(online)) = (&result, self.online(server)) {
            // As the server keeps it
            let title: String = title.chars().filter(|c| !c.is_control()).take(200).collect();
            online.inboxes.insert(id.clone(), title.trim().to_owned());
            // Without it, the person is asked after a restart.
            _ = self.save_servers();
        }
        self.fetch_links_again();
        _ = reply.send(answer(result.map(Some)));
    }

    /// What still comes through it needs a yes again.
    pub(super) fn forget_inbox(&mut self, server: &str, inbox: &str) {
        if let Ok(online) = self.online(server)
            && online.inboxes.remove(inbox).is_some()
        {
            _ = self.save_servers();
        }
    }

    // Links

    pub(super) fn share(
        &mut self,
        server: &str,
        paths: Vec<PathBuf>,
        mut wish: Wish,
    ) -> Result<Option<String>, String> {
        let online = self.online(server)?;
        if paths.is_empty() {
            return Err("Choose files first".into());
        }
        if !online.shown.uploads && !online.shown.version.is_empty() {
            return Err(format!("Only admins can upload to {}", online.shown.name));
        }
        let anonymous = self.settings.shown_name() == bf_core::settings::ANONYMOUS;
        wish.sender = (!anonymous).then(|| self.settings.shown_name().to_owned());
        let share = Share {
            server: server.to_owned(),
            paths: paths.clone(),
            wish,
            reserved: None,
        };
        self.count += 1;
        let id = format!("link-{}", self.count);
        let name = self.server_name(server);
        self.add(Running::sharing(id.clone(), name, share));
        self.collect(id.clone(), paths);
        if self.settings.link_server != server {
            self.settings.link_server = server.to_owned();
            // It is only a comfort for the next time.
            _ = bf_core::settings::save(&self.data_dir, &self.settings);
        }
        Ok(Some(id))
    }

    /// The files are listed, so the upload can start, or go on after a restart.
    pub(super) fn upload(&mut self, id: &str, selection: Selection) {
        let pace: Pace = Arc::new(self.node.pace());
        let inputs = self.inputs.clone();
        let Ok(transfer) = self.transfer(id) else { return };
        let Some(share) = transfer.share.clone() else { return };
        let server = self.online(&share.server).map(|online| online.server.clone());
        let Ok(transfer) = self.transfer(id) else { return };
        let server = match server {
            Ok(server) => server,
            Err(problem) => return transfer.end(Stage::Failed(problem)),
        };
        let made = waiting::fingerprint(&selection);
        // Links have no empty folders.
        let list: Vec<_> = selection.files.into_iter().filter(|file| !file.dir).collect();
        if share.reserved.as_ref().is_some_and(|(_, before)| *before != made) {
            let (reserved, _) = share.reserved.expect("just looked");
            tokio::spawn(async move { server.withdraw(&reserved.id).await });
            transfer.share.as_mut().expect("just looked").reserved = None;
            let fail = Fail::Local(
                "The files were changed or moved while Bulkferry was not running. Try again to send what is there now"
                    .into(),
            );
            return self.shared(id, Err(fail));
        }
        transfer.shown.failed = selection
            .skipped
            .iter()
            .map(|(path, reason)| (path.display().to_string(), reason.clone()))
            .collect();
        if list.is_empty() {
            return transfer.end(Stage::Failed("There are no files in it that can be read".into()));
        }
        transfer.set_files(
            (0..)
                .zip(&list)
                .map(|(id, file)| OfferedFile {
                    id,
                    path: file.path.clone(),
                    size: Some(file.size),
                    dir: false,
                })
                .collect(),
        );
        transfer.shown.total = list.iter().map(|file| file.size).sum();
        let cancel = CancellationToken::new();
        transfer.cancel = Some(cancel.clone());
        let id = id.to_owned();
        let task = tokio::spawn(async move {
            let known = share.reserved.is_some();
            let work = async {
                let reserved = match share.reserved {
                    Some((reserved, _)) => reserved,
                    None => tokio::select! {
                        reserved = server.reserve(&list, &share.wish) => reserved?,
                        () = cancel.cancelled() => return Err(Fail::Cancelled),
                    },
                };
                let upload = Upload::new(server.clone(), reserved.clone(), list, pace);
                let monitor = upload.monitor.clone();
                let share = reserved.id.clone();
                _ = inputs.send(Input::Uploading(id.clone(), reserved, made, monitor));
                let result = upload.run(known, cancel).await;
                if result.as_ref().is_err_and(|fail| *fail != Fail::Cancelled) {
                    // Visitors should not wait for something that never comes.
                    _ = tokio::time::timeout(Duration::from_secs(10), server.withdraw(&share)).await;
                }
                result
            };
            let result = work.await;
            _ = inputs.send(Input::Shared(id, result));
        });
        transfer.task = Some(task.abort_handle());
    }

    pub(super) fn uploading(&mut self, id: &str, reserved: Reserved, made: String, monitor: Arc<Monitor>) {
        let Ok(transfer) = self.transfer(id) else { return };
        if transfer.shown.stage.is_over() {
            return;
        }
        if let Some(link) = &mut transfer.shown.link {
            link.url.clone_from(&reserved.url);
        }
        if let Some(share) = &mut transfer.share {
            share.reserved = Some((reserved, made));
        }
        transfer.source = Source::Uploading(monitor);
    }

    pub(super) fn shared(&mut self, id: &str, result: Result<Done, Fail>) {
        let Ok(transfer) = self.transfer(id) else { return };
        // The server may have a new name by now.
        let name = transfer.shown.other.name.clone();
        let stage = match &result {
            Ok(_) => Stage::Done,
            Err(Fail::Cancelled) => Stage::Cancelled,
            Err(Fail::Lost(_)) => Stage::Failed("The server does not answer. Try again later".into()),
            Err(fail) => Stage::Failed(fail.to_string()),
        };
        transfer.end(stage.clone());
        let share = transfer.share.as_mut().expect("this is a link");
        share.reserved = None;
        let (sources, zip) = (share.paths.clone(), share.wish.zip);
        let shown = &mut transfer.shown;
        let link = shown.link.get_or_insert_default();
        match &result {
            Ok(done) => {
                (link.url, link.expires) = (done.url.clone(), done.expires);
                shown.bytes = shown.total;
            }
            // It leads nowhere any more.
            Err(_) => link.url.clear(),
        }
        let (count, entry) = (
            shown.count,
            Entry {
                time: bf_core::now_ms(),
                direction: Direction::Sent,
                device: String::new(),
                device_name: name,
                names: shown
                    .files
                    .iter()
                    .take(MAX_NAMES)
                    .map(|file| file.path.clone())
                    .collect(),
                files: shown.count,
                bytes: shown.bytes,
                sources,
                zip,
                folder: None,
                link: result.as_ref().ok().map(|done| done.url.clone()),
                problem: match stage {
                    Stage::Done => None,
                    Stage::Failed(reason) => Some(reason),
                    _ => Some(CANCELLED.into()),
                },
            },
        );
        self.node.note(entry);
        match result {
            Ok(done) => {
                let copied = self.host.copy(&done.url).is_ok();
                let body = if copied {
                    "It is copied. Paste it wherever you want"
                } else {
                    ""
                };
                let title = "Your link is ready".to_owned();
                self.tell(Happening::LinkReady, id, title, body.into(), Buttons::CopyLink);
            }
            Err(Fail::Cancelled) => {}
            Err(fail) => {
                let title = format!("No link for {}", files(count.max(1)));
                self.tell(Happening::Failed, id, title, fail.to_string(), Buttons::Retry);
            }
        }
    }

    /// The same link once more, after a problem.
    pub(super) fn share_again(&mut self, id: &str) -> Result<Option<String>, String> {
        let transfer = self.transfer(id)?;
        let share = transfer.share.clone().ok_or("This was no link")?;
        if !transfer.shown.stage.is_over() {
            return Ok(None);
        }
        // Nobody wrote the password down, and a link without one would be a bad surprise.
        if share.wish.password.as_deref() == Some("") {
            return Err("The password was not kept. Choose the files again, and set a new one".into());
        }
        let shown = &mut transfer.shown;
        (shown.stage, shown.bytes) = (Stage::Connecting, 0);
        shown.failed.clear();
        self.host.withdraw(id);
        self.collect(id.to_owned(), share.paths);
        Ok(None)
    }

    pub(super) fn copy_link(&mut self, id: &str) -> Result<(), String> {
        let link = self
            .transfer(id)?
            .shown
            .link
            .as_ref()
            .filter(|link| !link.url.is_empty());
        let url = link.ok_or("There is no link yet")?.url.clone();
        self.host.copy(&url)?;
        self.host.withdraw(id);
        Ok(())
    }

    /// Writes down what has to go on after a restart.
    pub(super) fn keep_uploads(&mut self) {
        let kept: Vec<Kept> = self
            .transfers
            .iter()
            .filter(|transfer| !transfer.shown.stage.is_over())
            .filter_map(|transfer| {
                let share = transfer.share.as_ref()?;
                let (reserved, made) = share.reserved.clone()?;
                Some(Kept {
                    server: share.server.clone(),
                    paused: transfer.paused,
                    reserved,
                    paths: share.paths.clone(),
                    zip: share.wish.zip,
                    password: share.wish.password.is_some(),
                    lifetime: share.wish.lifetime,
                    made,
                })
            })
            .collect();
        if kept != self.kept {
            _ = store::save(&uploads(&self.data_dir), &kept);
            self.kept = kept;
        }
    }
}

/// The title, or what is in it
fn link_name(title: &str, first: Option<&str>, count: usize) -> String {
    match (title.trim(), first) {
        ("", Some(first)) if count == 1 => first.rsplit('/').next().unwrap_or(first).to_owned(),
        // The folder says more than one of the files in it.
        ("", Some(first)) => match first.split_once('/') {
            Some((folder, _)) => folder.to_owned(),
            None => format!("{first} and {} more", count.saturating_sub(1)),
        },
        ("", None) => files(count),
        (title, _) => title.to_owned(),
    }
}

fn show_link(server: &str, link: &MyLink) -> bf_ipc::MyLink {
    let percent = (link.received * 100).checked_div(link.size).unwrap_or(0);
    bf_ipc::MyLink {
        server: server.to_owned(),
        id: link.id.clone(),
        url: link.url.clone(),
        name: link_name(&link.title, link.first.as_deref(), link.files),
        life: match link.status.as_str() {
            "ready" => Life::Ready,
            "uploading" => Life::Uploading(percent.min(100) as u8),
            "revoked" => Life::Withdrawn(link.purge),
            _ => Life::Over,
        },
        files: link.files,
        bytes: link.size,
        password: link.password,
        encrypted: link.encrypted,
        from: link.received_files.then(|| link.sender.clone()),
        downloads: link.downloads,
        created: link.created,
        expires: link.expires,
        opens: link.opens,
    }
}

fn describe(shown: &mut bf_ipc::Server, about: &About) {
    let about = about.clone();
    (shown.name, shown.version, shown.user) = (about.name, about.app, about.user);
    (shown.uploads, shown.anonymous, shown.max_size) = (about.uploads, about.anonymous, about.max_size);
    shown.encrypted = about.encrypted;
    (shown.default_lifetime, shown.max_lifetime) = (about.default_lifetime, about.max_lifetime);
}

/// Stays connected. The server answers at once if something is new, otherwise every 50 seconds.
async fn listen(
    id: String,
    server: Arc<Server>,
    mut hello: watch::Receiver<(String, bool)>,
    hurry: Arc<Notify>,
    inputs: mpsc::UnboundedSender<Input>,
) {
    let mut line: Option<Line> = None;
    let mut seen: Option<String> = None;
    let mut pause = FIRST_PAUSE;
    loop {
        let (name, receiving) = hello.borrow_and_update().clone();
        let result = tokio::select! {
            result = server.news(&mut line, seen.as_deref(), &name, receiving) => Some(result),
            changed = hello.changed() => match changed {
                Ok(()) => None,
                Err(_) => return,
            },
        };
        match result {
            // The connection is still busy with the old question.
            None => line = None,
            Some(Ok(news)) => {
                (seen, pause) = (Some(news.version.clone()), FIRST_PAUSE);
                _ = inputs.send(Input::News(id.clone(), news));
            }
            Some(Err(fail)) => {
                let wait = if fail.is_unknown_device() {
                    HOPELESS_PAUSE
                } else {
                    pause
                };
                (line, seen) = (None, None);
                _ = inputs.send(Input::ServerAway(id.clone(), fail));
                tokio::select! {
                    () = tokio::time::sleep(wait) => pause = (pause * 2).min(LONGEST_PAUSE),
                    () = hurry.notified() => pause = FIRST_PAUSE,
                }
            }
        }
    }
}

enum Start {
    New(BoxFuture<Result<Parcel, Result<Reason, Error>>>),
    /// Accepted before a restart
    Known(BoxFuture<Option<Parcel>>),
    /// Asked for here, and perhaps begun before a restart
    Expected(
        BoxFuture<Option<Parcel>>,
        BoxFuture<Result<Parcel, Result<Reason, Error>>>,
    ),
}

/// Takes care of one offer from the website, from the question to the finished files.
async fn carry(
    server: Arc<Server>,
    offer: Offer,
    start: Start,
    left: CancellationToken,
    mut ready: watch::Receiver<bool>,
) {
    let started = match start {
        Start::Known(parcel) => match parcel.await {
            Some(parcel) => Ok(parcel),
            None => return refuse(&server, &offer.id, "fail").await,
        },
        Start::New(asked) => asked.await,
        Start::Expected(known, asked) => match known.await {
            Some(parcel) => Ok(parcel),
            None => asked.await,
        },
    };
    let parcel = match started {
        Ok(parcel) => parcel,
        Err(Ok(Reason::Expired)) => return refuse(&server, &offer.id, "expire").await,
        Err(Ok(Reason::NoSpace | Reason::Failed)) => return refuse(&server, &offer.id, "fail").await,
        Err(Ok(_)) => return refuse(&server, &offer.id, "decline").await,
        // It is gone on the server.
        Err(Err(_)) => return,
    };
    let work = async {
        // The server waits for no answer about files that came through a link.
        if !offer.accepted && !offer.expected {
            let wanted = parcel.wanted();
            let ids: Vec<String> = wanted.iter().map(|id| offer.files[*id as usize].id.clone()).collect();
            let some = (ids.len() < offer.files.len()).then_some(ids.as_slice());
            insist(|| server.accept(&offer.id, some)).await?;
        }
        // The sender uploads now.
        ready.wait_for(|ready| *ready).await.map_err(|_| Fail::Cancelled)?;
        for _ in 0..3 {
            fetch(&server, &offer, &parcel).await?;
            if parcel.finish() {
                return insist(|| server.taken(&offer.id)).await;
            }
        }
        Err(Fail::Local("The server always misses something".into()))
    };
    let (error, why) = tokio::select! {
        result = work => match result {
            Ok(()) => return,
            Err(Fail::Cancelled) => (Error::Cancelled { by_other: true }, None),
            Err(fail) => (Error::Local(fail.to_string()), Some("fail")),
        },
        error = parcel.stopped() => {
            let own = matches!(error, Error::Cancelled { .. });
            (error, Some(if own { "decline" } else { "fail" }))
        }
        () = left.cancelled() => (Error::Cancelled { by_other: true }, None),
    };
    // Does nothing if everything was saved before.
    parcel.give_up(&error).await;
    if let Some(why) = why {
        refuse(&server, &offer.id, why).await;
    }
}

async fn refuse(server: &Server, offer: &str, why: &str) {
    _ = insist(|| server.refuse(offer, why)).await;
}

/// Tries for some minutes, because the connection can break at any time.
async fn insist<F: Future<Output = Result<(), Fail>>>(ask: impl Fn() -> F) -> Result<(), Fail> {
    let mut pause = Duration::from_secs(1);
    loop {
        match ask().await {
            Err(fail) if fail.may_pass() && pause < Duration::from_secs(200) => {
                tokio::time::sleep(pause).await;
                pause *= 2;
            }
            result => return result,
        }
    }
}

/// Loads everything that is missing.
async fn fetch(server: &Arc<Server>, offer: &Offer, parcel: &Parcel) -> Result<(), Fail> {
    let mut pieces = BTreeSet::new();
    for (file, from, to) in parcel.missing() {
        pieces.extend((from / Server::PIECE..to.div_ceil(Server::PIECE)).map(|n| (file, n)));
    }
    let queue = Arc::new(Mutex::new(pieces.into_iter().collect::<VecDeque<_>>()));
    let mut lanes = JoinSet::new();
    for _ in 0..LANES {
        let (server, parcel, queue) = (server.clone(), parcel.clone(), queue.clone());
        let (id, files) = (
            offer.id.clone(),
            offer.files.iter().map(|f| f.id.clone()).collect::<Vec<_>>(),
        );
        lanes.spawn(async move {
            let mut line = None;
            loop {
                let Some((file, n)) = queue.lock().unwrap().pop_front() else {
                    return Ok(());
                };
                let mut pause = Duration::from_secs(1);
                let data = loop {
                    match server.piece(&mut line, &id, &files[file as usize], n).await {
                        Err(fail) if fail.may_pass() => {
                            parcel.pause();
                            tokio::time::sleep(pause).await;
                            pause = (pause * 2).min(Duration::from_secs(15));
                        }
                        result => break result?,
                    }
                };
                let to = parcel.clone();
                let stored = tokio::task::spawn_blocking(move || to.store(file, n * Server::PIECE, &data));
                match stored.await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => return Err(Fail::Local(error.to_string())),
                    Err(error) => return Err(Fail::Local(format!("Bulkferry has a problem: {error}"))),
                }
            }
        });
    }
    while let Some(result) = lanes.join_next().await {
        result.map_err(|error| Fail::Local(format!("Bulkferry has a problem: {error}")))??;
    }
    Ok(())
}
