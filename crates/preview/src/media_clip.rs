
use crate::{Frame, FrameSource, Fps, Us, Want, SECOND};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use yunxin_media::{FrameIter, FrameOpts, Source, Tools};

pub struct MediaClip {
    src: Source,
    proxy: Option<Source>,
    fps: f64,
    seq: Mutex<Seq>,
}

#[derive(Default)]
struct Seq {
    it: Option<FrameIter>,
    size: (u32, u32),
    next: i64,
    ahead: BTreeMap<i64, Frame>,
    back: BTreeMap<i64, Frame>,
}

const MAX_SKIP: i64 = 60;

impl MediaClip {
    pub fn open(tools: &Tools, path: &Path, proxy: Option<&Path>, fps: Fps) -> Result<MediaClip, String> {
        let src = Source::open(tools, path).map_err(|e| e.to_string())?;
        let proxy = proxy.map(|p| Source::open(tools, p)).transpose().map_err(|e| e.to_string())?.filter(|p| !p.color().tonemapped);
        Ok(MediaClip { src, proxy, fps: fps.num as f64 / fps.den.max(1) as f64, seq: Mutex::new(Seq::default()) })
    }

    fn size(&self, max_w: u32, max_h: u32) -> (u32, u32) {
        self.src.info().video.as_ref().map_or((max_w, max_h), |v| v.fit_within(max_w, max_h))
    }

    fn sequential(&self, idx: i64, size: (u32, u32)) -> Result<Frame, String> {
        let mut s = self.seq.lock().unwrap();
        if let Some(f) = s.ahead.remove(&idx) {
            return Ok(f);
        }
        if s.it.is_none() || s.size != size || idx < s.next || idx > s.next + MAX_SKIP {
            let opts = FrameOpts { fps: Some(self.fps), ..FrameOpts::rgba(size.0, size.1) };
            let from = idx as f64 / self.fps;
            let to = self.src.info().duration.max(from + 1.0 / self.fps);
            s.it = Some(self.src.frames(from, to, &opts).map_err(|e| e.to_string())?);
            s.size = size;
            s.next = idx;
            s.ahead.clear();
        }
        loop {
            let mut fr = yunxin_media::Frame { t: 0.0, width: 0, height: 0, format: yunxin_media::PixFmt::Rgba, data: Vec::new() };
            let it = s.it.as_mut().expect("刚开过");
            if !it.read_into(&mut fr).map_err(|e| e.to_string())? {
                s.it = None;
                return Err(format!("第 {idx} 帧超出素材"));
            }
            let k = s.next;
            s.next += 1;
            let frame = Frame::from_rgba(size.0, size.1, fr.data);
            if k == idx {
                return Ok(frame);
            }
            s.ahead.insert(k, frame);
            while s.ahead.len() > 8 {
                s.ahead.pop_first();
            }
        }
    }
}

impl MediaClip {
    fn backward(&self, idx: i64, size: (u32, u32)) -> Result<Frame, String> {
        let mut s = self.seq.lock().unwrap();
        if s.back.values().next().is_some_and(|f| (f.width, f.height) != size) {
            s.back.clear();
        }
        if let Some(f) = s.back.remove(&idx) {
            return Ok(f);
        }
        let from = (idx - (0.5 * self.fps).round().max(1.0) as i64 + 1).max(0);
        let opts = FrameOpts { fps: Some(self.fps), ..FrameOpts::rgba(size.0, size.1) };
        let mut it = self.src.frames(from as f64 / self.fps, (idx + 1) as f64 / self.fps, &opts).map_err(|e| e.to_string())?;
        s.back.clear();
        for k in from..=idx {
            let mut fr = yunxin_media::Frame { t: 0.0, width: 0, height: 0, format: yunxin_media::PixFmt::Rgba, data: Vec::new() };
            if !it.read_into(&mut fr).map_err(|e| e.to_string())? {
                break;
            }
            s.back.insert(k, Frame::from_rgba(size.0, size.1, fr.data));
        }
        s.back.remove(&idx).ok_or_else(|| format!("第 {idx} 帧超出素材"))
    }
}

impl FrameSource for MediaClip {
    fn frame_at(&self, t: Us, want: Want, max_w: u32, max_h: u32) -> Result<Frame, String> {
        let size = self.size(max_w, max_h);
        let secs = t as f64 / SECOND as f64;
        let one = |src: &Source| {
            let opts = FrameOpts { fps: Some(self.fps), ..FrameOpts::rgba(size.0, size.1) };
            let f = src.frame_at(secs, &opts).map_err(|e| e.to_string())?;
            Ok(Frame::from_rgba(f.width, f.height, f.data))
        };
        match want {
            Want::Play => self.sequential((secs * self.fps).round() as i64, size),
            Want::Reverse => self.backward((secs * self.fps).round() as i64, size),
            Want::Scrub => one(self.proxy.as_ref().unwrap_or(&self.src)),
            Want::Still => one(&self.src),
        }
    }
}
