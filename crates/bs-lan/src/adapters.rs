//! The network cards of this device: cable or Wi-Fi, how fast, and how to wake it.

use bs_core::devices::parse_hex;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Medium {
    Cable,
    Wifi,
    /// A virtual network such as a VPN, or a system that does not tell.
    #[default]
    #[serde(other)]
    Other,
}

/// One end of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Link {
    pub medium: Medium,
    /// Bits per second that the network card reports. 0 if nobody knows.
    pub speed: u64,
}

pub struct Adapter {
    pub address: IpAddr,
    pub link: Link,
    /// Such as `02:00:5e:00:53:01`. Only for real network cards.
    pub hardware: Option<String>,
}

pub fn adapters() -> Vec<Adapter> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    let known = interfaces.into_iter().filter(|interface| !interface.is_loopback());
    known
        .map(|interface| {
            let (link, hardware) = details(&interface);
            Adapter {
                address: interface.ip(),
                link,
                hardware,
            }
        })
        .collect()
}

/// What a connection from this address runs over.
pub fn link(address: IpAddr) -> Link {
    let address = address.to_canonical();
    let found = adapters().into_iter().find(|adapter| adapter.address == address);
    found.map(|adapter| adapter.link).unwrap_or_default()
}

/// Hardware addresses for others that may wake this device.
pub fn hardware() -> Vec<String> {
    let mut all: Vec<_> = adapters().into_iter().filter_map(|adapter| adapter.hardware).collect();
    all.sort_unstable();
    all.dedup();
    all.truncate(MAX_HARDWARE);
    all
}

pub const MAX_HARDWARE: usize = 8;

fn parse(hardware: &str) -> Option<[u8; 6]> {
    parse_hex(&hardware.replace(':', ""))
}

/// Keeps only what looks like a hardware address, because the list comes from another device.
pub fn clean(hardware: &[String]) -> Vec<String> {
    let good = hardware.iter().filter(|text| parse(text).is_some());
    good.take(MAX_HARDWARE).cloned().collect()
}

/// The "magic packet": six times 0xFF, then the hardware address 16 times.
fn packet(hardware: [u8; 6]) -> Vec<u8> {
    [vec![0xFF; 6], hardware.repeat(16)].concat()
}

/// Sends a wake-up signal through every network card. Nobody answers it.
pub fn wake(hardware: &[String]) {
    let packets: Vec<_> = hardware.iter().filter_map(|text| parse(text)).map(packet).collect();
    let own = adapters().into_iter().map(|adapter| adapter.address);
    for address in own.filter(IpAddr::is_ipv4) {
        let Ok(socket) = UdpSocket::bind((address, 0)) else {
            continue;
        };
        if socket.set_broadcast(true).is_ok() {
            for packet in &packets {
                _ = socket.send_to(packet, (Ipv4Addr::BROADCAST, 9));
            }
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn details(interface: &if_addrs::Interface) -> (Link, Option<String>) {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIfEntry2, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, MIB_IF_ROW2,
    };
    let mut row = MIB_IF_ROW2 {
        InterfaceIndex: interface.index.unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: the row is valid, and only the index in it is read.
    if unsafe { GetIfEntry2(&mut row) } != 0 {
        return Default::default();
    }
    // The first bit says that it is real hardware.
    let real = row.InterfaceAndOperStatusFlags._bitfield & 1 == 1;
    let medium = match row.Type {
        IF_TYPE_IEEE80211 if real => Medium::Wifi,
        IF_TYPE_ETHERNET_CSMACD if real => Medium::Cable,
        _ => Medium::Other,
    };
    let bytes = &row.PhysicalAddress[..(row.PhysicalAddressLength as usize).min(32)];
    let hardware = (medium != Medium::Other && bytes.len() == 6).then(|| show(bytes));
    let link = Link {
        medium,
        // Unknown speeds have all bits set.
        speed: Some(row.TransmitLinkSpeed)
            .filter(|speed| *speed < u64::MAX)
            .unwrap_or(0),
    };
    (link, hardware)
}

#[cfg(windows)]
fn show(bytes: &[u8]) -> String {
    let parts: Vec<_> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    parts.join(":")
}

#[cfg(target_os = "linux")]
fn details(interface: &if_addrs::Interface) -> (Link, Option<String>) {
    let folder = std::path::Path::new("/sys/class/net").join(&interface.name);
    // Virtual networks have no device behind them.
    if !folder.join("device").exists() {
        return Default::default();
    }
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();
    let medium = if folder.join("wireless").exists() || folder.join("phy80211").exists() {
        Medium::Wifi
    } else {
        Medium::Cable
    };
    let megabits = read("speed").and_then(|text| text.trim().parse::<u64>().ok());
    let link = Link {
        medium,
        speed: megabits.unwrap_or(0) * 1_000_000,
    };
    let hardware = read("address").map(|text| text.trim().to_owned());
    (link, hardware.filter(|text| parse(text).is_some()))
}

/// macOS gets its own way together with the app for it.
#[cfg(not(any(windows, target_os = "linux")))]
fn details(_: &if_addrs::Interface) -> (Link, Option<String>) {
    Default::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wake_up_signal_has_the_right_form() {
        let packet = packet(parse("02:00:5e:00:53:01").unwrap());
        assert_eq!(packet.len(), 102);
        assert!(packet[..6].iter().all(|byte| *byte == 0xFF));
        assert!(packet[6..].chunks(6).all(|part| part == [2, 0, 0x5E, 0, 0x53, 1]));
        let list = ["nonsense".to_owned(), "02:00:5e:00:53:01".into(), "02:00".into()];
        assert_eq!(clean(&list), ["02:00:5e:00:53:01"]);
    }

    #[test]
    fn own_cards_can_be_read() {
        for adapter in adapters() {
            println!("{:?} {}", adapter.link, adapter.hardware.is_some());
            assert!(adapter.hardware.is_none_or(|text| parse(&text).is_some()));
        }
        assert_eq!(link(Ipv4Addr::LOCALHOST.into()), Link::default());
    }
}
