//! The server: the connection to it, links, and files that come from its website.

use super::{Agent, Input, answer};
use crate::transfers::{Running, Share, Source};
use crate::{Buttons, Host, waiting};
use bs_client::{About, Access, Done, Fail, Http, Line, Monitor, News, Offer, Pace, Reserved, Server, Upload, Wish};
use bs_core::history::{CANCELLED, Direction, Entry, MAX_NAMES};
use bs_core::settings::Happening;
use bs_core::sources::Selection;
use bs_core::store;
use bs_core::text::files;
use bs_ipc::{Reply, Stage, Way};
use bs_lan::{BoxFuture, Error, OfferedFile, Outside, Parcel, Reason};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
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

/// An upload that goes on after a restart. The password is not in here, the server knows it already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    reserved: Reserved,
    paths: Vec<PathBuf>,
    zip: bool,
    password: bool,
    lifetime: Option<i64>,
    made: String,
}

pub struct Online {
    server: Arc<Server>,
    pub shown: bs_ipc::Server,
    /// Name, and whether others may send files here
    hello: watch::Sender<(String, bool)>,
    /// Ends a break between two tries
    hurry: Arc<Notify>,
    task: tokio::task::AbortHandle,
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
    data_dir.join("server.json")
}

fn uploads(data_dir: &Path) -> PathBuf {
    data_dir.join("uploads.json")
}

impl<H: Host> Agent<H> {
    /// Uses the server from the last time.
    pub(super) fn restore_server(&mut self) {
        let access: Access = store::load(&file(&self.data_dir)).unwrap_or_default();
        if access.device.is_empty() {
            return;
        }
        let Some(key) = self.host.secret(&access.device) else {
            self.lost_server = Some(access.name);
            return;
        };
        if let Err(problem) = self.use_server(access, key) {
            self.problem = Some(problem);
            return;
        }
        for kept in store::load::<Vec<Kept>>(&uploads(&self.data_dir)).unwrap_or_default() {
            self.count += 1;
            let id = format!("link-{}", self.count);
            let share = Share {
                paths: kept.paths.clone(),
                wish: Wish {
                    zip: kept.zip,
                    // Only says that there is one.
                    password: kept.password.then(String::new),
                    lifetime: kept.lifetime,
                    ..Wish::default()
                },
                reserved: Some((kept.reserved, kept.made)),
            };
            let name = self.server_name();
            self.add(Running::sharing(id.clone(), name, share));
            self.collect(id, kept.paths);
        }
    }

    fn server_name(&self) -> String {
        self.online
            .as_ref()
            .map(|online| online.shown.name.clone())
            .unwrap_or_default()
    }

    fn use_server(&mut self, access: Access, key: String) -> Result<(), String> {
        let http = Http::new().map_err(|fail| fail.to_string())?;
        let shown = bs_ipc::Server {
            name: access.name.clone(),
            address: access.address.clone(),
            ..bs_ipc::Server::default()
        };
        let server = Arc::new(Server::new(http, access, key));
        let (hello, heard) = watch::channel(self.hello());
        let hurry = Arc::new(Notify::new());
        let task = tokio::spawn(listen(server.clone(), heard, hurry.clone(), self.inputs.clone()));
        self.lost_server = None;
        self.online = Some(Online {
            server,
            shown,
            hello,
            hurry,
            task: task.abort_handle(),
            offers: HashMap::new(),
        });
        Ok(())
    }

    fn hello(&self) -> (String, bool) {
        let settings = &self.settings;
        (settings.shown_name().to_owned(), settings.online && settings.welcomed)
    }

    /// After a change of the settings, or when somebody looks.
    pub(super) fn greet_server(&mut self) {
        let hello = self.hello();
        if let Some(online) = &self.online {
            online.hello.send_if_modified(|before| {
                let new = *before != hello;
                *before = hello;
                new
            });
            online.hurry.notify_one();
        }
    }

    pub(super) fn connect(&mut self, address: String, code: String, reply: oneshot::Sender<Reply>) {
        if self.is_sharing() {
            _ = reply.send(answer(Err("An upload is still running. Cancel it first".into())));
            return;
        }
        let (name, inputs) = (self.settings.shown_name().to_owned(), self.inputs.clone());
        tokio::spawn(async move {
            let work = async { bs_client::pair(&Http::new()?, &address, &code, &name).await };
            let result = work.await.map_err(|fail| fail.to_string());
            _ = inputs.send(Input::Paired(result, reply));
        });
    }

    pub(super) fn paired(&mut self, result: Result<(Access, String), String>, reply: oneshot::Sender<Reply>) {
        let result = result.and_then(|(access, key)| {
            self.forget_server();
            self.host.set_secret(&access.device, Some(&key))?;
            store::save(&file(&self.data_dir), &access)
                .map_err(|error| format!("The connection cannot be saved ({})", bs_core::text::reason(&error)))?;
            self.use_server(access, key)
        });
        _ = reply.send(answer(result.map(|()| None)));
    }

    pub(super) fn disconnect(&mut self) -> Result<(), String> {
        if self.is_sharing() {
            return Err("An upload is still running. Cancel it first".into());
        }
        self.forget_server();
        Ok(())
    }

    fn is_sharing(&self) -> bool {
        let sharing = |transfer: &Running| transfer.share.is_some() && !transfer.shown.stage.is_over();
        self.transfers.iter().any(sharing)
    }

    fn forget_server(&mut self) {
        let access: Access = store::load(&file(&self.data_dir)).unwrap_or_default();
        if !access.device.is_empty() {
            _ = self.host.set_secret(&access.device, None);
            _ = std::fs::remove_file(file(&self.data_dir));
        }
        // Uploads that wait for the old server mean nothing to another one.
        _ = std::fs::remove_file(uploads(&self.data_dir));
        self.kept.clear();
        self.lost_server = None;
        if let Some(online) = self.online.take() {
            let server = online.server.clone();
            // The server may be away. Then somebody can remove this computer on its website.
            tokio::spawn(async move {
                _ = tokio::time::timeout(Duration::from_secs(20), server.leave()).await;
            });
        }
    }

    pub(super) fn away(&mut self, fail: &Fail) {
        if let Some(online) = &mut self.online {
            online.shown.way = Way::Lost(if fail.is_unknown_device() {
                "It does not know this computer any more. Connect again".into()
            } else {
                fail.to_string()
            });
        }
    }

    pub(super) fn news(&mut self, news: News) {
        let Some(online) = &mut self.online else { return };
        let shown = &mut online.shown;
        shown.room = news.room;
        if let Some(about) = &news.server {
            describe(shown, about);
            if online.server.learn(about) {
                _ = store::save(&file(&self.data_dir), &online.server.access());
            }
        }
        shown.way = if online.server.is_at_home() {
            Way::Home
        } else {
            Way::Internet
        };
        shown.address = online.server.address().unwrap_or_default();
        let Some(offers) = news.offers else { return };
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
            };
            let start = if offer.accepted {
                Start::Known(self.node.continue_with(from))
            } else {
                Start::New(self.node.ask_about(from, care.left.clone()))
            };
            let (left, ready, id) = (care.left.clone(), care.ready.subscribe(), offer.id.clone());
            let task = tokio::spawn(carry(online.server.clone(), offer, start, left, ready));
            care.task = Some(task.abort_handle());
            online.offers.insert(id, care);
        }
    }

    // Links

    pub(super) fn share(&mut self, paths: Vec<PathBuf>, mut wish: Wish) -> Result<Option<String>, String> {
        let online = self.online.as_ref().ok_or("Connect a server first")?;
        if paths.is_empty() {
            return Err("Choose files first".into());
        }
        if !online.shown.uploads && !online.shown.version.is_empty() {
            return Err(format!("Only admins can upload to {}", online.shown.name));
        }
        let anonymous = self.settings.shown_name() == bs_core::settings::ANONYMOUS;
        wish.sender = (!anonymous).then(|| self.settings.shown_name().to_owned());
        let share = Share {
            paths: paths.clone(),
            wish,
            reserved: None,
        };
        self.count += 1;
        let id = format!("link-{}", self.count);
        let name = self.server_name();
        self.add(Running::sharing(id.clone(), name, share));
        self.collect(id.clone(), paths);
        Ok(Some(id))
    }

    /// The files are listed, so the upload can start, or go on after a restart.
    pub(super) fn upload(&mut self, id: &str, selection: Selection) {
        let pace: Pace = Arc::new(self.node.pace());
        let server = self.online.as_ref().map(|online| online.server.clone());
        let inputs = self.inputs.clone();
        let Ok(transfer) = self.transfer(id) else { return };
        let (Some(share), Some(server)) = (transfer.share.clone(), server) else {
            return transfer.end(Stage::Failed("There is no server any more".into()));
        };
        let made = waiting::fingerprint(&selection);
        // Links have no empty folders.
        let list: Vec<_> = selection.files.into_iter().filter(|file| !file.dir).collect();
        if share.reserved.as_ref().is_some_and(|(_, before)| *before != made) {
            let (reserved, _) = share.reserved.expect("just looked");
            tokio::spawn(async move { server.withdraw(&reserved.id).await });
            transfer.share.as_mut().expect("just looked").reserved = None;
            let fail = Fail::Local(
                "The files were changed or moved while BulkShare was not running. Try again to send what is there now"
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
        tokio::spawn(async move {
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
        let name = self.server_name();
        let Ok(transfer) = self.transfer(id) else { return };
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
                time: bs_core::now_ms(),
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

fn describe(shown: &mut bs_ipc::Server, about: &About) {
    let about = about.clone();
    (shown.name, shown.version, shown.user) = (about.name, about.app, about.user);
    (shown.uploads, shown.anonymous, shown.max_size) = (about.uploads, about.anonymous, about.max_size);
    (shown.default_lifetime, shown.max_lifetime) = (about.default_lifetime, about.max_lifetime);
}

/// Stays connected. The server answers at once if something is new, otherwise every 50 seconds.
async fn listen(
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
                _ = inputs.send(Input::News(news));
            }
            Some(Err(fail)) => {
                let wait = if fail.is_unknown_device() {
                    HOPELESS_PAUSE
                } else {
                    pause
                };
                (line, seen) = (None, None);
                _ = inputs.send(Input::ServerAway(fail));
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
}

/// Takes care of one offer from the website, from the question to the finished files.
async fn carry(
    server: Arc<Server>,
    offer: Offer,
    start: Start,
    left: CancellationToken,
    mut ready: watch::Receiver<bool>,
) {
    let parcel = match start {
        Start::Known(parcel) => match parcel.await {
            Some(parcel) => parcel,
            None => return refuse(&server, &offer.id, "fail").await,
        },
        Start::New(asked) => match asked.await {
            Ok(parcel) => parcel,
            Err(Ok(Reason::Expired)) => return refuse(&server, &offer.id, "expire").await,
            Err(Ok(Reason::NoSpace | Reason::Failed)) => return refuse(&server, &offer.id, "fail").await,
            Err(Ok(_)) => return refuse(&server, &offer.id, "decline").await,
            // It is gone on the server.
            Err(Err(_)) => return,
        },
    };
    let work = async {
        if !offer.accepted {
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
                    Err(error) => return Err(Fail::Local(format!("BulkShare has a problem: {error}"))),
                }
            }
        });
    }
    while let Some(result) = lanes.join_next().await {
        result.map_err(|error| Fail::Local(format!("BulkShare has a problem: {error}")))??;
    }
    Ok(())
}
