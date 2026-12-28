//! How long a new link works, and what else it can do

use crate::Server;
use bf_core::text::count;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const LIFETIMES: [(&str, i64); 4] = [
    ("1 hour", HOUR),
    ("1 day", DAY),
    ("7 days", 7 * DAY),
    ("30 days", 30 * DAY),
];

/// How a new link should be. The password stands in the text field of the screen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkForm {
    pub locked: bool,
    /// Only counts if the server takes such links
    pub encrypted: bool,
    /// Milliseconds. `None` for a link without an end
    pub lifetime: Option<i64>,
    /// Typed days, if none of the usual times fits
    pub days: Option<String>,
}

impl LinkForm {
    /// What the server usually does
    pub fn new(server: Option<&Server>) -> Self {
        let lifetime = server.and_then(|server| server.default_lifetime);
        let usual = lifetime.is_some_and(|time| LIFETIMES.iter().any(|(_, usual)| *usual == time));
        Self {
            locked: false,
            encrypted: false,
            lifetime,
            days: (!usual).then(|| lifetime.map(days).unwrap_or_default()),
        }
    }

    pub fn week() -> Self {
        Self {
            lifetime: Some(7 * DAY),
            ..Self::default()
        }
    }

    /// The same wishes for another server
    pub fn like(self, other: &Self) -> Self {
        Self {
            locked: other.locked,
            encrypted: other.encrypted,
            ..self
        }
    }

    pub fn choose(&mut self, index: usize, server: Option<&Server>) {
        match allowed(server).get(index) {
            Some((_, time)) => (self.lifetime, self.days) = (Some(*time), None),
            None => self.days = Some(self.lifetime.map(days).unwrap_or_default()),
        }
    }

    pub fn write_days(&mut self, text: String) {
        self.days = Some(text);
    }

    /// The time in milliseconds, or what is wrong with it
    pub fn time(&self, server: Option<&Server>) -> Result<Option<i64>, String> {
        let most = server.and_then(|server| server.max_lifetime);
        let time = match self.days.as_deref().map(str::trim) {
            None => self.lifetime,
            Some("") => None,
            Some(text) => {
                let days: Option<f64> = text.replace(',', ".").parse().ok();
                let days = days.filter(|days| (0.001..=36_500.0).contains(days));
                Some((days.ok_or("Enter a number of days, such as 14")? * DAY as f64) as i64)
            }
        };
        match most {
            Some(most) if time.is_none_or(|time| time > most) => {
                Err(format!("Links on this server work for at most {}", words(most)))
            }
            _ => Ok(time),
        }
    }
}

fn days(time: i64) -> String {
    let days = (time as f64 / DAY as f64 * 100.0).round() / 100.0;
    format!("{days}")
}

fn words(time: i64) -> String {
    match time {
        ..HOUR => count((time / 60_000) as usize, "minute", "minutes"),
        HOUR..DAY => count((time / HOUR) as usize, "hour", "hours"),
        _ if time % DAY == 0 => count((time / DAY) as usize, "day", "days"),
        _ => format!("{} days", days(time)),
    }
}

/// The usual times that the server takes
pub fn allowed(server: Option<&Server>) -> Vec<(&'static str, i64)> {
    let most = server.and_then(|server| server.max_lifetime).unwrap_or(i64::MAX);
    LIFETIMES.into_iter().filter(|(_, time)| *time <= most).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_for_links() {
        let server = |default_lifetime, max_lifetime| Server {
            default_lifetime,
            max_lifetime,
            ..Server::default()
        };
        let free = server(Some(7 * DAY), None);
        let mut form = LinkForm::new(Some(&free));
        assert_eq!((form.time(Some(&free)), &form.days), (Ok(Some(7 * DAY)), &None));
        form.choose(4, Some(&free));
        assert_eq!(form.days.as_deref(), Some("7"), "it starts with what was chosen before");
        for (typed, expected) in [("0,5", Ok(Some(DAY / 2))), (" ", Ok(None)), ("14", Ok(Some(14 * DAY)))] {
            form.write_days(typed.into());
            assert_eq!(form.time(Some(&free)), expected, "{typed}");
        }
        form.write_days("soon".into());
        assert!(form.time(Some(&free)).is_err());

        let strict = server(Some(3 * DAY), Some(7 * DAY));
        let mut form = LinkForm::new(Some(&strict));
        assert_eq!(
            (form.time(Some(&strict)), form.days.as_deref()),
            (Ok(Some(3 * DAY)), Some("3"))
        );
        form.write_days(String::new());
        assert_eq!(
            form.time(Some(&strict)),
            Err("Links on this server work for at most 7 days".into())
        );
        assert_eq!(allowed(Some(&strict)).len(), 3);
    }
}
