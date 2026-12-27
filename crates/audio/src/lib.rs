pub mod beats;
pub mod decode;
pub mod denoise;
pub mod dsp;
pub mod duck;
pub mod enhance;
pub mod envelope;
pub mod loudness;
pub mod mixer;
pub mod stretch;
pub mod talk;
pub mod voice;

pub use yunxin_core::{Error, ErrorCode, Reporter, Result, Us};

pub const RATE: u32 = 48_000;

pub fn frames_of(t: Us, rate: u32) -> i64 {
    ((t as i128 * rate as i128 + 500_000 * t.signum() as i128) / 1_000_000) as i64
}

pub fn us_of(frames: i64, rate: u32) -> Us {
    ((frames as i128 * 1_000_000 + (rate as i128 / 2) * frames.signum() as i128) / rate as i128) as Us
}

pub(crate) fn us(s: f64) -> Us {
    (s * 1e6).round() as Us
}
