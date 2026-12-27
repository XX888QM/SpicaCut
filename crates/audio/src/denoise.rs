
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
