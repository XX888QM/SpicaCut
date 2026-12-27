
pub use yunxin_core::Ease;
use crate::Us;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub t: Us,
    pub gain: f32,
    pub ease: Ease,
}

impl Key {
    pub fn new(t: Us, gain: f32) -> Self {
        Key { t, gain, ease: Ease::Linear }
    }
}

pub fn level_at(keys: &[Key], t: Us) -> f32 {
    level_f(keys, t as f64)
}

pub(crate) fn level_f(keys: &[Key], t: f64) -> f32 {
    let Some(first) = keys.first() else { return 1.0 };
    if t <= first.t as f64 {
        return first.gain;
    }
    let i = keys.partition_point(|k| k.t as f64 <= t);
    if i >= keys.len() {
        return keys[keys.len() - 1].gain;
    }
    segment(&keys[i - 1], &keys[i], t)
}

pub(crate) fn segment(a: &Key, b: &Key, t: f64) -> f32 {
    let (ca, cb) = ((a.gain as f64).cbrt(), (b.gain as f64).cbrt());
    let x = (t - a.t as f64) / (b.t - a.t).max(1) as f64;
    (ca + (cb - ca) * a.ease.apply(x)).powi(3) as f32
}

pub fn fade_gain(local: f64, length: f64, fade_in: Us, fade_out: Us) -> f32 {
    let (fade_in, fade_out) = (fade_in as f64, fade_out as f64);
    if length <= 0.0 || (fade_in <= 0.0 && fade_out <= 0.0) {
        return 1.0;
    }
    let k = if fade_in + fade_out > length { length / (fade_in + fade_out) } else { 1.0 };
    let (fi, fo) = (fade_in * k, fade_out * k);
    let mut g: f64 = 1.0;
    if fi > 0.0 {
        g = g.min(local / fi);
    }
    if fo > 0.0 {
        g = g.min((length - local) / fo);
    }
    g.clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 音量线跟现版一样() {
        const S: i64 = 1_000_000;
        let keys = [Key::new(S, 1.0), Key::new(3 * S, 0.125), Key { t: 5 * S, gain: 1.0, ease: Ease::EaseIn }, Key::new(7 * S, 0.0)];
        let at = |s: f64| level_f(&keys, s * 1e6);
        assert_eq!(at(0.0), 1.0);
        assert_eq!(level_at(&[], 3), 1.0);
        assert!((at(2.0) - 0.421875).abs() < 1e-6);
        assert_eq!(at(3.0), 0.125);
        let half = at(6.0) as f64;
        assert!(half.cbrt() > 0.5, "{half}");
        assert_eq!(at(9.0), 0.0);
        let hold = [Key { t: 0, gain: 0.5, ease: Ease::Hold }, Key::new(S, 1.0)];
        assert_eq!(level_at(&hold, 999_999), 0.5);
        assert_eq!(level_at(&hold, S), 1.0);
    }

    #[test]
    fn 淡入淡出太长按比例缩() {
        assert_eq!(fade_gain(0.5, 10.0, 1, 2), 0.5);
        assert_eq!(fade_gain(9.0, 10.0, 1, 2), 0.5);
        assert_eq!(fade_gain(5.0, 10.0, 1, 2), 1.0);
        assert_eq!(fade_gain(1.0, 4.0, 4, 4), 0.5);
        assert_eq!(fade_gain(1.0, 4.0, 0, 0), 1.0);
    }
}
