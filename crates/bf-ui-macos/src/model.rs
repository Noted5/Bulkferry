//! What the window knows, and what happens when somebody does something. The same decisions as in the Windows window.
//! Nothing here waits: what takes time or belongs to macOS leaves as an [`Effect`], and comes back as a [`Message`].

use crate::page::{Chooses, Typed};
use bf_core::devices::Trust;
use bf_core::history::Entry;
use bf_core::kind::Kind;
use bf_core::settings::{Existing, Settings, Shortcut, Sort, Theme, parse_limit, show_limit};
use bf_ipc::form::LinkForm;
use bf_ipc::words::split;
use bf_ipc::{Change, Command, Offer, Place, Push, Server, Show, Stage, State, Transfer, Way};
use std::path::PathBuf;

/// Speed limits to choose from, in bytes per second. 0 is none.
pub const LIMITS: [u64; 4] = [0, 2_000_000, 10_000_000, 50_000_000];

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    Welcome,
    Home,
    Send,
    Nearby,
    Address,
    /// Options for a new link
    Link,
    /// All servers, one of them, and connecting one. The ID is of a server that the new one takes the place of.
    Servers,
    Server(String),
    Connect(Option<String>),
    /// The own links, and one of them: the server and its ID there
    Links,
    MyLink(String, String),
    /// How long it goes on
    Extend(String, String),
    /// Links where others send files to this computer
    Inboxes,
    NewInbox,
    Inbox(String, String),
    /// A text to send.
    Write,
    /// The QR code for a phone.
    Guest,
    History,
    /// One entry of the history.
    Past(usize),
    Offer(String),
    Transfer(String),
    /// The files of a transfer
    Files(String),
    Text(String),
    Settings,
    Profile,
    Receiving,
    Kinds,
    Sending,
    Sounds,
    Notifications,
    Devices,
    Device(String),
    General,
}

impl Screen {
    /// How many steps it lies behind the first screen.
    fn depth(&self) -> u8 {
        match self {
            Self::Welcome => 0,
            Self::Home => 1,
            Self::Nearby
            | Self::Link
            | Self::Servers
            | Self::MyLink(..)
            | Self::NewInbox
            | Self::Inbox(..)
            | Self::Past(_)
            | Self::Files(_)
            | Self::Profile
            | Self::Receiving
            | Self::Sending
            | Self::Sounds
            | Self::Notifications
            | Self::Devices
            | Self::General => 3,
            Self::Address | Self::Kinds | Self::Device(_) | Self::Server(_) | Self::Extend(..) => 4,
            Self::Connect(_) => 5,
            // Everything that the first screen leads to.
            _ => 2,
        }
    }

    /// Shows something that only the servers know.
    fn needs_links(&self) -> bool {
        matches!(
            self,
            Self::Links | Self::MyLink(..) | Self::Extend(..) | Self::Inboxes | Self::NewInbox | Self::Inbox(..)
        )
    }

    /// Opens from the main screen like something that pops up. The settings are a place of their own, beside it.
    fn pops_up(&self) -> bool {
        self.depth() == 2 && *self != Self::Settings
    }
}

/// How the next page comes in
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Arrive {
    /// It is just there.
    #[default]
    Here,
    /// Opens from the main screen, and closes again
    Pop,
    Close,
    Deeper,
    Back,
}

/// What comes after an answer from the agent
#[derive(Debug, Clone, PartialEq)]
pub enum After {
    Nothing,
    Go(Screen),
    /// Go to the transfer that the answer names.
    Sent,
    /// The offer was declined.
    Declined,
    Say(&'static str),
    /// The text has arrived.
    Told,
    /// The server works. Files that wait for a link go on.
    Connected,
    /// A link for receiving is there, on this server.
    Opened(String),
}

/// What gets a folder of its own
#[derive(Debug, Clone, PartialEq)]
pub enum Own {
    Kind(Kind),
    Device(String),
}

/// What somebody chooses in a dialog of macOS
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Files,
    Folders,
    Picture,
    /// The folder for one offer, or for everything
    Target,
    Own(Own),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Push(Box<Push>),
    /// The answer of the agent, and the screen that asked
    Answer(After, Screen, Result<Option<String>, String>),
    Go(Screen),
    Back,
    /// Somebody can see the window, or it lies behind others.
    Seen(bool),
    /// The page has arrived.
    Settled,
    Dropped(Vec<PathBuf>),
    Hover(bool),
    Pick(Pick),
    Picked(Pick, Vec<PathBuf>),
    /// Somebody from the first screen gets the next files.
    To(String),
    /// Choose several people, or one of them.
    Several,
    Person(String),
    /// Go on with the text that was written.
    Words,
    Paste,
    Pasted(String),
    NoPicture,
    /// The own picture has changed.
    Picture(Result<(), String>),
    /// Open the page for a phone, with the chosen files.
    Invite,
    Past(Vec<Entry>),
    /// Put the files of an old transfer into the list.
    Again(usize),
    /// An own folder is not wanted any more.
    NoOwn(Kind),
    SaveLimit,
    /// Wait for new keys, and the keys
    Record(bool),
    Keys(Shortcut),
    Measured(PathBuf, u64, usize),
    Remove(usize),
    Typed(Typed, String),
    Choose(Chooses, usize),
    /// The main action of a page with a text field
    Enter,
    /// Whether these files of an offer are wanted
    Want(Vec<u32>, bool),
    Accept,
    Expand,
    Volume(u8),
    SaveVolume,
    Copy(String),
    Browse(String),
    Lock(bool),
    Encrypt(bool),
    Suggest,
    /// The server for the new link
    UseServer(String),
    /// Everything as it should be from now on
    Set(Box<Settings>),
    Do(Command, After),
}

/// Something for the program around the model
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Ask(Command, After, Screen),
    /// Save, and play the sound with the new volume afterwards.
    Volume(Box<Settings>),
    Pick(Pick),
    /// Read the history.
    Past,
    /// Count what is in a folder.
    Measure(PathBuf),
    Picture(PathBuf),
    NoPicture,
    Copy(String),
    Paste,
    Browse(String),
    /// Say this message later. A new one takes the place of the last.
    Later(Message, u64),
    /// The page has changed. After a moment comes [`Message::Settled`].
    Turn,
    /// Come to the front, or only show up.
    Front(Place),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    /// `None` while a folder is being counted
    pub size: Option<u64>,
    pub files: usize,
}

#[derive(Debug, Clone)]
pub struct Model {
    pub state: State,
    pub screen: Screen,
    pub arrive: Arrive,
    pub settled: bool,
    /// On top of everything, because somebody waits for an answer
    pub on_top: bool,
    /// Nobody here asked for this page. Then no key may press its main button by accident.
    pub unasked: bool,
    pub seen: bool,
    pub items: Vec<Item>,
    pub zip: bool,
    pub to: Option<String>,
    /// The text to send, instead of files
    pub words: Option<String>,
    /// People who all get it. `None` while a click on one is enough
    pub several: Option<Vec<String>>,
    /// Newest first
    pub past: Vec<Entry>,
    /// The offer that gets the folder that is being chosen
    folder_for: Option<String>,
    pub recording: bool,
    /// The field for an own speed limit is open.
    pub own_limit: bool,
    pub hover: bool,
    pub field: String,
    pub code: String,
    pub link_form: LinkForm,
    /// The ID of the server that gets the new link
    pub link_server: String,
    /// What went wrong or worked last, in words
    pub notice: Option<String>,
    /// The agent is working on the last request.
    pub busy: bool,
    /// Files of the current offer that are not wanted
    pub without: Vec<u32>,
    pub replace: bool,
    /// The offer that this window has answered itself
    answered: Option<String>,
    /// The second question before something is deleted
    pub expanded: bool,
    /// Counts changes of the own picture
    pub pictures: u32,
    effects: Vec<Effect>,
}

impl Model {
    pub fn new(state: State, show: Show, place: Place) -> Self {
        let welcomed = state.settings.welcomed;
        let mut model = Self {
            state,
            screen: if welcomed { Screen::Home } else { Screen::Welcome },
            arrive: Arrive::Here,
            settled: true,
            on_top: false,
            unasked: false,
            seen: true,
            items: Vec::new(),
            zip: false,
            to: None,
            words: None,
            several: None,
            past: Vec::new(),
            folder_for: None,
            recording: false,
            own_limit: false,
            hover: false,
            field: String::new(),
            code: String::new(),
            link_form: LinkForm::default(),
            link_server: String::new(),
            notice: None,
            busy: false,
            without: Vec::new(),
            replace: false,
            answered: None,
            expanded: false,
            pictures: 0,
            effects: Vec::new(),
        };
        model.show(show, place);
        // The window itself just opens, which is enough movement.
        (model.arrive, model.settled) = (Arrive::Here, true);
        model
    }

    /// What there is to do now, in this order
    pub fn effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::Push(push) => match *push {
                Push::State(state) => self.news(*state),
                Push::Show(show, place) => {
                    self.show(show, place);
                    self.effects.push(Effect::Front(place));
                }
            },
            Message::Answer(after, from, result) => self.answer(after, &from, result),
            Message::Go(screen) => self.go(screen),
            Message::Back => {
                if let Some(screen) = self.back() {
                    // The page is only there while somebody can see its code.
                    if self.screen == Screen::Guest {
                        self.tell(Command::Invite(None));
                    }
                    if screen == Screen::Home {
                        self.clear();
                    }
                    self.several = None;
                    self.go(screen);
                }
            }
            Message::Seen(seen) => {
                self.seen = seen;
                self.tell_viewing();
            }
            Message::Settled => self.settled = true,
            Message::Hover(on) => self.hover = on,
            Message::Dropped(paths) => {
                self.hover = false;
                if self.screen != Screen::Welcome {
                    self.add_here(paths);
                }
            }
            Message::To(person) => {
                self.to = Some(person);
                self.pick(Pick::Files);
            }
            Message::Pick(what) => self.pick(what),
            Message::Picked(what, paths) => self.picked(what, paths),
            Message::Several => self.several = self.several.is_none().then(Vec::new),
            Message::Person(person) => {
                let several = self.several.get_or_insert_default();
                match several.iter().position(|other| *other == person) {
                    Some(at) => _ = several.remove(at),
                    None => several.push(person),
                }
            }
            Message::Words => {
                let words = self.field.trim_end().to_owned();
                self.go(Screen::Nearby);
                self.words = Some(words);
            }
            Message::Paste => self.effects.push(Effect::Paste),
            Message::Pasted(text) => self.field.push_str(&text),
            Message::Invite => {
                let paths = self.items.iter().map(|item| item.path.clone()).collect();
                self.invite(paths);
            }
            Message::NoPicture => self.effects.push(Effect::NoPicture),
            Message::Picture(result) => {
                self.notice = result.err();
                self.pictures += 1;
                self.tell(Command::Picture);
            }
            Message::Past(entries) => self.past = entries,
            Message::Again(index) => {
                if let Some(entry) = self.past.get(index) {
                    let (paths, zip) = (entry.sources.clone(), entry.zip);
                    self.clear();
                    self.add(paths);
                    self.zip = zip;
                }
            }
            Message::NoOwn(kind) => {
                self.state.settings.kind_folders.remove(&kind);
                self.save();
            }
            Message::SaveLimit => self.save_limit(),
            Message::Record(on) => (self.recording, self.notice) = (on, None),
            Message::Keys(keys) => {
                self.recording = false;
                // The agent answers whether the keys are free, and its news bring the new ones.
                let settings = Settings {
                    shortcut: Some(keys),
                    ..self.state.settings.clone()
                };
                let after = After::Say("The new keys work everywhere now");
                self.ask(Command::Save(Box::new(settings)), after);
            }
            Message::Measured(path, size, files) => {
                if let Some(item) = self.items.iter_mut().find(|item| item.path == path) {
                    (item.size, item.files) = (Some(size), files);
                }
            }
            // A second click can come before the row is gone.
            Message::Remove(index) if index >= self.items.len() => {}
            Message::Remove(index) => {
                self.items.remove(index);
                if self.items.is_empty() {
                    self.clear();
                    self.go(Screen::Home);
                }
            }
            Message::Typed(typed, text) => self.typed(typed, text),
            Message::Choose(what, index) => self.choose(what, index),
            Message::UseServer(server) => {
                self.link_server = server;
                // Every server has its own usual time.
                self.link_form = LinkForm::new(self.limits()).like(&self.link_form);
            }
            Message::Lock(on) => {
                self.link_form.locked = on;
                if on && self.field.is_empty() {
                    self.field = password();
                }
            }
            Message::Encrypt(on) => self.link_form.encrypted = on,
            Message::Suggest => self.field = password(),
            Message::Browse(address) => self.effects.push(Effect::Browse(address)),
            Message::Copy(text) => {
                self.effects.push(Effect::Copy(text));
                self.notice = Some("Copied".into());
            }
            Message::Enter if self.busy => {}
            Message::Enter => self.enter(),
            Message::Want(files, wanted) => {
                self.without.retain(|id| !files.contains(id));
                if !wanted {
                    self.without.extend(files);
                }
            }
            Message::Accept => self.accept(),
            Message::Expand => self.expanded = !self.expanded,
            Message::Volume(volume) => {
                self.state.settings.volume = volume;
                self.effects.push(Effect::Later(Message::SaveVolume, 300));
            }
            Message::SaveVolume => {
                let settings = Box::new(self.state.settings.clone());
                self.effects.push(Effect::Volume(settings));
            }
            Message::Set(settings) => {
                self.state.settings = *settings;
                self.save();
            }
            // A second click while the first one is still at work
            Message::Do(Command::Send { .. } | Command::Text { .. } | Command::Share { .. }, _) if self.busy => {}
            Message::Do(command, after) => {
                self.busy = after != After::Nothing;
                self.notice = None;
                match &command {
                    Command::ClearHistory => (self.past, self.expanded) = (Vec::new(), false),
                    Command::Decline(offer) => {
                        self.answered = Some(offer.clone());
                        self.on_top = false;
                    }
                    Command::Online(on) => self.state.settings.online = *on,
                    _ => {}
                }
                self.ask(command, after);
            }
        }
    }

    fn answer(&mut self, after: After, from: &Screen, result: Result<Option<String>, String>) {
        // The person may be somewhere else by now, and stays there.
        let here = *from == self.screen;
        if after != After::Nothing && here {
            self.busy = false;
        }
        let id = match result {
            Ok(id) => id,
            Err(problem) => {
                self.answered = None;
                if matches!(self.screen, Screen::Offer(_)) && self.offer().is_none() {
                    self.next();
                }
                self.notice = Some(problem);
                return;
            }
        };
        match after {
            After::Told => {
                if here || self.words.is_some() {
                    self.clear();
                }
                if here {
                    self.go(Screen::Home);
                }
                self.notice = Some("The text was sent".into());
            }
            After::Sent if !here => self.clear(),
            _ if !here => {}
            After::Nothing => {}
            After::Say(words) => self.notice = Some(words.into()),
            After::Go(screen) => self.go(screen),
            After::Declined => self.next(),
            After::Opened(server) => self.go(id.map_or(Screen::Inboxes, |id| Screen::Inbox(server, id))),
            After::Connected if self.items.is_empty() => {
                self.go(id.map_or(Screen::Settings, Screen::Server));
                self.notice = Some("Connected. You can make links now".into());
            }
            After::Connected => self.go(Screen::Link),
            After::Sent => {
                let one = self.several.as_ref().is_none_or(|several| several.len() == 1);
                self.clear();
                self.go(id.filter(|_| one).map_or(Screen::Home, Screen::Transfer));
            }
        }
    }

    fn typed(&mut self, typed: Typed, text: String) {
        match typed {
            // The website shows address and code next to each other, so both can be pasted at once.
            Typed::Field => match split(&text).filter(|_| matches!(self.screen, Screen::Connect(_))) {
                Some((address, code)) => (self.field, self.code) = (address, code),
                None => self.field = text,
            },
            Typed::Code => self.code = text,
            Typed::Days => self.link_form.write_days(text),
            Typed::Limit => {
                self.field = text;
                self.effects.push(Effect::Later(Message::SaveLimit, 900));
            }
        }
    }

    fn choose(&mut self, what: Chooses, index: usize) {
        let settings = &mut self.state.settings;
        match what {
            Chooses::Zip => return self.zip = index == 1,
            Chooses::Replace => return self.replace = index == 1,
            Chooses::Lifetime => {
                let mut form = std::mem::take(&mut self.link_form);
                form.choose(index, self.limits());
                return self.link_form = form;
            }
            Chooses::Trust(device) => {
                let trust = [Trust::Ask, Trust::Trusted, Trust::Blocked][index];
                // Shows the choice at once, and the agent confirms it.
                for known in self.state.devices.iter_mut().filter(|known| known.id == device) {
                    known.trust = trust;
                }
                return self.tell(Command::Trust { device, trust });
            }
            Chooses::Sort => settings.sort = [Sort::Off, Sort::Type, Sort::Date][index],
            Chooses::Existing => settings.existing = [Existing::KeepBoth, Existing::Replace, Existing::Ask][index],
            Chooses::Theme => settings.theme = [Theme::System, Theme::Light, Theme::Dark][index],
            Chooses::Limit => match LIMITS.get(index) {
                Some(limit) => {
                    settings.speed_limit = Some(*limit).filter(|limit| *limit > 0);
                    self.own_limit = false;
                }
                None => {
                    self.field = settings.speed_limit.map(show_limit).unwrap_or_default();
                    return self.own_limit = true;
                }
            },
        }
        self.save();
    }

    fn save_limit(&mut self) {
        if self.screen != Screen::Sending || !self.own_limit || self.field.trim().is_empty() {
            return;
        }
        match parse_limit(&self.field) {
            Some(limit) if self.state.settings.speed_limit == Some(limit) => self.notice = None,
            Some(limit) => {
                self.state.settings.speed_limit = Some(limit);
                self.save();
            }
            None => self.notice = Some("Enter a number between 0.1 and 10,000".into()),
        }
    }

    pub fn offer(&self) -> Option<&Offer> {
        let Screen::Offer(id) = &self.screen else { return None };
        self.state.offers.iter().find(|offer| offer.id == *id)
    }

    pub fn transfer(&self) -> Option<&Transfer> {
        let (Screen::Transfer(id) | Screen::Files(id)) = &self.screen else {
            return None;
        };
        self.state.transfers.iter().find(|transfer| transfer.id == *id)
    }

    /// The transfer on screen has just been asked for. Otherwise it is one from long ago.
    pub fn about_to_start(&self) -> bool {
        let accepted = matches!(&self.screen, Screen::Transfer(id) if self.answered.as_ref() == Some(id));
        accepted || !self.settled
    }

    /// Where "Back" leads
    pub fn back(&self) -> Option<Screen> {
        Some(match self.screen {
            Screen::Welcome | Screen::Home | Screen::Offer(_) => return None,
            Screen::Send | Screen::Transfer(_) | Screen::Text(_) | Screen::Settings => Screen::Home,
            Screen::Write | Screen::Guest | Screen::History => Screen::Home,
            Screen::Past(_) => Screen::History,
            Screen::Files(ref id) => Screen::Transfer(id.clone()),
            Screen::Nearby if self.words.is_some() => Screen::Write,
            Screen::Nearby | Screen::Link => Screen::Send,
            Screen::Connect(_) if !self.items.is_empty() => Screen::Send,
            Screen::Connect(Some(ref server)) => Screen::Server(server.clone()),
            Screen::Connect(None) | Screen::Server(_) => match self.state.servers.as_slice() {
                [_, _, ..] => Screen::Servers,
                [one] if self.screen == Screen::Connect(None) => Screen::Server(one.id.clone()),
                _ => Screen::Settings,
            },
            Screen::Links | Screen::Inboxes => Screen::Home,
            Screen::MyLink(..) => Screen::Links,
            Screen::Extend(ref server, ref id) => Screen::MyLink(server.clone(), id.clone()),
            Screen::NewInbox | Screen::Inbox(..) => Screen::Inboxes,
            Screen::Kinds => Screen::Receiving,
            Screen::Address => Screen::Nearby,
            Screen::Device(_) => Screen::Devices,
            _ => Screen::Settings,
        })
    }

    /// Forgets the selection.
    fn clear(&mut self) {
        self.items.clear();
        (self.zip, self.to) = (false, None);
        (self.words, self.several) = (None, None);
    }

    fn go(&mut self, screen: Screen) {
        // Somebody else interrupts. What was written so far comes back afterwards.
        if self.screen == Screen::Write && matches!(screen, Screen::Offer(_)) {
            self.words = Some(std::mem::take(&mut self.field));
        }
        self.own_limit = false;
        self.field = match &screen {
            Screen::Profile => self.state.settings.name.clone(),
            Screen::Device(id) => {
                let known = self.state.devices.iter().find(|known| known.id == *id);
                known.map(|known| known.name.clone()).unwrap_or_default()
            }
            // Back from the list of people, the text is still there.
            Screen::Write => self.words.take().unwrap_or_default(),
            Screen::Connect(Some(server)) => {
                let server = self.server_by(server);
                server.map(|server| server.address.clone()).unwrap_or_default()
            }
            Screen::Sending => {
                let limit = self.state.settings.speed_limit;
                self.own_limit = limit.is_some_and(|limit| !LIMITS.contains(&limit));
                limit.map(show_limit).unwrap_or_default()
            }
            _ => String::new(),
        };
        if screen == Screen::History {
            self.effects.push(Effect::Past);
        }
        self.recording = false;
        self.unasked = false;
        self.code = String::new();
        if let Screen::Offer(_) = screen {
            (self.replace, self.answered) = (false, None);
            self.without.clear();
        }
        (self.notice, self.expanded) = (None, false);
        if screen.needs_links() != self.screen.needs_links() {
            self.tell(Command::Links(screen.needs_links()));
        }
        if screen != self.screen {
            self.busy = false;
            self.arrive = match (&self.screen, &screen) {
                (Screen::Home, to) if to.pops_up() => Arrive::Pop,
                (from, Screen::Home) if from.pops_up() => Arrive::Close,
                (from, to) if to.depth() >= from.depth() => Arrive::Deeper,
                _ => Arrive::Back,
            };
            self.settled = false;
            self.effects.push(Effect::Turn);
        }
        self.screen = screen;
        self.tell_viewing();
        if matches!(self.screen, Screen::Link | Screen::NewInbox | Screen::Extend(..)) {
            self.link_server = self.usual_server();
            self.link_form = match self.screen {
                Screen::NewInbox => LinkForm::week(),
                _ => LinkForm::new(self.limits()),
            };
        }
    }

    /// The agent does not have to announce what somebody sees.
    fn tell_viewing(&mut self) {
        let viewing = match &self.screen {
            Screen::Offer(id) | Screen::Transfer(id) | Screen::Files(id) | Screen::Text(id) => Some(id.clone()),
            _ => None,
        };
        self.tell(Command::Viewing(viewing.filter(|_| self.seen)));
    }

    pub fn server_by(&self, id: &str) -> Option<&Server> {
        self.state.servers.iter().find(|server| server.id == *id)
    }

    /// The one from the last time, otherwise one that answers
    fn usual_server(&self) -> String {
        let last = self.server_by(&self.state.settings.link_server);
        let mut servers = self.state.servers.iter();
        let works = servers.find(|server| !matches!(server.way, Way::Lost(_)));
        let server = last.or(works).or(self.state.servers.first());
        server.map(|server| server.id.clone()).unwrap_or_default()
    }

    /// The server whose rules count for the time on this screen. A link for receiving may stay open for ever.
    pub fn limits(&self) -> Option<&Server> {
        match &self.screen {
            Screen::NewInbox => None,
            Screen::Extend(server, _) => self.server_by(server),
            _ => self.server_by(&self.link_server),
        }
    }

    /// Does what the agent wants to see.
    fn show(&mut self, show: Show, place: Place) {
        self.on_top = place == Place::Quiet;
        self.tell(Command::Shown);
        if self.screen == Screen::Welcome {
            if let Show::Send(paths) = show {
                self.collect(paths);
            }
            return;
        }
        match show {
            // Whatever is open stays, it only comes to the front.
            Show::Home => {}
            Show::Send(paths) => {
                if !matches!(
                    self.screen,
                    Screen::Send | Screen::Nearby | Screen::Address | Screen::Link | Screen::Connect(_)
                ) {
                    self.clear();
                }
                self.add(paths);
            }
            Show::Text(text) => {
                self.clear();
                self.words = Some(text);
                self.go(Screen::Write);
            }
            // A click meant for one offer must not answer another. The new one waits as a notification.
            Show::Offer(_) if place == Place::Quiet && self.offer().is_some() => {}
            Show::Offer(id) => {
                self.go(Screen::Offer(id));
                self.unasked = place == Place::Quiet;
            }
            Show::Transfer(Some(id)) if id.starts_with("text-") => self.go(Screen::Text(id)),
            Show::Transfer(Some(id)) => self.go(Screen::Transfer(id)),
            Show::Transfer(None) => self.go(Screen::Home),
            Show::Settings => self.go(Screen::Settings),
            Show::Links => self.go(Screen::Links),
            Show::Update => self.go(Screen::General),
        }
    }

    fn news(&mut self, state: State) {
        let running = |model: &Self| model.transfer().is_some_and(|transfer| !transfer.stage.is_over());
        let before = running(self);
        self.state = state;
        if before && !running(self) {
            let link = self
                .transfer()
                .is_some_and(|transfer| transfer.link.is_some() && transfer.stage == Stage::Done);
            self.notice = link.then(|| "The link is copied. Paste it wherever you want".into());
        }
        let gone = match &self.screen {
            Screen::Offer(id) if self.offer().is_none() => Some(id.clone()),
            _ => None,
        };
        // Otherwise the answer of the agent says how it goes on.
        if gone.is_some() && self.answered != gone {
            self.on_top = false;
            self.next();
            self.notice = Some("The offer is gone. The sender took it back, or it was open for too long".into());
        }
    }

    /// After an offer: the next one, then what the person did before
    fn next(&mut self) {
        let mut open = self.state.offers.iter();
        let next = open.find(|offer| self.answered.as_ref() != Some(&offer.id));
        let (next, unasked) = match next {
            Some(offer) => (Screen::Offer(offer.id.clone()), true),
            None if !self.items.is_empty() => (Screen::Send, false),
            None if self.words.is_some() => (Screen::Write, false),
            None => (Screen::Home, false),
        };
        self.go(next);
        self.unasked = unasked;
    }

    /// Files chosen while the code is on screen are for the phone. A new page would throw out one that is connected.
    fn add_here(&mut self, paths: Vec<PathBuf>) {
        let unused = self.state.guest.as_ref().is_some_and(|guest| guest.browser.is_none());
        if self.screen == Screen::Guest && unused {
            self.invite(paths);
        } else {
            self.add(paths);
        }
    }

    /// Adds files and goes to the list.
    fn add(&mut self, paths: Vec<PathBuf>) {
        if self.words.is_some() || self.screen == Screen::Write {
            self.clear();
        }
        self.notice = None;
        self.collect(paths);
        if self.offer().is_some() {
            self.notice = Some("Answer this first. Your files are kept until then".into());
        } else if !self.items.is_empty() && self.screen != Screen::Send {
            let notice = self.notice.take();
            self.go(Screen::Send);
            self.notice = notice;
        }
    }

    fn collect(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if self.items.iter().any(|item| item.path == path) {
                continue;
            }
            let name = path.file_name().unwrap_or(path.as_os_str());
            let name = name.to_string_lossy().into_owned();
            let Ok(info) = std::fs::metadata(&path) else {
                self.notice = Some(format!("{name} cannot be read"));
                continue;
            };
            let folder = info.is_dir();
            if folder {
                // Counting a large folder takes a while.
                self.effects.push(Effect::Measure(path.clone()));
            }
            self.items.push(Item {
                kind: if folder { Kind::Folder } else { Kind::of(&name) },
                size: (!folder).then_some(info.len()),
                files: 1,
                name,
                path,
            });
        }
    }

    fn invite(&mut self, paths: Vec<PathBuf>) {
        (self.busy, self.notice) = (true, None);
        self.ask(Command::Invite(Some(paths)), After::Go(Screen::Guest));
    }

    fn pick(&mut self, what: Pick) {
        self.folder_for = self.offer().map(|offer| offer.id.clone());
        self.effects.push(Effect::Pick(what));
    }

    fn picked(&mut self, what: Pick, mut paths: Vec<PathBuf>) {
        if paths.is_empty() {
            if self.items.is_empty() {
                self.to = None;
            }
            return;
        }
        match what {
            Pick::Files | Pick::Folders => self.add_here(paths),
            Pick::Picture => self.effects.push(Effect::Picture(paths.remove(0))),
            Pick::Own(Own::Kind(kind)) => {
                self.state.settings.kind_folders.insert(kind, paths.remove(0));
                self.save();
            }
            Pick::Own(Own::Device(device)) => {
                let folder = Some(paths.remove(0));
                self.tell(Command::Keep { device, folder });
            }
            Pick::Target => {
                let folder = paths.remove(0);
                match self.folder_for.take() {
                    // If the offer is gone meanwhile, the agent says so, and nothing else changes.
                    Some(offer) => self.tell(Command::Folder { offer, folder }),
                    None => {
                        self.state.settings.download_dir = Some(folder);
                        self.save();
                    }
                }
            }
        }
    }

    fn save(&mut self) {
        self.notice = None;
        self.tell(Command::Save(Box::new(self.state.settings.clone())));
    }

    fn enter(&mut self) {
        let text = self.field.trim().to_owned();
        let mut settings = Box::new(self.state.settings.clone());
        let (command, after) = match &self.screen {
            Screen::Welcome => {
                settings.welcomed = true;
                settings.anonymous = text.is_empty();
                if !text.is_empty() {
                    settings.name = text;
                }
                let next = if self.items.is_empty() {
                    Screen::Home
                } else {
                    Screen::Send
                };
                (Command::Save(settings), After::Go(next))
            }
            Screen::Profile => {
                settings.name = text;
                (Command::Save(settings), After::Say("Saved"))
            }
            Screen::Link => {
                let Ok(lifetime) = self.link_form.time(self.limits()) else {
                    return;
                };
                let command = Command::Share {
                    server: self.link_server.clone(),
                    paths: self.items.iter().map(|item| item.path.clone()).collect(),
                    zip: self.zip && self.can_zip(),
                    encrypt: self.link_form.encrypted && self.limits().is_some_and(|server| server.encrypted),
                    password: self.link_form.locked.then_some(text),
                    lifetime,
                };
                (command, After::Sent)
            }
            Screen::Connect(instead) => {
                let code = self.code.trim().to_owned();
                if text.is_empty() || code.is_empty() {
                    return;
                }
                let command = Command::Connect {
                    address: text,
                    code,
                    instead: instead.clone(),
                };
                (command, After::Connected)
            }
            Screen::NewInbox => {
                let Ok(lifetime) = self.link_form.time(None) else {
                    return;
                };
                if text.is_empty() {
                    return;
                }
                let server = self.link_server.clone();
                let command = Command::OpenInbox {
                    server: server.clone(),
                    title: text,
                    lifetime,
                };
                (command, After::Opened(server))
            }
            Screen::Extend(server, id) => {
                let Ok(lifetime) = self.link_form.time(self.limits()) else {
                    return;
                };
                let command = Command::Change {
                    server: server.clone(),
                    link: id.clone(),
                    what: Change::Extend(lifetime),
                };
                (command, After::Go(Screen::MyLink(server.clone(), id.clone())))
            }
            Screen::Address if !text.is_empty() => (Command::Find(text), After::Go(Screen::Nearby)),
            Screen::Device(id) => {
                let device = id.clone();
                (Command::Rename { device, name: text }, After::Say("Saved"))
            }
            Screen::Sending => return self.save_limit(),
            _ => return,
        };
        (self.busy, self.notice) = (true, None);
        self.ask(command, after);
    }

    fn accept(&mut self) {
        let asks = self.state.settings.existing == Existing::Ask;
        let Some(offer) = self.offer() else { return };
        let id = offer.id.clone();
        let all = offer.files.iter().map(|file| file.id);
        let wanted = all.filter(|id| !self.without.contains(id));
        let command = Command::Accept {
            offer: id.clone(),
            files: (!self.without.is_empty()).then(|| wanted.collect()),
            replace: asks.then_some(self.replace),
        };
        self.answered = Some(id.clone());
        (self.on_top, self.notice) = (false, None);
        self.busy = true;
        self.ask(command, After::Go(Screen::Transfer(id)));
    }

    fn ask(&mut self, command: Command, after: After) {
        self.effects.push(Effect::Ask(command, after, self.screen.clone()));
    }

    /// The same without waiting: the news of the agent show what has changed.
    fn tell(&mut self, command: Command) {
        self.ask(command, After::Nothing);
    }

    /// The choice is only a question if there is more than one file.
    pub fn can_zip(&self) -> bool {
        self.items.len() > 1 || self.items.iter().any(|item| item.kind == Kind::Folder)
    }
}

/// A password for a link. Without letters that look alike, because people read it out to others.
fn password() -> String {
    use std::io::Read as _;
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0; 15];
    let random = std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if random.is_err() {
        // Better none than one that can be guessed
        return String::new();
    }
    let letters = bytes.map(|byte| char::from(LETTERS[usize::from(byte % 32)]));
    let groups: Vec<String> = letters.chunks(5).map(|group| group.iter().collect()).collect();
    groups.join("-")
}
