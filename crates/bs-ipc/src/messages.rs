use bs_core::devices::Trust;
use bs_core::settings::{Happening, Settings};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    Watch { process: u32 },
    Do(Command),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Open the window, or bring it to the front.
    Open(Show, Place),
    /// The window has shown what was asked for last.
    Shown,
    /// The transfer on screen. It needs no notification.
    Viewing(Option<String>),
    /// Look for a device at an address. The reply has its ID.
    Find(String),
    /// Send to devices from the lists. For a known one that is not there, the files wait.
    /// The reply has the ID of the first transfer.
    Send {
        to: Vec<String>,
        paths: Vec<PathBuf>,
        zip: bool,
    },
    /// The reply comes when everybody has it.
    Text {
        to: Vec<String>,
        body: String,
    },
    /// Send a failed transfer when the device is there again.
    Wait(String),
    /// Open the page for a browser, with files for it. `None` closes it.
    Invite(Option<Vec<PathBuf>>),
    /// Measure the speed to a device from the list.
    Check(String),
    Accept {
        offer: String,
        /// `None` for all files.
        files: Option<Vec<u32>>,
        /// `None` for the answer from the settings.
        replace: Option<bool>,
    },
    Decline(String),
    /// Another folder for one offer.
    Folder {
        offer: String,
        folder: PathBuf,
    },
    Cancel(String),
    Retry(String),
    /// Remove a finished transfer or a text from the lists.
    Dismiss(String),
    /// Show received files in the file manager.
    Reveal(String),
    /// The same for a place from the history.
    Locate(PathBuf),
    ClearHistory,
    Save(Box<Settings>),
    Online(bool),
    /// The file `picture.jpg` in the data folder has changed.
    Picture,
    Trust {
        device: String,
        trust: Trust,
    },
    Rename {
        device: String,
        name: String,
    },
    /// A folder for everything from this device. `None` for the normal one.
    Keep {
        device: String,
        folder: Option<PathBuf>,
    },
    Forget(String),
    Play(Happening),
    Autostart(bool),
    /// Add or remove the right-click entry.
    Menu(bool),
    LookForUpdate,
    /// Load and install the version that was found.
    InstallUpdate,
    Quit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub problem: Option<String>,
    pub id: Option<String>,
}

/// What the window opens with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Show {
    Home,
    Send(Vec<PathBuf>),
    /// A text to send, such as a copied link.
    Text(String),
    Offer(String),
    Transfer(Option<String>),
    Settings,
    /// Where updates are shown.
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// In the middle of the screen that the person works on.
    Centre,
    Tray,
    /// On top, but without taking the keyboard. Nobody asked for the window.
    Quiet,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Push {
    State(Box<State>),
    Show(Show, Place),
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub version: String,
    pub settings: Settings,
    /// Others can really send to this device right now.
    pub online: bool,
    /// The port in use, 0 while offline.
    pub port: u16,
    /// Why it is not online, or another problem that stays.
    pub problem: Option<String>,
    /// Addresses for people who have to type one.
    pub addresses: Vec<String>,
    pub nearby: Vec<Person>,
    pub offers: Vec<Offer>,
    /// Newest last.
    pub transfers: Vec<Transfer>,
    pub texts: Vec<Text>,
    pub devices: Vec<Known>,
    pub autostart: bool,
    pub menu: bool,
    /// Why the shortcut for copied files does not work.
    pub shortcut_problem: Option<String>,
    pub guest: Option<Guest>,
    pub check: Option<Check>,
    pub update: Update,
}

/// The way to a new version.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update {
    /// This copy cannot update itself.
    #[default]
    None,
    /// Nobody has looked yet.
    Unknown,
    Looking,
    /// This is the newest one.
    Newest,
    Found(String),
    /// Percent.
    Loading(String, u8),
    /// It is installed as soon as no transfer is running.
    Ready(String),
    Failed(String),
}

/// The page that is open for a browser.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guest {
    pub address: String,
    /// Files that wait for the guest, and how many it has.
    pub files: usize,
    pub downloaded: usize,
    pub busy: bool,
    /// Such as `iPhone`, once the code was used.
    pub browser: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub device: String,
    /// `None` while it is running.
    pub result: Option<Result<Speed, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speed {
    /// Bytes per second to the device, and back.
    pub there: u64,
    pub back: u64,
    pub here: Link,
    pub other: Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub medium: Medium,
    /// Bits per second that the network card reports. 0 if nobody knows.
    pub speed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Medium {
    Cable,
    Wifi,
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// The short device ID.
    pub id: String,
    pub name: String,
    pub os: String,
    pub known: bool,
    pub trusted: bool,
    /// Uses the name of another known device.
    pub name_taken: bool,
    pub picture: Option<PathBuf>,
    /// Somebody with a browser instead of BulkShare.
    pub guest: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub id: u32,
    pub path: String,
    /// `None` for folders and for a zip that is still being created.
    pub size: Option<u64>,
    pub dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: String,
    pub from: Person,
    /// The first [`MAX_SHOWN`] files.
    pub files: Vec<File>,
    pub count: usize,
    pub total: u64,
    pub folder: PathBuf,
    pub free: Option<u64>,
    /// Items with a name that is taken in the folder.
    pub taken: usize,
    /// Files that go to a folder of their own, because of their kind.
    pub elsewhere: usize,
}

/// Longer lists only say how many more there are.
pub const MAX_SHOWN: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    /// The device is not there. It starts by itself when it comes.
    Waiting,
    Connecting,
    /// The other person has to accept.
    Asking,
    Running,
    /// The connection broke. It goes on by itself.
    Paused,
    Done,
    Failed(String),
    /// Somebody here cancelled it.
    Cancelled,
}

impl Stage {
    pub fn is_over(&self) -> bool {
        matches!(self, Self::Done | Self::Failed(_) | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    pub id: String,
    pub receiving: bool,
    pub other: Person,
    /// The first [`MAX_SHOWN`] files.
    pub files: Vec<File>,
    pub count: usize,
    pub bytes: u64,
    pub total: u64,
    /// Bytes per second.
    pub speed: u64,
    /// Seconds.
    pub left: Option<u64>,
    pub current: Option<String>,
    pub stage: Stage,
    /// Path and reason of every file that did not arrive.
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text {
    pub id: String,
    pub from: Person,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub id: String,
    pub name: String,
    pub trust: Trust,
    pub last_seen: i64,
    /// Its files go here instead of the normal folder.
    pub folder: Option<PathBuf>,
    /// It is on the network right now.
    pub near: bool,
    /// It has told how to wake it.
    pub wakes: bool,
}
