
use crate::dsp::{sinc_at, to_mono};
use crate::{Reporter, Result};

pub fn out_len(frames: usize, speed: f64) -> usize {
    (frames as f64 / speed).round() as usize
}

pub fn stretch(x: &[f32], channels: u16, rate: u32, speed: f64, r: &Reporter) -> Result<Vec<f32>> {
    if !(speed > 0.0 && speed.is_finite()) {
        return Err(crate::Error::invalid(format!("倍速要大于 0，现在是 {speed}")));
    }
    let n = out_len(x.len() / channels as usize, speed);
    if (speed - 1.0).abs() < 1e-12 {
        return Ok(x.to_vec());
    }
    wsola(x, channels, rate, n, |t| t * speed, r)
}

pub fn stretch_map(x: &[f32], channels: u16, rate: u32, out_frames: usize, map: impl Fn(f64) -> f64, r: &Reporter) -> Result<Vec<f32>> {
    wsola(x, channels, rate, out_frames, map, r)
}

pub fn pitch_shift(x: &[f32], channels: u16, rate: u32, factor: f64) -> Vec<f32> {
    let ch = channels as usize;
    let frames = x.len() / ch;
    let long = wsola(x, channels, rate, out_len(frames, 1.0 / factor), |t| t / factor, &Reporter::silent()).expect("不会取消");
    let cutoff = (1.0 / factor).min(1.0) * 0.97;
    let mut out = vec![0f32; frames * ch];
    for f in 0..frames {
        for c in 0..ch {
            out[f * ch + c] = sinc_at(&long, ch, c, f as f64 * factor, cutoff);
        }
    }
    out
}

fn wsola(x: &[f32], channels: u16, rate: u32, n: usize, map: impl Fn(f64) -> f64, r: &Reporter) -> Result<Vec<f32>> {
    let ch = channels as usize;
    let frames = (x.len() / ch) as i64;
    let hop = (rate as usize / 50).max(16);
    let win = 2 * hop;
    let tol = (rate as i64 / 100).max(4);
    let w: Vec<f32> = (0..win).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / win as f64).cos()) as f32).collect();
    const D: usize = 4;
    let mono = to_mono(x, channels);
    let coarse: Vec<f32> = mono.chunks(D).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let at = |v: &[f32], i: i64| if i >= 0 && (i as usize) < v.len() { v[i as usize] } else { 0.0 };
    let corr = |v: &[f32], a: i64, b: i64, len: usize, step: usize| -> f32 { (0..len).step_by(step).map(|k| at(v, a + k as i64) * at(v, b + k as i64)).sum() };

    let mut out = vec![0f32; n * ch];
    let mut wsum = vec![0f32; n];
    let mut prev: Option<i64> = None;
    let mut k: i64 = -1;
    let total = (n / hop) as u64 + 2;
    while k * (hop as i64) < n as i64 {
        if k % 500 == 0 {
            r.check()?;
            r.report("变速", (k + 1) as u64, total, "");
        }
        let o = k * hop as i64;
        let nominal = (map((o + hop as i64) as f64) - hop as f64).round() as i64;
        let pos = match prev {
            None => nominal,
            Some(p) => {
                let natural = p + hop as i64;
                let (mut best, mut arg) = (f32::NEG_INFINITY, 0i64);
                let mut d = -tol;
                while d <= tol {
                    let c = corr(&coarse, (nominal + d) / D as i64, natural / D as i64, win / D, 2);
                    if c > best {
                        (best, arg) = (c, d);
                    }
                    d += D as i64;
                }
                let (mut best2, mut arg2) = (f32::NEG_INFINITY, arg);
                for d in (arg - D as i64)..=(arg + D as i64) {
                    let c = corr(&mono, nominal + d, natural, win, 1);
                    if c > best2 {
                        (best2, arg2) = (c, d);
                    }
                }
                nominal + arg2.clamp(-tol, tol)
            }
        };
        for (i, &wi) in w.iter().enumerate() {
            let (oi, si) = (o + i as i64, pos + i as i64);
            if oi < 0 || oi >= n as i64 {
                continue;
            }
            wsum[oi as usize] += wi;
            if si >= 0 && si < frames {
                for c in 0..ch {
                    out[oi as usize * ch + c] += x[si as usize * ch + c] * wi;
                }
            }
        }
        prev = Some(pos);
        k += 1;
    }
    for (f, s) in wsum.iter().enumerate() {
        if *s > 1e-3 {
            for v in &mut out[f * ch..f * ch + ch] {
                *v /= s;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::rms;

    fn tone(f: f64, secs: f64, rate: u32) -> Vec<f32> {
        (0..(secs * rate as f64) as usize).map(|i| (2.0 * std::f64::consts::PI * f * i as f64 / rate as f64).sin() as f32 * 0.5).collect()
    }

    fn freq(x: &[f32], rate: u32) -> f64 {
        let z = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        z as f64 * rate as f64 / x.len() as f64
    }

    #[test]
    fn 匀速变速_长度精确_音调不变() {
        let rate = 48_000;
        let x = tone(440.0, 3.0, rate);
        for speed in [0.5, 0.8, 1.25, 1.5, 2.0, 3.0] {
            let y = stretch(&x, 1, rate, speed, &Reporter::silent()).unwrap();
            assert_eq!(y.len(), (x.len() as f64 / speed).round() as usize, "{speed}");
            let mid = &y[y.len() / 4..y.len() * 3 / 4];
            assert!((freq(mid, rate) - 440.0).abs() < 3.0, "{speed}: {}", freq(mid, rate));
            assert!((rms(mid) - 0.3536).abs() < 0.03, "{speed}: 音量 {}", rms(mid));
        }
        let st: Vec<f32> = x.iter().flat_map(|&v| [v, -v]).collect();
        let y = stretch(&st, 2, rate, 1.3, &Reporter::silent()).unwrap();
        assert!(stretch(&st, 2, rate, 0.0, &Reporter::silent()).is_err());
        assert_eq!(y.len(), out_len(x.len(), 1.3) * 2);
        assert!(y.chunks(2).all(|f| (f[0] + f[1]).abs() < 1e-5));
    }

    #[test]
    fn 曲线变速不漂_标记落在该在的地方() {
        let rate = 48_000;
        let mut x = vec![0f32; rate as usize * 10];
        for s in 0..10 {
            for i in 0..960 {
                x[s * rate as usize + 2000 + i] = (i as f32 * 0.2).sin() * 0.9;
            }
        }
        let expect = |t: f64| 10.0 * (1.0 + 0.1 * t).ln();
        let n = (expect(10.0) * rate as f64).round() as usize;
        let sr = rate as f64;
        let y = stretch_map(&x, 1, rate, n, |o| 10.0 * ((o / sr / 10.0).exp() - 1.0) * sr, &Reporter::silent()).unwrap();
        assert_eq!(y.len(), n);
        for s in 0..10 {
            let want = (expect(s as f64 + 2480.0 / rate as f64) * rate as f64) as i64;
            let around = &y[(want - 480).max(0) as usize..(want + 480) as usize];
            let peak = around.iter().cloned().fold(0f32, f32::max);
            assert!(peak > 0.5, "第 {s} 个咔不见了（{peak}）");
        }
        let r = Reporter::silent();
        r.cancel();
        assert!(stretch_map(&x, 1, rate, n, |o| o, &r).is_err());
    }

    #[test]
    fn 变调长度不变() {
        let rate = 48_000;
        let x = tone(300.0, 2.0, rate);
        for f in [0.58, 0.78, 1.22, 1.8] {
            let y = pitch_shift(&x, 1, rate, f);
            assert_eq!(y.len(), x.len());
            let mid = &y[y.len() / 4..y.len() * 3 / 4];
            assert!((freq(mid, rate) / 300.0 - f).abs() < 0.03, "{f}: {}", freq(mid, rate));
        }
    }
}
