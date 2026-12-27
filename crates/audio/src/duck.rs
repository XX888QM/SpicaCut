
use crate::envelope::Key;
use crate::{us, Us};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Speech {
    pub runs: Vec<(Us, Us)>,
    pub music: bool,
}

pub fn speech(x: &[f32], rate: u32) -> Speech {
    let step = (rate / 50) as usize;
    let n = x.len() / step;
    if n < 10 {
        return Speech::default();
    }
    let db: Vec<f64> = x
        .chunks_exact(step)
        .map(|c| 10.0 * (c.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / step as f64 + 1e-12).log10())
        .collect();
    let mut sorted = db.clone();
    sorted.sort_by(f64::total_cmp);
    let (p10, p95) = (sorted[n / 10], sorted[n * 95 / 100]);
    let thr = (-55f64).max(p95 - 28.0).max(p10 + 10.0);
    let active: Vec<bool> = db.iter().map(|&v| v > thr).collect();
    let frac = active.iter().filter(|&&a| a).count() as f64 / n as f64;
    if frac > 0.97 && p95 - p10 < 10.0 {
        return Speech { runs: Vec::new(), music: true };
    }
    let mut raw = Vec::new();
    let (mut s, mut quiet) = (None::<usize>, 0usize);
    for k in 0..=n {
        if active.get(k) == Some(&true) {
            s.get_or_insert(k);
            quiet = 0;
        } else if let Some(a) = s {
            quiet += 1;
            if quiet > 3 || k == n {
                raw.push((a, k + 1 - quiet));
                s = None;
                quiet = 0;
            }
        }
    }
    let len = x.len() as f64 / rate as f64;
    let runs = raw.into_iter().map(|(a, b)| (a as f64 * 0.02, (b as f64 * 0.02).min(len))).filter(|(a, b)| b - a >= 0.12).map(|(a, b)| (us(a), us(b))).collect();
    Speech { runs, music: false }
}

pub fn merge_runs(runs: &[(Us, Us)], gap: Us) -> Vec<(Us, Us)> {
    let mut out: Vec<(Us, Us)> = Vec::new();
    for &(a, b) in runs {
        match out.last_mut() {
            Some(last) if a - last.1 < gap => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Duck {
    pub speak_db: f64,
    pub between_db: f64,
    pub attack: Us,
    pub release: Us,
}

impl Default for Duck {
    fn default() -> Self {
        Duck { speak_db: -17.0, between_db: -10.0, attack: 200_000, release: 350_000 }
    }
}

impl Duck {
    pub fn keys(&self, speech: &[(Us, Us)], t0: Us, t1: Us) -> Vec<Key> {
        let (lo, hi) = (10f64.powf(self.speak_db / 20.0) as f32, 10f64.powf(self.between_db / 20.0) as f32);
        let clipped: Vec<(Us, Us)> = speech.iter().map(|&(a, b)| (a.max(t0), b.min(t1))).filter(|(a, b)| b - a > 50_000).collect();
        let mut gap = 600_000;
        loop {
            let runs = merge_runs(&clipped, gap);
            let mut pts: Vec<Key> = Vec::new();
            let mut put = |t: Us, v: f32| {
                let t = t.clamp(t0, t1) - t0;
                match pts.last_mut() {
                    Some(last) if t <= last.t => last.gain = v,
                    _ => pts.push(Key::new(t, v)),
                }
            };
            if runs.is_empty() {
                put(t0, hi);
            }
            for (a, b) in runs {
                put(a - self.attack, hi);
                put(a, lo);
                put(b, lo);
                put(b + self.release, hi);
            }
            if pts.len() <= 1000 {
                return pts;
            }
            gap += 300_000;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::level_at;

    fn talk(secs: usize, rate: u32) -> Vec<f32> {
        (0..secs * rate as usize)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let a = if t % 1.0 < 0.5 { 0.5 } else { 0.0005 };
                (a * (2.0 * std::f64::consts::PI * 400.0 * t).sin()) as f32
            })
            .collect()
    }

    #[test]
    fn 找出说话的区间() {
        let s = speech(&talk(8, 16_000), 16_000);
        assert!(!s.music);
        assert_eq!(s.runs.len(), 8, "{:?}", s.runs);
        for (k, &(a, b)) in s.runs.iter().enumerate() {
            let k = k as i64 * 1_000_000;
            assert!((a - k).abs() < 30_000 && (b - (k + 500_000)).abs() < 30_000, "{a} {b}");
        }
        let hum: Vec<f32> = (0..16_000 * 5).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        assert!(speech(&hum, 16_000).runs.is_empty());
    }

    #[test]
    fn 音量线快降慢升() {
        let d = Duck::default();
        const S: Us = 1_000_000;
        let keys = d.keys(&[(S, 2 * S), (2_300_000, 3 * S), (6 * S, 7 * S)], 0, 10 * S);
        let lo = 10f32.powf(-17.0 / 20.0);
        let hi = 10f32.powf(-10.0 / 20.0);
        assert_eq!(keys.len(), 8);
        assert!((level_at(&keys, 500_000) - hi).abs() < 1e-6);
        assert!((level_at(&keys, 2_150_000) - lo).abs() < 1e-6);
        assert!((level_at(&keys, 5 * S) - hi).abs() < 1e-6);
        assert_eq!((keys[0].t, keys[3].t), (800_000, 3_350_000));
        assert_eq!(d.keys(&[(2 * S, 3 * S)], S, 10 * S)[0].t, 800_000);
        let many: Vec<(Us, Us)> = (0..2000).map(|k| (k * 500_000, k * 500_000 + 200_000)).collect();
        assert!(d.keys(&many, 0, 1000 * S).len() <= 1000);
        assert_eq!(d.keys(&[], 0, 5 * S), vec![Key::new(0, hi)]);
    }
}
