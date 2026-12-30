//! What differs between machines. It comes from environment variables, everything else is set in the WebUI.

use crate::storage::Place;
use ipnet::IpNet;
use std::net::SocketAddr;
use std::path::PathBuf;

/// How the internet gets here. The compose files say it, so that warnings can name the likely reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Relay,
    Direct,
    Cloudflare,
    Tailscale,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: SocketAddr,
    pub data: PathBuf,
    pub files: PathBuf,
    /// `files` and more disks
    pub places: Vec<Place>,
    /// Proxies that may tell the address of a visitor and whether the visitor uses HTTPS
    pub proxies: Vec<IpNet>,
    /// These two are locked in the WebUI if they are set here.
    pub public_url: Option<String>,
    pub lan_url: Option<String>,
    pub way: Option<Way>,
    /// A folder where other containers write down how they are
    pub status: Option<PathBuf>,
    /// Name or address of ClamAV, with its port
    pub scanner: Option<String>,
    /// The folder that tells its container when to work. Without it, the scanner always runs.
    pub scanner_folder: Option<PathBuf>,
    /// Where to ask for new versions
    pub releases: String,
    pub telegram: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Self::read(|name| std::env::var(name).ok())
    }

    pub fn read(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let get = |name: &str| get(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let wrong = |name: &str, why: String| format!("{name} is wrong: {why}");
        let files = get("BULKFERRY_FILES").unwrap_or_else(|| "/files".into());
        // The names are for people. In a container, the folders outside of it have other ones.
        let named = |variable: &str, path: &str| get(&format!("{variable}_NAME")).unwrap_or_else(|| path.to_owned());
        let mut places = vec![Place {
            id: String::new(),
            path: files.clone().into(),
            name: named("BULKFERRY_FILES", &files),
        }];
        for number in 2..=9 {
            let variable = format!("BULKFERRY_FILES_{number}");
            if let Some(path) = get(&variable) {
                places.push(Place {
                    id: number.to_string(),
                    name: named(&variable, &path),
                    path: path.into(),
                });
            }
        }
        let listen = get("BULKFERRY_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
        let url = |name, check: fn(&str) -> Result<String, String>| {
            get(name).map(|v| check(&v).map_err(|e| wrong(name, e))).transpose()
        };
        Ok(Self {
            listen: listen.parse().map_err(|_| {
                wrong(
                    "BULKFERRY_LISTEN",
                    format!("{listen} is not an address with a port, such as 0.0.0.0:8080"),
                )
            })?,
            data: get("BULKFERRY_DATA").unwrap_or_else(|| "/data".into()).into(),
            files: files.clone().into(),
            places,
            proxies: get("BULKFERRY_TRUSTED_PROXIES")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(|part| {
                    network(part).ok_or_else(|| {
                        wrong(
                            "BULKFERRY_TRUSTED_PROXIES",
                            format!("{part} is not an address or network, such as 172.30.50.0/24"),
                        )
                    })
                })
                .collect::<Result<_, _>>()?,
            public_url: url("BULKFERRY_PUBLIC_URL", public_url)?,
            lan_url: url("BULKFERRY_LAN_URL", lan_url)?,
            way: get("BULKFERRY_WAY")
                .map(|way| match way.as_str() {
                    "relay" => Ok(Way::Relay),
                    "direct" => Ok(Way::Direct),
                    "cloudflare" => Ok(Way::Cloudflare),
                    "tailscale" => Ok(Way::Tailscale),
                    _ => Err(wrong(
                        "BULKFERRY_WAY",
                        format!("{way} is not one of relay, direct, cloudflare and tailscale"),
                    )),
                })
                .transpose()?,
            status: get("BULKFERRY_STATUS").map(Into::into),
            scanner: get("BULKFERRY_SCANNER").map(|address| match address.rsplit_once(':') {
                Some((_, port)) if port.parse::<u16>().is_ok() => address,
                _ => format!("{address}:3310"),
            }),
            scanner_folder: get("BULKFERRY_SCANNER_FOLDER").map(Into::into),
            telegram: get("BULKFERRY_TELEGRAM").unwrap_or_else(|| "https://api.telegram.org".into()),
            releases: get("BULKFERRY_RELEASES").unwrap_or_else(|| crate::updates::RELEASES.into()),
        })
    }
}

/// One address or a network, for example 203.0.113.10 or 203.0.113.0/24.
pub fn network(text: &str) -> Option<IpNet> {
    let net: IpNet = text
        .parse()
        .or_else(|_| text.parse::<std::net::IpAddr>().map(|ip| ip.to_canonical().into()))
        .ok()?;
    Some(net.trunc())
}

/// The address in links. It reaches the internet, so it must be encrypted.
pub fn public_url(text: &str) -> Result<String, String> {
    if text.to_ascii_lowercase().starts_with("http://") {
        return Err(
            "a public address must start with https://, otherwise passwords and files travel unprotected".into(),
        );
    }
    origin(text, "https://")
        .ok_or_else(|| "write it like https://share.example.com, without anything after the name".into())
}

pub fn lan_url(text: &str) -> Result<String, String> {
    ["http://", "https://"]
        .iter()
        .find_map(|scheme| origin(text, scheme))
        .ok_or_else(|| "write it like http://192.168.1.10:8080, without anything after the port".into())
}

fn origin(text: &str, scheme: &str) -> Option<String> {
    let text = text.trim().trim_end_matches('/').to_ascii_lowercase();
    let host = text.strip_prefix(scheme)?;
    let authority: axum::http::uri::Authority = host.parse().ok()?;
    (!authority.host().is_empty() && !host.contains('@')).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(
            public_url("https://Share.example.com/").unwrap(),
            "https://share.example.com"
        );
        assert_eq!(
            public_url("https://share.example.com:8443").unwrap(),
            "https://share.example.com:8443"
        );
        for bad in [
            "http://share.example.com",
            "share.example.com",
            "https://",
            "https://a/b",
            "https://me@a",
            "ftp://a",
        ] {
            assert!(public_url(bad).is_err(), "{bad}");
        }
        assert_eq!(lan_url("http://192.168.1.10:8080").unwrap(), "http://192.168.1.10:8080");
        assert!(lan_url("192.168.1.10").is_err());
    }

    #[test]
    fn mistakes_name_the_variable() {
        let read =
            |name: &'static str, value: &'static str| Config::read(move |n| (n == name).then(|| value.to_owned()));
        assert!(
            read("BULKFERRY_LISTEN", "8080")
                .unwrap_err()
                .starts_with("BULKFERRY_LISTEN")
        );
        assert!(
            read("BULKFERRY_TRUSTED_PROXIES", "172.30.50.0/24, caddy")
                .unwrap_err()
                .contains("caddy")
        );
        assert!(
            read("BULKFERRY_PUBLIC_URL", "http://share.example.com")
                .unwrap_err()
                .contains("https://")
        );
        let config = read("BULKFERRY_TRUSTED_PROXIES", "172.30.50.7/24,203.0.113.10").unwrap();
        assert_eq!(
            config.proxies.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["172.30.50.0/24", "203.0.113.10/32"]
        );
        assert_eq!(config.listen.port(), 8080);
    }
}
