//! Local network protocol "BS-LAN v1", described in `docs/protocol-lan.md`.

mod adapters;
mod blocks;
mod body;
mod check;
mod control;
mod data;
pub mod discovery;
mod error;
mod guest;
pub mod identity;
mod incoming;
mod journal;
mod limiter;
mod localsend;
pub mod message;
mod node;
mod outgoing;
mod parcel;
mod platform;
mod tls;

pub use adapters::{Link, Medium};
pub use blocks::BLOCK;
pub use check::Check;
pub use error::Error;
pub use guest::{GuestNews, Invitation};
pub use localsend::PORT as LOCALSEND_PORT;
pub use message::Reason;
pub use node::BoxFuture;
pub use node::{Answer, Config, Event, Listen, Node, Offered, OfferedFile, Peer, Received, Target};
pub use outgoing::{Outgoing, Phase, Progress, Report, What};
pub use parcel::{Outside, Parcel};

/// mDNS service that Bulkferry devices announce.
pub const SERVICE_TYPE: &str = "_bulkferry._tcp.local.";

/// TLS application protocol name. A device that speaks another version refuses the connection.
pub const ALPN: &[u8] = b"bulkferry/1";

/// Version field of every message.
pub const PROTOCOL_VERSION: u32 = 1;

/// Inner parts for the fuzzer in `fuzz/` and for tests that break the rules on purpose.
#[doc(hidden)]
pub mod internals {
    pub use crate::data::*;
    pub use crate::incoming::check_offer;
    pub use crate::tls::{Stream, Tls};
}
