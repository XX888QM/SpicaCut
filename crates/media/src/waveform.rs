use crate::audio::{AudioOpts, AudioStream};
use crate::cache::{cache_path, file_key, part_path};
use crate::{MediaError, Result, Tools};
use std::path::Path;

const RATE: u32 = 16000;
const PER: usize = 80;
const MAGIC: &[u8; 6] = b"YXPK1\n";

#[derive(Debug, Clone, PartialEq)]
pub struct Peaks {
    pub base_rate: f64,
    pub levels: Vec<Vec<[i16; 2]>>,
}

impl Peaks {
    pub fn level_for(&self, px_per_sec: f64) -> (&[[i16; 2]], f64) {
        let mut pick = 0;
        for k in 1..self.levels.len() {
            if self.base_rate / f64::from(1u32 << k) >= px_per_sec {
                pick = k;
            }
        }
        (&self.levels[pick], self.base_rate / f64::from(1u32 << pick))
    }

    fn build(base: Vec<[i16; 2]>) -> Peaks {
        let mut levels = vec![base];
        while levels.last().unwrap().len() > 256 {
            let next = levels.last().unwrap().chunks(2).map(|c| c.iter().fold([i16::MAX, i16::MIN], |a, p| [a[0].min(p[0]), a[1].max(p[1])])).collect();
            levels.push(next);
        }
        Peaks { base_rate: f64::from(RATE) / PER as f64, levels }
    }

    fn encode(&self) -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        b.extend(self.base_rate.to_le_bytes());
        b.extend((self.levels[0].len() as u64).to_le_bytes());
        for p in &self.levels[0] {
            b.extend(p[0].to_le_bytes());
            b.extend(p[1].to_le_bytes());
        }
        b
    }

    fn decode(b: &[u8]) -> Option<Peaks> {
        let rest = b.strip_prefix(MAGIC)?;
        let n = u64::from_le_bytes(rest.get(8..16)?.try_into().ok()?) as usize;
        let body = rest.get(16..)?;
        if body.len() != n * 4 {
            return None;
        }
        let base = body.chunks_exact(4).map(|c| [i16::from_le_bytes([c[0], c[1]]), i16::from_le_bytes([c[2], c[3]])]).collect();
        Some(Peaks::build(base))
    }
}

pub fn waveform(tools: &Tools, path: &Path, cache_dir: &Path) -> Result<Peaks> {
    let dst = cache_path(cache_dir, "wave", &format!("{}.peaks", file_key(path)?))?;
    if let Some(p) = std::fs::read(&dst).ok().and_then(|b| Peaks::decode(&b)) {
        return Ok(p);
    }
    let mut s = AudioStream::open(tools, path, &AudioOpts::new(RATE, 1))?;
    let mut buf = vec![0f32; PER * 1024];
    let mut base = Vec::new();
    let mut cur = [i16::MAX, i16::MIN];
    let mut count = 0;
    loop {
        let n = s.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &x in &buf[..n] {
            let v = (x.clamp(-1.0, 1.0) * 32767.0) as i16;
            cur = [cur[0].min(v), cur[1].max(v)];
            count += 1;
            if count == PER {
                base.push(cur);
                (cur, count) = ([i16::MAX, i16::MIN], 0);
            }
        }
    }
    if count > 0 {
        base.push(cur);
    }
    if base.is_empty() {
        return Err(MediaError::Ffmpeg(format!("没有解出声音: {}", path.display())));
    }
    let peaks = Peaks::build(base);
    let part = part_path(&dst);
    std::fs::write(&part, peaks.encode())?;
    std::fs::rename(&part, &dst)?;
    Ok(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_halve_and_roundtrip() {
        let base: Vec<[i16; 2]> = (0..1000).map(|i| [-(i as i16), i as i16]).collect();
        let p = Peaks::build(base);
        assert_eq!(p.levels.iter().map(Vec::len).collect::<Vec<_>>(), vec![1000, 500, 250]);
        assert_eq!(p.levels[1][0], [-1, 1]);
        assert_eq!(p.levels[2][249], [-999, 999]);
        assert_eq!(Peaks::decode(&p.encode()).unwrap(), p);
        assert!(Peaks::decode(b"junk").is_none());
        assert_eq!(p.level_for(60.0).1, 100.0);
        assert_eq!(p.level_for(1000.0).1, 200.0);
        assert_eq!(p.level_for(1.0).1, 50.0);
    }
}
