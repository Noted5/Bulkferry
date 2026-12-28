//! Uploads and downloads that run right now. The database only knows finished parts.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

const SPEED_OVER: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Hub {
    shares: Mutex<HashMap<String, Live>>,
    freed: Notify,
}

struct Live {
    /// While a share is being finished or removed, no part may start.
    closed: bool,
    writing: Vec<Arc<Writing>>,
    received: u64,
    samples: VecDeque<(Instant, u64)>,
    changed: watch::Sender<()>,
    /// Ends running downloads when a share is withdrawn
    cut: Arc<CancellationToken>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            closed: false,
            writing: Vec::new(),
            received: 0,
            samples: VecDeque::new(),
            changed: watch::Sender::new(()),
            cut: Arc::default(),
        }
    }
}

pub struct Writing {
    file: String,
    start: u64,
    end: u64,
    written: AtomicU64,
    pub stop: CancellationToken,
}

/// The right to write one part. Dropping it gives the place free.
pub struct Turn<'a> {
    hub: &'a Hub,
    share: String,
    pub part: Arc<Writing>,
}

impl Hub {
    fn with<T>(&self, share: &str, work: impl FnOnce(&mut Live) -> T) -> T {
        work(self.shares.lock().unwrap().entry(share.to_owned()).or_default())
    }

    /// Waits until nobody else writes at this place. A second try stops the first one, which has probably lost
    /// its connection. `None` if the share takes no more parts.
    pub async fn write(&self, share: &str, file: &str, start: u64, end: u64) -> Option<Turn<'_>> {
        loop {
            let mut freed = std::pin::pin!(self.freed.notified());
            freed.as_mut().enable();
            let turn = self.with(share, |live| {
                if live.closed {
                    return Some(None);
                }
                let mut free = true;
                for other in &live.writing {
                    if other.file == file && other.start < end && start < other.end {
                        other.stop.cancel();
                        free = false;
                    }
                }
                free.then(|| {
                    let part = Arc::new(Writing {
                        file: file.into(),
                        start,
                        end,
                        written: AtomicU64::new(0),
                        stop: CancellationToken::new(),
                    });
                    live.writing.push(part.clone());
                    Some(part)
                })
            });
            match turn {
                Some(part) => {
                    return part.map(|part| Turn {
                        hub: self,
                        share: share.into(),
                        part,
                    });
                }
                None => freed.await,
            }
        }
    }

    /// No more parts from now on. `false` if some are still arriving.
    pub fn close(&self, share: &str) -> bool {
        self.with(share, |live| {
            live.closed = live.writing.is_empty();
            live.closed
        })
    }

    pub fn reopen(&self, share: &str) {
        self.with(share, |live| live.closed = false);
    }

    /// Stops uploads and downloads of this share.
    pub fn end(&self, share: &str) {
        self.with(share, |live| {
            live.closed = true;
            live.writing.iter().for_each(|part| part.stop.cancel());
            live.cut.cancel();
            live.changed.send_replace(());
        });
    }

    /// After a withdrawn share has come back.
    pub fn renew(&self, share: &str) {
        self.shares.lock().unwrap().remove(share);
    }

    /// Stops running downloads, new ones may start.
    pub fn cut(&self, share: &str) {
        self.with(share, |live| std::mem::take(&mut live.cut).cancel());
    }

    pub fn downloading(&self, share: &str) -> Arc<CancellationToken> {
        self.with(share, |live| live.cut.clone())
    }

    pub fn is_writing(&self, share: &str) -> bool {
        self.shares
            .lock()
            .unwrap()
            .get(share)
            .is_some_and(|live| !live.writing.is_empty())
    }

    pub fn changed(&self, share: &str) {
        self.with(share, |live| live.changed.send_replace(()));
    }

    pub fn watch(&self, share: &str) -> watch::Receiver<()> {
        self.with(share, |live| live.changed.subscribe())
    }

    /// Bytes per file in parts that are not finished yet, and the speed in bytes per second.
    pub fn progress(&self, share: &str) -> (HashMap<String, u64>, u64) {
        let shares = self.shares.lock().unwrap();
        let Some(live) = shares.get(share) else {
            return Default::default();
        };
        let mut files = HashMap::new();
        for part in &live.writing {
            *files.entry(part.file.clone()).or_default() += part.written.load(Ordering::Relaxed);
        }
        let speed = match live.samples.front() {
            Some((since, before)) if !live.writing.is_empty() => {
                ((live.received - before) as f64 / since.elapsed().as_secs_f64().max(1.0)) as u64
            }
            _ => 0,
        };
        (files, speed)
    }

    /// Forgets shares that nobody uses.
    pub fn clean(&self) {
        self.shares.lock().unwrap().retain(|_, live| {
            // Closed and not ended: the share is being finished at this moment.
            let used = if live.closed {
                !live.cut.is_cancelled()
            } else {
                Arc::strong_count(&live.cut) > 1
            };
            used || !live.writing.is_empty() || live.changed.receiver_count() > 0
        });
    }
}

impl Turn<'_> {
    pub fn wrote(&self, bytes: usize) {
        self.part.written.fetch_add(bytes as u64, Ordering::Relaxed);
        self.hub.with(&self.share, |live| {
            live.received += bytes as u64;
            let now = Instant::now();
            if live
                .samples
                .back()
                .is_none_or(|(last, _)| now.duration_since(*last) > Duration::from_millis(500))
            {
                live.samples.push_back((now, live.received));
                while live
                    .samples
                    .front()
                    .is_some_and(|(first, _)| now.duration_since(*first) > SPEED_OVER)
                {
                    live.samples.pop_front();
                }
                live.changed.send_replace(());
            }
        });
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.hub.with(&self.share, |live| {
            live.writing.retain(|part| !Arc::ptr_eq(part, &self.part));
            live.changed.send_replace(());
        });
        self.hub.freed.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_second_try_stops_the_first() {
        let hub = Hub::default();
        let first = hub.write("s", "f", 0, 10).await.unwrap();
        let other = hub.write("s", "f", 10, 20).await.unwrap();
        first.wrote(4);
        assert_eq!(hub.progress("s").0["f"], 4);
        let mut second = std::pin::pin!(hub.write("s", "f", 5, 10));
        let waits = tokio::time::timeout(Duration::from_millis(20), second.as_mut()).await;
        assert!(waits.is_err(), "the first one is still writing");
        assert!(first.part.stop.is_cancelled() && !other.part.stop.is_cancelled());
        drop(first);
        let second = second.await.unwrap();
        assert!(!hub.close("s"), "parts are still arriving");
        drop((second, other));
        assert!(hub.close("s"));
        assert!(hub.write("s", "f", 0, 10).await.is_none());
        hub.reopen("s");
        assert!(hub.write("s", "f", 0, 10).await.is_some());
        hub.clean();
        assert!(hub.shares.lock().unwrap().is_empty());
    }
}
