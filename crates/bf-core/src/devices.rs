//! Devices this one has met. Everything is tied to the device ID, never to a name.

use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;

/// SHA-256 fingerprint of the device certificate.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId(pub [u8; 32]);

impl DeviceId {
    /// The first 16 characters, for people and for discovery.
    pub fn short(&self) -> String {
        self.to_string()[..16].to_owned()
    }
}

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl std::fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.short())
    }
}

impl std::str::FromStr for DeviceId {
    type Err = &'static str;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        parse_hex(text).map(Self).ok_or("a device ID has 64 hex characters")
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Reads exactly `N` bytes of hex text.
pub fn parse_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if pairs.len() != N || !rest.is_empty() {
        return None;
    }
    let mut bytes = [0; N];
    for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
        let high = char::from(*high).to_digit(16)?;
        let low = char::from(*low).to_digit(16)?;
        *byte = (high * 16 + low) as u8;
    }
    Some(bytes)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    /// Asks before every transfer.
    #[default]
    Ask,
    /// Accepts without asking.
    Trusted,
    /// Is refused without telling the owner.
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    /// What the person here calls it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_name: Option<String>,
    #[serde(default)]
    pub trust: Trust,
    #[serde(default)]
    pub first_seen: i64,
    #[serde(default)]
    pub last_seen: i64,
    /// Its files go here instead of the normal folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// Where it was last, to reach it without a search.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<SocketAddr>,
    /// It has the LocalSend app instead of Bulkferry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub localsend: bool,
    /// Hardware addresses of its network cards, if it lets this device wake it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wake: Vec<String>,
}

impl Device {
    pub fn shown_name(&self) -> &str {
        self.own_name.as_deref().unwrap_or(&self.name)
    }
}

/// What we know about a device that is talking to us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub known: bool,
    pub trust: Trust,
    /// Another known device already uses this name, so this may be an impostor.
    pub name_taken: bool,
}

/// A name as eyes see it: without letters that show nothing, and with one kind of gap.
fn seen(name: &str) -> String {
    let nothing = |c: char| {
        matches!(c, '\u{AD}' | '\u{34F}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{2800}' | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{E0000}'..='\u{E0FFF}')
    };
    let kept: String = name.chars().filter(|c| !nothing(*c)).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub struct Devices {
    path: PathBuf,
    list: BTreeMap<String, Device>,
}

impl Devices {
    pub fn load(path: PathBuf) -> std::io::Result<Self> {
        let list = store::load(&path)?;
        Ok(Self { path, list })
    }

    /// Reads the list again, because another Bulkferry program may have changed it.
    pub fn reload(&mut self) -> std::io::Result<()> {
        self.list = store::load(&self.path)?;
        Ok(())
    }

    pub fn iter(&self) -> impl Iterator<Item = (DeviceId, &Device)> {
        self.list
            .iter()
            .filter_map(|(id, device)| Some((id.parse().ok()?, device)))
    }

    pub fn standing(&self, id: DeviceId, name: &str) -> Standing {
        let device = self.list.get(&id.to_string());
        let name = seen(name);
        let same = |other: &str| seen(other) == name;
        Standing {
            known: device.is_some(),
            trust: device.map_or(Trust::Ask, |device| device.trust),
            name_taken: self
                .iter()
                .any(|(other, device)| other != id && (same(&device.name) || same(device.shown_name()))),
        }
    }

    /// Remembers a device after a transfer or text was accepted.
    pub fn remember(&mut self, id: DeviceId, name: &str) -> std::io::Result<()> {
        let now = crate::now_ms();
        let device = self.list.entry(id.to_string()).or_insert_with(|| Device {
            name: String::new(),
            own_name: None,
            trust: Trust::Ask,
            first_seen: now,
            last_seen: now,
            folder: None,
            addresses: Vec::new(),
            localsend: false,
            wake: Vec::new(),
        });
        device.name = name.to_owned();
        device.last_seen = now;
        store::save(&self.path, &self.list)
    }

    /// Returns `false` if the device is not known.
    pub fn set_trust(&mut self, id: DeviceId, trust: Trust) -> std::io::Result<bool> {
        let Some(device) = self.list.get_mut(&id.to_string()) else {
            return Ok(false);
        };
        device.trust = trust;
        store::save(&self.path, &self.list)?;
        Ok(true)
    }

    /// Gives a device an own name here. The one it calls itself no longer matters then.
    pub fn rename(&mut self, id: DeviceId, name: &str) -> std::io::Result<bool> {
        let Some(device) = self.list.get_mut(&id.to_string()) else {
            return Ok(false);
        };
        let name = name.trim();
        device.own_name = (!name.is_empty()).then(|| name.to_owned());
        store::save(&self.path, &self.list)?;
        Ok(true)
    }

    /// `None` means the normal folder.
    pub fn set_folder(&mut self, id: DeviceId, folder: Option<PathBuf>) -> std::io::Result<bool> {
        let Some(device) = self.list.get_mut(&id.to_string()) else {
            return Ok(false);
        };
        device.folder = folder;
        store::save(&self.path, &self.list)?;
        Ok(true)
    }

    pub fn get(&self, id: DeviceId) -> Option<&Device> {
        self.list.get(&id.to_string())
    }

    /// Notes how to reach a known device. Most of the time nothing is new and nothing is written.
    pub fn met(
        &mut self,
        id: DeviceId,
        addresses: &[SocketAddr],
        wake: &[String],
        localsend: bool,
    ) -> std::io::Result<()> {
        let Some(device) = self.list.get_mut(&id.to_string()) else {
            return Ok(());
        };
        if device.addresses == addresses && device.wake == wake && device.localsend == localsend {
            return Ok(());
        }
        (device.addresses, device.wake) = (addresses.to_vec(), wake.to_vec());
        device.localsend = localsend;
        store::save(&self.path, &self.list)
    }

    pub fn forget(&mut self, id: DeviceId) -> std::io::Result<bool> {
        let found = self.list.remove(&id.to_string()).is_some();
        store::save(&self.path, &self.list)?;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_belongs_to_the_id_and_not_to_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let (mac, fake) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut devices = Devices::load(path.clone()).unwrap();
        assert!(!devices.standing(mac, "Mac").known);
        assert!(
            !devices.set_trust(mac, Trust::Trusted).unwrap(),
            "unknown devices cannot be trusted"
        );
        devices.remember(mac, "Mac").unwrap();
        assert_eq!(
            devices.standing(mac, "Mac").trust,
            Trust::Ask,
            "trust is off by default"
        );
        devices.set_trust(mac, Trust::Trusted).unwrap();

        let devices = Devices::load(path).unwrap();
        assert_eq!(devices.standing(mac, "New name").trust, Trust::Trusted);
        let standing = devices.standing(fake, " mac");
        assert_eq!(
            standing,
            Standing {
                known: false,
                trust: Trust::Ask,
                name_taken: true
            }
        );
        assert!(!devices.standing(mac, "Mac").name_taken);
        for trick in ["Mac\u{200B}", "M\u{2060}ac", "\u{3164}Mac", "Mac\u{A0}"] {
            assert!(devices.standing(fake, trick).name_taken, "{trick:?} looks the same");
        }
        assert!(!devices.standing(fake, "Mac 2").name_taken);

        let mut devices = devices;
        devices.rename(mac, " My Mac ").unwrap();
        assert!(devices.standing(fake, "my mac").name_taken && devices.standing(fake, "Mac").name_taken);
        devices.remember(mac, "Mac").unwrap();
        assert_eq!(devices.iter().next().unwrap().1.shown_name(), "My Mac");
    }

    #[test]
    fn ids_survive_text() {
        let id = DeviceId(std::array::from_fn(|i| i as u8 * 7));
        assert_eq!(id.to_string().parse(), Ok(id));
        assert_eq!(id.short().len(), 16);
        assert!("xyz".parse::<DeviceId>().is_err());
        assert!("é".repeat(32).parse::<DeviceId>().is_err());
    }
}
