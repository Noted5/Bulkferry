//! Numbers, sizes and names for people.

use bs_core::devices::{Standing, Trust};
use bs_core::history::{Direction, Entry};

pub fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if value < 999.5 {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1000.0;
    }
    format!("{value:.2} TB")
}

/// Reads sizes such as 500K, 10M or 4G.
pub fn parse_size(text: &str) -> Result<u64, String> {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let factor: u64 = match text[digits.len()..].to_uppercase().trim_end_matches('B') {
        "" => 1,
        "K" => 1000,
        "M" => 1_000_000,
        "G" => 1_000_000_000,
        _ => return Err("use a number with K, M or G, such as 10M".into()),
    };
    let number: u64 = digits
        .parse()
        .map_err(|_| "use a number with K, M or G, such as 10M".to_owned())?;
    number.checked_mul(factor).ok_or("this number is too large".into())
}

/// Reads file numbers such as `1,3-5`, counted from 1.
pub fn parse_choice(text: &str, count: usize) -> Option<Vec<u32>> {
    let mut chosen = Vec::new();
    for part in text.split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (from, to): (usize, usize) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
        if from == 0 || from > to || to > count {
            return None;
        }
        chosen.extend(from as u32 - 1..to as u32);
    }
    Some(chosen)
}

/// Text from other devices could contain codes that control the terminal.
pub fn plain(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() && c != '\n' && c != '\t' {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

pub fn standing(standing: &Standing) -> &'static str {
    match standing {
        Standing {
            trust: Trust::Trusted, ..
        } => "trusted",
        Standing {
            trust: Trust::Blocked, ..
        } => "blocked",
        Standing { known: true, .. } => "known",
        Standing { name_taken: true, .. } => "WARNING: another device that you know uses this name",
        _ => "new device",
    }
}

pub fn time(ms: i64) -> String {
    let time = jiff::Timestamp::from_millisecond(ms).unwrap_or_default();
    time.to_zoned(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d %H:%M")
        .to_string()
}

pub fn entry(entry: &Entry) -> String {
    let direction = if entry.direction == Direction::Sent {
        "sent to"
    } else {
        "received from"
    };
    let problem = entry
        .problem
        .as_deref()
        .map(|problem| format!("  ({problem})"))
        .unwrap_or_default();
    let names = match entry.names.as_slice() {
        [] => String::new(),
        [name] => plain(name),
        [name, ..] => format!("{} and more", plain(name)),
    };
    let (time, name) = (time(entry.time), plain(&entry.device_name));
    format!(
        "{time}  {direction} {name}  {} files, {}  {names}{problem}",
        entry.files,
        size(entry.bytes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(
            [size(0), size(999), size(1500), size(4_000_000_000)],
            ["0 B", "999 B", "1.5 KB", "4.0 GB"]
        );
        assert_eq!(
            [parse_size("10M"), parse_size("4gb"), parse_size("7")],
            [Ok(10_000_000), Ok(4_000_000_000), Ok(7)]
        );
        assert!(
            ["", "M", "1X", "-1", "99999999999999G"]
                .iter()
                .all(|text| parse_size(text).is_err())
        );
    }

    #[test]
    fn choices() {
        assert_eq!(parse_choice("1, 3-5", 5), Some(vec![0, 2, 3, 4]));
        assert!(
            ["0", "6", "3-2", "x", "", "1,"]
                .iter()
                .all(|text| parse_choice(text, 5).is_none())
        );
    }

    #[test]
    fn terminal_codes_are_removed() {
        assert_eq!(plain("a\u{1b}[2Jb\nc"), "a\u{fffd}[2Jb\nc");
    }
}
