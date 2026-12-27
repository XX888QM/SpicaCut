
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
