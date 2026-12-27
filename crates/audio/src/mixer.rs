
use crate::envelope::{fade_gain, segment, Key};
use crate::{Reporter, Result, Us};
use std::sync::Arc;

pub trait Source: Send {
    fn channels(&self) -> u16;
    fn read(&mut self, frame: usize, out: &mut [f32]);
}

#[derive(Clone)]
pub struct Pcm {
    pub data: Arc<[f32]>,
    pub channels: u16,
}

impl Source for Pcm {
    fn channels(&self) -> u16 {
        self.channels
    }
    fn read(&mut self, frame: usize, out: &mut [f32]) {
        let start = (frame * self.channels as usize).min(self.data.len());
        let n = out.len().min(self.data.len() - start);
        out[..n].copy_from_slice(&self.data[start..start + n]);
        out[n..].fill(0.0);
    }
}

pub struct Clip {
    pub source: Box<dyn Source>,
    pub at: i64,
    pub from: usize,
    pub len: usize,
    pub gain: f32,
    pub keys: Vec<Key>,
    pub fade_in: Us,
    pub fade_out: Us,
    pub pan: f32,
    pub muted: bool,
}

impl Clip {
    pub fn new(source: Box<dyn Source>, at: i64, from: usize, len: usize) -> Self {
        Clip { source, at, from, len, gain: 1.0, keys: Vec::new(), fade_in: 0, fade_out: 0, pan: 0.0, muted: false }
    }
}

pub struct Mixer {
    pub clips: Vec<Clip>,
    pub master: f32,
    scratch: Vec<f32>,
}

impl Default for Mixer {
    fn default() -> Self {
        Mixer { clips: Vec::new(), master: 1.0, scratch: Vec::new() }
    }
}

impl Mixer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn end(&self) -> i64 {
        self.clips.iter().map(|c| c.at + c.len as i64).max().unwrap_or(0)
    }

    pub fn render(&mut self, start: i64, out: &mut [f32]) {
        out.fill(0.0);
        let frames = (out.len() / 2) as i64;
        let us_per = 1e6 / crate::RATE as f64;
        for clip in self.clips.iter_mut().filter(|c| !c.muted && c.gain != 0.0) {
            let a = start.max(clip.at);
            let b = (start + frames).min(clip.at + clip.len as i64);
            if a >= b {
                continue;
            }
            let n = (b - a) as usize;
            let ch = clip.source.channels() as usize;
            self.scratch.resize(n * ch, 0.0);
            clip.source.read(clip.from + (a - clip.at) as usize, &mut self.scratch);
            let (pl, pr) = ((1.0 - clip.pan).min(1.0), (1.0 + clip.pan).min(1.0));
            let length = clip.len as f64 * us_per;
            let base = clip.gain * self.master;
            let o = &mut out[(a - start) as usize * 2..];
            let mut seg = 0usize;
            for i in 0..n {
                let local = (a - clip.at + i as i64) as f64 * us_per;
                let mut g = base * fade_gain(local, length, clip.fade_in, clip.fade_out);
                if !clip.keys.is_empty() {
                    while seg < clip.keys.len() && clip.keys[seg].t as f64 <= local {
                        seg += 1;
                    }
                    g *= match seg {
                        0 => clip.keys[0].gain,
                        s if s == clip.keys.len() => clip.keys[s - 1].gain,
                        s => segment(&clip.keys[s - 1], &clip.keys[s], local),
                    };
                }
                let (l, r) = if ch == 1 { (self.scratch[i], self.scratch[i]) } else { (self.scratch[2 * i], self.scratch[2 * i + 1]) };
                o[2 * i] += l * g * pl;
                o[2 * i + 1] += r * g * pr;
            }
        }
    }

    pub fn render_all(&mut self, block: usize, r: &Reporter) -> Result<Vec<f32>> {
        let end = self.end().max(0) as usize;
        let mut all = vec![0.0; end * 2];
        let total = end.div_ceil(block.max(1)) as u64;
        for (k, chunk) in all.chunks_mut(block.max(1) * 2).enumerate() {
            r.check()?;
            self.render((k * block) as i64, chunk);
            r.report("混音", k as u64 + 1, total, "");
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::level_f;

    fn dc(v: f32, frames: usize, ch: u16) -> Box<dyn Source> {
        Box::new(Pcm { data: vec![v; frames * ch as usize].into(), channels: ch })
    }

    #[test]
    fn 按块出和整段出一模一样_精确到样本() {
        let mut m = Mixer::new();
        let mut c = Clip::new(dc(0.5, 96_000, 1), 1000, 100, 48_000);
        c.keys = vec![Key::new(200_000, 1.0), Key::new(600_000, 0.1)];
        c.fade_in = 100_000;
        c.fade_out = 300_000;
        c.pan = 0.5;
        m.clips.push(c);
        m.clips.push(Clip::new(dc(0.25, 10_000, 2), 3, 0, 10_000));
        let r = Reporter::silent();
        let whole = m.render_all(1 << 20, &r).unwrap();
        let blocks = m.render_all(37, &r).unwrap();
        assert_eq!(whole, blocks);
        assert_eq!(whole[2 * 2], 0.0);
        assert_eq!(whole[3 * 2], 0.25);
        assert_eq!(whole[999 * 2 + 1] - 0.25, 0.0);
        let f = 1000 + 20_000;
        let t = 20_000.0 / 48_000.0 * 1e6;
        let g = 0.5 * fade_gain(t, 1e6, 100_000, 300_000) * level_f(&[Key::new(200_000, 1.0), Key::new(600_000, 0.1)], t);
        assert!((whole[f * 2 + 1] - g).abs() < 1e-6);
        assert!((whole[f * 2] - g * 0.5).abs() < 1e-6);
        assert_eq!(whole.len(), (1000 + 48_000) * 2);
    }

    #[test]
    fn 单声道居中两边原样() {
        let mut m = Mixer::new();
        m.clips.push(Clip::new(dc(0.3, 100, 1), 0, 0, 100));
        let out = m.render_all(64, &Reporter::silent()).unwrap();
        assert!(out.iter().all(|&v| v == 0.3));
        let r = Reporter::silent();
        r.cancel();
        assert_eq!(m.render_all(64, &r).unwrap_err().code, crate::ErrorCode::Cancelled);
    }
}
