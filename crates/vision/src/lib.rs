
pub mod face;
pub mod ffmpeg;
pub mod interp;
pub mod matte;
pub mod separate;
pub mod steady;

pub use yunxin_core::{Error, ErrorCode, Reporter, Result, Us};

pub(crate) fn fail<T>(m: impl Into<String>) -> Result<T> {
    Err(Error::new(ErrorCode::Io, m))
}

pub(crate) trait Ctx<T> {
    fn ctx(self, what: &str) -> Result<T>;
}
impl<T, E: std::fmt::Display> Ctx<T> for std::result::Result<T, E> {
    fn ctx(self, what: &str) -> Result<T> {
        self.map_err(|e| Error::new(ErrorCode::Io, format!("{what}：{e}")))
    }
}

pub(crate) fn sec(t: Us) -> f64 {
    t as f64 / yunxin_core::SECOND as f64
}
