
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
    #[cfg(test)]
    pub(crate) park: Option<Arc<crate::busy_tests::Gate>>,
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
            #[cfg(test)]
            park: None,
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
        #[cfg(test)]
        if let Some(g) = &self.park {
            g.pass(1);
        }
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

    #[cfg(debug_assertions)]
    pub fn grab(&self, id: &str, at: Option<Us>, scrub: bool, long: u32, out: &Path) -> Res<(u32, u32, Us)> {
        use yunxin_preview::{FrameSource, Want};
        let mut t = 0;
        self.with(id, |p| t = at.unwrap_or(p.status().pos))?;
        let stage = self.source.project().stage;
        let k = long.clamp(16, 3840) as f64 / stage.width.max(stage.height).max(1) as f64;
        let (w, h) = (((stage.width as f64 * k) as u32).max(2), ((stage.height as f64 * k) as u32).max(2));
        let f = self.source.frame_at(t, if scrub { Want::Scrub } else { Want::Still }, w, h).map_err(CmdError::invalid)?;
        let rgba = match &f.texture {
            Some(tex) => yunxin_preview::read_rgba(&self.ctx, tex),
            None => f.rgba.clone(),
        };
        yunxin_render::harness::write_png(out, f.width, f.height, &rgba).map_err(|e| CmdError::new("io", e.0))?;
        Ok((f.width, f.height, t))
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

#[cfg(test)]
mod tests {
    use super::*;
    use yunxin_preview::{FrameSource, Want};

    #[test]
    fn preview_volume_scales_only_what_goes_to_the_speakers() {
        let Ok(tools) = yunxin_media::Tools::locate(None) else { return };
        let Ok(pv) = Preview::new(Arc::new(|_: &str, _| {}), tools, &[]) else { return };
        let meter = Arc::new(Mutex::new(crate::meters::Meter::default()));
        let mut out = gained(crate::meters::metered(|_, o: &mut [f32]| o.fill(0.8), meter.clone()), pv.gain.clone());
        let block = |out: &mut dyn FnMut(i64, &mut [f32])| { let mut b = [0f32; 8]; out(0, &mut b); b };
        assert_eq!(block(&mut out), [0.8; 8]);
        pv.set_volume(0.5, false).unwrap();
        assert_eq!(block(&mut out), [0.4; 8]);
        assert_eq!(pv.gain(), 0.5);
        meter.lock().unwrap().take();
        pv.set_volume(0.5, true).unwrap();
        assert_eq!(block(&mut out), [0.0; 8], "静音");
        assert_eq!(meter.lock().unwrap().take().unwrap().peak, [0.8, 0.8], "音量表量的是混出来的（导出的样子），不跟着预览音量变");
        assert!(pv.set_volume(1.5, false).is_err() && pv.set_volume(f64::NAN, false).is_err());
        assert_eq!(pv.gain(), 0.0, "给错了不改");
        pv.set_volume(1.0, false).unwrap();
        assert_eq!(block(&mut out), [0.8; 8]);
    }

    #[test]
    fn switching_drafts_back_and_forth_does_not_stall() {
        use crate::busy_tests::{until, Gate, WATCHDOG};
        let Ok(tools) = yunxin_media::Tools::locate(None) else { return };
        let Ok(mut pv) = Preview::new(Arc::new(|_: &str, _| {}), tools.clone(), &[]) else { return };
        pv.audio_device = false;
        let gate = Arc::new(Gate::default());
        pv.park = Some(gate.clone());
        let pv = Arc::new(pv);
        let t = tempfile::tempdir().unwrap();
        let draft = |name: &str| {
            let dir = t.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            assert!(std::process::Command::new(&tools.ffmpeg)
                .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=720x1280:rate=30:duration=3", "-pix_fmt", "yuv420p"])
                .arg(dir.join("a.mp4"))
                .status()
                .unwrap()
                .success());
            let mut ed = yunxin_core::Editor::new(Project::new(720, 1280, yunxin_core::Fps::new(30, 1)));
            let op: yunxin_core::Op = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": 3_000_000,
                "source": {"type": "video", "path": "a.mp4", "duration": 3_000_000}}})).unwrap();
            ed.apply(&[op], "放视频").unwrap();
            (ed.project, dir)
        };
        let drafts = [("A", draft("A")), ("B", draft("B"))];
        let load = |i: usize| { let (p, d) = drafts[i].1.clone(); move || Ok((p, d)) };

        pv.show("A", drafts[0].1 .0.clone(), &drafts[0].1 .1);
        pv.with("A", |p| p.seek(2_000_000)).unwrap();
        pv.show("A", drafts[0].1 .0.clone(), &drafts[0].1 .1);
        let mut at = 0;
        pv.with("A", |p| at = p.status().pos).unwrap();
        assert_eq!(at, 2_000_000, "同一个草稿又开了一遍播放器");

        gate.close();
        let (p2, l2) = (pv.clone(), load(1));
        let switching = std::thread::spawn(move || p2.attach("B", true, l2).unwrap());
        until("换草稿停在慢活半路", || gate.parked());
        let (p3, (pb, _)) = (pv.clone(), drafts[1].1.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let now = p3.current();
            let seek = p3.with("B", |p| p.seek(1_000_000)).is_ok();
            p3.changed("B", &pb);
            p3.set_preview_size(400, 700);
            let again = p3.attach("B", true, || unreachable!("正在换的草稿又开一遍")).unwrap();
            let _ = tx.send((now, seek, again));
        });
        let (now, seek, again) = rx.recv_timeout(WATCHDOG).expect("换草稿的慢活半路上，跳播放头、改草稿、报框被预览锁挡住了");
        assert_eq!((now.as_deref(), seek, again), (Some("B"), false, true));
        gate.open();
        switching.join().unwrap();
        assert!(pv.with("B", |p| p.seek(1_000_000)).is_ok(), "换完了乙该能跳播放头");

        let stop = Arc::new(AtomicBool::new(false));
        let (pv2, stop2) = (pv.clone(), stop.clone());
        let seeker = std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                let id = pv2.current().unwrap_or_default();
                let _ = pv2.with(&id, |p| p.seek(1_000_000));
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        let t0 = std::time::Instant::now();
        for n in 1..=40 {
            let (to, from) = (n % 2, (n + 1) % 2);
            std::thread::scope(|s| {
                for _ in 0..3 {
                    let l = load(to);
                    s.spawn(|| assert!(pv.attach(drafts[to].0, true, l).unwrap()));
                }
            });
            assert!(!pv.attach(drafts[from].0, false, load(from)).unwrap(), "卸下的旧页报 0 不该换草稿");
            assert_eq!(pv.current().as_deref(), Some(drafts[to].0), "第 {n} 次切换后放的不是切到的草稿");
        }
        let took = t0.elapsed();
        stop.store(true, Ordering::Relaxed);
        seeker.join().unwrap();
        assert_eq!(pv.current().as_deref(), Some("A"));
        assert!(pv.with("A", |_| ()).is_ok());
        assert!(took < WATCHDOG, "切 40 次用了 {took:?}（卡住了）");
    }

    #[test]
    fn lost_data_is_listed_by_clip() {
        let Ok(tools) = yunxin_media::Tools::locate(None) else {
            return;
        };
        let Ok(pv) = Preview::new(Arc::new(|_: &str, _| {}), tools.clone(), &[]) else {
            return;
        };
        let t = tempfile::tempdir().unwrap();
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=180x320", "-frames:v", "1"])
            .arg(t.path().join("a.png"))
            .status()
            .unwrap()
            .success());
        let p = Project::from_json(r#"{"version":1,"stage":{"width":180,"height":320,"fps":{"num":30,"den":1}},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[
            {"id":"c1","name":"口播","start":0,"src_in":0,"src_out":500000,"source":{"type":"image","path":"a.png"},
             "matte":[{"from":0,"to":500000,"file":".yunxin/matte/没了.mp4"}],"visual":{"effects":[{"name":"cutout","params":{"softness":0.3}}]}},
            {"id":"c2","name":"空镜","start":500000,"src_in":0,"src_out":500000,"source":{"type":"image","path":"a.png"}}]}]}"#).unwrap();
        pv.source().set_project(p, Some(t.path()));
        pv.source().frame_at(0, Want::Still, 180, 320).unwrap();
        assert!(pv.source().last_error().is_some_and(|e| e.contains("抠像数据找不到")));
        assert_eq!(warnings_of(&pv.source().last_lost()), json!([{ "clip": "c1", "kind": "matte" }]));
        pv.source().frame_at(600_000, Want::Still, 180, 320).unwrap();
        assert_eq!(warnings_of(&pv.source().last_lost()), json!([]));
    }

    #[test]
    fn renders_a_real_draft() {
        let Ok(tools) = yunxin_media::Tools::locate(None) else {
            return;
        };
        let Ok(pv) = Preview::new(Arc::new(|_: &str, _| {}), tools.clone(), &[]) else {
            return;
        };
        let t = tempfile::tempdir().unwrap();
        let clip = t.path().join("a.mp4");
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=360x640:rate=30:duration=2",
                "-pix_fmt",
                "yuv420p"
            ])
            .arg(&clip)
            .status()
            .unwrap()
            .success());
        let mut ed = yunxin_core::Editor::new(Project::new(360, 640, yunxin_core::Fps::new(30, 1)));
        let op: yunxin_core::Op = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000,
            "source": {"type": "video", "path": "a.mp4", "duration": 2_000_000}}}))
        .unwrap();
        ed.apply(&[op], "放视频").unwrap();
        pv.source().set_project(ed.project.clone(), Some(t.path()));
        for i in 0..5 {
            let f = pv
                .source()
                .frame_at(i * 33_333, Want::Play, 180, 320)
                .unwrap();
            assert_eq!((f.width, f.height), (180, 320));
        }
        for i in (0..5).rev() {
            let f = pv
                .source()
                .frame_at(i * 33_333, Want::Reverse, 180, 320)
                .unwrap();
            assert_eq!((f.width, f.height), (180, 320));
        }
        let still = pv
            .source()
            .frame_at(1_000_000, Want::Still, 360, 640)
            .unwrap();
        assert_eq!((still.width, still.height), (360, 640));
        let dark = |e: &mut yunxin_core::Editor| {
            let op: yunxin_core::Op = serde_json::from_value(json!({"op": "set", "clip": "c1", "path": "/visual/adjust/brightness", "value": -0.6})).unwrap();
            e.apply(&[op], "压暗").unwrap();
        };
        let mut graded = ed.clone();
        dark(&mut graded);
        let export_mean = |p: &Project, name: &str| -> Option<f64> {
            let ex = crate::export::Exports::new(
                Arc::new(crate::export::ProjectExporter::default()),
                Arc::new(|_: &str, _| {}),
            );
            let out = t.path().join(name);
            let opts = crate::export::ExportOptions { range: Some((0, 500_000)), ..Default::default() };
            let j = ex.start("p", p.clone(), t.path().into(), opts, out.clone());
            let end = ex.wait(&j.job).unwrap();
            if end.state != "done" {
                return None;
            }
            let o = std::process::Command::new(&tools.ffmpeg)
                .args(["-v", "error", "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-vf", "format=gray", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            Some(o.stdout.iter().map(|&b| b as f64).sum::<f64>() / o.stdout.len().max(1) as f64)
        };
        pv.show("p", graded.project.clone(), t.path());
        pv.source().set_compare(Some(yunxin_preview::Compare::All));
        let with_compare = export_mean(&graded.project, "对比开着.mp4");
        pv.source().set_compare(None);
        let normal = export_mean(&graded.project, "照常.mp4");
        let plain = export_mean(&ed.project, "没调色.mp4");
        if let (Some(a), Some(b), Some(c)) = (with_compare, normal, plain) {
            assert!((a - b).abs() < 1.0, "对比开着导出的 {a} 跟照常导出的 {b} 不一样");
            assert!(c - a > 20.0, "导出没调色：{a} vs 没调色的 {c}");
        }
        pv.compare("p", true, Some("c1".into())).unwrap();
        pv.show("p", ed.project.clone(), t.path());
        pv.compare("p", true, None).unwrap();
        pv.closed("p");
        assert!(pv.compare("别的", true, None).is_err());
        let q = pv.source().quads_at(1_000_000);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].0 .0, "c1");
        let want = [[0.0, 0.0], [360.0, 0.0], [360.0, 640.0], [0.0, 640.0]];
        for (got, w) in q[0].1.iter().zip(want) {
            assert!((got[0] - w[0]).abs() < 1.0 && (got[1] - w[1]).abs() < 1.0, "{:?}", q[0].1);
        }

        let road = yunxin_templates::templates()
            .into_iter()
            .find(|t| t.id == "road")
            .unwrap();
        let len = (road.beats * road.music.beat * 1e6) as i64;
        let mid = 2_000_000
            + ((road.slots[0].start + road.slots[0].beats / 2.0) * road.music.beat * 1e6) as i64;
        let with = |path: &str| {
            let mut e = ed.clone();
            let op: yunxin_core::Op = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c2", "start": 2_000_000, "src_in": 0, "src_out": len,
                "source": {"type": "template", "template": "road", "duration": len, "params": {"fill": {"media": [{"path": path, "video": true, "secs": 2.0}]}}}}}))
            .unwrap();
            e.apply(&[op], "放模板").unwrap();
            pv.source().set_project(e.project, None);
            pv.source().frame_at(mid, Want::Still, 360, 640).unwrap();
            pv.source().last_error()
        };
        assert!(with("/没有/这个.mp4").is_some(), "路径不对应该报出来");
        let abs = clip.display().to_string();
        assert_eq!(with(&abs), None, "完整路径的素材没画出来");

        let mut only =
            yunxin_core::Editor::new(Project::new(360, 640, yunxin_core::Fps::new(30, 1)));
        let op: yunxin_core::Op = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": len,
            "source": {"type": "template", "template": "road", "duration": len, "params": {"fill": {"media": [{"path": abs, "video": true, "secs": 2.0}]}}}}}))
        .unwrap();
        only.apply(&[op], "放模板").unwrap();
        assert_eq!(
            cover_time(&only.project),
            (road.cover * road.music.beat * 1e6) as Us
        );
        let png = t.path().join("cover.png");
        pv.cover(&only.project, t.path(), &png).unwrap();
        let bytes = std::fs::metadata(&png).unwrap().len();
        assert!(bytes > 8_000, "封面像是空白（{bytes} 字节）");
    }

    #[test]
    fn switching_drafts_rejects_late_frames_from_old_player() {
        use crate::busy_tests::until;
        let Ok(tools) = yunxin_media::Tools::locate(None) else { return };
        let Ok(mut pv) = Preview::new(Arc::new(|_: &str, _| {}), tools, &[]) else { return };
        pv.audio_device = false;
        let pv = Arc::new(pv);
        let t = tempfile::tempdir().unwrap();
        let solid_draft = |w: u32, h: u32, color: &str| {
            Project::from_json(&json!({
                "version": 1,
                "stage": {"width": w, "height": h, "fps": {"num": 30, "den": 1}},
                "tracks": [{"id": "t1", "kind": "video", "main": true, "clips": [{
                    "id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000,
                    "source": {"type": "solid", "color": color}
                }]}]
            }).to_string()).unwrap()
        };
        struct SizeRec(Mutex<Vec<(u32, u32, Us, bool)>>);
        impl FrameSink for SizeRec {
            fn present(&self, f: &Arc<yunxin_preview::Frame>, at: Us, full: bool) -> bool {
                self.0.lock().unwrap().push((f.width, f.height, at, full));
                true
            }
        }
        let rec = Arc::new(SizeRec(Mutex::new(Vec::new())));
        pv.set_sink(rec.clone());
        let a = solid_draft(120, 200, "#FF0000");
        let b = solid_draft(240, 160, "#0000FF");
        pv.show("A", a, t.path());
        until("草稿 A 上屏", || rec.0.lock().unwrap().contains(&(120, 200, 0, true)));
        let old_gen = lock(&pv.state).player_gen;
        let stale_sink = pv.guard_sink(rec.clone(), old_gen);
        let stale_frame = Arc::new(yunxin_preview::Frame::from_rgba(120, 200, vec![255; 120 * 200 * 4]));
        rec.0.lock().unwrap().clear();
        pv.show("B", b, t.path());
        assert!(!stale_sink.present(&stale_frame, 0, true));
        until("草稿 B 上屏", || rec.0.lock().unwrap().contains(&(240, 160, 0, true)));
        assert!(!stale_sink.present(&stale_frame, 0, true));
        assert!(rec.0.lock().unwrap().iter().all(|&(w, h, _, _)| (w, h) == (240, 160)));
        let gen_b = lock(&pv.state).player_gen;
        let sink_b = pv.guard_sink(rec.clone(), gen_b);
        pv.closed("B");
        rec.0.lock().unwrap().clear();
        let frame_b = Arc::new(yunxin_preview::Frame::from_rgba(240, 160, vec![255; 240 * 160 * 4]));
        assert!(!sink_b.present(&frame_b, 0, true));
        assert!(rec.0.lock().unwrap().is_empty());
    }
}

#[cfg(test)]
mod props_shell_jobs {
    use super::*;
    use crate::busy_tests::{until, Gate, WATCHDOG};

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    fn with_len(p: &Project, us: i64) -> Project {
        let mut q = p.clone();
        q.tracks[0].clips[0].src_out = us;
        q
    }

    #[test]
    fn pending_edit_is_applied_before_the_player_is_published() {
        let tools = yunxin_media::Tools::locate(None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=d=3", "-ar", "48000"])
            .arg(dir.path().join("tone.wav")).status().unwrap().success());
        let latest = Project::from_json(&json!({
            "version": 1, "stage": {"width": 64, "height": 64},
            "tracks": [{"id": "a1", "kind": "audio", "clips": [{"id": "c1", "start": 0, "src_in": 0, "src_out": 3_000_000,
                "source": {"type": "audio", "path": "tone.wav", "duration": 3_000_000}}]}]
        }).to_string()).unwrap();
        let mut initial = with_len(&latest, 1_000_000);
        initial.tracks[0].muted = true;
        let pending = with_len(&initial, 2_000_000);
        let audible = Arc::new(AtomicBool::new(false));
        let heard = audible.clone();
        let mut pv = Preview::new(Arc::new(move |_, v| {
            if v["levels"]["peak"][0].as_f64().is_some_and(|x| x > 0.01) {
                heard.store(true, Ordering::Release);
            }
        }), tools, &[]).unwrap();
        pv.audio_device = false;
        let gate = Arc::new(Gate::default());
        pv.park = Some(gate.clone());
        gate.close();
        std::thread::scope(|scope| {
            scope.spawn(|| pv.show("A", initial, dir.path()));
            until("切换中", || gate.parked());
            pv.changed("A", &pending);
            gate.open();
            until("新播放器可用", || pv.with("A", |p| assert_eq!(p.status().duration, 2_000_000)).is_ok());
            pv.changed("A", &latest);
        });
        assert_eq!(pv.source().project(), latest);
        assert_eq!(lock(&pv.state).audio_gen, 2);
        pv.with("A", |p| {
            assert_eq!(p.status().duration, 3_000_000);
            p.set_loop(Some((0, 3_000_000)));
            p.play();
        }).unwrap();
        until("最新版本有声音", || audible.load(Ordering::Acquire));
        pv.closed("A");
    }

    fn at_once<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(WATCHDOG).unwrap_or_else(|_| panic!("{what}：被预览锁挡住了"))
    }

    #[test]
    fn random_switching_matches_the_model() {
        let tools = yunxin_media::Tools::locate(None).unwrap();
        let mut pv = Preview::new(Arc::new(|_: &str, _| {}), tools.clone(), &[]).unwrap();
        pv.audio_device = false;
        let gate = Arc::new(Gate::default());
        pv.park = Some(gate.clone());
        let pv = Arc::new(pv);
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("a.mp4");
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=180x320:rate=30:duration=3", "-pix_fmt", "yuv420p"])
            .arg(&src)
            .status()
            .unwrap()
            .success());
        let names = ["A", "B", "C"];
        let drafts: Vec<(Project, PathBuf)> = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let dir = t.path().join(n);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::copy(&src, dir.join("a.mp4")).unwrap();
                let mut ed = yunxin_core::Editor::new(Project::new(180, 320, yunxin_core::Fps::new(30, 1)));
                let op: yunxin_core::Op = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0,
                    "src_out": (i as i64 + 1) * 1_000_000, "source": {"type": "video", "path": "a.mp4", "duration": 3_000_000}}})).unwrap();
                ed.apply(&[op], "放视频").unwrap();
                (ed.project, dir)
            })
            .collect();
        let load = |i: usize| {
            let (p, d) = drafts[i].clone();
            move || Ok((p, d))
        };
        let mut r = Rng(0xB202);
        let mut cur: Option<usize> = None;
        for step in 0..40 {
            let d = r.below(3) as usize;
            let ctx = format!("第 {step} 步（草稿 {}）", names[d]);
            match r.below(10) {
                0..=3 if cur == Some(d) => {
                    assert!(pv.attach(names[d], true, || unreachable!("同一个草稿又开一遍")).unwrap(), "{ctx}");
                }
                0..=1 => {
                    assert!(pv.attach(names[d], true, load(d)).unwrap(), "{ctx}");
                    cur = Some(d);
                }
                2..=3 => {
                    gate.close();
                    let (p2, l2) = (pv.clone(), load(d));
                    let switching = std::thread::spawn(move || p2.attach(names[d], true, l2).unwrap());
                    until("换草稿停在慢活半路", || gate.parked());
                    let (mut closed, mut pending) = (false, None);
                    for _ in 0..1 + r.below(5) {
                        let p = pv.clone();
                        match r.below(7) {
                            0 => assert_eq!(at_once("问放哪个", move || p.current()).as_deref(), Some(names[d]), "{ctx}"),
                            1 => assert!(at_once("跳播放头", move || p.with(names[d], |p| p.seek(500_000)).is_err()) || closed, "{ctx}：新播放器还没挂上却说打开了"),
                            2 if !closed => assert!(at_once("同一个草稿再报", move || p.attach(names[d], true, || unreachable!()).unwrap()), "{ctx}"),
                            3 => {
                                let other = names[(d + 1) % 3];
                                assert!(!at_once("旧页报 0", move || p.attach(other, false, || unreachable!()).unwrap()), "{ctx}");
                            }
                            4 => {
                                let q = with_len(&drafts[d].0, 500_000 + r.below(2_500_000) as i64);
                                if !closed {
                                    pending = Some(q.clone());
                                }
                                at_once("改草稿", move || p.changed(names[d], &q));
                            }
                            5 if r.below(3) == 0 => {
                                at_once("关草稿", move || p.closed(names[d]));
                                closed = true;
                            }
                            _ => {
                                let (w, h) = (2 + r.below(800) as u32, 2 + r.below(800) as u32);
                                at_once("报框", move || p.set_preview_size(w, h));
                            }
                        }
                    }
                    gate.open();
                    switching.join().unwrap();
                    cur = (!closed).then_some(d);
                    if let (Some(_), Some(q)) = (cur, pending) {
                        assert_eq!(yunxin_core::duration(&pv.source().project()), yunxin_core::duration(&q), "{ctx}：半路上的改动没补上");
                    }
                }
                4..=5 => {
                    let showing = cur == Some(d);
                    let got = pv.attach(names[d], false, || unreachable!("报 0 不该换草稿")).unwrap();
                    assert_eq!(got, showing, "{ctx}");
                }
                6 => {
                    pv.closed(names[d]);
                    if cur == Some(d) {
                        cur = None;
                    }
                }
                7..=8 => {
                    let q = with_len(&drafts[d].0, 500_000 + r.below(2_500_000) as i64);
                    pv.changed(names[d], &q);
                    if cur == Some(d) {
                        assert_eq!(yunxin_core::duration(&pv.source().project()), yunxin_core::duration(&q), "{ctx}：改了没跟上");
                    }
                }
                _ => pv.set_preview_size(2 + r.below(800) as u32, 2 + r.below(800) as u32),
            }
            assert_eq!(pv.current().as_deref(), cur.map(|c| names[c]), "{ctx}：放的不是模型说的那个");
            for (i, n) in names.iter().enumerate() {
                assert_eq!(pv.with(n, |_| ()).is_ok(), cur == Some(i), "{ctx}：{n} 能不能控制不对");
            }
        }
    }
}
