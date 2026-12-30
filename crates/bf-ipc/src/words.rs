//! What the windows say about the news of the agent. Shared, so that every system uses the same words.

use crate::{Life, Link, Medium, MyLink, Person, Server, Speed, Stage, Transfer, Way};
use bf_core::history::{Direction, Entry};
use bf_core::text::{count, until};

/// Under the switch for phones
pub const LOCALSEND: &str = "They can send files here. Switch it off to use the LocalSend app on this computer";

pub fn system_name(os: &str) -> &str {
    match os {
        "windows" => "Windows PC",
        "macos" => "Mac",
        "linux" => "Linux PC",
        "" => "Computer",
        other => other,
    }
}

pub fn about(person: &Person) -> String {
    let device = system_name(&person.os);
    if person.guest {
        format!("{device}, in a browser")
    } else if person.name_taken {
        format!("{device}, not the one you know by this name")
    } else if person.known {
        device.to_owned()
    } else {
        format!("{device}, new")
    }
}

pub fn past_title(entry: &Entry) -> String {
    let name = &entry.device_name;
    match (entry.direction, &entry.problem) {
        (Direction::Sent, None) if entry.link.is_some() => format!("Link on {name}"),
        (Direction::Sent, None) => format!("Sent to {name}"),
        (Direction::Received, None) => format!("Received from {name}"),
        // Some of it may have arrived. The reason stands below.
        (Direction::Sent, _) => format!("To {name}"),
        (Direction::Received, _) => format!("From {name}"),
    }
}

/// The first file or folder, without the path inside it.
pub fn past_names(entry: &Entry) -> String {
    let mut tops = entry.names.iter().map(|name| name.split('/').next().unwrap_or(name));
    let first = tops.next().unwrap_or("Nothing");
    if tops.any(|other| other != first) {
        format!("{first} and more")
    } else {
        first.to_owned()
    }
}

pub fn share(transfer: &Transfer) -> f64 {
    if transfer.total == 0 {
        0.0
    } else {
        transfer.bytes as f64 / transfer.total as f64
    }
}

pub fn transfer_title(transfer: &Transfer) -> String {
    let name = &transfer.other.name;
    if transfer.link.is_some() {
        return match &transfer.stage {
            Stage::Done if !transfer.failed.is_empty() => "Not everything is in the link".into(),
            Stage::Done => "Your link is ready".into(),
            Stage::Failed(_) => "There is no link".into(),
            Stage::Cancelled => "Cancelled".into(),
            _ => format!("Uploading to {name}"),
        };
    }
    match (&transfer.stage, transfer.receiving) {
        (Stage::Waiting, _) => format!("Waiting for {name}"),
        (Stage::Done, _) if !transfer.failed.is_empty() => "Not everything arrived".into(),
        (Stage::Done, true) => format!("Received from {name}"),
        (Stage::Done, false) => format!("Sent to {name}"),
        (Stage::Failed(_), true) => format!("Not received from {name}"),
        (Stage::Failed(_), false) => format!("Not sent to {name}"),
        (Stage::Cancelled, _) => "Cancelled".into(),
        (_, true) => format!("Receiving from {name}"),
        (_, false) => format!("Sending to {name}"),
    }
}

pub fn state_words(transfer: &Transfer) -> String {
    match &transfer.stage {
        Stage::Paused if transfer.link.is_some() => "The server does not answer. It goes on by itself".into(),
        Stage::Connecting if transfer.link.is_some() => "Making the link".into(),
        Stage::Connecting if transfer.other.server.is_some() => "The files are on their way to the server".into(),
        stage => stage_words(stage),
    }
}

fn stage_words(stage: &Stage) -> String {
    match stage {
        Stage::Waiting => "Starts when the device is there".into(),
        Stage::Connecting => "Connecting".into(),
        Stage::Asking => "Waiting for the other person to accept".into(),
        Stage::Running => "Running".into(),
        Stage::Paused => "The connection broke. It goes on by itself".into(),
        Stage::Held => "Paused".into(),
        Stage::Queued => "Waits until another one is through".into(),
        Stage::Done => "Done".into(),
        Stage::Failed(reason) => reason.clone(),
        Stage::Cancelled => "Cancelled".into(),
    }
}

/// One line about the way to the server
pub fn way(server: &Server) -> String {
    match &server.way {
        Way::Looking => "Connecting".into(),
        Way::Home => "Connected through your home network".into(),
        Way::Internet => "Connected through the internet".into(),
        Way::Lost(problem) => problem.clone(),
    }
}

/// The address without what every address has
pub fn place(server: &Server) -> String {
    let short = server
        .address
        .split_once("://")
        .map_or(server.address.as_str(), |(_, rest)| rest);
    short.trim_end_matches('/').to_owned()
}

/// The website shows address and code next to each other, so both can be pasted at once.
pub fn split(text: &str) -> Option<(String, String)> {
    let (address, code) = text.trim().split_once(char::is_whitespace)?;
    let code = code.trim();
    (code.len() == 11 && code.contains('-')).then(|| (address.to_owned(), code.to_owned()))
}

pub fn times(number: u64) -> String {
    match number {
        0 => "Not downloaded yet".into(),
        number => format!("Downloaded {}", count(number as usize, "time", "times")),
    }
}

/// Until when a link works, or why it does not
pub fn end(link: &MyLink) -> String {
    match (&link.life, link.expires) {
        (Life::Uploading(percent), _) => format!("Uploading, {percent} %"),
        (Life::Withdrawn(Some(end)), _) => format!("Withdrawn. It can come back until {}", until(*end)),
        (Life::Withdrawn(None), _) => "Withdrawn".into(),
        (Life::Over, _) => "It has ended".into(),
        (Life::Ready, Some(end)) => format!("Until {}", until(end)),
        (Life::Ready, None) => "Without an end".into(),
    }
}

fn over(link: Link) -> String {
    let name = match link.medium {
        Medium::Cable => "cable",
        Medium::Wifi => "Wi-Fi",
        Medium::Other => return "an unknown or virtual network".into(),
    };
    match link.speed {
        0 => name.into(),
        // The number that is printed on routers and cables.
        speed if speed >= 1_000_000_000 => format!("{name}, {} Gbit/s", (speed as f64 / 1e8).round() / 10.0),
        speed => format!("{name}, {} Mbit/s", speed / 1_000_000),
    }
}

/// What the numbers mean, and what would help.
pub fn explain(speed: &Speed, name: &str) -> String {
    let ends = format!(
        "This computer uses {}. {name} uses {}.",
        over(speed.here),
        over(speed.other)
    );
    let slowest = speed.there.min(speed.back) * 8;
    let limits = [speed.here, speed.other]
        .map(|link| link.speed)
        .into_iter()
        .filter(|speed| *speed > 0);
    let wifi = [speed.here, speed.other].iter().any(|link| link.medium == Medium::Wifi);
    let advice = if wifi {
        " Wi-Fi is usually the limit here. A cable is faster."
    } else if limits.min().is_some_and(|limit| slowest > limit / 10 * 7) {
        " That is about as fast as this cable can be."
    } else {
        ""
    };
    ends + advice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_and_code_can_come_together() {
        let both = split(" http://192.168.1.10:8080  abcde-fghij ").unwrap();
        assert_eq!(both, ("http://192.168.1.10:8080".into(), "abcde-fghij".into()));
        assert_eq!(split("share.example.com"), None);
        assert_eq!(split("share example"), None);
    }
}
