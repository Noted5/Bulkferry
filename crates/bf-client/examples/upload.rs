//! Measures an upload: cargo run --release -p bf-client --example upload -- <address> <code> <file> [certificate.der]

use bf_client::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Fail> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [address, code, file, more @ ..] = arguments.as_slice() else {
        println!("upload <address> <code> <file> [certificate.der]");
        return Ok(());
    };
    let extra = more
        .iter()
        .map(|path| std::fs::read(path).expect("the certificate").into())
        .collect();
    let http = Http::trusting(extra)?;
    let (access, token) = pair(&http, address, code, "Measurement").await?;
    let server = Arc::new(Server::new(http, access, token));
    let files = bf_core::sources::collect(&[file.into()]).files;
    let wish = Wish {
        encrypt: std::env::var_os("ENCRYPT").is_some(),
        lifetime: Some(3_600_000),
        ..Wish::default()
    };
    let reserved = server.reserve(&files, &wish).await?;
    println!("{} through {}", reserved.url, server.address().unwrap_or_default());
    let upload = Upload::new(server.clone(), reserved, files, Arc::new(|_| Box::pin(async {})));
    let (monitor, start) = (upload.monitor.clone(), Instant::now());
    let running = tokio::spawn(upload.run(false, CancellationToken::new()));
    let (mut offline, mut shown) = (false, 0);
    while !running.is_finished() {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let now = monitor.offline.load(Ordering::Relaxed);
        let percent = monitor.bytes() * 100 / monitor.total.max(1);
        if now != offline || percent >= shown + 10 {
            let state = if now { "paused" } else { "running" };
            println!("{:6.1} s  {percent:3} %  {state}", start.elapsed().as_secs_f64());
            (offline, shown) = (now, percent);
        }
    }
    let done = running.await.expect("no panic")?;
    let time = start.elapsed().as_secs_f64();
    println!(
        "{} MB in {time:.1} s, {:.0} MB per second",
        monitor.total / 1_000_000,
        monitor.total as f64 / 1e6 / time
    );
    println!("{}", done.url);
    server.leave().await
}
