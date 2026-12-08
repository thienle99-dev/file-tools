//! Periodic auto-save scheduling.
//!
//! Each session has **at most one** timer. Reconfigure stops the old timer
//! before creating a new one. After disable or close, the old timer produces
//! no further writes.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::task::JoinHandle;

/// Auto-save timer of one session.
#[derive(Debug, Default)]
pub struct Scheduler {
    task: Mutex<Option<JoinHandle<()>>>,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start the timer. Stops the old timer first if present.
    ///
    /// `tick` is called every `interval` and returns a future. It must check
    /// itself whether the session is still open.
    pub async fn start<F, Fut>(&self, interval: Duration, tick: F)
    where
        F: Fn() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = futures_tick::Tick> + Send,
    {
        self.stop().await;
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Skip the first tick so it does not save right after being enabled.
            ticker.tick().await;
            loop {
                ticker.tick().await;
                if tick().await.is_break() {
                    break;
                }
            }
        });
        *self.task.lock().await = Some(handle);
    }

    /// Stop the timer and wait for the task to finish.
    pub async fn stop(&self) {
        let handle = self.task.lock().await.take();
        if let Some(h) = handle {
            h.abort();
            let _ = h.await;
        }
    }

    /// Whether the timer is running.
    pub async fn is_running(&self) -> bool {
        self.task
            .lock()
            .await
            .as_ref()
            .is_some_and(|h| !h.is_finished())
    }
}

/// Result of one tick: continue or stop.
pub mod futures_tick {
    /// Continue or stop the loop.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Tick {
        Continue,
        Break,
    }

    impl Tick {
        pub fn is_break(self) -> bool {
            matches!(self, Tick::Break)
        }
    }
}

/// Wrap the scheduler in `Arc` to share between the session and the close path.
pub type SharedScheduler = Arc<Scheduler>;

#[cfg(test)]
mod tests {
    use super::futures_tick::Tick;
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn start_then_stop() {
        let s = Scheduler::new();
        s.start(Duration::from_millis(10), || async { Tick::Continue })
            .await;
        assert!(s.is_running().await);
        s.stop().await;
        assert!(!s.is_running().await);
    }

    #[tokio::test]
    async fn restart_stops_old_timer() {
        let counter = Arc::new(AtomicUsize::new(0));
        let s = Scheduler::new();

        let c1 = counter.clone();
        s.start(Duration::from_millis(5), move || {
            let c = c1.clone();
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Tick::Continue
            }
        })
        .await;

        // Restart: the old timer must stop.
        let c2 = counter.clone();
        s.start(Duration::from_millis(5), move || {
            let c = c2.clone();
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Tick::Continue
            }
        })
        .await;

        tokio::time::sleep(Duration::from_millis(30)).await;
        s.stop().await;
        let after_stop = counter.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(
            counter.load(Ordering::SeqCst),
            after_stop,
            "sau stop không được có tick mới"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn tick_can_break_loop() {
        let counter = Arc::new(AtomicUsize::new(0));
        let s = Scheduler::new();
        let c = counter.clone();
        s.start(Duration::from_millis(5), move || {
            let c = c.clone();
            async move {
                let n = c.fetch_add(1, Ordering::SeqCst);
                if n >= 2 {
                    Tick::Break
                } else {
                    Tick::Continue
                }
            }
        })
        .await;
        // Let the spawned task consume interval's immediate first tick before
        // advancing virtual time; then advance one period at a time so the
        // scheduler's Delay policy does not coalesce missed ticks.
        tokio::task::yield_now().await;
        for _ in 0..3 {
            tokio::time::advance(Duration::from_millis(5)).await;
            tokio::task::yield_now().await;
        }
        assert_eq!(counter.load(Ordering::SeqCst), 3, "dừng sau tick thứ ba");
    }
}
