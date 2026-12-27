
use std::f64::consts::PI;

pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

pub fn gain_to_db(g: f64) -> f64 {
    20.0 * g.max(1e-12).log10()
}

pub fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

pub fn to_mono(x: &[f32], channels: u16) -> Vec<f32> {
    let ch = channels as usize;
    if ch == 1 {
        return x.to_vec();
    }
    x.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect()
}

#[derive(Clone, Debug)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: Vec<[f64; 2]>,
}

impl Biquad {
    fn make(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64, channels: u16) -> Self {
        Biquad { b: [b0 / a0, b1 / a0, b2 / a0], a: [a1 / a0, a2 / a0], z: vec![[0.0; 2]; channels as usize] }
    }
    fn w(f: f64, rate: u32, q: f64) -> (f64, f64) {
        let w0 = 2.0 * PI * (f / rate as f64).min(0.49);
        (w0.cos(), w0.sin() / (2.0 * q))
    }
    pub fn highpass(f: f64, q: f64, rate: u32, channels: u16) -> Self {
        let (c, al) = Self::w(f, rate, q);
        Self::make((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al, channels)
    }
    pub fn lowpass(f: f64, q: f64, rate: u32, channels: u16) -> Self {
        let (c, al) = Self::w(f, rate, q);
        Self::make((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al, channels)
    }
    pub fn peaking(f: f64, q: f64, db: f64, rate: u32, channels: u16) -> Self {
        let (c, al) = Self::w(f, rate, q);
        let a = 10f64.powf(db / 40.0);
        Self::make(1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a, channels)
    }
    pub fn lowshelf(f: f64, db: f64, rate: u32, channels: u16) -> Self {
        let (c, al) = Self::w(f, rate, std::f64::consts::FRAC_1_SQRT_2);
        let a = 10f64.powf(db / 40.0);
        let s = 2.0 * a.sqrt() * al;
        Self::make(
            a * ((a + 1.0) - (a - 1.0) * c + s),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - s),
            (a + 1.0) + (a - 1.0) * c + s,
            -2.0 * ((a - 1.0) + (a + 1.0) * c),
            (a + 1.0) + (a - 1.0) * c - s,
            channels,
        )
    }
    pub fn run(&mut self, x: &mut [f32]) {
        let ch = self.z.len();
        for (i, v) in x.iter_mut().enumerate() {
            let z = &mut self.z[i % ch];
            let inp = *v as f64;
            let out = self.b[0] * inp + z[0];
            z[0] = self.b[1] * inp - self.a[0] * out + z[1];
            z[1] = self.b[2] * inp - self.a[1] * out;
            *v = out as f32;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compress(x: &mut [f32], channels: u16, rate: u32, thr_db: f64, ratio: f64, attack_ms: f64, release_ms: f64, makeup: f64) {
    let ch = channels as usize;
    let thr = db_to_gain(thr_db).powi(2);
    let coef = |ms: f64| (4000.0 / (ms * rate as f64)).min(1.0);
    let (att, rel) = (coef(attack_ms), coef(release_ms));
    let mut env = 0f64;
    for fr in x.chunks_mut(ch) {
        let p = fr.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / ch as f64;
        env += (p - env) * if p > env { att } else { rel };
        let g = if env > thr { (thr / env).powf((1.0 - 1.0 / ratio) / 2.0) } else { 1.0 } * makeup;
        fr.iter_mut().for_each(|v| *v *= g as f32);
    }
}

pub fn sinc_at(x: &[f32], channels: usize, ch: usize, pos: f64, cutoff: f64) -> f32 {
    const HALF: i64 = 16;
    let frames = (x.len() / channels) as i64;
    let i0 = pos.floor() as i64;
    let mut acc = 0.0;
    for k in (i0 - HALF + 1)..=(i0 + HALF) {
        if k < 0 || k >= frames {
            continue;
        }
        let d = pos - k as f64;
        let w = 0.5 + 0.5 * (PI * d / HALF as f64).cos();
        let s = if d.abs() < 1e-9 { 1.0 } else { (PI * d * cutoff).sin() / (PI * d) };
        acc += x[k as usize * channels + ch] as f64 * s * w;
    }
    acc as f32
}

fn phases() -> [[f32; 32]; 3] {
    let mut h = [[0f32; 32]; 3];
    for (q, row) in h.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            let d = (q + 1) as f64 / 4.0 - (j as f64 - 15.0);
            let w = 0.5 + 0.5 * (PI * d / 16.0).cos();
            *v = ((PI * d).sin() / (PI * d) * w) as f32;
        }
    }
    h
}

pub fn true_peaks(x: &[f32], channels: u16) -> Vec<f32> {
    let ch = channels as usize;
    let frames = x.len() / ch;
    let h = phases();
    let mut peak = vec![0f32; frames];
    let mut buf = [0f32; 32];
    for c in 0..ch {
        for (f, p) in peak.iter_mut().enumerate() {
            let mut m = x[f * ch + c].abs();
            if f >= 15 && f + 17 <= frames {
                for (j, b) in buf.iter_mut().enumerate() {
                    *b = x[(f + j - 15) * ch + c];
                }
            } else {
                for (j, b) in buf.iter_mut().enumerate() {
                    let k = f as i64 + j as i64 - 15;
                    *b = if k >= 0 && (k as usize) < frames { x[k as usize * ch + c] } else { 0.0 };
                }
            }
            for row in &h {
                m = m.max(row.iter().zip(&buf).map(|(a, b)| a * b).sum::<f32>().abs());
            }
            *p = p.max(m);
        }
    }
    peak
}

pub fn limit(x: &mut [f32], channels: u16, rate: u32, ceiling_db: f64) -> f64 {
    let peaks = true_peaks(x, channels);
    limit_with(x, channels, rate, ceiling_db, &peaks, 1.0)
}

pub fn limit_with(x: &mut [f32], channels: u16, rate: u32, ceiling_db: f64, peaks: &[f32], scale: f32) -> f64 {
    let ch = channels as usize;
    let ceil = db_to_gain(ceiling_db) as f32;
    let need: Vec<f32> = peaks.iter().map(|&p| if p * scale > ceil { ceil / (p * scale) } else { 1.0 }).collect();
    let worst = need.iter().cloned().fold(1.0f32, f32::min);
    if worst >= 1.0 {
        return 0.0;
    }
    let n = need.len();
    let l = (rate as usize / 500).max(1);
    let mut minw = vec![1f32; n];
    let mut dq: std::collections::VecDeque<usize> = Default::default();
    for j in 0..n + l {
        if j < n {
            while dq.back().is_some_and(|&b| need[b] >= need[j]) {
                dq.pop_back();
            }
            dq.push_back(j);
        }
        if j >= l {
            let i = j - l;
            while dq.front().is_some_and(|&f| f + l < i) {
                dq.pop_front();
            }
            minw[i] = need[*dq.front().unwrap()];
        }
    }
    let rel = (-1.0 / (0.08 * rate as f64)).exp() as f32;
    let mut g = 1f32;
    for v in minw.iter_mut() {
        g = (*v).min(1.0 - (1.0 - g) * rel);
        *v = g;
    }
    let mut sum = 0f64;
    let mut smooth = vec![0f32; n];
    for j in 0..n + l {
        if j < n {
            sum += minw[j] as f64;
        }
        if j > 2 * l {
            sum -= minw[j - 2 * l - 1] as f64;
        }
        if j >= l {
            let i = j - l;
            let lo = i.saturating_sub(l);
            let hi = (i + l).min(n - 1);
            *smooth.get_mut(i).unwrap() = (sum / (hi - lo + 1) as f64) as f32;
        }
    }
    for (f, g) in smooth.iter().enumerate() {
        for v in &mut x[f * ch..f * ch + ch] {
            *v *= g;
        }
    }
    -gain_to_db(worst as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 限幅后峰值压住() {
        let rate = 48_000;
        let mut x: Vec<f32> = (0..rate).map(|i| ((i as f32) * 0.11).sin() * if (20_000..20_100).contains(&i) { 3.0 } else { 0.5 }).collect();
        let before = x.clone();
        let db = limit(&mut x, 1, rate, -1.0);
        assert!(db > 9.0, "{db}");
        let peak = true_peaks(&x, 1).into_iter().fold(0f32, f32::max);
        assert!(gain_to_db(peak as f64) <= -0.98, "{}", gain_to_db(peak as f64));
        assert_eq!(x[5000], before[5000]);
        let p = true_peaks(&before, 1);
        let slow = (0..4).map(|q| sinc_at(&before, 1, 0, 30_000.0 + q as f64 / 4.0, 1.0).abs()).fold(0f32, f32::max);
        assert!((p[30_000] - slow).abs() < 1e-4);
    }

    #[test]
    fn 滤波器方向对() {
        let tone = |f: f64| -> Vec<f32> { (0..48_000).map(|i| (2.0 * PI * f * i as f64 / 48_000.0).sin() as f32).collect() };
        let mut lo = tone(100.0);
        Biquad::highpass(1000.0, 0.707, 48_000, 1).run(&mut lo);
        assert!(rms(&lo[24_000..]) < 0.02);
        let mut hi = tone(5000.0);
        Biquad::highpass(1000.0, 0.707, 48_000, 1).run(&mut hi);
        assert!((rms(&hi[24_000..]) - 0.707).abs() < 0.02);
        let mut pk = tone(3000.0);
        Biquad::peaking(3000.0, 1.0, 6.0, 48_000, 1).run(&mut pk);
        assert!((gain_to_db(rms(&pk[24_000..]) / std::f64::consts::FRAC_1_SQRT_2) - 6.0).abs() < 0.1);
    }
}
