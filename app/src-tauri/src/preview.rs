
use crate::error::{CmdError, Res};
use crate::Emit;
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yunxin_core::{Project, Us};
use yunxin_preview::{changed_ranges, FrameSink, GpuContext, Player, PlayerConfig, ProjectSource};

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub(crate) fn fonts(dirs: &[PathBuf]) -> yunxin_render_text::FontLib {
    let mut f = yunxin_render_text::FontLib::new();
    f.load_system();
    for d in dirs.iter().filter(|d| d.is_dir()) {
        f.load_dir(d, true);
    }
    f
}

pub fn cover_time(p: &Project) -> Us {
    if let Some(at) = p.cover.as_ref().and_then(|c| c.at) {
        return at.clamp(0, (yunxin_core::duration(p) - 1).max(0));
    }
    let Some(c) = p
        .tracks
        .iter()
        .find(|t| t.main)
        .and_then(|t| t.clips.first())
    else {
        return 0;
    };
    if let yunxin_core::Source::Template {
        template, params, ..
    } = &c.source
    {
        if let Ok((t, inst)) = yunxin_templates::source::resolve(template, params) {
            let at = (t.cover * inst.beat * 1e6) as Us;
            return c.start + at.clamp(0, (c.len() - 1).max(0));
        }
    }
    c.start
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}


struct State {
    id: Option<String>,
    dir: PathBuf,
    player: Option<Arc<Player>>,
    player_gen: u64,
    sink: Option<Arc<dyn FrameSink>>,
    size: (u32, u32),
    proxy_size: Option<u32>,
    fine_enabled: bool,
    fine: Option<Arc<crate::fine_preview::Fine>>,
    audio_gen: u64,
    pending: Option<Project>,
}

pub struct Preview {
    pub ctx: GpuContext,
    pub(crate) tools: yunxin_media::Tools,
    pub(crate) font_dirs: Vec<PathBuf>,
    source: Arc<ProjectSource>,
    emit: Emit,
    state: Arc<Mutex<State>>,
    switching: Mutex<()>,
    sink_gen: Arc<AtomicU64>,
    present_lock: Arc<Mutex<()>>,
    #[cfg(target_os = "macos")]
    surface: Mutex<Option<Arc<yunxin_preview::NativeSurface>>>,
    peek: Mutex<Option<(Us, bool)>>,
    peeking: Arc<AtomicBool>,
    keep_pitch: AtomicBool,
    scrub_audio: AtomicBool,
    audio_cache: Arc<Mutex<yunxin_export::AudioCache>>,
    meter: Arc<Mutex<crate::meters::Meter>>,
    gain: Arc<AtomicU32>,
    pub(crate) audio_device: bool,
}

pub fn gained(mut render: impl FnMut(i64, &mut [f32]) + Send, gain: Arc<AtomicU32>) -> impl FnMut(i64, &mut [f32]) + Send {
    move |start: i64, out: &mut [f32]| {
        render(start, out);
        let g = f32::from_bits(gain.load(Ordering::Relaxed));
        if g != 1.0 {
            out.iter_mut().for_each(|s| *s *= g);
        }
    }
}

impl Preview {
    pub fn new(emit: Emit, tools: yunxin_media::Tools, font_dirs: &[PathBuf]) -> Res<Preview> {
        let ctx = GpuContext::new()
            .map_err(|e| CmdError::not_ready(format!("显卡用不了，预览开不了：{e}")))?;
        let dirs = font_dirs.to_vec();
        let source = Arc::new(ProjectSource::new(&ctx, tools.clone(), move || {
            fonts(&dirs)
        }));
        let state = State {
            id: None,
            dir: PathBuf::new(),
            player: None,
            player_gen: 0,
            sink: None,
            size: (540, 960),
            proxy_size: Some(540),
            fine_enabled: true,
            fine: None,
            audio_gen: 0,
            pending: None,
        };
        Ok(Preview {
            ctx,
            tools,
            font_dirs: font_dirs.to_vec(),
            source,
            emit,
            state: Arc::new(Mutex::new(state)),
            switching: Mutex::default(),
            sink_gen: Arc::new(AtomicU64::new(0)),
            present_lock: Arc::new(Mutex::new(())),
            #[cfg(target_os = "macos")]
            surface: Mutex::default(),
            peek: Mutex::default(),
            peeking: Arc::default(),
            keep_pitch: AtomicBool::new(true),
            scrub_audio: AtomicBool::new(true),
            audio_cache: Arc::default(),
            meter: Arc::default(),
            gain: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            audio_device: true,
        })
    }

    pub fn cover(&self, p: &Project, dir: &Path, out: &Path) -> Result<(), String> {
        let gpu = yunxin_render::Gpu::from_device(self.ctx.device.clone(), self.ctx.queue.clone());
        let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
        let k = 640.0 / sw.max(sh);
        let even = |v: f64| ((v.round() as u32) & !1).max(2);
        let size = (even(sw * k), even(sh * k));
        let mut pr = yunxin_render::ProjectRenderer::new(&gpu, fonts(&self.font_dirs));
        let mut src = yunxin_templates::gpu::TemplateSources::new(
            yunxin_export::MediaSources::new(&self.tools, dir, size),
            &gpu,
            fonts(&self.font_dirs),
            dir,
            size,
        );
        let at = cover_time(p);
        let words = yunxin_engine::cover::CoverText::of(p);
        let view = yunxin_engine::cover::view_of(p, None);
        let p = yunxin_engine::cover::with_text(p, at, &words, view, &mut fonts(&self.font_dirs))
            .map_err(|e| e.message)?;
        pr.render_at(&p, at, size, &mut src).map_err(|e| e.0)?;
        let rgba = pr.compositor().read_rgba().map_err(|e| e.0)?;
        yunxin_render::harness::write_png(out, size.0, size.1, &rgba).map_err(|e| e.0)
    }

    pub fn source(&self) -> &Arc<ProjectSource> {
        &self.source
    }

    #[cfg(target_os = "macos")]
    pub fn set_surface(&self, surface: Arc<yunxin_preview::NativeSurface>) {
        self.set_sink(surface.clone());
        *lock(&self.surface) = Some(surface);
    }

    pub fn set_rect(&self, r: Rect, viewport_h: f64) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let surface = lock(&self.surface).clone();
            let Some(s) = surface else {
                return Err("播放器图层没挂上".into());
            };
            let changed = s.set_rect(r.x, r.y, r.w, r.h, viewport_h)?;
            if changed {
                if let Some(p) = &lock(&self.state).player {
                    p.reshow();
                }
            }
            return Ok(());
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (r, viewport_h);
            Err("这个系统上还没有播放器图层（见 app/Windows待办.md）".into())
        }
    }

    pub fn set_keep_pitch(&self, on: bool) {
        self.keep_pitch.store(on, Ordering::Relaxed);
        if let Some(p) = &lock(&self.state).player {
            p.set_keep_pitch(on);
        }
    }

    pub fn set_scrub_audio(&self, on: bool) {
        self.scrub_audio.store(on, Ordering::Relaxed);
        if let Some(p) = &lock(&self.state).player {
            p.set_scrub_audio(on);
        }
    }

    pub fn set_volume(&self, volume: f64, muted: bool) -> Res<()> {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err(CmdError::invalid(format!("预览音量要在 0 到 1 之间，给的是 {volume}")));
        }
        let g = if muted { 0.0 } else { volume as f32 };
        self.gain.store(g.to_bits(), Ordering::Relaxed);
        Ok(())
    }

    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }

    pub fn uncrop(&self, id: &str, clip: Option<String>) -> Res<()> {
        self.with(id, |_| ())?;
        self.source.set_uncrop(clip.map(yunxin_core::Id));
        Ok(())
    }

    fn guard_sink(&self, sink: Arc<dyn FrameSink>, mine: u64) -> Arc<dyn FrameSink> {
        Arc::new(GuardedSink {
            inner: sink,
            gen: self.sink_gen.clone(),
            lock: self.present_lock.clone(),
            mine,
        })
    }

    fn bump_sink_gen(&self) -> u64 {
        let _g = lock(&self.present_lock);
        self.sink_gen.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn set_sink(&self, sink: Arc<dyn FrameSink>) {
        let mut s = lock(&self.state);
        if let Some(p) = &s.player {
            p.set_sink(self.guard_sink(sink.clone(), s.player_gen));
        }
        s.sink = Some(sink);
    }

    pub fn compare(&self, id: &str, on: bool, clip: Option<String>) -> Res<()> {
        self.with(id, |_| ())?;
        let c = on.then_some(match clip {
            Some(c) => yunxin_preview::Compare::Clip(yunxin_core::Id(c)),
            None => yunxin_preview::Compare::All,
        });
        self.source.set_compare(c);
        Ok(())
    }

    fn bind_proxies(&self, dir: PathBuf, size: Option<u32>) {
        self.source.set_proxies(move |p| yunxin_engine::proxy::proxy_file_at(&dir, &dir.join(p), size?).ok());
    }

    pub(crate) fn set_playback_options(&self, p: &crate::settings::PreviewSettings) {
        let mut s = lock(&self.state);
        let size = p.proxy_on.then_some(p.proxy_size);
        if s.proxy_size != size {
            s.proxy_size = size;
            if s.player.is_some() {
                self.bind_proxies(s.dir.clone(), size);
            }
        }
        if s.fine_enabled != p.fine_preview {
            s.fine_enabled = p.fine_preview;
            if let Some(fine) = &s.fine { fine.reset(s.fine_enabled, s.size); }
        }
    }

    pub(crate) fn render_control(&self, action: &str) -> Res<serde_json::Value> {
        let s = lock(&self.state);
        let (Some(fine), Some(player)) = (&s.fine, &s.player) else {
            return if action == "status" { Ok(crate::fine_preview::unavailable()) } else { Err(CmdError::not_ready("请先打开草稿")) };
        };
        let st = player.status();
        fine.control(action, st.pos, st.duration)
    }

    pub fn closed(&self, id: &str) {
        let old = {
            let mut s = lock(&self.state);
            if s.id.as_deref() != Some(id) {
                return;
            }
            if let Some(fine) = s.fine.take() { fine.reset(false, s.size); }
            s.id = None;
            s.pending = None;
            s.player_gen = self.bump_sink_gen();
            self.source.set_compare(None);
            self.source.set_uncrop(None);
            s.player.take()
        };
        retire(old);
    }

    pub fn current(&self) -> Option<String> {
        lock(&self.state).id.clone()
    }

    fn rebuild_audio(&self, s: &mut State, project: Project) {
        let state = self.state.clone();
        let tools = self.tools.clone();
        let cache = self.audio_cache.clone();
        let meter = self.meter.clone();
        let gain = self.gain.clone();
        s.audio_gen += 1;
        let (dir, gen) = (s.dir.clone(), s.audio_gen);
        std::thread::spawn(move || {
            let built = yunxin_export::build_mixer_cached(&tools, &project, &dir, &mut lock(&cache));
            let Ok(mut mixer) = built else {
                return;
            };
            let s = lock(&state);
            if s.audio_gen == gen {
                if let Some(p) = &s.player {
                    p.set_audio(Box::new(gained(
                        crate::meters::metered(move |start: i64, out: &mut [f32]| mixer.render(start, out), meter),
                        gain,
                    )));
                }
            }
        });
    }

    pub fn attach(&self, id: &str, shown: bool, load: impl FnOnce() -> Res<(Project, PathBuf)>) -> Res<bool> {
        if self.current().as_deref() == Some(id) {
            return Ok(true);
        }
        if !shown {
            return Ok(false);
        }
        let (project, dir) = load()?;
        self.show(id, project, &dir);
        Ok(true)
    }

    pub fn show(&self, id: &str, mut project: Project, dir: &Path) {
        let _one = lock(&self.switching);
        let (size, mut proxy_size, old_player) = {
            let mut s = lock(&self.state);
            if s.id.as_deref() == Some(id) && s.player.is_some() {
                return;
            }
            if let Some(fine) = s.fine.take() { fine.reset(false, s.size); }
            let old = s.player.take();
            s.player_gen = self.bump_sink_gen();
            (s.id, s.dir, s.pending) = (Some(id.into()), dir.into(), None);
            (s.size, s.proxy_size, old)
        };
        let still_delay = if old_player.is_some() { Duration::from_millis(16) } else { Duration::ZERO };
        retire(old_player);
        self.source.set_project(project.clone(), Some(dir));
        self.source.set_compare(None);
        self.source.set_uncrop(None);
        self.bind_proxies(dir.to_path_buf(), proxy_size);
        let fine = crate::fine_preview::Fine::new(self, dir.to_path_buf(), project.stage.fps);
        let cfg = PlayerConfig {
            fps: project.stage.fps,
            full_size: (project.stage.width, project.stage.height),
            preview_size: size,
            duration: yunxin_core::duration(&project),
            workers: 1,
            audio_device: self.audio_device,
            ..Default::default()
        };
        let player = Arc::new(Player::new_with_initial_still_delay(
            cfg,
            self.source.clone(),
            yunxin_preview::silence(),
            Arc::new(yunxin_preview::NoSink),
            still_delay,
        ));
        let mut s = loop {
            let mut s = lock(&self.state);
            if s.id.as_deref() != Some(id) {
                drop(s);
                retire(Some(player));
                return;
            }
            if let Some(next) = s.pending.take() {
                drop(s);
                project = next;
                self.source.set_project(project.clone(), None);
                player.set_stage(project.stage.fps, (project.stage.width, project.stage.height), size);
                player.set_duration(yunxin_core::duration(&project));
            } else if proxy_size != s.proxy_size {
                proxy_size = s.proxy_size;
                drop(s);
                self.bind_proxies(dir.to_path_buf(), proxy_size);
            } else {
                break s;
            }
        };
        let (emit, pid) = (self.emit.clone(), id.to_string());
        let peeking = self.peeking.clone();
        let src = self.source.clone();
        let meter = self.meter.clone();
        let f2 = fine.clone();
        player.on_status(move |st| {
            f2.observe(st);
            let mut v = serde_json::to_value(st).unwrap_or_default();
            v["id"] = json!(pid);
            v["at"] = json!(st.pos);
            v["peeking"] = json!(peeking.load(Ordering::Relaxed));
            v["warnings"] = json!(warnings_of(&src.last_lost()));
            v["levels"] = json!(lock(&meter).take());
            emit("preview:state", v);
        });
        player.set_keep_pitch(self.keep_pitch.load(Ordering::Relaxed));
        player.set_scrub_audio(self.scrub_audio.load(Ordering::Relaxed));
        if s.size != size {
            player.set_preview_size(s.size.0, s.size.1);
        }
        fine.reset_for_stage(s.fine_enabled, s.size, project.stage.fps);
        let mine = self.bump_sink_gen();
        s.player_gen = mine;
        if let Some(now) = &s.sink {
            player.set_sink(self.guard_sink(now.clone(), mine));
        }
        (s.player, s.fine) = (Some(player), Some(fine));
        self.rebuild_audio(&mut s, project);
    }

    pub fn changed(&self, id: &str, project: &Project) {
        let mut s = lock(&self.state);
        if s.id.as_deref() != Some(id) { return; }
        let Some(player) = &s.player else {
            s.pending = Some(project.clone());
            return;
        };
        let old = self.source.set_project(project.clone(), None);
        if let Some(fine) = &s.fine { fine.reset_for_stage(s.fine_enabled, s.size, project.stage.fps); }
        match changed_ranges(&old, project) {
            Some(r) => r.iter().for_each(|&(a, b)| player.invalidate(a, b)),
            None if old.stage != project.stage => player.set_stage(project.stage.fps, (project.stage.width, project.stage.height), s.size),
            None => player.invalidate_all(),
        }
        player.set_duration(yunxin_core::duration(project));
        self.rebuild_audio(&mut s, project.clone());
    }

    pub fn set_preview_size(&self, w: u32, h: u32) {
        let mut s = lock(&self.state);
        if s.size != (w, h) && w > 1 && h > 1 {
            s.size = (w, h);
            if let Some(fine) = &s.fine { fine.reset(s.fine_enabled, s.size); }
            if let Some(p) = &s.player {
                p.set_preview_size(w, h);
            }
        }
    }

    pub fn peek(&self, id: &str, t: Us) -> Res<()> {
        self.with(id, |p| {
            let mut pk = lock(&self.peek);
            if pk.is_none() {
                let st = p.status();
                *pk = Some((st.pos, st.playing));
                self.peeking.store(true, Ordering::Relaxed);
            }
            p.scrub(t);
        })
    }

    pub fn peek_end(&self, id: &str) -> Res<()> {
        self.with(id, |p| {
            if let Some((pos, playing)) = lock(&self.peek).take() {
                p.scrub_end();
                p.seek(pos);
                if playing {
                    p.play();
                }
            }
            self.peeking.store(false, Ordering::Relaxed);
        })
    }

    pub fn with(&self, id: &str, f: impl FnOnce(&Player)) -> Res<()> {
        let s = lock(&self.state);
        match (&s.id, &s.player) {
            (Some(cur), Some(p)) if cur == id => {
                f(p);
                Ok(())
            }
            _ => Err(CmdError::invalid(
                "播放器还没打开这个草稿，先调 preview_attach",
            )),
        }
    }
}

struct GuardedSink {
    inner: Arc<dyn FrameSink>,
    gen: Arc<AtomicU64>,
    lock: Arc<Mutex<()>>,
    mine: u64,
}

impl FrameSink for GuardedSink {
    fn present(&self, frame: &Arc<yunxin_preview::Frame>, t: Us, full: bool) -> bool {
        let _g = lock(&self.lock);
        if self.gen.load(Ordering::Acquire) != self.mine {
            return false;
        }
        self.inner.present(frame, t, full)
    }
}

fn retire(player: Option<Arc<Player>>) {
    if let Some(p) = player {
        p.stop_now();
        p.on_status(|_| {});
        p.pause();
        p.set_sink(Arc::new(yunxin_preview::NoSink));
        std::thread::spawn(move || drop(p));
    }
}

fn warnings_of(lost: &[(yunxin_core::Id, &'static str)]) -> serde_json::Value {
    lost.iter().map(|(clip, kind)| json!({ "clip": clip.0, "kind": kind })).collect()
}
