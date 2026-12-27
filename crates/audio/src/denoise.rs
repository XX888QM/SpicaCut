
use crate::{Reporter, Result};
use nnnoiseless::DenoiseState;

pub const MAX_REDUCTION_DB: f64 = 30.0;

pub fn denoise(x: &[f32], channels: u16, strength: f64, r: &Reporter) -> Result<Vec<f32>> {
    let s = strength.clamp(0.0, 1.0);
    if s == 0.0 || s.is_nan() {
        return Ok(x.to_vec());
    }
    let dry = 10f64.powf(-MAX_REDUCTION_DB * s / 20.0) as f32;
    let ch = channels as usize;
    let frames = x.len() / ch;
    const F: usize = DenoiseState::FRAME_SIZE;
    let mut out = vec![0f32; x.len()];
    let mut inp = [0f32; F];
    let mut res = [0f32; F];
    for c in 0..ch {
        let mut st = DenoiseState::new();
        let total = frames.div_ceil(F) as u64 + 1;
        for k in 0..=frames.div_ceil(F) {
            if k % 1000 == 0 {
                r.check()?;
                r.report("降噪", c as u64 * total + k as u64, total * ch as u64, "");
            }
            for (i, v) in inp.iter_mut().enumerate() {
                let f = k * F + i;
                *v = if f < frames { x[f * ch + c] * 32768.0 } else { 0.0 };
            }
            st.process_frame(&mut res, &inp);
            if k == 0 {
                continue;
            }
            for (i, &w) in res.iter().enumerate() {
                let f = (k - 1) * F + i;
                if f < frames {
                    let d = x[f * ch + c];
                    out[f * ch + c] = w / 32768.0 * (1.0 - dry) + d * dry;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::{gain_to_db, rms};

    fn noise(n: usize, amp: f32) -> Vec<f32> {
        let mut seed: u32 = 11;
        let mut b = [0f32; 3];
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let w = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                b[0] = 0.99765 * b[0] + w * 0.0990460;
                b[1] = 0.96300 * b[1] + w * 0.2965164;
                b[2] = 0.57000 * b[2] + w * 1.0526913;
                (b[0] + b[1] + b[2] + w * 0.1848) * amp
            })
            .collect()
    }

    #[test]
    fn 噪声压下去但不压成真空_长度对齐不变() {
        let x = noise(48_000 * 3, 0.02);
        let r = Reporter::silent();
        let y = denoise(&x, 1, 1.0, &r).unwrap();
        assert_eq!(y.len(), x.len());
        let drop = gain_to_db(rms(&x[48_000..]) / rms(&y[48_000..]));
        assert!(drop > 3.0 && drop <= MAX_REDUCTION_DB + 0.5, "压了 {drop} dB");
        let half = denoise(&x, 1, 0.5, &r).unwrap();
        let drop_half = gain_to_db(rms(&x[48_000..]) / rms(&half[48_000..]));
        assert!(drop_half < drop && drop_half <= 15.5, "半力度压了 {drop_half} dB");
        assert_eq!(denoise(&x, 1, 0.0, &r).unwrap(), x);
    }
}
