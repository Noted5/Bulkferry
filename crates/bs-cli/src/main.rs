//! Command line for development and tests.

mod bench;
mod receive;
mod send;
mod show;

use bs_core::devices::{DeviceId, Trust};
use bs_core::settings::Settings;
use bs_core::{dirs, store};
use bs_lan::discovery::{Change, Discovery};
use bs_lan::{Config, Event, Listen, Node, Target};
use clap::{Args, Parser, Subcommand};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::JoinSet;

type Problem = Box<dyn std::error::Error + Send + Sync>;

#[derive(Parser)]
#[command(name = bs_core::PRODUCT_NAME, bin_name = "bs-cli", version, about = "BulkShare command line for tests")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Wait for files and text from other devices
    Receive(receive::Options),
    /// Send files and folders
    Send(send::Options),
    /// Send a text or a link
    Text {
        body: String,
        #[command(flatten)]
        to: To,
    },
    /// Look for devices on this network
    Nearby {
        #[arg(long, default_value_t = 4)]
        seconds: u64,
    },
    /// Show the ID of this device
    Id,
    /// List known devices
    Devices,
    /// Accept everything from a known device without asking
    Trust { id: String },
    /// Ask again before accepting from a device
    Ask { id: String },
    /// Refuse everything from a known device
    Block { id: String },
    /// Forget a device
    Forget { id: String },
    /// Show what was sent and received
    History {
        /// Empty the list
        #[arg(long)]
        clear: bool,
    },
    /// Show or change the settings
    Settings(NewSettings),
    /// Create test files, send them and show the speed
    Bench(bench::Options),
}

#[derive(Args)]
struct NewSettings {
    /// Name that others see
    #[arg(long)]
    name: Option<String>,
    #[arg(long)]
    port: Option<u16>,
    /// Folder for received files
    #[arg(long)]
    folder: Option<PathBuf>,
    /// Bytes per second for sending, such as 10M. 0 removes the limit
    #[arg(long, value_parser = show::parse_size)]
    limit: Option<u64>,
}

#[derive(Args)]
struct To {
    /// Address such as 203.0.113.10 or 203.0.113.10:16979, or an ID from `nearby`. Can be repeated
    #[arg(long = "to", value_name = "DEVICE")]
    to: Vec<String>,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse().command).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command: Command) -> Result<bool, Problem> {
    match command {
        Command::Receive(options) => return receive::run(options).await,
        Command::Send(options) => return send::files(options).await,
        Command::Text { body, to } => return send::text(body, to).await,
        Command::Bench(options) => return bench::run(options).await,
        Command::Nearby { seconds } => nearby(Duration::from_secs(seconds)).await?,
        Command::Id => println!("{}", offline().await?.id()),
        Command::Devices => {
            let node = offline().await?;
            node.devices(|devices| {
                for (id, device) in devices.iter() {
                    println!(
                        "{id}  {:?}  {}  last seen {}",
                        device.trust,
                        device.name,
                        show::time(device.last_seen)
                    );
                }
            });
        }
        Command::Trust { id } => set_trust(&id, Trust::Trusted).await?,
        Command::Ask { id } => set_trust(&id, Trust::Ask).await?,
        Command::Block { id } => set_trust(&id, Trust::Blocked).await?,
        Command::Forget { id } => {
            let node = offline().await?;
            let id = known(&node, &id)?;
            node.devices(|devices| devices.forget(id))?;
            println!("Forgotten");
        }
        Command::History { clear } => {
            let node = offline().await?;
            if clear {
                node.history(|history| history.clear())?;
            }
            for (number, entry) in (1..).zip(node.history(|history| history.entries())?) {
                println!("{number:>3}  {}", show::entry(&entry));
            }
        }
        Command::Settings(change) => {
            let path = data_dir()?.join("settings.json");
            let mut settings: Settings = store::load(&path)?;
            settings.name = change.name.unwrap_or(settings.name);
            settings.port = change.port.unwrap_or(settings.port);
            settings.download_dir = change
                .folder
                .map(std::path::absolute)
                .transpose()?
                .or(settings.download_dir);
            if let Some(limit) = change.limit {
                settings.speed_limit = (limit > 0).then_some(limit);
            }
            store::save(&path, &settings)?;
            println!("{settings:#?}");
        }
    }
    Ok(true)
}

fn data_dir() -> Result<PathBuf, Problem> {
    Ok(dirs::data_dir().ok_or("The home folder is unknown. Set BULKSHARE_HOME to a folder")?)
}

/// Starts this device with its saved settings.
async fn start(
    listen: Listen,
    change: impl FnOnce(&mut Settings),
) -> Result<(Node, UnboundedReceiver<Event>), Problem> {
    let dir = data_dir()?;
    let mut settings: Settings = store::load(&dir.join("settings.json"))?;
    change(&mut settings);
    Ok(Node::start(Config {
        listen,
        ..Config::new(dir, settings)
    })
    .await?)
}

async fn offline() -> Result<Node, Problem> {
    Ok(start(Listen::Off, |_| {}).await?.0)
}

/// Finds a known device by its full or short ID.
fn known(node: &Node, text: &str) -> Result<DeviceId, Problem> {
    let text = text.to_lowercase();
    let found = node.devices(|devices| devices.iter().map(|(id, _)| id).find(|id| is_id(id, &text)));
    Ok(found.ok_or("No known device has this ID. `bs-cli devices` lists them")?)
}

/// Shorter pieces of an ID could be copied by a stranger, so they never count.
fn is_id(id: &DeviceId, text: &str) -> bool {
    id.short() == text || id.to_string() == text
}

async fn set_trust(id: &str, trust: Trust) -> Result<(), Problem> {
    let node = offline().await?;
    let id = known(&node, id)?;
    node.devices(|devices| devices.set_trust(id, trust))?;
    println!("{id} is now {trust:?}");
    Ok(())
}

async fn nearby(time: Duration) -> Result<(), Problem> {
    let node = std::sync::Arc::new(offline().await?);
    let discovery = Discovery::new(node.id())?;
    let search = discovery.search()?;
    let mut looks = JoinSet::new();
    let mut seen = std::collections::HashSet::new();
    let end = tokio::time::sleep(time);
    tokio::pin!(end);
    loop {
        tokio::select! {
            () = &mut end => break,
            change = search.next() => {
                let Some(Change::Found { id, os, target }) = change else { continue };
                if seen.insert(id.clone()) {
                    let node = node.clone();
                    looks.spawn(async move {
                        let addresses: Vec<_> = target.addresses.iter().map(SocketAddr::to_string).collect();
                        let name = match node.look(&target).await {
                            Ok(peer) => format!("{} ({})", peer.name, show::standing(&peer.standing)),
                            Err(error) => format!("(no name: {error})"),
                        };
                        println!("{id}  {name}  {os}  {}", addresses.join(" "));
                    });
                }
            }
        }
    }
    looks.join_all().await;
    if seen.is_empty() {
        println!("Nobody found. Some networks block this search. Use --to with an IP address instead");
    }
    Ok(())
}

/// Turns what somebody typed after `--to` into addresses.
async fn resolve(node: &Node, text: &str) -> Result<Target, Problem> {
    if let Ok(address) = text.parse::<SocketAddr>() {
        return Ok(Target {
            addresses: vec![address],
            id: None,
        });
    }
    let port = bs_core::settings::DEFAULT_PORT;
    if let Ok(address) = text.parse::<IpAddr>() {
        return Ok(Target {
            addresses: vec![(address, port).into()],
            id: None,
        });
    }
    let id = text.to_lowercase();
    if matches!(id.len(), 16 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        let discovery = Discovery::new(node.id())?;
        let search = discovery.search()?;
        let find = async {
            while let Some(change) = search.next().await {
                if let Change::Found { id: found, target, .. } = change
                    && id.starts_with(&found)
                {
                    return Some(Target {
                        id: Some(id.clone()),
                        ..target
                    });
                }
            }
            None
        };
        let found = tokio::time::timeout(Duration::from_secs(8), find).await;
        return Ok(found
            .ok()
            .flatten()
            .ok_or(format!("{text} was not found. Is it online? Try its IP address"))?);
    }
    let named = if text.contains(':') {
        text.to_owned()
    } else {
        format!("{text}:{port}")
    };
    let addresses = tokio::net::lookup_host(named)
        .await
        .map_err(|_| format!("There is no device called {text}"))?;
    Ok(Target {
        addresses: addresses.collect(),
        id: None,
    })
}
