
use crate::{AudioProducer, FrameProducer, PixelFormat, Tools};
use std::io;
use std::path::Path;
use yunxin_media::{Frame, FrameIter, FrameOpts, PixFmt, Source};

pub struct Pattern {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
}

impl FrameProducer for Pattern {
    fn format(&self) -> PixelFormat {
        self.format
    }
    fn frame(&mut self, index: u64, out: &mut [u8]) -> io::Result<()> {
        let (w, h) = (self.width as usize, self.height as usize);
        let level = |y: usize| 60 + ((y as u64 + index * 8) % 160) as u8;
        match self.format {
            PixelFormat::Nv12 => {
                let (luma, chroma) = out.split_at_mut(w * h);
                for (y, row) in luma.chunks_exact_mut(w).enumerate() {
                    row.fill(level(y));
                }
                for (y, row) in chroma.chunks_exact_mut(w).enumerate() {
                    for (x, uv) in row.chunks_exact_mut(2).enumerate() {
                        uv[0] = (64 + (x * 128 / (w / 2).max(1))) as u8;
                        uv[1] = (64 + (y * 2 * 128 / h.max(1))) as u8;
                    }
                }
            }
            PixelFormat::Rgba => {
                for (y, row) in out.chunks_exact_mut(w * 4).enumerate() {
                    let l = level(y);
                    for (x, px) in row.chunks_exact_mut(4).enumerate() {
                        px.copy_from_slice(&[l, (x * 255 / w) as u8, 255 - l, 255]);
                    }
                }
            }
        }
        Ok(())
    }
}

pub struct ClipFrames {
    src: Source,
    opts: FrameOpts,
    fps: u32,
    iter: Option<FrameIter>,
    next: u64,
    frame: Frame,
    pub captions: Vec<(u64, u64)>,
}

impl ClipFrames {
    pub fn open(tools: &Tools, path: &Path, width: u32, height: u32, fps: u32, format: PixelFormat) -> io::Result<ClipFrames> {
        let src = Source::open(tools, path).map_err(io::Error::other)?;
        let pix = if format == PixelFormat::Nv12 { PixFmt::Nv12 } else { PixFmt::Rgba };
        let opts = FrameOpts { width, height, fps: Some(fps as f64), format: pix, hw: cfg!(target_os = "macos") };
        let frame = Frame { t: 0.0, width, height, format: pix, data: Vec::new() };
        Ok(ClipFrames { src, opts, fps, iter: None, next: 0, frame, captions: Vec::new() })
    }

    fn caption(&self, i: u64, out: &mut [u8]) {
        let Some(k) = self.captions.iter().position(|&(a, b)| (a..b).contains(&i)) else { return };
        let (w, h) = (self.opts.width as usize, self.opts.height as usize);
        let bw = w * (5 + k % 4) / 10;
        let (x0, y0, bh) = (((w - bw) / 2) & !1, (h * 4 / 5) & !1, (h / 16) & !1);
        match self.opts.format {
            PixFmt::Nv12 => {
                for y in y0..y0 + bh {
                    for p in &mut out[y * w + x0..y * w + x0 + bw] {
                        *p = ((*p as u16 + 235 * 3) / 4) as u8;
                    }
                }
                let uv = &mut out[w * h..];
                for y in y0 / 2..(y0 + bh) / 2 {
                    for p in &mut uv[y * w + x0..y * w + x0 + bw] {
                        *p = ((*p as u16 + 128 * 3) / 4) as u8;
                    }
                }
            }
            PixFmt::Rgba => {
                for y in y0..y0 + bh {
                    for p in &mut out[(y * w + x0) * 4..(y * w + x0 + bw) * 4] {
                        *p = ((*p as u16 + 255 * 3) / 4) as u8;
                    }
                }
            }
        }
    }
}

impl FrameProducer for ClipFrames {
    fn format(&self) -> PixelFormat {
        if self.opts.format == PixFmt::Nv12 { PixelFormat::Nv12 } else { PixelFormat::Rgba }
    }
    fn frame(&mut self, index: u64, out: &mut [u8]) -> io::Result<()> {
        if self.iter.is_none() || index != self.next {
            let from = index as f64 / self.fps as f64;
            let to = self.src.info().duration.max(from + 1.0 / self.fps as f64);
            self.iter = Some(self.src.frames(from, to, &self.opts).map_err(io::Error::other)?);
        }
        let got = self.iter.as_mut().unwrap().read_into(&mut self.frame).map_err(io::Error::other)?;
        if got {
            out.copy_from_slice(&self.frame.data);
        } else if self.frame.data.len() == out.len() {
            out.copy_from_slice(&self.frame.data);
        } else {
            return Err(io::Error::other(format!("素材没有第 {index} 帧")));
        }
        self.next = index + 1;
        self.caption(index, out);
        Ok(())
    }
}

pub struct Tone {
    pub amp: f32,
}

impl AudioProducer for Tone {
    fn read(&mut self, at: u64, out: &mut [f32]) -> io::Result<()> {
        for (k, s) in out.chunks_exact_mut(2).enumerate() {
            let t = (at + k as u64) as f64 / crate::SAMPLE_RATE as f64;
            let v = (t * 440.0 * std::f64::consts::TAU).sin() as f32 * self.amp;
            s.fill(v);
        }
        Ok(())
    }
}
