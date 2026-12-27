
use crate::dsp::{compress, db_to_gain, limit, rms, Biquad};
use crate::{denoise, loudness, Reporter, Result};
use std::f64::consts::FRAC_1_SQRT_2;

pub const CEILING_DB: f64 = -1.0;

pub fn enhance(x: &[f32], channels: u16, rate: u32, amount: f64, r: &Reporter) -> Result<Vec<f32>> {
    let a = amount.clamp(0.0, 1.0);
    if a == 0.0 || a.is_nan() || x.is_empty() {
        return Ok(x.to_vec());
    }
    let before = loudness::measure(x, channels, rate).integrated;
    let mut y = x.to_vec();
    Biquad::highpass(90.0, FRAC_1_SQRT_2, rate, channels).run(&mut y);
    r.check()?;
    if rate == crate::RATE {
        y = denoise::denoise(&y, channels, 20.0 / denoise::MAX_REDUCTION_DB * a, r)?;
    }
    Biquad::peaking(250.0, 1.0, -2.0 * a, rate, channels).run(&mut y);
    Biquad::peaking(3500.0, 1.2, 3.0 * a, rate, channels).run(&mut y);
    r.check()?;
    compress(&mut y, channels, rate, -24.0, 1.0 + 2.0 * a, 8.0, 120.0, db_to_gain(5.0 * a));
    deess(&mut y, channels, rate, a);
    let target = if before.is_finite() && before > -70.0 { Some(before) } else { None };
    if target.and_then(|t| loudness::normalize(&mut y, channels, rate, t, CEILING_DB)).is_none() {
        let g = (rms(x) / rms(&y).max(1e-9)).clamp(0.25, 4.0) as f32;
        y.iter_mut().for_each(|v| *v *= g);
        limit(&mut y, channels, rate, CEILING_DB);
    }
    Ok(y)
}

fn deess(x: &mut [f32], channels: u16, rate: u32, a: f64) {
    const SHARE: f64 = 0.2;
    let ch = channels as usize;
    let mut hi = x.to_vec();
    for _ in 0..2 {
        Biquad::highpass(5000.0, FRAC_1_SQRT_2, rate, channels).run(&mut hi);
        hi.reverse();
    }
    let coef = |ms: f64| 1.0 - (-1000.0 / (ms * rate as f64)).exp();
    let (att, rel) = (coef(1.0), coef(60.0));
    let (g_att, g_rel) = (coef(0.5), coef(40.0));
    let floor = db_to_gain(-60.0).powi(2);
    let deepest = db_to_gain(-12.0 * a);
    let (mut es, mut ef, mut g) = (0f64, 0f64, 1f64);
    for (fx, fh) in x.chunks_mut(ch).zip(hi.chunks(ch)) {
        let ps = fh.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / ch as f64;
        let pf = fx.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / ch as f64;
        es += (ps - es) * if ps > es { att } else { rel };
        ef += (pf - ef) * if pf > ef { att } else { rel };
        let want = if es > floor && es > SHARE * ef { (SHARE * ef / es).sqrt().powf(a).max(deepest) } else { 1.0 };
        g += (want - g) * if want < g { g_att } else { g_rel };
        let cut = (1.0 - g) as f32;
        for (v, h) in fx.iter_mut().zip(fh) {
            *v -= cut * h;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 力度0原样_没声音不炸() {
        let r = Reporter::silent();
        let x: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        assert_eq!(enhance(&x, 1, 48_000, 0.0, &r).unwrap(), x);
        let quiet = vec![0f32; 9600];
        let y = enhance(&quiet, 2, 48_000, 1.0, &r).unwrap();
        assert_eq!(y.len(), quiet.len());
        assert!(y.iter().all(|v| v.is_finite() && v.abs() < 1e-6));
    }
}
