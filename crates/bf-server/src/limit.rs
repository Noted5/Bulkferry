//! Slows down guessing. The counts live in memory, a restart forgets them.

use crate::error::{Fail, Result};
use axum::http::StatusCode;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often something may happen in a while.
#[derive(Clone, Copy)]
pub struct Rule(&'static str, u32, Duration);

const QUARTER: Duration = Duration::from_secs(15 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
pub const LOGIN: Rule = Rule("login", 10, QUARTER);
/// Against many addresses that guess for one account or share together
pub const LOGIN_NAME: Rule = Rule("login name", 100, QUARTER);
pub const SHARE: Rule = Rule("share", 10, QUARTER);
pub const SHARE_TOTAL: Rule = Rule("share total", 200, QUARTER);
pub const SETUP: Rule = Rule("setup", 10, QUARTER);
/// Asking for a passkey happens with every visit of the sign-in page, and nothing can be guessed there.
pub const PASSKEY: Rule = Rule("passkey", 100, QUARTER);
pub const SERVICE: Rule = Rule("service", 30, QUARTER);
pub const FORGOT: Rule = Rule("forgot", 10, QUARTER);
pub const PAIR: Rule = Rule("pair", 10, QUARTER);
pub const INVITE: Rule = Rule("invite", 20, QUARTER);
pub const NEW_SHARE: Rule = Rule("new share", 600, QUARTER);
pub const NEW_SHARE_ANYONE: Rule = Rule("new share anyone", 30, QUARTER);

/// Letters with a link, each for up to 20 people
pub const MAIL: Rule = Rule("mail", 30, QUARTER);
/// Codes for the own address, sent and typed
pub const MAIL_CODE: Rule = Rule("mail code", 10, QUARTER);
/// They can go to anybody, so they must not be good for bothering people.
pub const MAIL_CODE_DAY: Rule = Rule("mail code day", 20, DAY);
/// Messages about viruses, for one account. A stranger can send thousands of infected files at once.
pub const VIRUS: Rule = Rule("virus", 1, QUARTER);

/// Since when, how often, and for how long that counts
#[derive(Default)]
pub struct Limits(Mutex<HashMap<Key, (Instant, u32, Duration)>>);

/// The rule, and who it is about
type Key = (&'static str, String);

impl Limits {
    /// Counts one try, or refuses it.
    pub fn count(&self, rule: Rule, who: &str) -> Result<()> {
        let Rule(name, most, span) = rule;
        let now = Instant::now();
        let mut counts = self.0.lock().unwrap();
        let (start, count, _) = counts.entry((name, who.to_owned())).or_insert((now, 0, span));
        if now.duration_since(*start) >= span {
            (*start, *count) = (now, 0);
        }
        if *count >= most {
            let wait = (span - now.duration_since(*start)).as_secs() + 1;
            let message = match wait.div_ceil(60) {
                minutes @ ..120 => format!("Too many tries. Wait {minutes} minutes and try again"),
                minutes => format!("Too many tries. Wait {} hours and try again", minutes.div_ceil(60)),
            };
            return Err(Fail::new(StatusCode::TOO_MANY_REQUESTS, "too_many", message).with("wait_seconds", wait));
        }
        *count += 1;
        Ok(())
    }

    /// After a success, so that normal use never reaches the limit.
    pub fn forget(&self, rule: Rule, who: &str) {
        self.0.lock().unwrap().remove(&(rule.0, who.to_owned()));
    }

    /// Takes one try back, because it was no guess.
    pub fn give_back(&self, rule: Rule, who: &str) {
        if let Some((_, count, _)) = self.0.lock().unwrap().get_mut(&(rule.0, who.to_owned())) {
            *count = count.saturating_sub(1);
        }
    }

    pub fn clean(&self) {
        self.0
            .lock()
            .unwrap()
            .retain(|_, (start, _, span)| start.elapsed() < *span);
    }
}

/// Requests that run right now, by visitor. Without a limit, one of them could take every connection of the server.
#[derive(Default)]
pub struct Crowd(Mutex<HashMap<String, usize>>);

/// Far more than a household behind one address needs
const MOST_AT_ONCE: usize = 200;

/// Dropping it makes room for the next one.
pub struct Place {
    crowd: Arc<Crowd>,
    who: String,
}

impl Crowd {
    pub fn enter(self: &Arc<Self>, who: String) -> Result<Place> {
        let mut here = self.0.lock().unwrap();
        let count = here.entry(who.clone()).or_default();
        if *count >= MOST_AT_ONCE {
            let message = "Too many things are running from your address at once. Try again in a moment";
            return Err(Fail::new(StatusCode::TOO_MANY_REQUESTS, "too_many", message).with("wait_seconds", 5));
        }
        *count += 1;
        Ok(Place {
            crowd: self.clone(),
            who,
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut here = self.crowd.0.lock().unwrap();
        if let Some(count) = here.get_mut(&self.who) {
            *count -= 1;
            if *count == 0 {
                here.remove(&self.who);
            }
        }
    }
}

/// One customer often has a whole /64 of IPv6 addresses, so they count as one.
pub fn who(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => {
            let s = ip.segments();
            format!("{:x}:{:x}:{:x}:{:x}::", s[0], s[1], s[2], s[3])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_after_the_limit_and_forgets_after_a_success() {
        let limits = Limits::default();
        for _ in 0..10 {
            limits.count(LOGIN, "a").unwrap();
        }
        let refused = limits.count(LOGIN, "a").unwrap_err();
        assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
        limits.count(LOGIN, "b").unwrap();
        limits.count(SHARE, "a").unwrap();
        limits.forget(LOGIN, "a");
        limits.count(LOGIN, "a").unwrap();
    }

    #[test]
    fn after_the_time_it_starts_again() {
        let limits = Limits::default();
        let earlier = |time: Duration| {
            for (start, ..) in limits.0.lock().unwrap().values_mut() {
                *start -= time;
            }
        };
        for _ in 0..10 {
            limits.count(LOGIN, "a").unwrap();
        }
        earlier(QUARTER - Duration::from_secs(90));
        let refused = limits.count(LOGIN, "a").unwrap_err();
        assert!(refused.message.contains("Wait 2 minutes"), "{}", refused.message);
        // Being refused does not make it longer.
        earlier(Duration::from_secs(90));
        for _ in 0..10 {
            limits.count(LOGIN, "a").unwrap();
        }
        limits.count(LOGIN, "a").unwrap_err();
    }

    #[test]
    fn a_try_that_was_no_guess_is_given_back() {
        let limits = Limits::default();
        for _ in 0..3 {
            limits.give_back(SHARE, "a");
        }
        for _ in 0..10 {
            limits.count(SHARE, "a").unwrap();
        }
        limits.count(SHARE, "a").unwrap_err();
        limits.give_back(SHARE, "a");
        limits.count(SHARE, "a").unwrap();
        limits.count(SHARE, "a").unwrap_err();
    }

    #[test]
    fn a_limit_for_a_day_outlives_the_short_ones() {
        let limits = Limits::default();
        limits.count(LOGIN, "a").unwrap();
        limits.count(MAIL_CODE_DAY, "a").unwrap();
        for (start, ..) in limits.0.lock().unwrap().values_mut() {
            *start -= 2 * QUARTER;
        }
        limits.clean();
        let left = limits.0.lock().unwrap();
        assert_eq!(
            left.keys().map(|(name, _)| *name).collect::<Vec<_>>(),
            ["mail code day"]
        );
    }

    #[test]
    fn many_visitors_with_the_right_password_are_no_guessers() {
        let limits = Limits::default();
        for _ in 0..1000 {
            limits.count(SHARE_TOTAL, "popular").unwrap();
            limits.give_back(SHARE_TOTAL, "popular");
        }
        for _ in 0..200 {
            limits.count(SHARE_TOTAL, "popular").unwrap();
        }
        assert!(limits.count(SHARE_TOTAL, "popular").is_err());
    }

    #[test]
    fn nobody_takes_all_places() {
        let crowd = Arc::new(Crowd::default());
        let mut places: Vec<Place> = (0..MOST_AT_ONCE)
            .map(|_| crowd.enter("a".into()).ok().unwrap())
            .collect();
        assert!(crowd.enter("a".into()).is_err());
        assert!(crowd.enter("b".into()).is_ok(), "others are not affected");
        places.pop();
        assert!(crowd.enter("a".into()).is_ok());
        drop(places);
        assert!(crowd.0.lock().unwrap().is_empty());
    }

    #[test]
    fn neighbours_in_ipv6_count_as_one() {
        assert_eq!(
            who("2001:db8:1:2::1".parse().unwrap()),
            who("2001:db8:1:2:ffff::9".parse().unwrap())
        );
        assert_ne!(who("203.0.113.1".parse().unwrap()), who("203.0.113.2".parse().unwrap()));
    }
}
