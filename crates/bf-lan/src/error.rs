use crate::message::Reason;
use std::fmt;

/// What can go wrong between two devices, in words for people.
#[derive(Debug)]
pub enum Error {
    /// The connection broke. Trying again can help.
    Lost(String),
    /// Nobody answered at any known address.
    Unreachable(String),
    /// The other side said something that makes no sense.
    Protocol(String),
    /// The other side said no.
    Declined(Reason),
    /// The other side gave up, with its explanation.
    Remote(String),
    /// Somebody cancelled.
    Cancelled { by_other: bool },
    /// The address belongs to another device than expected.
    WrongDevice,
    /// The same files are already on their way to this device.
    AlreadyRunning,
    /// A problem on this device, such as a full disk.
    Local(String),
}

impl Error {
    pub(crate) fn lost(error: impl fmt::Display) -> Self {
        Self::Lost(error.to_string())
    }

    pub(crate) fn protocol(text: impl Into<String>) -> Self {
        Self::Protocol(text.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // What the system says about it stays in the debug output. It helps nobody here.
            Self::Lost(_) => f.write_str("The connection was lost. Check the network and send again"),
            Self::Unreachable(_) => f.write_str(
                "The device does not answer. Check that Bulkferry or LocalSend is open there, and that its firewall allows it",
            ),
            Self::Protocol(why) => write!(f, "The other device sent something unexpected: {why}"),
            Self::Declined(reason) => f.write_str(reason.text()),
            Self::Remote(why) => write!(f, "The other device stopped the transfer: {why}"),
            Self::Cancelled { by_other: true } => f.write_str("The other person cancelled the transfer"),
            Self::Cancelled { by_other: false } => f.write_str(bf_core::history::CANCELLED),
            Self::WrongDevice => f.write_str("Another device answered at this address, so nothing was sent"),
            Self::AlreadyRunning => f.write_str("These files are already being sent to this device"),
            Self::Local(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}
