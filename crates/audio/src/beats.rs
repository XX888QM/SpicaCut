
use crate::{us, Us};
use rustfft::{num_complex::Complex, FftPlanner};

pub const BEAT_RATE: u32 = 22_050;
const N: usize = 1024;
const HOP: usize = 128;
const LAG: f64 = 768.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beats {
    pub bpm: f64,
    pub beats: Vec<Us>,
    pub strong: usize,
    pub strength: f64,
    pub hits: f64,
    pub stable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Strong,
    Every,
}

impl Beats {
    pub fn marks(&self, density: Density) -> Vec<Us> {
        match density {
            Density::Every => self.beats.clone(),
            Density::Strong => self.beats.iter().enumerate().filter(|(k, _)| k % 4 == self.strong).map(|(_, &t)| t).collect(),
        }
    }
}

pub fn onset_envelope(x: &[f32]) -> Vec<f64> {
    if x.len() < N {
        return Vec::new();
    }
    let frames = (x.len() - N) / HOP + 1;
    let win: Vec<f64> = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N as f64).cos()).collect();
    const BINS: usize = 330;
    let fft = FftPlanner::<f64>::new().plan_fft_forward(N);
    let mut buf = vec![Complex::new(0.0, 0.0); N];
    let mut prev = [0f64; BINS];
    let mut flux = vec![0f64; frames];
    for (f, fl) in flux.iter_mut().enumerate() {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = Complex::new(x[f * HOP + i] as f64 * win[i], 0.0);
        }
        fft.process(&mut buf);
        let mut s = 0.0;
        for k in 1..BINS {
            let cur = ((buf[k].norm() / N as f64) * 2000.0).ln_1p();
            if f > 0 {
                s += (cur - prev[k]).max(0.0);
            }
            prev[k] = cur;
        }
        *fl = s;
    }
    let half = (0.2 * (BEAT_RATE as f64 / HOP as f64)).round() as usize;
    let mut csum = vec![0f64; frames + 1];
    for i in 0..frames {
        csum[i + 1] = csum[i] + flux[i];
    }
    let mut out: Vec<f64> = (0..frames)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(frames));
            (flux[i] - (csum[b] - csum[a]) / (b - a) as f64).max(0.0)
        })
        .collect();
    let sd = (out.iter().map(|v| v * v).sum::<f64>() / frames.max(1) as f64).sqrt();
    let sd = if sd > 0.0 { sd } else { 1.0 };
    out.iter_mut().for_each(|v| *v /= sd);
    out
}

fn estimate_tempo(raw: &[f64], hint: f64) -> (f64, f64) {
    let n = raw.len();
    let mean = raw.iter().sum::<f64>() / n.max(1) as f64;
    let env: Vec<f64> = raw.iter().map(|v| v - mean).collect();
    let fps = BEAT_RATE as f64 / HOP as f64;
    let lag_of = |bpm: f64| fps * 60.0 / bpm;
    let lo = lag_of(if hint > 0.0 { hint * 1.08 } else { 200.0 }).floor() as usize;
    let hi = lag_of(if hint > 0.0 { hint / 1.08 } else { 60.0 }).ceil() as usize;
    let ac = |l: usize| -> f64 {
        if l >= n {
            return 0.0;
        }
        env[..n - l].iter().zip(&env[l..]).map(|(a, b)| a * b).sum::<f64>() / (n - l).max(1) as f64
    };
    let zero = match ac(0) {
        z if z != 0.0 => z,
        _ => 1.0,
    };
    let (mut best_lag, mut best_score, mut best_raw) = (0usize, f64::NEG_INFINITY, 0.0);
    let mut l = lo;
    while l <= hi && (l as f64) < n as f64 / 3.0 {
        let bpm = fps * 60.0 / l as f64;
        let prior = if hint > 0.0 { 1.0 } else { (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp() };
        let r = ac(l);
        if hint == 0.0 && r >= 0.9 * zero && r > ac(l - 1) && r >= ac(l + 1) && ac((l + 2) / 4) < 0.3 * zero {
            (best_lag, best_raw) = (l, r);
            break;
        }
        let score = (r + 0.5 * ac(2 * l) + 0.25 * if l * 4 < n / 2 { ac(4 * l) } else { 0.0 }) * prior;
        if score > best_score {
            (best_lag, best_score, best_raw) = (l, score, r);
        }
        l += 1;
    }
    if best_lag == 0 {
        return (0.0, 0.0);
    }
    let (a, b, c) = (ac(best_lag - 1), ac(best_lag), ac(best_lag + 1));
    let d = a - 2.0 * b + c;
    let period = best_lag as f64 + if d < 0.0 { (0.5 * (a - c) / d).clamp(-0.5, 0.5) } else { 0.0 };
    (period, best_raw / zero)
}

fn track(env: &[f64], period: f64, tight: f64) -> Vec<usize> {
    let n = env.len();
    let first = env.iter().position(|&v| v >= 1.0).unwrap_or(n);
    let mut score = vec![0f64; n];
    let mut from = vec![-1i64; n];
    for i in 0..n {
        let (mut best, mut arg) = (0.0, -1i64);
        let lo = (i as f64 - 2.0 * period).round() as i64;
        let hi = (i as f64 - period / 2.0).round() as i64;
        for m in lo.max(0)..=hi {
            let v = score[m as usize] - tight * (((i as i64 - m) as f64) / period).ln().powi(2);
            if v > best || (arg < 0 && i > first + 3) {
                (best, arg) = (v, m);
            }
        }
        score[i] = env[i] + best;
        from[i] = arg;
    }
    let mut end = 0usize;
    for i in n.saturating_sub(period.round() as usize)..n {
        if score[i] >= score[end] || end == 0 {
            end = i;
        }
    }
    let mut beats = Vec::new();
    let mut i = end as i64;
    while i >= 0 {
        beats.push(i as usize);
        i = from[i as usize];
    }
    beats.reverse();
    beats
}

pub fn find(x: &[f32], hint: f64) -> Beats {
    let env = onset_envelope(x);
    let rate = BEAT_RATE as f64;
    if (env.len() as f64) < 4.0 * (rate / HOP as f64) {
        return Beats::default();
    }
    let (period, strength) = estimate_tempo(&env, hint);
    if period == 0.0 {
        return Beats::default();
    }
    let mut idx = track(&env, period, 100.0);
    let peak = |i: usize| env[i.saturating_sub(3)..=(i + 3).min(env.len() - 1)].iter().cloned().fold(0.0, f64::max);
    let first = idx.iter().position(|&i| peak(i) >= 0.5).unwrap_or(idx.len());
    idx.drain(..first);
    while idx.last().is_some_and(|&i| peak(i) < 0.5) {
        idx.pop();
    }
    let hits = if idx.is_empty() { 0.0 } else { idx.iter().filter(|&&i| peak(i) >= 1.0).count() as f64 / idx.len() as f64 };
    let mut loud = [0f64; 4];
    for (k, &i) in idx.iter().enumerate() {
        loud[k % 4] += peak(i) / ((idx.len() - k % 4) as f64 / 4.0).ceil();
    }
    let strong = (0..4).fold(0, |b, k| if loud[k] > loud[b] { k } else { b });
    let bpm = rate / HOP as f64 * 60.0 / period;
    Beats {
        bpm: (bpm * 10.0).round() / 10.0,
        beats: idx.iter().map(|&i| us((i as f64 * HOP as f64 + LAG) / rate)).collect(),
        strong,
        strength: (strength * 100.0).round() / 100.0,
        hits: (hits * 100.0).round() / 100.0,
        stable: idx.len() >= 8 && strength >= 0.3 && hits >= 0.6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drums(bpm: f64, off: f64, seconds: usize) -> Vec<f32> {
        let rate = BEAT_RATE as f64;
        let p = 60.0 / bpm;
        let mut seed: u32 = 7;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f64 / 2f64.powi(32) * 2.0 - 1.0
        };
        (0..seconds * BEAT_RATE as usize)
            .map(|i| {
                let t = i as f64 / rate;
                let k = ((t - off) % p + p) % p;
                let h = ((t - off - p / 2.0) % p + p) % p;
                let mut v = 0.0;
                if t >= off {
                    v += 0.9 * (2.0 * std::f64::consts::PI * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp();
                }
                if t >= off + p / 2.0 {
                    v += 0.25 * rnd() * (-h * 70.0).exp();
                }
                v as f32
            })
            .collect()
    }

    #[test]
    fn 合成鼓点_速度和拍点都对() {
        for (bpm, off) in [(120.0, 0.25), (97.0, 0.1), (140.0, 0.33)] {
            let r = find(&drums(bpm, off, 30), 0.0);
            assert!(r.stable, "{bpm} 应有稳定节拍");
            assert!((r.bpm - bpm).abs() < 1.0, "{bpm} 估成了 {}", r.bpm);
            let p = 60.0 / bpm;
            for t in r.beats.iter().map(|&t| crate::secs(t)) {
                let k = ((t - off) / p).round();
                assert!((t - (off + k * p)).abs() < 0.03, "拍点 {t} 偏了");
            }
        }
    }

    #[test]
    fn 噪声没有节拍() {
        let mut seed: u32 = 3;
        let noise: Vec<f32> = (0..BEAT_RATE as usize * 20)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((seed as f64 / 2f64.powi(32) * 2.0 - 1.0) * 0.1) as f32
            })
            .collect();
        assert!(!find(&noise, 0.0).stable);
        assert!(!find(&[0.0; 1000], 0.0).stable);
    }

    #[test]
    fn 每4拍一个重音_找得出是哪一拍_稀的只踩重拍() {
        let mut x = drums(120.0, 0.25, 30);
        for (i, v) in x.iter_mut().enumerate() {
            if ((i as f64 / BEAT_RATE as f64 - 0.25) / 0.5).floor() as i64 % 4 != 2 {
                *v *= 0.35;
            }
        }
        let r = find(&x, 0.0);
        let first = ((crate::secs(r.beats[0]) - 0.25) / 0.5).round() as usize;
        assert_eq!((first + r.strong) % 4, 2);
        let strong = r.marks(Density::Strong);
        assert!(strong.len() * 4 + 3 >= r.beats.len() && strong.len() * 4 <= r.beats.len() + 3);
        for t in strong.iter().map(|&t| crate::secs(t)) {
            assert_eq!(((t - 0.25) / 0.5).round() as i64 % 4, 2, "{t}");
        }
    }
}
