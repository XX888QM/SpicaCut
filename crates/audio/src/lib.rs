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

#[cfg(test)]
pub(crate) fn secs(t: Us) -> f64 {
    t as f64 / 1e6
}

pub(crate) fn us(s: f64) -> Us {
    (s * 1e6).round() as Us
}

#[cfg(test)]
mod tests {
    #[test]
    fn 微秒和帧互换() {
        assert_eq!(super::frames_of(1_000_000, 48_000), 48_000);
        assert_eq!(super::frames_of(21, 48_000), 1);
        assert_eq!(super::frames_of(-21, 48_000), -1);
        assert_eq!(super::us_of(1, 48_000), 21);
        for f in [0i64, 1, 47_999, 123_456_789] {
            assert_eq!(super::frames_of(super::us_of(f, 48_000), 48_000), f);
        }
    }
}
