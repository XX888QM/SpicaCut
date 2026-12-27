
use crate::dsp::{db_to_gain, limit_with, true_peaks};
use ebur128::{Channel, EbuR128, Mode};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    pub integrated: f64,
    pub true_peak: f64,
    pub range: f64,
}

pub fn measure(x: &[f32], channels: u16, rate: u32) -> Loudness {
    let mut m = EbuR128::new(channels as u32, rate, Mode::I | Mode::TRUE_PEAK | Mode::LRA).expect("声道数/采样率不对");
    if channels == 1 {
        m.set_channel(0, Channel::DualMono).expect("dual mono");
    }
    m.add_frames_f32(x).expect("样本数要是声道数的整数倍");
    let tp = (0..channels as u32).map(|c| m.true_peak(c).unwrap_or(0.0)).fold(0.0, f64::max);
    Loudness {
        integrated: m.loudness_global().unwrap_or(f64::NEG_INFINITY),
        true_peak: 20.0 * tp.max(1e-12).log10(),
        range: m.loudness_range().unwrap_or(0.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Normalized {
    pub gain_db: f64,
    pub limited_db: f64,
    pub after: Loudness,
}

pub fn normalize(x: &mut [f32], channels: u16, rate: u32, target: f64, ceiling: f64) -> Option<Normalized> {
    let before = measure(x, channels, rate);
    if !before.integrated.is_finite() || before.integrated < -70.0 {
        return None;
    }
    let orig = x.to_vec();
    let peaks = true_peaks(&orig, channels);
    let mut gain_db = target - before.integrated;
    let mut ceil = ceiling;
    let mut best = None;
    for _ in 0..6 {
        let g = db_to_gain(gain_db) as f32;
        for (v, o) in x.iter_mut().zip(&orig) {
            *v = o * g;
        }
        let limited_db = limit_with(x, channels, rate, ceil, &peaks, g);
        let after = measure(x, channels, rate);
        best = Some(Normalized { gain_db, limited_db, after });
        let (miss, over) = (target - after.integrated, after.true_peak - ceiling);
        if miss.abs() < 0.05 && over <= 0.0 {
            break;
        }
        if over > 0.0 {
            ceil -= over + 0.02;
        }
        gain_db += miss.clamp(-6.0, 6.0);
    }
    best
}
