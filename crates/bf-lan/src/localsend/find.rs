//! Finding phones, and being found. LocalSend announces itself to the whole network, and everybody who hears it
//! answers over TLS.

use super::wire::Info;
use super::{Desk, PORT};
use socket2::{Domain, Protocol, SockRef, Socket, Type};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::Instant;

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
/// A single packet gets lost easily, so the first ones follow each other quickly.
const FIRST: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];
/// While somebody looks at the list
const ROUND: Duration = Duration::from_secs(10);
/// Otherwise it only looks for new networks.
const IDLE: Duration = Duration::from_secs(60);
const MAX_WORDS: usize = 8 << 10;

fn open() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Other programs may listen to the same announcements.
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.set_multicast_ttl_v4(1)?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    UdpSocket::from_std(socket.into())
}

fn networks() -> Vec<if_addrs::Ifv4Addr> {
    let all = if_addrs::get_if_addrs().unwrap_or_default().into_iter();
    let ours = all.filter_map(|interface| match interface.addr {
        if_addrs::IfAddr::V4(address) if !address.ip.is_loopback() => Some(address),
        _ => None,
    });
    ours.collect()
}

/// Whether somebody is in a network of this computer. Everybody else gets no answer.
fn is_here(ip: Ipv4Addr) -> bool {
    let part = |ip: Ipv4Addr, mask: Ipv4Addr| u32::from(ip) & u32::from(mask);
    networks()
        .iter()
        .any(|own| part(own.ip, own.netmask) == part(ip, own.netmask))
}

/// Joins the networks that are new. Returns whether there were any.
fn join(socket: &UdpSocket, joined: &mut HashSet<Ipv4Addr>) -> bool {
    let now: HashSet<_> = networks().into_iter().map(|own| own.ip).collect();
    joined.retain(|ip| now.contains(ip));
    let before = joined.len();
    // Some virtual networks refuse this. The others still work.
    joined.extend(
        now.into_iter()
            .filter(|ip| socket.join_multicast_v4(GROUP, *ip).is_ok()),
    );
    joined.len() > before
}

fn announce(desk: &Desk, socket: &UdpSocket, joined: &HashSet<Ipv4Addr>) {
    // Everybody can read this, so it does not carry the name of the person.
    let mut info = Info::own(&desk.node, super::wire::MODEL.into());
    info.announce = Some(true);
    let words = serde_json::to_vec(&info).expect("plain data");
    for ip in joined {
        if SockRef::from(socket).set_multicast_if_v4(ip).is_ok() {
            _ = socket.try_send_to(&words, (GROUP, PORT).into());
        }
    }
}

pub(super) async fn run(desk: Arc<Desk>) {
    // Without this, devices can still be found by their address.
    let Ok(socket) = open() else { return };
    let mut searching = desk.searching.clone();
    let mut joined = HashSet::new();
    let mut words = vec![0; MAX_WORDS];
    let (mut first, mut next) = (0, Instant::now());
    loop {
        tokio::select! {
            () = desk.stop.cancelled() => return,
            changed = searching.changed() => match changed {
                Ok(()) if *searching.borrow_and_update() => (first, next) = (0, Instant::now()),
                Ok(()) => {}
                Err(_) => return,
            },
            heard = socket.recv_from(&mut words) => match heard {
                Ok((length, from)) => hear(&desk, &words[..length], from),
                // Windows reports here that somebody did not want an earlier packet.
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            },
            () = tokio::time::sleep_until(next) => {
                let new = join(&socket, &mut joined);
                let looks = *searching.borrow();
                if new || looks || first < FIRST.len() {
                    announce(&desk, &socket, &joined);
                }
                if looks {
                    desk.look_again();
                }
                let pause = FIRST.get(first).copied().unwrap_or(if looks { ROUND } else { IDLE });
                (first, next) = (first + 1, Instant::now() + pause);
            }
        }
    }
}

fn hear(desk: &Arc<Desk>, words: &[u8], from: SocketAddr) {
    let Ok(info) = serde_json::from_slice::<Info>(words) else {
        return;
    };
    let IpAddr::V4(ip) = from.ip() else { return };
    if info.is_bulkferry() || info.protocol != "https" || info.port == 0 || !is_here(ip) {
        return;
    }
    if let Some(id) = info.id() {
        desk.meet(id, (ip, info.port).into());
    }
}
