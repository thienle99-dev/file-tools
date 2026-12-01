//! Lập lịch auto-save theo chu kỳ.
//!
//! Mỗi session có **tối đa một** timer. Reconfigure dừng timer cũ trước khi
//! tạo timer mới. Sau disable hoặc close, timer cũ không phát sinh lượt ghi.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::task::JoinHandle;

/// Timer auto-save của một session.
#[derive(Debug, Default)]
pub struct Scheduler {
    task: Mutex<Option<JoinHandle<()>>>,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Khởi động timer. Dừng timer cũ trước nếu có.
    ///
    /// `tick` được gọi mỗi `interval` và trả future. Nó phải tự kiểm tra
    /// session còn mở.
    pub async fn start<F, Fut>(&self, interval: Duration, tick: F)
    where
        F: Fn() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = futures_tick::Tick> + Send,
    {
        self.stop().await;
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Bỏ tick đầu tiên để không lưu ngay khi vừa bật.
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

    /// Dừng timer và chờ task kết thúc.
    pub async fn stop(&self) {
        let handle = self.task.lock().await.take();
        if let Some(h) = handle {
            h.abort();
            let _ = h.await;
        }
    }

    /// Timer có đang chạy không.
    pub async fn is_running(&self) -> bool {
        self.task
            .lock()
            .await
            .as_ref()
            .is_some_and(|h| !h.is_finished())
    }
}

/// Kết quả một tick: tiếp tục hay dừng.
pub mod futures_tick {
    /// Tiếp tục hoặc dừng vòng lặp.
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

/// Bọc scheduler trong `Arc` để chia sẻ giữa session và luồng đóng.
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

        // Khởi động lại: timer cũ phải dừng.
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

    #[tokio::test]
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
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(counter.load(Ordering::SeqCst), 3, "dừng sau tick thứ ba");
    }
}
