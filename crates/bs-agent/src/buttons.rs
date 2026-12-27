//! What the buttons of a notification say and do, on every system.

use crate::{Buttons, Note};
use bs_ipc::{Command, Place, Show};

/// Label and argument of every button
pub fn of(note: &Note) -> &'static [(&'static str, &'static str)] {
    match note.buttons {
        Buttons::None | Buttons::Links => &[],
        Buttons::Offer => &[("Accept", "accept"), ("Decline", "decline"), ("Show", "offer")],
        Buttons::OpenFolder => &[("Open folder", "folder")],
        Buttons::Retry => &[("Try again", "retry")],
        Buttons::CopyLink => &[("Copy link", "copy")],
        Buttons::Update => &[("Update now", "install"), ("Later", "later")],
    }
}

/// The argument of a click next to the buttons
pub fn press(note: &Note) -> &'static str {
    match note.buttons {
        Buttons::Offer => "offer",
        Buttons::Update => "update",
        Buttons::Links => "links",
        _ if note.id == "window" => "window",
        _ => "show",
    }
}

/// `id`: what the notification is about
pub fn command(argument: &str, id: String) -> Command {
    match argument {
        "accept" => Command::Accept {
            offer: id,
            files: None,
            replace: None,
        },
        "decline" => Command::Decline(id),
        "folder" => Command::Reveal(id),
        "retry" => Command::Retry(id),
        "copy" => Command::CopyLink(id),
        "offer" => Command::Open(Show::Offer(id), Place::Centre),
        "window" => Command::Open(Show::Home, Place::Centre),
        "update" => Command::Open(Show::Update, Place::Centre),
        "links" => Command::Open(Show::Links, Place::Centre),
        "install" => Command::InstallUpdate,
        // Only the notification goes away.
        "later" => Command::Viewing(None),
        _ => Command::Open(Show::Transfer(Some(id)), Place::Centre),
    }
}
