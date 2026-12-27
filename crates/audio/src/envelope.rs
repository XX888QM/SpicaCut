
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
