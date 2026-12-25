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

/// Windows wakes a sleeping task only about every 15 ms, often later than asked. What was missed can be
/// made up for within this time, or high limits would never be reached.
const CATCH_UP: Duration = Duration::from_millis(60);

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
            let now = Instant::now();
            let start = next.map_or(now, |next| next.max(now.checked_sub(CATCH_UP).unwrap_or(now)));
            *next = Some(start + Duration::from_secs_f64(bytes as f64 / rate as f64));
            start
        };
        tokio::time::sleep_until(start).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_limit_is_reached_and_kept() {
        for rate in [2_000_000, 7_500_000, 50_000_000, 200_000_000] {
            let limiter = Limiter::default();
            limiter.set(Some(rate));
            let (start, mut sent) = (Instant::now(), 0);
            while start.elapsed() < Duration::from_millis(1200) {
                limiter.take(PIECE).await;
                sent += PIECE;
            }
            let share = sent as f64 / start.elapsed().as_secs_f64() / rate as f64;
            println!("{rate}: {:.0} %", share * 100.0);
            // Busy test computers can be slower, but nothing may be clearly faster.
            assert!((0.8..1.12).contains(&share), "{rate}: {share}");
        }
    }
}
