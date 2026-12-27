
use crate::{Error, Range};
use std::path::Path;

pub const RATE: usize = 16000;
const HOP: f64 = 0.01;
const N: usize = RATE / 100;

pub(crate) fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn volume(len: usize, at: impl Fn(usize) -> f64) -> Vec<f32> {
    (0..len / N)
        .map(|k| {
            let sum: f64 = (k * N..(k + 1) * N).map(|i| at(i).powi(2)).sum();
            (20.0 * ((sum / N as f64).sqrt() + 1e-6).log10()) as f32
        })
        .collect()
}

fn tenth(list: &[f32], q: f64, none: f32) -> f32 {
    let mut v = list.to_vec();
    v.sort_by(f32::total_cmp);
    v.get((v.len() as f64 * q).floor() as usize).copied().unwrap_or(none)
}

pub fn measure(x: &[f32]) -> Vec<i8> {
    let x2 = |i: usize| if i > 1 { (x[i] - 2.0 * x[i - 1] + x[i - 2]) as f64 } else { 0.0 };
    let bands = [volume(x.len(), |i| x[i] as f64), volume(x.len(), x2)];
    let mut out = vec![-60i8; bands[0].len()];
    for db in &bands {
        let real: Vec<f32> = db.iter().copied().filter(|d| *d > -100.0).collect();
        let floor = tenth(&real, 0.1, -60.0) as f64;
        let top = tenth(&real, 0.9, -20.0) as f64;
        let th = (floor + 10.0).min((floor + top) / 2.0);
        for (o, d) in out.iter_mut().zip(db) {
            let v = js_round(*d as f64 - th).clamp(-128.0, 60.0) as i8;
            *o = (*o).max(v);
        }
    }
    out
}

pub fn levels(x: &[f32]) -> Vec<i8> {
    volume(x.len(), |i| x[i] as f64).into_iter().map(|d| js_round((d as f64).max(-120.0)) as i8).collect()
}

#[derive(Debug, Clone)]
pub struct Voice {
    pub m: Vec<i8>,
}

impl Voice {
    pub fn new(m: Vec<i8>) -> Self {
        Voice { m }
    }
    pub fn seconds(&self) -> f64 {
        self.m.len() as f64 * HOP
    }
    pub fn on(&self, a: f64, b: f64) -> f64 {
        let from = (a / HOP).floor().max(0.0) as usize;
        let to = ((b / HOP).ceil().max(0.0) as usize).min(self.m.len());
        (from..to).filter(|&i| self.m[i] > 0).count() as f64 * HOP
    }
    pub fn quiet(&self, a: f64, b: f64, min: f64) -> Vec<Range> {
        let mut out = vec![];
        let to = ((b / HOP + 1e-6).floor().max(0.0) as usize).min(self.m.len());
        let mut i = (a / HOP - 1e-6).ceil().max(0.0) as usize;
        while i < to {
            if self.m[i] > 0 {
                i += 1;
                continue;
            }
            let s = i;
            while i < to && self.m[i] <= 0 {
                i += 1;
            }
            if (i - s) as f64 * HOP >= min - 1e-9 {
                out.push((s as f64 * HOP, i as f64 * HOP));
            }
            i += 1;
        }
        out
    }
}

pub fn read_wav(file: &Path) -> Result<Vec<f32>, Error> {
    let b = std::fs::read(file).map_err(|e| Error::Other(format!("读不了声音文件 {}：{e}", file.display())))?;
    let bad = || Error::Other(format!("声音文件不是 16000 赫兹单声道 16 位 wav：{}", file.display()));
    let u16at = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let u32at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    if b.get(0..4) != Some(b"RIFF") || b.get(8..12) != Some(b"WAVE") {
        return Err(bad());
    }
    let mut at = 12;
    let mut fmt_ok = false;
    loop {
        let id = b.get(at..at + 4).ok_or_else(bad)?;
        let size = u32at(at + 4).ok_or_else(bad)? as usize;
        if id == b"fmt " {
            fmt_ok = u16at(at + 8) == Some(1) && u16at(at + 10) == Some(1) && u32at(at + 12) == Some(RATE as u32) && u16at(at + 22) == Some(16);
        }
        if id == b"data" {
            if !fmt_ok {
                return Err(bad());
            }
            let data = &b[at + 8..(at + 8 + size).min(b.len())];
            return Ok(data.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).collect());
        }
        at += 8 + size + size % 2;
    }
}

pub fn write_wav(file: &Path, x: &[f32]) -> Result<(), Error> {
    let n = (x.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + x.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&(RATE as u32).to_le_bytes());
    b.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&n.to_le_bytes());
    for v in x {
        b.extend_from_slice(&(js_round(*v as f64 * 32768.0).clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(file, b).map_err(|e| Error::Other(format!("写不了 {}：{e}", file.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip_and_reject() {
        let dir = std::env::temp_dir().join(format!("yx-asr-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.wav");
        let x: Vec<f32> = (0..1600).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect();
        write_wav(&f, &x).unwrap();
        let y = read_wav(&f).unwrap();
        assert_eq!(y.len(), x.len());
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-4));
        std::fs::write(&f, b"bad").unwrap();
        assert!(read_wav(&f).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quiet_and_on() {
        let mut m = vec![-20i8; 600];
        m[100..200].fill(20);
        let v = Voice::new(m);
        assert!((v.on(0.0, 6.0) - 1.0).abs() < 1e-9);
        assert_eq!(v.quiet(0.0, 6.0, 0.06), vec![(0.0, 1.0), (2.0, 6.0)]);
    }
}
