//! What the window knows, and what happens when somebody does something.

use crate::look::{HEIGHT, Look, WIDTH};
use crate::motion::Arrive;
use crate::settings::LIMITS;
use crate::system::{self, Pick};
use bs_core::history::{Entry, History};
use bs_core::kind::Kind;
use bs_core::settings::{Happening, Settings, Shortcut, Theme, parse_limit, show_limit};
use bs_ipc::form::LinkForm;
use bs_ipc::words;
use bs_ipc::{Change, Command, Offer, Place, Push, Server, Show, Stage, State, Transfer, Watch, Way};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use windows_reactor::*;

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

/// What comes after an answer from the agent.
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

/// What gets a folder of its own.
#[derive(Debug, Clone, PartialEq)]
pub enum Own {
    Kind(Kind),
    Device(String),
}

#[derive(Clone)]
pub enum Message {
    /// `None` when the agent has ended.
    Push(Option<Push>),
    /// The answer of the agent, and the screen that asked.
    Answer(After, Screen, Result<Option<String>, String>),
    Go(Screen),
    Back,
    Scheme(ColorScheme),
    Handle(isize),
    /// The window is on the screen.
    Open,
    /// The page has arrived.
    Settled,
    Drop(DroppedData),
    Hover(bool),
    Pick(Pick),
    Picked(Pick, Vec<PathBuf>),
    /// Somebody from the first screen gets the next files.
    To(String),
    /// Choose several people, or one of them.
    Several,
    Choose(String),
    /// Go on with the text that was written.
    Words,
    Paste,
    /// Forget the own picture.
    NoPicture,
    /// Open the page for a phone, with the chosen files.
    Invite,
    Past(Vec<Entry>),
    /// Put the files of an old transfer into the list.
    Again(usize),
    PickOwn(Own),
    /// One of the fixed speed limits, or none.
    FixedLimit(Option<u64>),
    /// An own speed limit, what is typed for it, and the end of typing.
    OwnLimit,
    Limit(String),
    SaveLimit,
    /// Wait for new keys, and the keys.
    Record(bool),
    Keys(Shortcut),
    Measured(PathBuf, u64, usize),
    Remove(usize),
    Zip(bool),
    Field(String),
    /// The main action of a screen with a text field.
    Enter,
    /// Whether these files of an offer are wanted
    Want(Vec<u32>, bool),
    Replace(bool),
    Accept,
    Expand,
    Volume(f64),
    SaveVolume,
    Copy(String),
    Link(&'static str),
    Website(String),
    /// The options of a new link
    Lock(bool),
    Encrypt(bool),
    Suggest,
    Lifetime(usize),
    Days(String),
    /// The server for the new link
    UseServer(String),
    /// The code for a server
    Code(String),
    Set(fn(&mut Settings)),
    Do(Command, After),
}

pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    /// `None` while a folder is being counted.
    pub size: Option<u64>,
    pub files: usize,
}

pub struct Window {
    pub look: Look,
    dark: bool,
    pub state: State,
    pub screen: Screen,
    /// How the page comes in, and whether it is there. Before that, its rows do not move on their own.
    pub arrive: Arrive,
    /// The page on screen with its name, and the one before it, for as long as it fades out.
    pub shown: RefCell<Option<(String, View)>>,
    pub leaving: Option<(String, View)>,
    pub settled: bool,
    settling: Option<ComponentTimer>,
    handle: isize,
    /// On top of everything, because somebody waits for an answer.
    on_top: bool,
    /// Until an unasked window is open.
    behind: Option<(system::StayBehind, Option<ComponentTimer>)>,
    /// Where the window opens, and how high it is there.
    spot: Option<(i32, i32)>,
    height: f64,
    pub items: Vec<Item>,
    pub zip: bool,
    pub to: Option<String>,
    /// The text to send, instead of files.
    pub words: Option<String>,
    /// People who all get it. `None` while a click on one is enough.
    pub several: Option<Vec<String>>,
    /// Newest first.
    pub past: Vec<Entry>,
    own: Option<Own>,
    /// The offer that gets the folder that is being chosen.
    folder_for: Option<String>,
    pub recording: bool,
    /// The field for an own speed limit is open.
    pub own_limit: bool,
    /// It gets the keyboard as soon as it is there.
    pub limit_field: ElementRef,
    pub hover: bool,
    pub field: String,
    pub link_form: LinkForm,
    /// The ID of the server that gets the new link
    pub link_server: String,
    pub code: String,
    /// What went wrong or worked last, in words.
    pub notice: Option<String>,
    /// The agent is working on the last request.
    pub busy: bool,
    /// Files of the current offer that are not wanted.
    pub without: Vec<u32>,
    pub replace: bool,
    /// The offer that this window has answered itself.
    answered: Option<String>,
    pub expanded: bool,
    pub volume: Option<f64>,
    timer: Option<ComponentTimer>,
    /// The first control of a screen gets the keyboard.
    pub first: ElementRef,
}

/// The connection to the agent. It is read on a background thread.
static AGENT: Mutex<Option<Watch>> = Mutex::new(None);
static START: Mutex<Option<(State, Show, Place)>> = Mutex::new(None);

pub fn run() {
    let Some(mut watch) = bs_core::dirs::data_dir().and_then(|dir| bs_ipc::watch(&dir).ok()) else {
        return start_agent();
    };
    // The first news come at once, so the window opens with the right screen.
    let mut state = State::default();
    for push in &mut watch {
        match push {
            Push::State(new) => state = *new,
            Push::Show(show, place) => {
                *START.lock().unwrap() = Some((state, show, place));
                break;
            }
        }
    }
    *AGENT.lock().unwrap() = Some(watch);
    let start = START.lock().unwrap().is_some();
    if start && let Err(error) = App::run_component::<Window>(()) {
        system::say(&format!(
            "The BulkShare window does not start ({}). Install BulkShare again. If that does not help, \
             get the Windows App Runtime from Microsoft.",
            error.message()
        ));
    }
}

/// Somebody started the window itself. The agent does everything else.
fn start_agent() {
    if std::env::var_os(bs_ipc::OPENED).is_none()
        && let Ok(own) = std::env::current_exe()
    {
        _ = std::process::Command::new(own.with_file_name("bulkshare-agent.exe")).spawn();
    }
}

impl Component for Window {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        let start = START.lock().unwrap().take();
        let (state, show, place) = start.unwrap_or((State::default(), Show::Home, Place::Centre));
        let dark = match state.settings.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => system::dark(),
        };
        let (spot, height) = match system::position(WIDTH, HEIGHT, place != Place::Centre) {
            Some((x, y, height)) => (Some((x, y)), height),
            None => (None, HEIGHT),
        };
        let mut window = Self {
            look: Look::new(dark),
            dark,
            screen: Screen::Home,
            // The window itself just opened, which is enough movement.
            arrive: Arrive::Here,
            shown: RefCell::new(None),
            leaving: None,
            settled: true,
            settling: None,
            state,
            handle: 0,
            on_top: false,
            behind: (place == Place::Quiet)
                .then(system::StayBehind::new)
                .flatten()
                .map(|hook| (hook, None)),
            spot,
            height,
            items: Vec::new(),
            zip: false,
            to: None,
            words: None,
            several: None,
            past: Vec::new(),
            own: None,
            folder_for: None,
            recording: false,
            own_limit: false,
            limit_field: ElementRef::new(),
            hover: false,
            field: String::new(),
            link_form: LinkForm::default(),
            link_server: String::new(),
            code: String::new(),
            notice: None,
            busy: false,
            without: Vec::new(),
            replace: false,
            answered: None,
            expanded: false,
            volume: None,
            timer: None,
            first: ElementRef::new(),
        };
        _ = context.run_window(|handle| Message::Handle(handle.as_raw() as isize));
        window.show(show, place, context);
        if !window.state.settings.welcomed {
            window.screen = Screen::Welcome;
        }
        listen(context);
        window
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Push(None) => _ = context.close_window(),
            Message::Push(Some(push)) => {
                listen(context);
                match push {
                    Push::State(state) => self.news(*state, context),
                    Push::Show(show, place) => {
                        self.show(show, place, context);
                        if place != Place::Quiet {
                            if let Some((x, y, _)) = system::position(WIDTH, self.height, true)
                                && place == Place::Tray
                            {
                                system::move_to(self.handle, (x, y));
                            }
                            system::to_front(self.handle);
                        }
                    }
                }
            }
            Message::Handle(handle) => {
                self.handle = handle;
                if let Some((_, timer)) = &mut self.behind {
                    // By then the window is on the screen.
                    *timer = Some(context.set_timeout(Duration::from_millis(700), Message::Open));
                } else {
                    system::to_front(handle);
                }
            }
            Message::Open => self.behind = None,
            Message::Settled => (self.settled, self.settling, self.leaving) = (true, None, None),
            Message::Answer(after, from, result) => {
                // The person may be somewhere else by now, and stays there.
                let here = from == self.screen;
                if after != After::Nothing && here {
                    self.busy = false;
                }
                match (result, after) {
                    (Err(problem), _) => {
                        self.answered = None;
                        if matches!(self.screen, Screen::Offer(_)) && self.offer().is_none() {
                            self.next(context);
                        }
                        self.notice = Some(problem);
                    }
                    (Ok(_), After::Told) if !here => {
                        if self.words.is_some() {
                            self.clear();
                        }
                        self.notice = Some("The text was sent".into());
                    }
                    (Ok(_), After::Sent) if !here => self.clear(),
                    (Ok(_), _) if !here => {}
                    (Ok(_), After::Nothing) => {}
                    (Ok(_), After::Say(words)) => self.notice = Some(words.into()),
                    (Ok(_), After::Go(screen)) => self.go(screen, context),
                    (Ok(_), After::Declined) => self.next(context),
                    (Ok(id), After::Opened(server)) => {
                        self.go(id.map_or(Screen::Inboxes, |id| Screen::Inbox(server, id)), context);
                    }
                    (Ok(id), After::Connected) if self.items.is_empty() => {
                        self.go(id.map_or(Screen::Settings, Screen::Server), context);
                        self.notice = Some("Connected. You can make links now".into());
                    }
                    (Ok(_), After::Connected) => self.go(Screen::Link, context),
                    (Ok(_), After::Told) => {
                        self.clear();
                        self.go(Screen::Home, context);
                        self.notice = Some("The text was sent".into());
                    }
                    (Ok(id), After::Sent) => {
                        let one = self.several.as_ref().is_none_or(|several| several.len() == 1);
                        self.clear();
                        self.go(id.filter(|_| one).map_or(Screen::Home, Screen::Transfer), context);
                    }
                }
            }
            Message::Go(screen) => self.go(screen, context),
            Message::Back => {
                if let Some(screen) = self.back() {
                    // The page is only there while somebody can see its code.
                    if self.screen == Screen::Guest {
                        self.ask(context, Command::Invite(None), After::Nothing);
                    }
                    if screen == Screen::Home {
                        self.clear();
                    }
                    self.several = None;
                    self.go(screen, context);
                }
            }
            Message::Scheme(scheme) => {
                if self.state.settings.theme == Theme::System {
                    self.dark = scheme == ColorScheme::Dark;
                }
                self.look = Look::new(self.dark);
            }
            Message::Hover(on) => self.hover = on,
            Message::Drop(data) => {
                self.hover = false;
                if let DroppedData::StorageItems(files) = data
                    && self.screen != Screen::Welcome
                {
                    let paths = files.into_iter().map(|file| PathBuf::from(&*file.path)).collect();
                    self.add_here(paths, context);
                }
            }
            Message::To(person) => {
                self.to = Some(person);
                self.pick(Pick::Files, context);
            }
            Message::Several => self.several = self.several.is_none().then(Vec::new),
            Message::Choose(person) => {
                let several = self.several.get_or_insert_default();
                match several.iter().position(|other| *other == person) {
                    Some(at) => _ = several.remove(at),
                    None => several.push(person),
                }
            }
            Message::Words => {
                let words = self.field.trim_end().to_owned();
                self.go(Screen::Nearby, context);
                self.words = Some(words);
            }
            Message::Paste => {
                if let Some(text) = system::copied_text(self.handle) {
                    self.field.push_str(&text);
                }
            }
            Message::Invite => {
                let paths = self.items.iter().map(|item| item.path.clone()).collect();
                self.invite(paths, context);
            }
            Message::NoPicture => {
                context.spawn_background(|_| {
                    if let Some(dir) = bs_core::dirs::data_dir() {
                        _ = std::fs::remove_file(dir.join("picture.jpg"));
                    }
                    Message::Answer(After::Nothing, Screen::Profile, send(Command::Picture))
                });
            }
            Message::Past(entries) => self.past = entries,
            Message::Again(index) => {
                if let Some(entry) = self.past.get(index) {
                    let (paths, zip) = (entry.sources.clone(), entry.zip);
                    self.clear();
                    self.add(paths, context);
                    self.zip = zip;
                }
            }
            Message::PickOwn(own) => {
                self.own = Some(own);
                self.pick(Pick::Own, context);
            }
            Message::FixedLimit(limit) => {
                (self.own_limit, self.timer) = (false, None);
                self.state.settings.speed_limit = limit;
                self.save(context);
            }
            Message::OwnLimit => {
                self.own_limit = true;
                self.field = self.state.settings.speed_limit.map(show_limit).unwrap_or_default();
            }
            Message::Limit(text) => {
                self.field = text;
                self.timer = Some(context.set_timeout(Duration::from_millis(900), Message::SaveLimit));
            }
            Message::SaveLimit => {
                self.timer = None;
                if self.screen != Screen::Sending || !self.own_limit || self.field.trim().is_empty() {
                    return;
                }
                match parse_limit(&self.field) {
                    Some(limit) if self.state.settings.speed_limit == Some(limit) => self.notice = None,
                    Some(limit) => {
                        self.state.settings.speed_limit = Some(limit);
                        self.save(context);
                    }
                    None => self.notice = Some("Enter a number between 0.1 and 10,000".into()),
                }
            }
            Message::Record(on) => (self.recording, self.notice) = (on, None),
            Message::Keys(keys) => {
                self.recording = false;
                // The agent answers whether the keys are free, and its news bring the new ones.
                let settings = Settings {
                    shortcut: Some(keys),
                    ..self.state.settings.clone()
                };
                self.ask(
                    context,
                    Command::Save(Box::new(settings)),
                    After::Say("The new keys work everywhere now"),
                );
            }
            Message::Pick(what) => self.pick(what, context),
            Message::Picked(what, paths) => self.picked(what, paths, context),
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
                    self.go(Screen::Home, context);
                }
            }
            Message::Zip(zip) => self.zip = zip,
            Message::Field(text) => match words::split(&text).filter(|_| matches!(self.screen, Screen::Connect(_))) {
                Some((address, code)) => (self.field, self.code) = (address, code),
                None => self.field = text,
            },
            Message::Code(code) => self.code = code,
            Message::UseServer(server) => {
                self.link_server = server;
                // Every server has its own usual time.
                let form = LinkForm::new(self.limits());
                self.link_form = form.like(&self.link_form);
            }
            Message::Lock(on) => {
                self.link_form.locked = on;
                if on && self.field.is_empty() {
                    self.field = system::password();
                }
            }
            Message::Encrypt(on) => self.link_form.encrypted = on,
            Message::Suggest => self.field = system::password(),
            Message::Lifetime(index) => {
                let mut form = std::mem::take(&mut self.link_form);
                form.choose(index, self.limits());
                self.link_form = form;
            }
            Message::Days(days) => self.link_form.write_days(days),
            Message::Website(address) => system::open_link(&address),
            Message::Enter => self.enter(context),
            Message::Want(files, wanted) => {
                self.without.retain(|id| !files.contains(id));
                if !wanted {
                    self.without.extend(files);
                }
            }
            Message::Replace(replace) => self.replace = replace,
            Message::Accept => self.accept(context),
            Message::Expand => self.expanded = !self.expanded,
            Message::Volume(volume) => {
                self.volume = Some(volume);
                self.timer = Some(context.set_timeout(Duration::from_millis(300), Message::SaveVolume));
            }
            Message::SaveVolume => {
                if let Some(volume) = self.volume {
                    self.state.settings.volume = volume as u8;
                    let settings = Box::new(self.state.settings.clone());
                    // One after the other, or the sound could still have the old volume.
                    context.spawn_background(|_| {
                        let done = send(Command::Save(settings)).and_then(|_| send(Command::Play(Happening::Received)));
                        Message::Answer(After::Nothing, Screen::Sounds, done)
                    });
                }
            }
            Message::Copy(text) => {
                let copied = system::copy_text(self.handle, &text);
                self.notice = Some(
                    if copied {
                        "Copied"
                    } else {
                        "This cannot be copied right now"
                    }
                    .into(),
                );
            }
            Message::Link(link) => system::open_link(link),
            Message::Set(change) => {
                change(&mut self.state.settings);
                self.save(context);
                self.theme();
            }
            // A second click while the first one is still at work.
            Message::Do(Command::Send { .. } | Command::Text { .. } | Command::Share { .. }, _) if self.busy => {}
            Message::Do(command, after) => {
                self.busy = after != After::Nothing;
                self.notice = None;
                match &command {
                    Command::Reveal(_) | Command::Locate(_) => system::let_others_to_front(),
                    Command::ClearHistory => self.past.clear(),
                    Command::Decline(offer) => {
                        self.answered = Some(offer.clone());
                        self.on_top = false;
                    }
                    Command::Trust { device, trust } => {
                        // Shows the choice at once, and the agent confirms it.
                        for known in self.state.devices.iter_mut().filter(|known| known.id == *device) {
                            known.trust = *trust;
                        }
                    }
                    _ => {}
                }
                self.ask(context, command, after);
            }
        }
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        context.window_title("BulkShare");
        context.on_color_scheme(context.callback(Message::Scheme));
        let visuals = WindowVisuals::new()
            .client_size(WIDTH, self.height)
            .constraints(WindowConstraints {
                min_width: Some(WIDTH),
                max_width: Some(WIDTH),
                min_height: Some(480.0),
                max_height: Some(760.0),
            })
            .maximizable(false)
            .always_on_top(self.on_top)
            .theme(match self.state.settings.theme {
                Theme::System => WindowTheme::System,
                Theme::Light => WindowTheme::Light,
                Theme::Dark => WindowTheme::Dark,
            });
        context.window_visuals(match self.spot {
            Some((x, y)) => visuals.initial_position(ScreenPoint::new(x, y)),
            None => visuals,
        });
        let (first, title) = (self.first.clone(), self.title());
        context.use_effect("focus", self.screen.clone(), move || {
            _ = first.request_focus();
            _ = first.request_notification(AutomationNotification::new(title));
            None
        });
        let (field, open) = (
            self.limit_field.clone(),
            self.own_limit && self.screen == Screen::Sending,
        );
        context.use_effect("limit", open, move || {
            if open {
                _ = field.request_focus();
            }
            None
        });
        self.frame(context)
    }
}

impl Window {
    pub fn theme_key(&self) -> String {
        format!("{:?} {}", self.screen, self.look == Look::new(true))
    }

    /// Rows may come and go with movement.
    pub fn lively(&self) -> bool {
        self.settled && !self.look.still
    }

    fn theme(&mut self) {
        let before = self.look;
        self.dark = match self.state.settings.theme {
            Theme::System => system::dark(),
            theme => theme == Theme::Dark,
        };
        self.look = Look::new(self.dark);
        if self.look != before {
            self.arrive = Arrive::Recoloured;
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

    /// Where "Back" leads.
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

    fn go(&mut self, screen: Screen, context: &ComponentContext<Self>) {
        // Somebody else interrupts. What was written so far comes back afterwards.
        if self.screen == Screen::Write && matches!(screen, Screen::Offer(_)) {
            self.words = Some(std::mem::take(&mut self.field));
        }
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
            context.spawn_background(|_| {
                let history = bs_core::dirs::data_dir().map(|dir| History::new(dir.join("history.json")));
                let mut entries = history.and_then(|history| history.entries().ok()).unwrap_or_default();
                entries.reverse();
                Message::Past(entries)
            });
        }
        self.recording = false;
        self.code = String::new();
        if let Screen::Offer(_) = screen {
            (self.replace, self.answered) = (false, None);
            self.without.clear();
        }
        (self.notice, self.expanded) = (None, false);
        // The agent does not have to announce what is on screen.
        let viewing = match &screen {
            Screen::Offer(id) | Screen::Transfer(id) | Screen::Files(id) | Screen::Text(id) => Some(id.clone()),
            _ => None,
        };
        self.ask(context, Command::Viewing(viewing), After::Nothing);
        if screen.needs_links() != self.screen.needs_links() {
            self.ask(context, Command::Links(screen.needs_links()), After::Nothing);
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
            // The old page keeps its own parts until it is gone.
            (self.first, self.limit_field) = (ElementRef::new(), ElementRef::new());
            self.leaving = self.shown.take().filter(|_| !self.look.still);
            self.settling = Some(context.set_timeout(Duration::from_millis(450), Message::Settled));
        }
        self.screen = screen;
        if matches!(self.screen, Screen::Link | Screen::NewInbox | Screen::Extend(..)) {
            self.link_server = self.usual_server();
            self.link_form = match self.screen {
                Screen::NewInbox => LinkForm::week(),
                _ => LinkForm::new(self.limits()),
            };
        }
    }

    pub fn server_by(&self, id: &str) -> Option<&Server> {
        self.state.servers.iter().find(|server| server.id == *id)
    }

    /// The one from the last time, otherwise one that answers.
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
    fn show(&mut self, show: Show, place: Place, context: &ComponentContext<Self>) {
        self.on_top = place == Place::Quiet;
        self.ask(context, Command::Shown, After::Nothing);
        if self.screen == Screen::Welcome {
            if let Show::Send(paths) = show {
                self.collect(paths, context);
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
                self.add(paths, context);
            }
            Show::Text(text) => {
                self.clear();
                self.words = Some(text);
                self.go(Screen::Write, context);
            }
            // A click meant for one offer must not answer another. The new one waits as a notification.
            Show::Offer(_) if place == Place::Quiet && self.offer().is_some() => {}
            Show::Offer(id) => self.go(Screen::Offer(id), context),
            Show::Transfer(Some(id)) if id.starts_with("text-") => self.go(Screen::Text(id), context),
            Show::Transfer(Some(id)) => self.go(Screen::Transfer(id), context),
            Show::Transfer(None) => self.go(Screen::Home, context),
            Show::Settings => self.go(Screen::Settings, context),
            Show::Links => self.go(Screen::Links, context),
            Show::Update => self.go(Screen::General, context),
        }
    }

    fn news(&mut self, state: State, context: &ComponentContext<Self>) {
        let running = |window: &Self| window.transfer().is_some_and(|transfer| !transfer.stage.is_over());
        let before = running(self);
        self.state = state;
        self.theme();
        if before && !running(self) {
            let link = self
                .transfer()
                .is_some_and(|transfer| transfer.link.is_some() && transfer.stage == Stage::Done);
            self.notice = link.then(|| "The link is copied. Paste it wherever you want".into());
        }
        let gone = match &self.screen {
            Screen::Offer(id) => self.offer().is_none().then(|| id.clone()),
            _ => None,
        };
        if let Some(id) = gone {
            // Otherwise the answer of the agent says how it goes on.
            if self.answered.as_ref() != Some(&id) {
                self.on_top = false;
                self.next(context);
                self.notice = Some("The offer is gone. The sender took it back, or it was open for too long".into());
            }
        }
    }

    /// After an offer: the next one, then what the person did before.
    fn next(&mut self, context: &ComponentContext<Self>) {
        let mut open = self
            .state
            .offers
            .iter()
            .filter(|offer| self.answered.as_ref() != Some(&offer.id));
        let next = match open.next() {
            Some(offer) => Screen::Offer(offer.id.clone()),
            None if !self.items.is_empty() => Screen::Send,
            None if self.words.is_some() => Screen::Write,
            None => Screen::Home,
        };
        self.go(next, context);
    }

    /// Files chosen while the code is on screen are for the phone. A new page would throw out one that is connected.
    fn add_here(&mut self, paths: Vec<PathBuf>, context: &ComponentContext<Self>) {
        let unused = self.state.guest.as_ref().is_some_and(|guest| guest.browser.is_none());
        if self.screen == Screen::Guest && unused {
            self.invite(paths, context);
        } else {
            self.add(paths, context);
        }
    }

    /// Adds files and goes to the list.
    fn add(&mut self, paths: Vec<PathBuf>, context: &ComponentContext<Self>) {
        if self.words.is_some() || self.screen == Screen::Write {
            self.clear();
        }
        self.notice = None;
        self.collect(paths, context);
        if self.offer().is_some() {
            self.notice = Some("Answer this first. Your files are kept until then".into());
        } else if !self.items.is_empty() && self.screen != Screen::Send {
            let notice = self.notice.take();
            self.go(Screen::Send, context);
            self.notice = notice;
        }
    }

    fn collect(&mut self, paths: Vec<PathBuf>, context: &ComponentContext<Self>) {
        for path in paths {
            if self.items.iter().any(|item| item.path == path) {
                continue;
            }
            let Ok(info) = std::fs::metadata(&path) else {
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                self.notice = Some(format!("{name} cannot be read"));
                continue;
            };
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
            let folder = info.is_dir();
            if folder {
                // Counting a large folder takes a while.
                let path = path.clone();
                context.spawn_background(move |_| {
                    let found = bs_core::sources::collect(std::slice::from_ref(&path));
                    let files = found.files.iter().filter(|file| !file.dir).count();
                    Message::Measured(path, found.total(), files)
                });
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

    fn invite(&mut self, paths: Vec<PathBuf>, context: &ComponentContext<Self>) {
        (self.busy, self.notice) = (true, None);
        self.ask(context, Command::Invite(Some(paths)), After::Go(Screen::Guest));
    }

    fn pick(&mut self, what: Pick, context: &ComponentContext<Self>) {
        let owner = self.handle;
        self.folder_for = self.offer().map(|offer| offer.id.clone());
        context.spawn_background(move |_| Message::Picked(what, system::pick(owner, what)));
    }

    fn picked(&mut self, what: Pick, mut paths: Vec<PathBuf>, context: &ComponentContext<Self>) {
        if paths.is_empty() {
            if self.items.is_empty() {
                self.to = None;
            }
            return;
        }
        match what {
            Pick::Files | Pick::Folders => self.add_here(paths, context),
            Pick::Picture => {
                let Some(to) = bs_core::dirs::data_dir().map(|dir| dir.join("picture.jpg")) else {
                    return;
                };
                context.spawn_background(move |_| {
                    let saved = system::save_picture(paths.remove(0), to).and_then(|()| send(Command::Picture));
                    Message::Answer(After::Nothing, Screen::Profile, saved)
                });
            }
            Pick::Own => {
                let folder = paths.remove(0);
                match self.own.take() {
                    Some(Own::Kind(kind)) => {
                        self.state.settings.kind_folders.insert(kind, folder);
                        self.save(context);
                    }
                    Some(Own::Device(device)) => {
                        let folder = Some(folder);
                        self.ask(context, Command::Keep { device, folder }, After::Nothing);
                    }
                    None => {}
                }
            }
            Pick::Target => {
                let folder = paths.remove(0);
                match self.folder_for.take() {
                    // If the offer is gone meanwhile, the agent says so, and nothing else changes.
                    Some(offer) => self.ask(context, Command::Folder { offer, folder }, After::Nothing),
                    None => {
                        self.state.settings.download_dir = Some(folder);
                        self.save(context);
                    }
                }
            }
        }
    }

    fn save(&mut self, context: &ComponentContext<Self>) {
        self.notice = None;
        let settings = Box::new(self.state.settings.clone());
        self.ask(context, Command::Save(settings), After::Nothing);
    }

    fn enter(&mut self, context: &ComponentContext<Self>) {
        let text = self.field.trim().to_owned();
        let settings = |change: &dyn Fn(&mut Settings)| {
            let mut settings = self.state.settings.clone();
            change(&mut settings);
            Command::Save(Box::new(settings))
        };
        let (command, after) = match &self.screen {
            Screen::Welcome => {
                let next = if self.items.is_empty() {
                    Screen::Home
                } else {
                    Screen::Send
                };
                let start = |settings: &mut Settings| {
                    settings.welcomed = true;
                    settings.anonymous = text.is_empty();
                    if !text.is_empty() {
                        settings.name.clone_from(&text);
                    }
                };
                (settings(&start), After::Go(next))
            }
            Screen::Profile => (
                settings(&|settings| settings.name.clone_from(&text)),
                After::Say("Saved"),
            ),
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
            Screen::Connect(_) if text.is_empty() || self.code.trim().is_empty() || self.busy => return,
            Screen::Connect(instead) => {
                let command = Command::Connect {
                    address: text,
                    code: self.code.trim().to_owned(),
                    instead: instead.clone(),
                };
                (command, After::Connected)
            }
            Screen::NewInbox if text.is_empty() || self.busy => return,
            Screen::NewInbox => {
                let Ok(lifetime) = self.link_form.time(None) else {
                    return;
                };
                let command = Command::OpenInbox {
                    server: self.link_server.clone(),
                    title: text,
                    lifetime,
                };
                (command, After::Opened(self.link_server.clone()))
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
            Screen::Address if text.is_empty() => return,
            Screen::Address => (Command::Find(text), After::Go(Screen::Nearby)),
            Screen::Device(id) => {
                let device = id.clone();
                (Command::Rename { device, name: text }, After::Say("Saved"))
            }
            _ => return,
        };
        (self.busy, self.notice) = (true, None);
        self.ask(context, command, after);
    }

    fn accept(&mut self, context: &ComponentContext<Self>) {
        let asks = self.state.settings.existing == bs_core::settings::Existing::Ask;
        let Some(offer) = self.offer() else { return };
        let wanted = offer
            .files
            .iter()
            .map(|file| file.id)
            .filter(|id| !self.without.contains(id));
        let command = Command::Accept {
            offer: offer.id.clone(),
            files: (!self.without.is_empty()).then(|| wanted.collect()),
            replace: asks.then_some(self.replace),
        };
        let after = After::Go(Screen::Transfer(offer.id.clone()));
        self.answered = Some(offer.id.clone());
        (self.on_top, self.notice) = (false, None);
        self.busy = true;
        self.ask(context, command, after);
    }

    /// Asks the agent on another thread, so the window never waits.
    fn ask(&self, context: &ComponentContext<Self>, command: Command, after: After) {
        let from = self.screen.clone();
        context.spawn_background(move |_| Message::Answer(after, from, send(command)));
    }

    /// The choice is only a question if there is more than one file.
    pub fn can_zip(&self) -> bool {
        self.items.len() > 1 || self.items.iter().any(|item| item.kind == Kind::Folder)
    }
}

/// Waits for the next news on another thread.
fn listen(context: &ComponentContext<Window>) {
    context.spawn_background(|_| Message::Push(AGENT.lock().unwrap().as_mut().and_then(Iterator::next)));
}

fn send(command: Command) -> Result<Option<String>, String> {
    let dir = bs_core::dirs::data_dir().ok_or("Windows does not say where settings belong")?;
    let reply = bs_ipc::send(&dir, command).map_err(|problem| problem.to_string())?;
    Ok(reply.id)
}

pub type Click = Callback<()>;
