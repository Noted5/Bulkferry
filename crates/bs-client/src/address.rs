//! Addresses of servers, as people type them.

use crate::Fail;
use hyper::http::uri::Authority;
use std::net::IpAddr;

/// `https://share.example.com` or `http://192.168.1.10:8080`, nothing after it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    pub https: bool,
    /// Name and perhaps port, exactly as the server gets to see them
    pub host: String,
    pub name: String,
    pub port: u16,
}

impl Base {
    fn new(https: bool, host: &str) -> Option<Self> {
        let host = host.trim_end_matches('/').to_ascii_lowercase();
        let authority: Authority = host.parse().ok()?;
        if authority.host().is_empty() || host.contains('@') {
            return None;
        }
        Some(Self {
            https,
            name: authority.host().trim_matches(['[', ']']).to_owned(),
            port: authority.port_u16().unwrap_or(if https { 443 } else { 80 }),
            host,
        })
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (scheme, rest) = text.trim().split_once("://")?;
        let https = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        // Somebody may copy the address of a page.
        Self::new(https, rest.split(['/', '?', '#']).next()?)
    }
}

impl std::fmt::Display for Base {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}://{}", if self.https { "https" } else { "http" }, self.host)
    }
}

/// What a typed address can mean, the most likely one first.
pub fn guesses(text: &str) -> Result<Vec<Base>, Fail> {
    let text = text.trim();
    let wrong = || Fail::Local("Write the address like share.example.com or 192.168.1.10:8080".into());
    if text.contains("://") {
        return Base::parse(text).map(|base| vec![base]).ok_or_else(wrong);
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let both = [Base::new(true, host), Base::new(false, host)];
    let mut both: Vec<Base> = both.into_iter().flatten().collect();
    let first = both.first().ok_or_else(wrong)?;
    // At home there is seldom a certificate, on the internet always.
    let home = match first.name.parse::<IpAddr>() {
        Ok(ip) => bs_core::net::is_near(ip),
        Err(_) => !first.name.contains('.') || first.name.ends_with(".local"),
    };
    if home {
        both.reverse();
    }
    Ok(both)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses() {
        let all = |text: &str| -> Vec<String> { guesses(text).unwrap().iter().map(ToString::to_string).collect() };
        assert_eq!(
            all(" Share.example.com "),
            ["https://share.example.com", "http://share.example.com"]
        );
        assert_eq!(all("192.168.1.10:8080")[0], "http://192.168.1.10:8080");
        assert_eq!(all("tower:8080")[0], "http://tower:8080");
        assert_eq!(
            all("https://share.example.com/devices#x"),
            ["https://share.example.com"]
        );
        assert_eq!(all("203.0.113.10")[0], "https://203.0.113.10");
        let six = Base::parse("http://[fd00::1]:8080").unwrap();
        assert_eq!((six.name.as_str(), six.port), ("fd00::1", 8080));
        for bad in ["", "ftp://a", "https://", "https://me@a", "a b"] {
            assert!(guesses(bad).is_err(), "{bad}");
        }
    }
}
