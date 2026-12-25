//! One speed limit for all connections together.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Default)]
pub struct Limiter {
    /// Bytes per second, 0 for no limit.
    rate: AtomicU64,
    /// When the next bytes may leave.
    next: Mutex<Option<Instant>>,
}

/// Limited data leaves in small pieces, so the connection stays smooth.
pub const PIECE: usize = 64 << 10;

impl Limiter {
    pub fn set(&self, rate: Option<u64>) {
        self.rate.store(rate.unwrap_or(0), Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.rate.load(Ordering::Relaxed) > 0
    }

    pub async fn take(&self, bytes: usize) {
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let start = {
            let mut next = self.next.lock().unwrap();
            let start = next.map_or_else(Instant::now, |next| next.max(Instant::now()));
            *next = Some(start + Duration::from_secs_f64(bytes as f64 / rate as f64));
            start
        };
        tokio::time::sleep_until(start).await;
    }
}
