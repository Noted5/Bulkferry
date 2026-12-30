//! Two devices on one computer, with a wire between them that can be cut.
#![allow(dead_code)]

use bf_core::settings::Settings;
use bf_lan::{Answer, Config, Error, Event, Listen, Node, Offered, Received, Report, Target, What};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedReceiver;

pub const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

pub struct Device {
    pub node: Node,
    pub events: UnboundedReceiver<Event>,
    pub home: PathBuf,
}

impl Device {
    pub async fn start(home: &Path, name: &str, port: u16) -> Self {
        let downloads = home.join("downloads");
        let settings = Settings {
            name: name.into(),
            port,
            download_dir: Some(downloads),
            ..Settings::default()
        };
        let mut config = Config::new(home.join("data"), settings);
        config.listen = Listen::Only(HERE);
        config.retry_for = Duration::from_secs(20);
        config.answer_for = Duration::from_secs(4);
        // A port can take a moment to become free after a restart.
        for _ in 0..50 {
            match Node::start(Config {
                settings: config.settings.clone(),
                data_dir: config.data_dir.clone(),
                ..config
            })
            .await
            {
                Ok((node, events)) => {
                    return Self {
                        node,
                        events,
                        home: home.to_owned(),
                    };
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
        panic!("the device does not start");
    }

    pub fn target(&self) -> Target {
        Target {
            addresses: vec![(HERE, self.node.port()).into()],
            id: Some(self.node.id().to_string()),
            localsend: false,
        }
    }

    pub fn downloads(&self) -> PathBuf {
        self.home.join("downloads")
    }

    pub async fn event(&mut self) -> Event {
        tokio::time::timeout(Duration::from_secs(30), self.events.recv())
            .await
            .expect("no event")
            .expect("still running")
    }

    pub async fn offer(&mut self) -> Offered {
        loop {
            match self.event().await {
                Event::Offer(offer) => return offer,
                Event::Failed { reason, .. } => panic!("{reason}"),
                _ => {}
            }
        }
    }

    pub async fn received(&mut self) -> Received {
        loop {
            match self.event().await {
                Event::Received(received) => return received,
                Event::Failed { reason, .. } => panic!("{reason}"),
                Event::Offer(_) => panic!("asked again"),
                _ => {}
            }
        }
    }

    pub async fn failure(&mut self) -> String {
        loop {
            if let Event::Failed { reason, .. } = self.event().await {
                return reason;
            }
        }
    }
}

pub fn yes(offer: Offered) {
    _ = offer.answer.send(Answer::Accept {
        files: None,
        folder: None,
        replace: false,
    });
}

/// Creates a file with content that depends on the name and never repeats.
pub fn write(folder: &Path, name: &str, size: usize) -> PathBuf {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut data = vec![0; size];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut data);
    std::fs::write(&path, data).unwrap();
    path
}

pub fn files(paths: &[PathBuf]) -> What {
    let selection = bf_core::sources::collect(paths);
    assert!(selection.skipped.is_empty(), "{:?}", selection.skipped);
    What::Files(selection.files)
}

/// Relative path and content hash of everything in a folder. Folders end with a slash.
pub fn list(folder: &Path) -> Vec<String> {
    fn walk(base: &Path, folder: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                out.push(format!("{name}/"));
                walk(base, &path, out);
            } else {
                out.push(format!(
                    "{name} {}",
                    &blake3::hash(&std::fs::read(&path).unwrap()).to_hex()[..16]
                ));
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, folder, &mut out);
    out.sort();
    out
}

pub async fn finish(outgoing: bf_lan::Outgoing) -> Result<Report, Error> {
    tokio::time::timeout(Duration::from_secs(60), outgoing.result)
        .await
        .expect("the transfer hangs")
        .unwrap()
}

/// Stands between two devices and cuts every connection after some bytes.
pub struct Wire {
    pub address: SocketAddr,
    /// Bytes towards the receiver.
    pub carried: Arc<AtomicU64>,
    pub connections: Arc<AtomicU64>,
}

impl Wire {
    /// `cuts` are positions in the stream of all bytes. At each one, everything breaks.
    pub async fn new(to: SocketAddr, cuts: Vec<u64>) -> Self {
        let listener = TcpListener::bind((HERE, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let (carried, connections) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let (count, opened) = (carried.clone(), connections.clone());
        let (cut, _) = tokio::sync::broadcast::channel::<()>(16);
        tokio::spawn(async move {
            let mut cuts = cuts;
            cuts.sort_unstable();
            let cuts = Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(cuts)));
            while let Ok((client, _)) = listener.accept().await {
                opened.fetch_add(1, Ordering::Relaxed);
                let Ok(server) = TcpStream::connect(to).await else {
                    continue;
                };
                let (count, cuts, cut, mut wait) = (count.clone(), cuts.clone(), cut.clone(), cut.subscribe());
                tokio::spawn(async move {
                    let (mut client_read, mut client_write) = client.into_split();
                    let (mut server_read, mut server_write) = server.into_split();
                    let forward = async {
                        let mut buffer = vec![0; 32 << 10];
                        while let Ok(read @ 1..) = client_read.read(&mut buffer).await {
                            let now = count.fetch_add(read as u64, Ordering::Relaxed) + read as u64;
                            let due = {
                                let mut cuts = cuts.lock().unwrap();
                                let due = cuts.front().is_some_and(|&at| now >= at);
                                if due {
                                    cuts.pop_front();
                                }
                                due
                            };
                            if due {
                                _ = cut.send(());
                            }
                            if server_write.write_all(&buffer[..read]).await.is_err() {
                                break;
                            }
                        }
                        _ = server_write.shutdown().await;
                    };
                    let back = async {
                        _ = tokio::io::copy(&mut server_read, &mut client_write).await;
                        _ = client_write.shutdown().await;
                    };
                    tokio::select! {
                        _ = async { tokio::join!(forward, back) } => {}
                        _ = wait.recv() => {}
                    }
                });
            }
        });
        Self {
            address,
            carried,
            connections,
        }
    }

    pub fn target(&self, device: &Device) -> Target {
        Target {
            addresses: vec![self.address],
            id: Some(device.node.id().to_string()),
            localsend: false,
        }
    }
}
