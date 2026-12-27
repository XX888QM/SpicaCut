
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    Bezier(f32, f32, f32, f32),
}

pub const EASE: Ease = Ease::Bezier(0.25, 0.1, 0.25, 1.0);
pub const EASE_IN: Ease = Ease::Bezier(0.42, 0.0, 1.0, 1.0);
pub const EASE_OUT: Ease = Ease::Bezier(0.0, 0.0, 0.58, 1.0);
pub const EASE_IN_OUT: Ease = Ease::Bezier(0.42, 0.0, 0.58, 1.0);
pub const SWIFT: Ease = Ease::Bezier(0.7, 0.0, 0.2, 1.0);
pub const OUT: Ease = Ease::Bezier(0.2, 0.8, 0.2, 1.0);
pub const IN: Ease = Ease::Bezier(0.6, 0.0, 0.8, 0.2);

impl Ease {
    pub fn at(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Ease::Linear => x,
            Ease::Bezier(x1, y1, x2, y2) => {
                let bez = |t: f32, a: f32, b: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
                let (mut lo, mut hi) = (0.0f32, 1.0f32);
                for _ in 0..30 {
                    let mid = 0.5 * (lo + hi);
                    if bez(mid, x1, x2) < x {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                bez(0.5 * (lo + hi), y1, y2)
            }
        }
    }
}

pub fn cubic_in_out(u: f32) -> f32 {
    if u < 0.5 {
        4.0 * u * u * u
    } else {
        1.0 - (-2.0 * u + 2.0).powi(3) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ends_and_middle() {
        for e in [EASE, EASE_IN, EASE_OUT, EASE_IN_OUT, SWIFT, OUT, IN, Ease::Linear] {
            assert!(e.at(0.0).abs() < 1e-5);
            assert!((e.at(1.0) - 1.0).abs() < 1e-5);
        }
        assert!((EASE_IN_OUT.at(0.5) - 0.5).abs() < 1e-4);
        assert!(EASE_OUT.at(0.3) > 0.3 && EASE_IN.at(0.3) < 0.3);
    }
}
