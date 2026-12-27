
use serde::{Deserialize, Serialize};

pub type Us = i64;

pub const SECOND: Us = 1_000_000;

pub fn secs(s: f64) -> Us {
    (s * SECOND as f64).round() as Us
}

pub fn to_secs(t: Us) -> f64 {
    t as f64 / SECOND as f64
}

pub fn fmt_time(t: Us) -> String {
    let neg = if t < 0 { "-" } else { "" };
    let cs = (t.unsigned_abs() + 5_000) / 10_000;
    let (m, s, c) = (cs / 6000, cs / 100 % 60, cs % 100);
    if m > 0 {
        format!("{neg}{m}:{s:02}.{c:02}")
    } else {
        format!("{neg}{s}.{c:02}s")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

impl Fps {
    pub const fn new(num: u32, den: u32) -> Self {
        Fps { num, den }
    }
    pub(crate) fn is_valid(self) -> bool {
        self.num > 0 && self.den > 0 && self.num as Us <= SECOND * self.den as Us
    }
    fn ratio(self) -> (i128, i128) {
        let den = SECOND as i128 * self.den.max(1) as i128;
        ((self.num as i128).clamp(1, den), den)
    }
    pub fn frame_us(self) -> Us {
        let (num, den) = self.ratio();
        ((den + num / 2) / num) as Us
    }
    pub fn frame_of(self, t: Us) -> i64 {
        let (num, den) = self.ratio();
        (t as i128 * num).div_euclid(den) as i64
    }
    pub fn time_of(self, n: i64) -> Us {
        let (num, den) = self.ratio();
        (n as i128 * den + num - 1).div_euclid(num).clamp(Us::MIN as i128, Us::MAX as i128) as Us
    }
    pub fn as_f64(self) -> f64 {
        (self.num.max(1) as f64 / self.den.max(1) as f64).min(SECOND as f64)
    }
}

impl Default for Fps {
    fn default() -> Self {
        Fps::new(30, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        for fps in [Fps::new(30, 1), Fps::new(30000, 1001), Fps::new(25, 1), Fps::new(60, 1)] {
            for n in [0, 1, 29, 30, 1799, 123_456] {
                assert_eq!(fps.frame_of(fps.time_of(n)), n, "{fps:?} {n}");
            }
        }
        assert_eq!(Fps::new(30, 1).frame_us(), 33_333);
        assert_eq!(fmt_time(62_500_000), "1:02.50");
        assert_eq!(fmt_time(2_500_000), "2.50s");
    }
}
