use bf_core::devices::Trust;
use bf_core::settings::{Happening, Settings};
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
    /// Upload files and make a link. The reply has the ID of the transfer.
    Share {
        /// The ID of a server
        server: String,
        paths: Vec<PathBuf>,
        zip: bool,
        /// Only the link has the key.
        encrypt: bool,
        password: Option<String>,
        /// Milliseconds. `None` for a link without an end
        lifetime: Option<i64>,
    },
    /// Put a text into the clipboard, where it stays after the window has closed.
    Copy(String),
    /// Put the link of an upload into the clipboard.
    CopyLink(String),
    /// Use this server, with a code from its website. The reply comes when it works.
    Connect {
        address: String,
        code: String,
        /// A server from the list that this one takes the place of
        instead: Option<String>,
    },
    Disconnect(String),
    /// Whether somebody looks at the own links. As long as they do, the list stays new.
    Links(bool),
    /// Change one of them. The reply comes when the server has done it.
    Change {
        server: String,
        link: String,
        what: Change,
    },
    /// Make a link where others send files to this computer. The reply has its ID.
    OpenInbox {
        server: String,
        title: String,
        /// How long it takes files, in milliseconds
        lifetime: Option<i64>,
    },
    CloseInbox {
        server: String,
        inbox: String,
    },
    /// Pause something that is being sent, and go on with it.
    Pause(String),
    Resume(String),
    /// Everything else that is being sent waits for this one.
    First(String),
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

/// What can happen to a link
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    /// It works for so long from now on, in milliseconds. `None` for no end
    Extend(Option<i64>),
    /// It stops working, and can come back for a day.
    Withdraw,
    Restore,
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
    /// The own links on all servers
    Links,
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
    /// Why phones with LocalSend cannot send here.
    pub localsend_problem: Option<String>,
    pub guest: Option<Guest>,
    pub check: Option<Check>,
    pub update: Update,
    pub servers: Vec<Server>,
    /// Only while somebody looks at them, and as soon as the first server has answered
    pub links: Option<Links>,
}

/// What is on the servers
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Links {
    /// The newest first
    pub links: Vec<MyLink>,
    pub inboxes: Vec<Inbox>,
    /// Servers that did not answer, and why
    pub problems: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyLink {
    pub server: String,
    pub id: String,
    pub url: String,
    /// The title, or the first file
    pub name: String,
    pub life: Life,
    pub files: usize,
    pub bytes: u64,
    /// Then `url` is complete only on the computer that made it.
    pub encrypted: bool,
    pub password: bool,
    /// Who sent the files, if it was not the owner
    pub from: Option<String>,
    pub downloads: u64,
    pub created: i64,
    pub expires: Option<i64>,
    /// Set as long as visitors have to wait
    pub opens: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Life {
    /// Percent that have arrived
    Uploading(u8),
    #[default]
    Ready,
    /// Until when it can come back
    Withdrawn(Option<i64>),
    /// It has ended, or was never finished.
    Over,
}

/// A link where others send files to this computer
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    pub server: String,
    pub id: String,
    pub url: String,
    pub title: String,
    pub uploads: u64,
    /// `None`: until it is closed
    pub expires: Option<i64>,
}

/// A server that this computer is connected to
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    /// The ID of this computer there. No two servers give the same one.
    pub id: String,
    pub name: String,
    /// The address in use, or the last one
    pub address: String,
    pub way: Way,
    /// Everything below is only known after it has answered once.
    pub version: String,
    /// The account that this computer belongs to
    pub user: String,
    /// Bytes that can still be uploaded
    pub room: u64,
    /// Whether this account may upload
    pub uploads: bool,
    /// Whether links may hide who made them
    pub anonymous: bool,
    /// Whether it takes links that it cannot read
    pub encrypted: bool,
    /// Milliseconds
    pub default_lifetime: Option<i64>,
    pub max_lifetime: Option<i64>,
    /// Bytes in one link
    pub max_size: Option<u64>,
}

/// How the server is reached
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    #[default]
    Looking,
    /// Through the home network
    Home,
    /// Through its public address
    Internet,
    /// Not at all, and why
    Lost(String),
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
    /// Somebody with a browser instead of Bulkferry.
    pub guest: bool,
    /// On the website of the server, and whether they are in the same network as the server
    pub server: Option<bool>,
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
    /// Somebody here paused it.
    Held,
    /// Another one goes first.
    Queued,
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
    /// Set if the files go to the server
    pub link: Option<ShareLink>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareLink {
    /// Empty for the first moment. It works before the upload is finished.
    pub url: String,
    pub password: bool,
    /// Known at the end. `None` for a link without an end
    pub expires: Option<i64>,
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
