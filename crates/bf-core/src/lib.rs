//! Shared building blocks without any user interface or network code.

pub mod devices;
pub mod dirs;
pub mod filename;
pub mod history;
pub mod kind;
pub mod net;
pub mod settings;
pub mod sources;
pub mod store;
pub mod text;
pub mod zip_stream;

/// Name shown to people.
pub const PRODUCT_NAME: &str = "Bulkferry";

/// Version of this build, the same for every Bulkferry program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Milliseconds since 1970, the only time format in files and messages.
pub fn now_ms() -> i64 {
    to_ms(std::time::SystemTime::now())
}

pub fn to_ms(time: std::time::SystemTime) -> i64 {
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

/// Such as `2026-12-30T09:41:00Z`, and back
pub fn read_time(text: &str) -> Option<i64> {
    text.parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
}

pub fn write_time(ms: i64) -> Option<String> {
    jiff::Timestamp::from_millisecond(ms).ok().map(|time| time.to_string())
}

/// The opposite of [`to_ms`]. `None` if the system cannot express the time.
pub fn from_ms(ms: i64) -> Option<std::time::SystemTime> {
    let distance = std::time::Duration::from_millis(ms.unsigned_abs());
    if ms >= 0 {
        std::time::UNIX_EPOCH.checked_add(distance)
    } else {
        std::time::UNIX_EPOCH.checked_sub(distance)
    }
}
