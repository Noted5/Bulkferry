//! A large upload to a server that is killed on the way. It takes a while and needs a running server:
//!
//! BULKFERRY_TEST_ADDRESS=127.0.0.1:8080 BULKFERRY_TEST_CODE=<setup code> BULKFERRY_TEST_GB=10 \
//! BULKFERRY_TEST_KILL="docker kill bulkferry-test && docker start bulkferry-test" \
//! cargo test --release -p bf-server --test large -- --ignored --nocapture

mod client;

use client::{Client, MIB, PASSWORD, noise};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

const PART: usize = 64 * MIB;

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is missing"))
}

/// The same bytes for the same part, so nothing has to be kept
fn content(n: usize) -> Vec<u8> {
    let mut data = noise(MIB, 9).repeat(PART / MIB);
    for (i, block) in data.chunks_mut(MIB).enumerate() {
        block[..8].copy_from_slice(&((n * PART / MIB + i) as u64).to_le_bytes());
    }
    data
}

/// `false` if the connection was lost
async fn send(up: &Client, file: &str, n: usize) -> bool {
    let data = content(n);
    let hash = blake3::hash(&data).to_hex();
    let path = format!("/api/v1/uploads/{file}/parts/{}", n * PART / MIB);
    let Ok(mut stream) = up.with("Part-Hash", &hash).try_open("PUT", &path, Some(PART)).await else {
        return false;
    };
    let mut answer = String::new();
    stream.write_all(&data).await.is_ok()
        && stream.read_to_string(&mut answer).await.is_ok()
        && answer.starts_with("HTTP/1.1 200")
}

/// Compares a download from this place on, and may stop early. Returns the bytes it got.
async fn compare(mut stream: TcpStream, mut at: usize, stop: usize) -> usize {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    let (start, mut part, mut buffer) = (at, (usize::MAX, Vec::new()), vec![0; MIB]);
    while at < stop {
        let read = stream.read(&mut buffer).await.unwrap();
        if read == 0 {
            break;
        }
        let mut chunk = &buffer[..read];
        while !chunk.is_empty() {
            if part.0 != at / PART {
                part = (at / PART, content(at / PART));
            }
            let expected = &part.1[at % PART..];
            let size = chunk.len().min(expected.len());
            assert!(chunk[..size] == expected[..size], "different near byte {at}");
            chunk = &chunk[size..];
            at += size;
        }
    }
    at - start
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a running server, see above"]
async fn a_large_upload_survives_a_killed_server() {
    let stranger = Client::new(setting("BULKFERRY_TEST_ADDRESS").parse().unwrap());
    let parts = setting("BULKFERRY_TEST_GB").parse::<usize>().unwrap() * 1_000_000_000 / PART;
    let size = parts * PART;
    let setup = json!({ "code": setting("BULKFERRY_TEST_CODE"), "name": "Alex", "password": PASSWORD });
    let admin = stranger.signed_in(&stranger.post("/api/v1/setup", setup).await);
    let share = admin
        .post(
            "/api/v1/shares",
            json!({ "files": [{ "path": "large.bin", "size": size }] }),
        )
        .await
        .ok();
    let file = share["files"][0]["id"].as_str().unwrap().to_owned();
    let up = stranger.token(&share["upload_token"]);

    let (start, done, lost) = (
        Instant::now(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    );
    let next = Arc::new(AtomicUsize::new(0));
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let (up, file, next, done, lost) = (up.clone(), file.clone(), next.clone(), done.clone(), lost.clone());
            tokio::spawn(async move {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= parts {
                        return;
                    }
                    while !send(&up, &file, n).await {
                        lost.fetch_add(1, Ordering::Relaxed);
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                }
            })
        })
        .collect();
    for at in [parts / 3, parts * 2 / 3] {
        while done.load(Ordering::Relaxed) < at {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let kill = setting("BULKFERRY_TEST_KILL");
        let shell = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
        assert!(
            std::process::Command::new(shell.0)
                .args([shell.1, &kill])
                .output()
                .unwrap()
                .status
                .success()
        );
        println!(
            "killed and started again after {} of {parts} parts",
            done.load(Ordering::Relaxed)
        );
    }
    for worker in workers {
        worker.await.unwrap();
    }
    let upload = start.elapsed().as_secs_f64();
    println!(
        "uploaded {:.2} GB in {upload:.0} s, {} tries were lost",
        size as f64 / 1e9,
        lost.load(Ordering::Relaxed)
    );
    let start = Instant::now();
    up.post(
        &format!("/api/v1/shares/{}/complete", share["id"].as_str().unwrap()),
        json!({}),
    )
    .await
    .ok();
    println!("completed in {} ms", start.elapsed().as_millis());

    let link = format!("/s/{}/file/{file}", share["slug"].as_str().unwrap());
    let start = Instant::now();
    let first = compare(stranger.open("GET", &link, None).await, 0, size / 2).await;
    let rest = stranger
        .with("Range", &format!("bytes={first}-"))
        .open("GET", &link, None)
        .await;
    assert_eq!(first + compare(rest, first, usize::MAX).await, size);
    println!(
        "downloaded in two pieces and compared every byte, {:.0} s",
        start.elapsed().as_secs_f64()
    );
}
