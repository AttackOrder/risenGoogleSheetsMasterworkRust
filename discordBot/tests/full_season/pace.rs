//! Keeps the test under Google's limit of 60 Sheets reads and 60 writes a minute per user. A
//! running bot signed in as the same account shares that limit, so some of it is left free.

use std::collections::VecDeque;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

const PER_MINUTE: usize = 45;
const WINDOW: Duration = Duration::from_secs(61);

#[derive(Default)]
pub struct Pace {
    /// When the last minute's reads and writes were made.
    recent: Mutex<[VecDeque<Instant>; 2]>,
}

impl Pace {
    /// Waits until this many more calls fit. The counts are upper estimates.
    pub async fn take(&self, reads: usize, writes: usize) {
        let mut recent = self.recent.lock().await;
        for (queue, count) in recent.iter_mut().zip([reads, writes]) {
            for _ in 0..count {
                if queue.len() == PER_MINUTE {
                    tokio::time::sleep_until(queue.pop_front().unwrap() + WINDOW).await;
                }
                queue.push_back(Instant::now());
            }
        }
    }
}
