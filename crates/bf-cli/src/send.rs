//! `send` and `text`.

use crate::{Problem, To, offline, resolve, show};
use bf_core::sources;
use bf_lan::{Node, Outgoing, Phase, Report, Target, What};
use clap::Args;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Args)]
pub struct Options {
    #[arg(required_unless_present = "again")]
    paths: Vec<PathBuf>,
    #[command(flatten)]
    to: To,
    /// Send everything as one zip with this name
    #[arg(long)]
    zip: Option<String>,
    /// Bytes per second, such as 10M
    #[arg(long, value_parser = show::parse_size)]
    limit: Option<u64>,
    /// Send the files of this number in `history` again, to the same device or to `--to`
    #[arg(long, conflicts_with = "paths")]
    again: Option<usize>,
}

pub async fn files(options: Options) -> Result<bool, Problem> {
    let node = offline().await?;
    if options.limit.is_some() {
        node.set_speed_limit(options.limit.filter(|&limit| limit > 0));
    }
    let (mut paths, mut to) = (options.paths, options.to.to);
    if let Some(number) = options.again {
        let entry = node
            .history(|history| history.entries())?
            .into_iter()
            .nth(number.wrapping_sub(1));
        let entry = entry
            .filter(|entry| !entry.sources.is_empty())
            .ok_or("This entry has no files to send again")?;
        paths = entry.sources;
        if to.is_empty() {
            to = vec![entry.device];
        }
    }
    let paths = paths.iter().map(std::path::absolute).collect::<Result<Vec<_>, _>>()?;
    let selection = sources::collect(&paths);
    for (path, reason) in &selection.skipped {
        eprintln!("Skipped {}: {reason}", path.display());
    }
    println!(
        "{} files and folders, {}",
        selection.files.len(),
        show::size(selection.total())
    );
    let targets = targets(&node, &to).await?;
    let what = || match &options.zip {
        Some(name) => What::Zip(name.clone(), selection.files.clone()),
        None => What::Files(selection.files.clone()),
    };
    let outgoing = targets
        .into_iter()
        .map(|target| node.send(target, what(), paths.clone()))
        .collect();
    let results = follow(outgoing).await;
    Ok(results
        .iter()
        .all(|report| report.as_ref().is_some_and(|report| report.failed.is_empty())))
}

pub async fn text(body: String, to: To) -> Result<bool, Problem> {
    let node = offline().await?;
    let targets = targets(&node, &to.to).await?;
    let send = |target| node.send(target, What::Text(body.clone()), Vec::new());
    Ok(follow(targets.into_iter().map(send).collect())
        .await
        .iter()
        .all(Option::is_some))
}

pub async fn targets(node: &Node, to: &[String]) -> Result<Vec<Target>, Problem> {
    if to.is_empty() {
        return Err("Say where to with --to. `bf-cli nearby` lists devices".into());
    }
    let mut targets = Vec::new();
    for text in to {
        targets.push(resolve(node, text).await?);
    }
    Ok(targets)
}

fn name(outgoing: &Outgoing) -> String {
    let progress = outgoing.progress.borrow();
    progress.peer.as_ref().map_or_else(
        || "Device".into(),
        |peer| format!("{} [{}]", peer.name, peer.id.short()),
    )
}

fn line(outgoing: &Outgoing) -> String {
    let name = name(outgoing);
    let progress = outgoing.progress.borrow();
    match progress.phase {
        Phase::Connecting => "Connecting".into(),
        Phase::Asking => {
            let standing = progress.peer.as_ref().map_or("", |peer| show::standing(&peer.standing));
            format!("{name} ({standing}): waiting for an answer")
        }
        Phase::Sending => {
            let (bytes, total) = (show::size(progress.bytes), show::size(progress.total));
            format!("{name}: {bytes} of {total}, {} connections", progress.connections)
        }
        Phase::Reconnecting => format!("{name}: connection lost, trying again"),
    }
}

/// Shows the progress of all transfers until the last one ends. Ctrl+C cancels them.
pub async fn follow(outgoing: Vec<Outgoing>) -> Vec<Option<Report>> {
    let mut shown: Vec<(Option<Phase>, String, Instant)> = vec![(None, String::new(), Instant::now()); outgoing.len()];
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while !outgoing.iter().all(|outgoing| outgoing.result.is_finished()) {
        tokio::select! {
            _ = tick.tick() => {}
            _ = tokio::signal::ctrl_c() => {
                println!("Cancelling");
                outgoing.iter().for_each(|outgoing| outgoing.cancel.cancel());
            }
        }
        for (outgoing, (phase, last, time)) in outgoing.iter().zip(&mut shown) {
            let now = Some(outgoing.progress.borrow().phase);
            if *phase == now && time.elapsed() < Duration::from_secs(1) {
                continue;
            }
            let line = line(outgoing);
            if line != *last {
                println!("{line}");
                (*phase, *last, *time) = (now, line, Instant::now());
            }
        }
    }
    let mut reports = Vec::new();
    for outgoing in outgoing {
        let name = name(&outgoing);
        reports.push(match outgoing.result.await {
            Ok(Ok(report)) => {
                let speed = (report.bytes - report.resumed) as f64 / report.time.as_secs_f64().max(0.001);
                let (size, seconds) = (show::size(report.bytes), report.time.as_secs_f64());
                println!(
                    "{name}: {} files, {size} in {seconds:.2} s, {}/s",
                    report.files,
                    show::size(speed as u64)
                );
                if report.resumed > 0 {
                    println!("  {} of it were there already", show::size(report.resumed));
                }
                for (path, reason) in &report.failed {
                    println!("  not sent: {path}: {reason}");
                }
                Some(report)
            }
            Ok(Err(error)) => {
                println!("{name}: {error}");
                None
            }
            Err(_) => {
                println!("{name}: stopped unexpectedly");
                None
            }
        });
    }
    reports
}
