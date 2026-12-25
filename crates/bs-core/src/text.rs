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

#[cfg(test)]
mod tests {
    use super::*;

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
