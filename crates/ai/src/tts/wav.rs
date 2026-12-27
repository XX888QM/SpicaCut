
pub const RATE: u32 = 24_000;

pub fn decode(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |i: usize| bytes.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |i: usize| bytes.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size = u32_at(i + 4)? as usize;
        let body = i + 8;
        let end = body.saturating_add(size).min(bytes.len());
        match id {
            b"fmt " => {
                let mut tag = u16_at(body)?;
                if tag == 0xFFFE && size >= 26 {
                    tag = u16_at(body + 24)?;
                }
                fmt = Some((tag, u16_at(body + 2)?, u32_at(body + 4)?, u16_at(body + 14)?));
            }
            b"data" => data = Some(&bytes[body..end]),
            _ => {}
        }
        i = body.saturating_add(size + (size & 1));
    }
    let (format, channels, rate, bits) = fmt?;
    let data = data?;
    let ch = channels.max(1) as usize;
    let width = (bits as usize).div_ceil(8);
    if width == 0 || rate < 8_000 {
        return None;
    }
    let float = format == 3;
    let sample = |b: &[u8]| -> f32 {
        match (width, float) {
            (2, _) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
            (3, _) => ((i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32) / 8_388_608.0,
            (4, true) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            (4, false) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
            (1, _) => (b[0] as f32 - 128.0) / 128.0,
            _ => 0.0,
        }
    };
    if !(format == 1 || format == 3) || width > 4 {
        return None;
    }
    let frame = width * ch;
    let mono: Vec<f32> = data.chunks_exact(frame).map(|f| f.chunks_exact(width).map(sample).sum::<f32>() / ch as f32).collect();
    Some(resample(&mono, rate))
}

fn resample(x: &[f32], from: u32) -> Vec<f32> {
    if from == RATE || x.is_empty() {
        return x.to_vec();
    }
    let n = (x.len() as u64 * RATE as u64 / from as u64) as usize;
    let step = from as f64 / RATE as f64;
    (0..n)
        .map(|i| {
            let p = i as f64 * step;
            let k = p as usize;
            let t = (p - k as f64) as f32;
            let a = x[k.min(x.len() - 1)];
            let b = x[(k + 1).min(x.len() - 1)];
            a + (b - a) * t
        })
        .collect()
}

pub fn tidy(x: &[f32]) -> Option<Vec<f32>> {
    let win = (RATE as f32 * 0.01).round() as usize;
    let n = x.len() / win;
    let level: Vec<f32> = (0..n).map(|i| (x[i * win..(i + 1) * win].iter().map(|v| v * v).sum::<f32>() / win as f32).sqrt()).collect();
    let top = level.iter().cloned().fold(0.0, f32::max);
    if top <= 0.003 {
        return None;
    }
    let on: Vec<usize> = (0..n).filter(|&i| level[i] > top * 0.02).collect();
    let (first, last) = (*on.first()?, *on.last()?);
    let y = &x[first.saturating_sub(4) * win..(last + 11).min(n) * win];
    let voiced: Vec<f32> = level.iter().cloned().filter(|&v| v > top * 0.12).collect();
    let rms = (voiced.iter().map(|v| v * v).sum::<f32>() / voiced.len() as f32).sqrt();
    let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let gain = (0.17 / rms).min(1.6 / peak);
    Some(
        y.iter()
            .map(|&v| {
                let a = (v * gain).abs();
                v.signum() * if a < 0.55 { a } else { 0.55 + 0.3 * ((a - 0.55) / 0.3).tanh() }
            })
            .collect(),
    )
}

pub fn encode(x: &[f32]) -> Vec<u8> {
    let len = (x.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + x.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&len.to_le_bytes());
    for v in x {
        b.extend_from_slice(&((v * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(secs: f32, amp: f32) -> Vec<f32> {
        (0..(RATE as f32 * secs) as usize).map(|i| amp * (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin()).collect()
    }

    #[test]
    fn 写了能读回来() {
        let x = tone(0.1, 0.5);
        let y = decode(&encode(&x)).unwrap();
        assert_eq!(y.len(), x.len());
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-3));
        assert!(decode(b"not a wav").is_none());
    }

    #[test]
    fn 立体声_48k_换成单声道_24k() {
        let mut b = encode(&[0.0; 4]);
        b[22] = 2;
        b[24..28].copy_from_slice(&48_000u32.to_le_bytes());
        b[32] = 4;
        assert_eq!(decode(&b).unwrap().len(), 1);
    }

    #[test]
    fn 整理_去静音_一样响() {
        let mut x = vec![0.0; RATE as usize];
        x.extend(tone(1.0, 0.05));
        x.extend(vec![0.0; RATE as usize]);
        let y = tidy(&x).unwrap();
        assert!(y.len() < (RATE as f32 * 1.2) as usize, "掐掉了前后的静音");
        let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.2, "小声的拉响了");
        assert!(tidy(&vec![0.0; RATE as usize]).is_none());
    }
}
