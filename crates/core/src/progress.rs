
use crate::error::{Error, ErrorCode, Result};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub task: String,
    pub done: u64,
    pub total: u64,
    #[serde(default)]
    pub message: String,
}

impl Progress {
    pub fn fraction(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f64 / self.total as f64).min(1.0)
        }
    }
}

type Sink = Arc<dyn Fn(&Progress) + Send + Sync>;

#[derive(Clone)]
pub struct Reporter {
    sink: Option<Sink>,
    cancel: Arc<AtomicBool>,
}

impl Reporter {
    pub fn new(f: impl Fn(&Progress) + Send + Sync + 'static) -> Self {
        Reporter { sink: Some(Arc::new(f)), cancel: Arc::default() }
    }
    pub fn silent() -> Self {
        Reporter { sink: None, cancel: Arc::default() }
    }
    pub fn channel() -> (Self, mpsc::Receiver<Progress>) {
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        (Reporter::new(move |p| drop(tx.lock().map(|t| t.send(p.clone())))), rx)
    }
    pub fn report(&self, task: &str, done: u64, total: u64, message: &str) {
        if let Some(f) = &self.sink {
            f(&Progress { task: task.into(), done, total, message: message.into() });
        }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(Error::new(ErrorCode::Cancelled, "已取消"))
        } else {
            Ok(())
        }
    }
}

impl std::fmt::Debug for Reporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reporter").field("cancelled", &self.is_cancelled()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_and_cancel() {
        let (r, rx) = Reporter::channel();
        let r2 = r.clone();
        r.report("导出", 3, 10, "");
        r2.cancel();
        assert!(r.check().is_err());
        drop((r, r2));
        let got: Vec<Progress> = rx.iter().collect();
        assert_eq!(got.len(), 1);
        assert!((got[0].fraction() - 0.3).abs() < 1e-9);
    }
}
