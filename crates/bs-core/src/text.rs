//! Numbers in words for people, the same in every BulkShare program.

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

/// What the system says about a problem, without the number that only programmers need.
pub fn reason(error: &std::io::Error) -> String {
    let text = error.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    text.trim_end_matches('.').to_owned()
}

pub fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

pub fn files(number: usize) -> String {
    count(number, "file", "files")
}

/// Time that is left. Rounded, because it is only a guess.
pub fn time_left(seconds: u64) -> String {
    match seconds {
        0..5 => "a few seconds left".into(),
        5..55 => format!("{} seconds left", seconds.next_multiple_of(5)),
        55..3300 => format!("{} left", count(seconds.div_ceil(60) as usize, "minute", "minutes")),
        3300..86400 => format!("{} left", count(seconds.div_ceil(3600) as usize, "hour", "hours")),
        _ => "more than a day left".into(),
    }
}

/// A moment in the past, as short as possible.
pub fn when(ms: i64) -> String {
    let zone = jiff::tz::TimeZone::system();
    let Ok(time) = jiff::Timestamp::from_millisecond(ms) else {
        return String::new();
    };
    ago(&time.to_zoned(zone), &jiff::Zoned::now())
}

/// A moment that is still to come, as short as possible.
pub fn until(ms: i64) -> String {
    let zone = jiff::tz::TimeZone::system();
    let Ok(time) = jiff::Timestamp::from_millisecond(ms) else {
        return String::new();
    };
    ahead(&time.to_zoned(zone), &jiff::Zoned::now())
}

fn ahead(time: &jiff::Zoned, now: &jiff::Zoned) -> String {
    let day = time.date();
    if day == now.date() {
        time.strftime("today, %H:%M").to_string()
    } else if now.date().tomorrow().is_ok_and(|tomorrow| tomorrow == day) {
        time.strftime("tomorrow, %H:%M").to_string()
    } else {
        time.strftime("%-d %B %Y").to_string()
    }
}

fn ago(time: &jiff::Zoned, now: &jiff::Zoned) -> String {
    let day = time.date();
    if day == now.date() {
        time.strftime("Today, %H:%M").to_string()
    } else if now.date().yesterday().is_ok_and(|yesterday| yesterday == day) {
        time.strftime("Yesterday, %H:%M").to_string()
    } else if time.year() == now.year() {
        time.strftime("%-d %B, %H:%M").to_string()
    } else {
        time.strftime("%-d %B %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_have_no_numbers() {
        let error = std::fs::read("this does not exist").unwrap_err();
        assert!(error.to_string().contains("os error"));
        let reason = reason(&error);
        assert!(
            !reason.is_empty() && !reason.contains("os error") && !reason.ends_with('.'),
            "{reason}"
        );
        assert_eq!(
            super::reason(&std::io::Error::other("The file changed")),
            "The file changed"
        );
    }

    #[test]
    fn dates_are_short() {
        let time = |text: &str| -> jiff::Zoned { text.parse().unwrap() };
        let coming = [
            "2026-12-31T20:15[UTC]",
            "2027-01-01T08:05[UTC]",
            "2027-01-07T10:00[UTC]",
        ]
        .map(|text| ahead(&time(text), &time("2026-12-31T09:00[UTC]")));
        assert_eq!(coming, ["today, 20:15", "tomorrow, 08:05", "7 January 2027"]);
        let now = time("2026-03-01T09:00[UTC]");
        let shown = [
            "2026-03-01T08:05[UTC]",
            "2026-02-28T23:59[UTC]",
            "2026-01-07T10:00[UTC]",
            "2025-12-24T10:00[UTC]",
        ]
        .map(|text| ago(&time(text), &now));
        assert_eq!(
            shown,
            [
                "Today, 08:05",
                "Yesterday, 23:59",
                "7 January, 10:00",
                "24 December 2025"
            ]
        );
    }

    #[test]
    fn numbers_are_easy_to_read() {
        assert_eq!(
            [size(0), size(999), size(1500), size(4_000_000_000)],
            ["0 B", "999 B", "1.5 KB", "4.0 GB"]
        );
        assert_eq!(
            [
                time_left(2),
                time_left(31),
                time_left(60),
                time_left(61),
                time_left(3400)
            ],
            [
                "a few seconds left",
                "35 seconds left",
                "1 minute left",
                "2 minutes left",
                "1 hour left"
            ]
        );
        assert_eq!([files(1), files(2)], ["1 file", "2 files"]);
    }
}
