
use crate::error::{CmdError, Res};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use yunxin_core::{Fps, Us, SECOND};
use yunxin_preview::{GpuContext, ProjectSource, Status};

const BUDGET: u64 = 256 << 20;

struct Span {
    file: File,
    first: i64,
    count: i64,
    size: (u32, u32),
    bytes: u64,
}

#[derive(Default)]
struct State {
    fps: Fps,
    enabled: bool,
    size: (u32, u32),
    generation: u64,
    spans: VecDeque<Span>,
    making: bool,
    ready: i64,
    total: i64,
    hits: u64,
    error: Option<String>,
    last: (u64, u64),
    heat: (Us, u64, u64),
    pending: VecDeque<Us>,
}

pub(crate) struct Fine {
    state: Mutex<State>,
    worker: Mutex<()>,
    source: Weak<ProjectSource>,
    ctx: GpuContext,
    tools: yunxin_media::Tools,
    fonts: Vec<PathBuf>,
    dir: PathBuf,
}

pub(crate) fn unavailable() -> Value {
    json!({"available":false,"state":"idle","ready":0,"total":0,"hits":0})
}

impl Fine {
    pub(crate) fn new(pv: &crate::preview::Preview, dir: PathBuf, fps: Fps) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State { fps, ..Default::default() }),
            worker: Mutex::default(),
            source: Arc::downgrade(pv.source()),
            ctx: pv.ctx.clone(),
            tools: pv.tools.clone(),
            fonts: pv.font_dirs.clone(),
            dir,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn reset(self: &Arc<Self>, enabled: bool, size: (u32, u32)) {
        let fps = self.lock().fps;
        self.reset_for_stage(enabled, size, fps);
    }

    pub(crate) fn reset_for_stage(self: &Arc<Self>, enabled: bool, size: (u32, u32), fps: Fps) {
        let mut s = self.lock();
        *s = State {
            fps,
            enabled,
            size,
            generation: s.generation + 1,
            last: s.last,
            ..Default::default()
        };
        drop(s);
        if enabled {
            let me = self.clone();
            if let Some(src) = self.source.upgrade() {
                src.set_rendered(move |t, w, h| me.read(t, w, h));
            }
        }
    }

    fn read(&self, t: Us, w: u32, h: u32) -> Option<Vec<u8>> {
        let mut s = self.lock();
        let n = s.fps.frame_of(t);
        let span = s
            .spans
            .iter_mut()
            .rev()
            .find(|a| a.size == (w, h) && (a.first..a.first + a.count).contains(&n))?;
        let len = u64::from(w) * u64::from(h) * 4;
        span.file.seek(SeekFrom::Start((n - span.first) as u64 * len)).ok()?;
        let mut bytes = vec![0; len as usize];
        span.file.read_exact(&mut bytes).ok()?;
        s.hits += 1;
        Some(bytes)
    }

    pub(crate) fn control(self: &Arc<Self>, action: &str, at: Us, duration: Us) -> Res<Value> {
        let mut s = self.lock();
        match action {
            "render" => {
                if !s.enabled || duration <= 0 {
                    return Err(CmdError::not_ready("请先打开有画面的草稿并开启精细预览"));
                }
                if s.making {
                    return Err(CmdError::busy("正在渲染精细预览"));
                }
                self.start(&mut s, at, duration);
            }
            "cancel" | "clear" => {
                s.generation += 1;
                s.making = false;
                s.error = None;
                s.pending.clear();
                s.heat = (0, 0, 0);
                if action == "clear" {
                    s.spans.clear();
                    s.hits = 0;
                }
                s.ready = s.spans.back().map_or(0, |a| a.count);
                s.total = s.ready;
            }
            "status" => {}
            _ => return Err(CmdError::invalid("不认识的精细预览操作")),
        }
        let state = if s.making {
            "making"
        } else if s.error.is_some() {
            "failed"
        } else if s.spans.is_empty() {
            "idle"
        } else {
            "ready"
        };
        Ok(json!({"available":s.enabled && duration>0,"state":state,"ready":s.ready,"total":s.total,"hits":s.hits,"error":s.error}))
    }

    pub(crate) fn observe(self: &Arc<Self>, st: &Status) {
        let mut s = self.lock();
        let (shown, missed) = s.last;
        s.last = (st.presented, st.dropped);
        if !s.enabled || st.scrubbing || st.duration <= 0 {
            return;
        }
        if st.playing && st.rate > 0.0 {
            let bucket = st.pos / (SECOND / 2);
            if s.heat.0 != bucket {
                s.heat = (bucket, 0, 0);
            }
            let late = st.dropped.saturating_sub(missed);
            s.heat.1 += late + st.presented.saturating_sub(shown);
            s.heat.2 += late;
            if s.heat.1 >= 10 && s.heat.2 * 100 >= 12 * s.heat.1 {
                let at = bucket * (SECOND / 2) + SECOND / 4;
                let n = s.fps.frame_of(at);
                if !s.pending.iter().any(|t| (t - at).abs() < SECOND) && !s.spans.iter().any(|a| (a.first..a.first + a.count).contains(&n)) {
                    if s.pending.len() == 8 {
                        s.pending.pop_front();
                    }
                    s.pending.push_back(at);
                }
            }
        } else if !st.playing && !s.making {
            if let Some(at) = s.pending.pop_front() {
                self.start(&mut s, at, st.duration);
            }
        }
    }

    fn start(self: &Arc<Self>, s: &mut State, at: Us, duration: Us) {
        let frames = s.fps.frame_of(duration - 1) + 1;
        s.generation += 1;
        s.making = true;
        s.ready = 0;
        s.total = frames.min(s.fps.as_f64().ceil() as i64);
        s.error = None;
        let (me, generation, size) = (self.clone(), s.generation, s.size);
        std::thread::spawn(move || {
            let _worker = me.worker.lock().unwrap_or_else(|e| e.into_inner());
            if me.lock().generation != generation { return; }
            let result = me.render(generation, size, at, frames);
            let mut s = me.lock();
            if s.generation != generation {
                return;
            }
            s.making = false;
            match result {
                Ok(span) => s.spans.push_back(span),
                Err(e) => s.error = Some(e),
            }
        });
    }

    fn render(&self, generation: u64, size: (u32, u32), at: Us, frames: i64) -> Result<Span, String> {
        let project = self.source.upgrade().ok_or("草稿已关闭")?.project();
        let fps = project.stage.fps;
        let out = ProjectSource::output_size(&project, size.0, size.1);
        let stride = u64::from(out.0) * u64::from(out.1) * 4;
        let count = frames.min(fps.as_f64().ceil() as i64).min((BUDGET / stride) as i64);
        if count == 0 {
            return Err("预览画面过大，请缩小播放器".into());
        }
        let first = (fps.frame_of(at) - count / 2).clamp(0, frames - count);
        let bytes = stride * count as u64;
        {
            let mut s = self.lock();
            if s.generation != generation { return Err("已取消".into()); }
            while s.spans.len() >= 16 || s.spans.iter().map(|a| a.bytes).sum::<u64>() + bytes > BUDGET {
                s.spans.pop_front();
            }
        }
        let mut file = tempfile::tempfile().map_err(|e| e.to_string())?;
        let gpu = yunxin_render::Gpu::from_device(self.ctx.device.clone(), self.ctx.queue.clone());
        let mut renderer = yunxin_render::ProjectRenderer::new(&gpu, crate::preview::fonts(&self.fonts));
        renderer.set_motion_cap(Some(yunxin_render::motion_blur::PREVIEW_SAMPLES));
        let mut media = yunxin_templates::gpu::TemplateSources::new(
            yunxin_export::MediaSources::new(&self.tools, &self.dir, out),
            &gpu,
            crate::preview::fonts(&self.fonts),
            &self.dir,
            out,
        );
        for n in 0..count {
            if self.lock().generation != generation {
                return Err("已取消".into());
            }
            renderer.render_at(&project, fps.time_of(first + n), out, &mut media).map_err(|e| e.0)?;
            media.inner.end_frame();
            if let Some(e) = media
                .error
                .take()
                .or_else(|| media.inner.error.take())
                .or_else(|| renderer.warnings().first().cloned())
            {
                return Err(e);
            }
            let bytes = renderer.compositor().read_rgba().map_err(|e| e.0)?;
            file.write_all(&bytes).map_err(|e| e.to_string())?;
            let mut s = self.lock();
            if s.generation != generation {
                return Err("已取消".into());
            }
            s.total = count;
            s.ready = n + 1;
        }
        Ok(Span {
            file,
            first,
            count,
            size: out,
            bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yunxin_preview::{FrameSource, Want};

    #[test]
    fn fine_preview_uses_disk_only_for_matching_playback() {
        let Ok(tools) = yunxin_media::Tools::locate(None) else { return };
        let Ok(pv) = crate::preview::Preview::new(Arc::new(|_, _| {}), tools, &[]) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        yunxin_render::harness::write_png(&dir.path().join("a.png"), 64, 64, &[200, 30, 10, 255].repeat(64 * 64)).unwrap();
        let p = yunxin_core::Project::from_json(r#"{"version":1,"stage":{"width":64,"height":64,"fps":{"num":25,"den":1}},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":1000000,"source":{"type":"image","path":"a.png"}}]}]}"#).unwrap();
        let fine = Fine::new(&pv, dir.path().into(), p.stage.fps);
        let src = pv.source();
        src.set_project(p.clone(), Some(dir.path()));
        fine.reset(true, (64, 64));
        let cmd = |action| fine.control(action, 0, SECOND).unwrap();
        assert_eq!(cmd("render")["state"], "making");
        assert_eq!(cmd("cancel")["state"], "idle");
        let mut st = Status {
            pos: 100_000,
            playing: true,
            scrubbing: false,
            rate: 1.0,
            looping: None,
            duration: SECOND,
            presented: 10,
            dropped: 0,
            cached_frames: 0,
            cache_mb: 0.0,
            audio_device: String::new(),
            error: None,
        };
        fine.observe(&st);
        assert!(fine.lock().pending.is_empty());
        st.dropped = 3;
        fine.observe(&st);
        assert_eq!(fine.lock().pending.len(), 1);
        st.playing = false;
        fine.observe(&st);
        for _ in 0..600 {
            if !fine.lock().making {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let status = cmd("status");
        assert_eq!(status["state"], "ready", "{status}");
        assert_eq!(status["ready"], 25);
        let pixels = |want, size| yunxin_preview::read_rgba(&pv.ctx, src.frame_at(0, want, size, size).unwrap().texture.as_ref().unwrap());
        let orig = pixels(Want::Still, 64);
        assert!(orig[0] > 150);
        pixels(Want::Scrub, 64);
        pixels(Want::Play, 32);
        src.set_compare(Some(yunxin_preview::Compare::All));
        pixels(Want::Play, 64);
        src.set_compare(None);
        assert_eq!(cmd("status")["hits"], 0);
        assert_eq!(pixels(Want::Play, 64), orig);
        assert_eq!(cmd("status")["hits"], 1);
        let mut switched = p;
        switched.stage.fps = Fps::new(60, 1);
        src.set_project(switched, None);
        pixels(Want::Play, 64);
        assert_eq!(cmd("status")["hits"], 1, "换草稿不能沿用旧画面");
        fine.reset_for_stage(true, (64,64), Fps::new(60, 1));
        assert_eq!(cmd("render")["total"], 60, "切时间线后按新帧率预渲染");
        assert_eq!(cmd("clear")["ready"], 0);
        fine.reset(false, (64, 64));
        assert!(fine.control("render", 0, SECOND).is_err());
        assert!(fine.control("unknown", 0, SECOND).is_err());
    }
}
