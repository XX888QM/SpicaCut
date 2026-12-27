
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f64, amp: f32, secs: f64, rate: u32) -> Vec<f32> {
        (0..(secs * rate as f64) as usize).map(|i| (2.0 * std::f64::consts::PI * f * i as f64 / rate as f64).sin() as f32 * amp).collect()
    }

    #[test]
    fn 正弦波的响度() {
        let mono = tone(1000.0, 0.1, 10.0, 48_000);
        let stereo: Vec<f32> = mono.iter().flat_map(|&v| [v, v]).collect();
        let s = measure(&stereo, 2, 48_000);
        assert!((s.integrated + 20.0).abs() < 0.1, "{s:?}");
        let m = measure(&mono, 1, 48_000);
        assert!((m.integrated - s.integrated).abs() < 0.01, "{m:?}");
        assert!((m.true_peak + 20.0).abs() < 0.1);
    }

    #[test]
    fn 统一响度_单声道不会响3分贝_峰值压住() {
        let mut mono = tone(440.0, 0.05, 8.0, 48_000);
        for k in 0..8 {
            for i in 0..100 {
                mono[k * 48_000 + i] = (i as f32 * 0.13).sin() * 0.9;
            }
        }
        let r = normalize(&mut mono, 1, 48_000, -14.0, -1.0).unwrap();
        assert!((r.after.integrated + 14.0).abs() < 0.1, "{r:?}");
        assert!(r.after.true_peak <= -1.0, "{r:?}");
        assert!(r.limited_db > 0.0);
        let stereo: Vec<f32> = mono.iter().flat_map(|&v| [v, v]).collect();
        assert!((measure(&stereo, 2, 48_000).integrated + 14.0).abs() < 0.1);
        let mut silent = vec![0.0; 48_000];
        assert!(normalize(&mut silent, 1, 48_000, -14.0, -1.0).is_none());
    }
}
