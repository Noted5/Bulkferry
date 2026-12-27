//! The way from the app to a BulkShare Server. The calls are described in `docs/api.md`.

mod address;
mod call;
mod http;
mod links;
pub mod secret;
mod server;
mod upload;

pub use address::Base;
pub use call::{Call, Kept, Reply};
pub use http::{Http, Line};
pub use hyper::Method;
pub use links::{Inbox, MyLink};
pub use server::{About, Access, News, Offer, OfferedFile, Pickup, Server, pair};
pub use upload::{Done, Monitor, Pace, Reserved, Upload, Wish};

/// Why something did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fail {
    /// The connection. Trying again can help.
    Lost(String),
    /// The server says no, with a code for programs and a sentence for people.
    Refused {
        status: u16,
        code: String,
        message: String,
    },
    /// The other side cannot prove who it is.
    Certificate(String),
    /// Something on this computer
    Local(String),
    Cancelled,
}

impl Fail {
    fn lost(error: impl std::fmt::Display) -> Self {
        Self::Lost(error.to_string())
    }

    pub fn code(&self) -> &str {
        match self {
            Self::Refused { code, .. } => code,
            _ => "",
        }
    }

    /// The server does not know this computer any more.
    pub fn is_unknown_device(&self) -> bool {
        self.code() == "bad_device"
    }

    /// It can work later without anybody changing something.
    pub fn may_pass(&self) -> bool {
        match self {
            Self::Lost(_) => true,
            Self::Refused { status, code, .. } => {
                code != "disk_full" && (*status >= 500 || matches!(status, 408 | 429) || code == "replaced")
            }
            _ => false,
        }
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lost(_) => f.write_str("The server does not answer"),
            Self::Refused { message, .. } | Self::Certificate(message) | Self::Local(message) => f.write_str(message),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

impl std::error::Error for Fail {}
