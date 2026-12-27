
pub mod align;
mod cloud;
mod local;
pub mod text;
pub mod voice;

pub use cloud::chars_of_transcript;
pub use local::{model_dir, Local};

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub type Range = (f64, f64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Char(pub String, pub f64, pub f64, pub String);

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Cancelled,
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Cancelled => write!(f, "已取消"),
            Error::Other(s) => write!(f, "{s}"),
        }
    }
}
impl std::error::Error for Error {}

type OnProgress = Box<dyn Fn(f64, &str) + Send + Sync>;

#[derive(Default, Clone)]
pub struct Job {
    cancel: Arc<AtomicBool>,
    progress: Option<Arc<OnProgress>>,
}

impl Job {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_progress(f: impl Fn(f64, &str) + Send + Sync + 'static) -> Self {
        Job { cancel: Arc::default(), progress: Some(Arc::new(Box::new(f))) }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    pub(crate) fn report(&self, done: f64, stage: &str) {
        if let Some(f) = &self.progress {
            f(done.clamp(0.0, 1.0), stage);
        }
    }
}

pub trait Engine {
    fn transcribe(&self, wav: &Path, job: &Job) -> Result<Vec<Char>, Error>;
    fn estimate(&self, seconds: f64) -> f64;
}

pub(crate) fn to_chars(all: impl IntoIterator<Item = align::Token>) -> Vec<Char> {
    let r3 = |x: f64| voice::js_round(x * 1000.0) / 1000.0;
    all.into_iter().map(|t| Char(t.t, r3(t.s), r3(t.e), t.mark)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_json_is_array() {
        let c = Char("大".into(), 0.37, 0.55, "，".into());
        assert_eq!(serde_json::to_string(&c).unwrap(), r#"["大",0.37,0.55,"，"]"#);
    }

    #[test]
    fn job_cancel_and_progress() {
        let seen = Arc::new(std::sync::Mutex::new(vec![]));
        let s = seen.clone();
        let job = Job::with_progress(move |d, st| s.lock().unwrap().push((d, st.to_string())));
        job.report(1.5, "认字");
        assert_eq!(seen.lock().unwrap()[0], (1.0, "认字".to_string()));
        let other = job.clone();
        assert!(job.check().is_ok());
        other.cancel();
        assert_eq!(job.check(), Err(Error::Cancelled));
    }
}
