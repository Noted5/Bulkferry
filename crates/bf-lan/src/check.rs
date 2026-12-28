//! The connection check: how fast it really is, without any files. See section 11 of `docs/protocol-lan.md`.

use crate::adapters::{self, Link, Medium};
use crate::data::KIND_SPEED;
use crate::message::Reason;
use crate::node::{Inner, Target};
use crate::tls::Stream;
use crate::{Error, Peer};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::task::JoinSet;
use tokio::time::timeout;

const UP: u8 = 1;
const DOWN: u8 = 2;
const PIECE: usize = 256 << 10;
/// Like a large transfer, which also uses several connections.
const CONNECTIONS: usize = 4;
/// Nobody can keep another device busy for longer.
const LONGEST: Duration = Duration::from_secs(5);
/// To choose between several ways to the device.
const SHORT: Duration = Duration::from_millis(400);
const LONG: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone)]
pub struct Check {
    pub peer: Peer,
    /// Bytes per second to the other device, and back.
    pub there: u64,
    pub back: u64,
    /// This end and the other one.
    pub here: Link,
    pub other: Link,
}

pub(crate) async fn run(node: &Arc<Inner>, target: &Target) -> Result<Check, Error> {
    let (control, peer, answered) = node.open_control(target).await?;
    control.close().await;
    let mut dials = JoinSet::new();
    // The one that has just answered needs no second look.
    for address in peer.addresses.iter().copied().filter(|address| *address != answered) {
        let (node, id) = (node.clone(), peer.id);
        dials.spawn(async move {
            let (_, found) = timeout(Duration::from_secs(2), node.dial(address)).await.ok()?.ok()?;
            (found == id).then_some(address)
        });
    }
    let others = dials.join_all().await.into_iter().flatten();
    let ways: Vec<SocketAddr> = [answered].into_iter().chain(others).collect();
    let mut best = (0, answered);
    for way in &ways {
        // One after the other, or they would slow each other down.
        let speed = match ways.len() {
            1 => 1,
            _ => measure(node, *way, UP, SHORT).await.map_or(0, |(speed, ..)| speed),
        };
        if speed > best.0 {
            best = (speed, *way);
        }
    }
    let way = best.1;
    let (there, here, other) = measure(node, way, UP, LONG).await?;
    let (back, ..) = measure(node, way, DOWN, LONG).await?;
    Ok(Check {
        peer,
        there,
        back,
        here,
        other,
    })
}

/// Bytes per second over several connections, and what both ends run over.
async fn measure(node: &Arc<Inner>, address: SocketAddr, way: u8, time: Duration) -> Result<(u64, Link, Link), Error> {
    let mut streams = Vec::new();
    for _ in 0..CONNECTIONS {
        let (mut stream, _) = node.dial(address).await?;
        let time = (time.as_millis() as u16).to_be_bytes();
        let start = [KIND_SPEED, way, time[0], time[1]];
        stream.write_all(&start).await.map_err(Error::lost)?;
        stream.flush().await.map_err(Error::lost)?;
        // A device that does not know this one simply closes the connection.
        let other = timeout(LONGEST, read_link(&mut stream)).await;
        let other = other
            .map_err(Error::lost)?
            .map_err(|_| Error::Declined(Reason::Declined))?;
        streams.push((stream, other));
    }
    let own = streams[0].0.get_ref().0.local_addr().map_err(Error::lost)?;
    let other = streams[0].1;
    let start = Instant::now();
    let mut running = JoinSet::new();
    for (mut stream, _) in streams {
        running.spawn(async move {
            stream.write_u8(1).await?;
            stream.flush().await?;
            if way == UP {
                let sent = send(&mut stream, time).await?;
                stream.read_u8().await?;
                Ok::<_, std::io::Error>(sent)
            } else {
                receive(&mut stream).await
            }
        });
    }
    let all = timeout(time + LONGEST, running.join_all()).await.map_err(Error::lost)?;
    let bytes: u64 = all.into_iter().sum::<Result<u64, _>>().map_err(Error::lost)?;
    let speed = bytes as f64 / start.elapsed().as_secs_f64();
    Ok((speed as u64, adapters::link(own.ip()), other))
}

/// The other end. The caller has checked who asks.
pub(crate) async fn serve(mut stream: Stream) -> std::io::Result<()> {
    let own = stream.get_ref().0.local_addr()?;
    let way = stream.read_u8().await?;
    let time = Duration::from_millis(stream.read_u16().await?.into()).min(LONGEST);
    write_link(&mut stream, adapters::link(own.ip())).await?;
    stream.read_u8().await?;
    if way == UP {
        receive(&mut stream).await?;
        stream.write_u8(1).await?;
    } else {
        send(&mut stream, time).await?;
    }
    stream.shutdown().await
}

/// The length stands in front of every piece, and 0 is the end.
async fn send(stream: &mut Stream, time: Duration) -> std::io::Result<u64> {
    let mut piece = vec![0; 4 + PIECE];
    // Not only zeros, in case something on the way compresses.
    blake3::Hasher::new().finalize_xof().fill(&mut piece[4..]);
    piece[..4].copy_from_slice(&(PIECE as u32).to_be_bytes());
    let (start, mut sent) = (Instant::now(), 0);
    while start.elapsed() < time {
        stream.write_all(&piece).await?;
        sent += PIECE as u64;
    }
    stream.write_u32(0).await?;
    stream.flush().await?;
    Ok(sent)
}

async fn receive(stream: &mut Stream) -> std::io::Result<u64> {
    let mut buffer = vec![0; PIECE];
    let mut received = 0;
    loop {
        let length = stream.read_u32().await? as usize;
        if length == 0 {
            return Ok(received);
        }
        let piece = buffer.get_mut(..length).ok_or(std::io::ErrorKind::InvalidData)?;
        stream.read_exact(piece).await?;
        received += length as u64;
    }
}

async fn write_link(stream: &mut Stream, link: Link) -> std::io::Result<()> {
    stream.write_u8(link.medium as u8).await?;
    stream.write_u64(link.speed).await?;
    stream.flush().await
}

async fn read_link(stream: &mut Stream) -> std::io::Result<Link> {
    let medium = match stream.read_u8().await? {
        0 => Medium::Cable,
        1 => Medium::Wifi,
        _ => Medium::Other,
    };
    Ok(Link {
        medium,
        speed: stream.read_u64().await?,
    })
}
