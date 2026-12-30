//! `receive`: goes online and asks before anything is saved.

use crate::{Problem, show, start};
use bf_lan::discovery::Discovery;
use bf_lan::message::TransferId;
use bf_lan::{Answer, Event, Listen, Offered};
use clap::Args;
use std::collections::VecDeque;
use std::io::BufRead as _;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

#[derive(Args)]
pub struct Options {
    /// Accept everything from everybody. Only for tests
    #[arg(long)]
    yes: bool,
    /// Stop after one transfer or text
    #[arg(long)]
    once: bool,
    /// Folder for received files
    #[arg(long)]
    folder: Option<PathBuf>,
    #[arg(long)]
    port: Option<u16>,
    /// Listen only at this address of this device, and do not announce it
    #[arg(long)]
    only: Option<IpAddr>,
}

struct Running {
    transfer: TransferId,
    name: String,
    total: u64,
    received: watch::Receiver<u64>,
    cancel: CancellationToken,
}

pub async fn run(options: Options) -> Result<bool, Problem> {
    let listen = options.only.map_or(Listen::Everywhere, Listen::Only);
    let folder = options.folder.map(std::path::absolute).transpose()?;
    let (node, mut events) = start(listen, |settings| {
        settings.port = options.port.unwrap_or(settings.port);
        settings.download_dir = folder.or(settings.download_dir.take());
    })
    .await?;
    println!("Online as {} on port {}", node.id().short(), node.port());
    let discovery = if options.only.is_none() {
        Some(Discovery::new(node.id())?)
    } else {
        None
    };
    if let Some(discovery) = &discovery {
        discovery.announce(node.port())?;
    }
    if !options.yes {
        println!(
            "Enter c to cancel running transfers. Ctrl+C goes offline, and unfinished transfers can continue later"
        );
    }

    let mut lines = lines();
    let mut offers: VecDeque<Offered> = VecDeque::new();
    let mut running: Vec<Running> = Vec::new();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return Ok(true),
            _ = tick.tick() => {
                for running in &mut running {
                    if running.received.has_changed().unwrap_or(false) {
                        let bytes = *running.received.borrow_and_update();
                        println!("{}: {} of {}", running.name, show::size(bytes), show::size(running.total));
                    }
                }
            }
            Some(line) = lines.recv() => match line.trim() {
                "c" => running.iter().for_each(|running| running.cancel.cancel()),
                line => {
                    if let Some(offer) = offers.pop_front() {
                        match answer(line, offer.files.len()) {
                            Some(answer) => _ = offer.answer.send(answer),
                            None => {
                                println!("Enter y for all files, n for none, or file numbers such as 1,3-5");
                                offers.push_front(offer);
                                continue;
                            }
                        }
                        offers.front().iter().for_each(|offer| show_offer(offer));
                    }
                }
            },
            event = events.recv() => match event {
                None => return Ok(false),
                // The command line invites nobody, and has nothing to do with LocalSend.
                Some(Event::Guest(_) | Event::Near(_) | Event::Gone(_)) => {}
                Some(Event::Offer(offer)) if options.yes => {
                    _ = offer.answer.send(Answer::Accept { files: None, folder: None, replace: false });
                }
                Some(Event::Offer(offer)) => {
                    // One question at a time.
                    if offers.is_empty() {
                        show_offer(&offer);
                    }
                    offers.push_back(offer);
                }
                Some(Event::OfferGone { transfer }) => {
                    println!("The offer is gone");
                    offers.retain(|offer| offer.transfer != transfer);
                }
                Some(Event::Started { transfer, peer, total, received, cancel, .. }) => {
                    println!("{}: receiving {}", peer.name, show::size(total));
                    running.retain(|running| running.transfer != transfer);
                    running.push(Running { transfer, name: peer.name, total, received, cancel });
                }
                Some(Event::Paused { transfer }) => {
                    let name = running.iter().find(|running| running.transfer == transfer).map_or("", |r| &r.name);
                    println!("{name}: connection lost, waiting for the sender");
                }
                Some(Event::Received(done)) => {
                    running.retain(|running| running.transfer != done.transfer);
                    let (size, folder) = (show::size(done.bytes), done.folder.display());
                    println!("{}: {} files, {size}, saved in {folder}", done.peer_name, done.files);
                    for (path, reason) in &done.failed {
                        println!("  not received: {path}: {reason}");
                    }
                    if options.once {
                        // The last message must reach the sender before the program ends.
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        return Ok(done.failed.is_empty());
                    }
                }
                Some(Event::Failed { transfer, reason }) => {
                    running.retain(|running| running.transfer != transfer);
                    println!("{reason}");
                    if options.once {
                        return Ok(false);
                    }
                }
                Some(Event::NotStarted { reason, .. }) => {
                    println!("{reason}");
                    if options.once {
                        return Ok(false);
                    }
                }
                Some(Event::Text { peer, body }) => {
                    println!("Text from {} ({}):\n{}", peer.name, show::standing(&peer.standing), show::plain(&body));
                    if options.once {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        return Ok(true);
                    }
                }
            },
        }
    }
}

/// Reads the keyboard on its own thread, because that cannot be interrupted.
fn lines() -> mpsc::UnboundedReceiver<String> {
    let (send, receive) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                return;
            }
        }
    });
    receive
}

fn answer(line: &str, files: usize) -> Option<Answer> {
    match line.to_lowercase().as_str() {
        "y" | "yes" => Some(Answer::Accept {
            files: None,
            folder: None,
            replace: false,
        }),
        "n" | "no" => Some(Answer::Decline),
        numbers => show::parse_choice(numbers, files).map(|files| Answer::Accept {
            files: Some(files),
            folder: None,
            replace: false,
        }),
    }
}

fn show_offer(offer: &Offered) {
    let (peer, count) = (&offer.peer, offer.files.len());
    println!(
        "\n{} [{}], {}",
        peer.name,
        peer.id.short(),
        show::standing(&peer.standing)
    );
    for file in offer.files.iter().take(30) {
        let size = if file.dir {
            "folder".into()
        } else {
            file.size.map_or("zip".into(), show::size)
        };
        println!("{:>6}  {size:>10}  {}", file.id + 1, file.path);
    }
    if count > 30 {
        println!("        and {} more", count - 30);
    }
    let free = offer
        .free
        .map(|free| format!(", {} free", show::size(free)))
        .unwrap_or_default();
    println!("{}, into {}{free}", show::size(offer.total), offer.folder.display());
    println!("Accept? y, n, or file numbers such as 1,3-5");
}
