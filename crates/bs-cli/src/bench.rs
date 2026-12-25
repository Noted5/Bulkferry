//! `bench`: sends test files and shows the speed. The other device runs `receive`.

use crate::send::{follow, targets};
use crate::{Problem, To, offline, show};
use bs_core::sources;
use bs_lan::What;
use clap::Args;
use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct Options {
    #[command(flatten)]
    to: To,
    /// Number of files
    #[arg(long, default_value_t = 1)]
    files: u64,
    /// Size of each file
    #[arg(long, default_value = "2G", value_parser = show::parse_size)]
    size: u64,
    #[arg(long, default_value_t = 1)]
    runs: usize,
    /// Folder for the test files, which are deleted at the end
    #[arg(long)]
    folder: Option<PathBuf>,
}

pub async fn run(options: Options) -> Result<bool, Problem> {
    let node = offline().await?;
    let targets = targets(&node, &options.to.to).await?;
    let dir = match &options.folder {
        Some(folder) => tempfile::tempdir_in(folder)?,
        None => tempfile::tempdir()?,
    };
    let data = dir.path().join("bulkshare-bench");
    println!("Creating {} files of {}", options.files, show::size(options.size));
    create(&data, options.files, options.size)?;
    let files = sources::collect(&[data]).files;
    let mut fine = true;
    for _ in 0..options.runs {
        let send = |target| node.send(target, What::Files(files.clone()), Vec::new());
        let reports = follow(targets.iter().cloned().map(send).collect()).await;
        fine &= reports
            .iter()
            .all(|report| report.as_ref().is_some_and(|report| report.failed.is_empty()));
    }
    Ok(fine)
}

/// Random content, so that nothing on the way can compress it.
fn create(folder: &Path, files: u64, size: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut buffer = vec![0; 1 << 20];
    for number in 0..files {
        let mut content = blake3::Hasher::new().update(&number.to_be_bytes()).finalize_xof();
        let mut file = std::fs::File::create(folder.join(format!("{number:06}.bin")))?;
        let mut left = size;
        while left > 0 {
            let part = left.min(buffer.len() as u64) as usize;
            content.fill(&mut buffer[..part]);
            file.write_all(&buffer[..part])?;
            left -= part as u64;
        }
    }
    Ok(())
}
