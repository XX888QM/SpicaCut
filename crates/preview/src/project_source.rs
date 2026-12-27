
use crate::{Frame, FrameSource, GpuContext, TexturePool, Us, Want};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yunxin_core::Project;
use yunxin_export::MediaSources;
use yunxin_media::Tools;
use yunxin_render::{Compare, Gpu, Image, ProjectRenderer, Sources};
use yunxin_render_text::FontLib;
use yunxin_templates::gpu::TemplateSources;

type Srcs = TemplateSources<ProxySources>;

pub type ProxyLookup = Arc<dyn Fn(&Path) -> Option<PathBuf> + Send + Sync>;

const RECHECK: Duration = Duration::from_secs(2);

struct ProxySources {
    inner: MediaSources,
    lookup: Option<ProxyLookup>,
    on: bool,
    known: HashMap<String, (Option<PathBuf>, Instant)>,
}

impl ProxySources {
    fn proxy(&mut self, path: &str) -> Option<PathBuf> {
        let lookup = self.lookup.as_ref()?;
        match self.known.get(path) {
            Some((Some(p), _)) => return Some(p.clone()),
            Some((None, at)) if at.elapsed() < RECHECK => return None,
            _ => {}
        }
        let found = lookup(Path::new(path));
        self.known.insert(path.to_string(), (found.clone(), Instant::now()));
        found
    }
}

impl Sources for ProxySources {
    fn frame(&mut self, gpu: &Gpu, layer: &yunxin_core::Layer) -> Option<Arc<Image>> {
        if let (true, yunxin_core::Source::Video { path, .. }) = (self.on, &layer.source) {
            if let Some(p) = self.proxy(path) {
                let mut l = layer.clone();
                if let yunxin_core::Source::Video { path, .. } = &mut l.source {
                    *path = p.to_string_lossy().into_owned();
                }
                l.clip = yunxin_core::Id(format!("{}#proxy", layer.clip.0));
                return self.inner.frame(gpu, &l);
            }
        }
        self.inner.frame(gpu, layer)
    }
    fn image(&mut self, gpu: &Gpu, path: &str) -> Option<Arc<Image>> {
        self.inner.image(gpu, path)
    }
    fn text_file(&mut self, path: &str) -> Option<String> {
        self.inner.text_file(path)
    }
    fn handles_anim(&self, layer: &yunxin_core::Layer, anim: &str) -> bool {
        self.inner.handles_anim(layer, anim)
    }
    fn matte(&mut self, gpu: &Gpu, layer: &yunxin_core::Layer) -> Option<Arc<Image>> {
        self.inner.matte(gpu, layer)
    }
    fn face_points(&mut self, path: &str) -> Option<String> {
        self.inner.face_points(path)
    }
    fn font_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.inner.font_file(path)
    }
}
type Fonts = Arc<dyn Fn() -> FontLib + Send + Sync>;
type Rendered = Box<dyn Fn(Us, u32, u32) -> Option<Vec<u8>> + Send + Sync>;

struct Inner {
    renderer: ProjectRenderer,
    project: Project,
    dir: PathBuf,
    play: Option<((u32, u32), Srcs)>,
    still: Option<((u32, u32), Srcs)>,
    error: Option<String>,
    proxies: Option<ProxyLookup>,
    comparing: bool,
    uncrop: Option<yunxin_core::Id>,
    trial: Option<(Vec<yunxin_core::Op>, Project)>,
}

fn shown<'a>(p: &'a Project, uncrop: Option<&yunxin_core::Id>) -> std::borrow::Cow<'a, Project> {
    use yunxin_core::keyframe::Prop;
    let Some(id) = uncrop else { return std::borrow::Cow::Borrowed(p) };
    let mut q = p.clone();
    for c in q.tracks.iter_mut().flat_map(|t| t.clips.iter_mut()).filter(|c| &c.id == id) {
        c.visual.crop = yunxin_core::Crop::default();
        for k in [Prop::CropLeft, Prop::CropTop, Prop::CropRight, Prop::CropBottom] {
            c.keyframes.remove(&k);
        }
    }
    std::borrow::Cow::Owned(q)
}

pub struct ProjectSource {
    ctx: GpuContext,
    tools: Tools,
    pool: TexturePool,
    fonts: Fonts,
    inner: Mutex<Inner>,
    version: std::sync::atomic::AtomicU64,
    lost: Mutex<Vec<(yunxin_core::Id, &'static str)>>,
    rendered: Mutex<Option<Rendered>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl ProjectSource {
    pub fn new(ctx: &GpuContext, tools: Tools, fonts: impl Fn() -> FontLib + Send + Sync + 'static) -> ProjectSource {
        let gpu = Gpu::from_device(ctx.device.clone(), ctx.queue.clone());
        let mut renderer = ProjectRenderer::new(&gpu, fonts());
        renderer.set_motion_cap(Some(yunxin_render::motion_blur::PREVIEW_SAMPLES));
        let inner = Inner {
            renderer,
            project: Project::new(1080, 1920, yunxin_core::Fps::new(30, 1)),
            dir: PathBuf::new(),
            play: None,
            still: None,
            error: None,
            proxies: None,
            comparing: false,
            uncrop: None,
            trial: None,
        };
        ProjectSource { ctx: ctx.clone(), tools, pool: TexturePool::new(), fonts: Arc::new(fonts), inner: Mutex::new(inner), version: Default::default(), lost: Mutex::default(), rendered: Mutex::default() }
    }

    pub fn set_project(&self, project: Project, dir: Option<&Path>) -> Project {
        let mut i = lock(&self.inner);
        *lock(&self.rendered) = None;
        if dir.is_some() || i.project.fonts != project.fonts {
            i.renderer.reset_draft_fonts(self.fonts.as_ref());
        }
        if let Some(d) = dir {
            i.dir = d.to_path_buf();
            (i.play, i.still) = (None, None);
        }
        i.trial = if dir.is_some() { None } else { i.trial.take().and_then(|(ops, _)| yunxin_core::apply(&project, &ops).ok().map(|d| (ops, d.project))) };
        std::mem::replace(&mut i.project, project)
    }

    pub fn set_rendered(&self, get: impl Fn(Us, u32, u32) -> Option<Vec<u8>> + Send + Sync + 'static) {
        *lock(&self.rendered) = Some(Box::new(get));
    }

    pub fn set_proxies(&self, lookup: impl Fn(&Path) -> Option<PathBuf> + Send + Sync + 'static) {
        let tools = self.tools.clone();
        let lookup: ProxyLookup = Arc::new(move |path| lookup(path).filter(|p| yunxin_media::proxy_ready(&tools, p)));
        let mut guard = lock(&self.inner);
        let i = &mut *guard;
        i.play = None;
        i.proxies = Some(lookup);
        self.version.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

    pub fn set_compare(&self, compare: Option<Compare>) {
        let mut i = lock(&self.inner);
        i.comparing = compare.is_some();
        i.renderer.set_compare(compare);
        self.version.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

    pub fn set_uncrop(&self, clip: Option<yunxin_core::Id>) {
        lock(&self.inner).uncrop = clip;
        self.version.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

    pub fn set_trial(&self, ops: Option<Vec<yunxin_core::Op>>) -> Result<(), String> {
        let mut i = lock(&self.inner);
        let tried = match ops {
            Some(ops) => yunxin_core::apply(&i.project, &ops).map(|d| (ops, d.project)).map(Some).map_err(|e| e.message),
            None => Ok(None),
        };
        i.trial = tried.as_ref().ok().cloned().flatten();
        drop(i);
        self.version.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        tried.map(|_| ())
    }

    pub fn project(&self) -> Project {
        lock(&self.inner).project.clone()
    }

    pub fn output_size(project: &Project, max_w: u32, max_h: u32) -> (u32, u32) {
        let (sw, sh) = (project.stage.width.max(2), project.stage.height.max(2));
        let ratio = sw as f64 / sh as f64;
        let cap_w = (max_w.min(sw) & !1).max(2);
        let cap_h = (max_h.min(sh) & !1).max(2);
        let even = |x: f64| ((x * 0.5).round() * 2.0) as u32;
        let width = even(cap_h as f64 * ratio).clamp(2, cap_w);
        let mut best = (width, cap_h);
        let mut error = f64::INFINITY;
        for w in (2..=width).rev().step_by(2) {
            let h = even(w as f64 / ratio).clamp(2, cap_h);
            let diff = (h as f64 * ratio / w as f64 - 1.0).abs();
            if diff < error {
                best = (w, h);
                error = diff;
                if error < 0.01 { break; }
            }
        }
        best
    }

    pub fn pool(&self) -> &TexturePool {
        &self.pool
    }

    pub fn last_error(&self) -> Option<String> {
        lock(&self.inner).error.clone()
    }

    pub fn last_lost(&self) -> Vec<(yunxin_core::Id, &'static str)> {
        lock(&self.lost).clone()
    }
}

impl ProjectSource {
    fn sources(&self, dir: &Path, lookup: Option<ProxyLookup>, out: (u32, u32)) -> Srcs {
        let gpu = Gpu::from_device(self.ctx.device.clone(), self.ctx.queue.clone());
        let media = ProxySources { inner: MediaSources::new(&self.tools, dir, out), lookup, on: false, known: HashMap::new() };
        TemplateSources::new_lazy(media, gpu, self.fonts.clone(), dir, out)
    }

    pub fn quads_at(&self, t: Us) -> Vec<(yunxin_core::Id, [[f32; 2]; 4])> {
        let mut guard = lock(&self.inner);
        let i = &mut *guard;
        let out = (i.project.stage.width.max(2), i.project.stage.height.max(2));
        if i.still.as_ref().is_none_or(|s| s.0 != out) {
            i.still = Some((out, self.sources(&i.dir, i.proxies.clone(), out)));
        }
        let src = &mut i.still.as_mut().expect("刚建好").1;
        src.inner.on = false;
        let q = i.renderer.quads_at(&shown(i.trial.as_ref().map_or(&i.project, |t| &t.1), i.uncrop.as_ref()), t, src);
        (src.error, src.inner.inner.error) = (None, None);
        q
    }
}

impl FrameSource for ProjectSource {
    fn problem(&self) -> Option<String> {
        self.last_error()
    }

    fn version(&self) -> u64 {
        self.version.load(std::sync::atomic::Ordering::Acquire)
    }

    fn frame_at(&self, t: Us, want: Want, max_w: u32, max_h: u32) -> Result<Frame, String> {
        let mut guard = lock(&self.inner);
        let i = &mut *guard;
        let out = Self::output_size(&i.project, max_w, max_h);
        if want == Want::Play && !i.comparing && i.uncrop.is_none() && i.trial.is_none() {
            let (w, h) = out;
            if let Some(bytes) = lock(&self.rendered).as_ref().and_then(|get| get(t, w, h)).filter(|b| b.len() == w as usize * h as usize * 4) {
                let f = self.pool.frame(&self.ctx.device, w, h, wgpu::TextureFormat::Rgba8Unorm);
                let tex = f.texture.as_ref().expect("池里的帧有纹理");
                self.ctx.queue.write_texture(tex.as_image_copy(), &bytes, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None }, tex.size());
                i.error = None;
                lock(&self.lost).clear();
                return Ok(f);
            }
        }
        let slot = if want == Want::Still { &mut i.still } else { &mut i.play };
        if slot.as_ref().is_none_or(|s| s.0 != out) {
            *slot = Some((out, self.sources(&i.dir, i.proxies.clone(), out)));
        }
        let src = &mut slot.as_mut().expect("刚建好").1;
        src.inner.on = matches!(want, Want::Scrub | Want::Reverse);
        (src.error, src.inner.inner.error) = (None, None);
        let drawn = i.renderer.render_at(&shown(i.trial.as_ref().map_or(&i.project, |t| &t.1), i.uncrop.as_ref()), t, out, src);
        *lock(&self.lost) = i.renderer.lost();
        drawn.map_err(|e| e.0)?;
        src.inner.inner.end_frame();
        i.error = src.error.take().or_else(|| src.inner.inner.error.take()).map(|e| format!("有一层画不出来：{e}"));
        if i.error.is_none() && !i.renderer.warnings().is_empty() {
            i.error = Some(i.renderer.warnings().join("；"));
        }
        let done = i.renderer.compositor().output().ok_or("没出画面")?;
        let f = self.pool.frame(&self.ctx.device, done.width(), done.height(), done.format());
        let mut enc = self.ctx.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_texture(done.as_image_copy(), f.texture.as_ref().expect("池里的帧有纹理").as_image_copy(), done.size());
        self.ctx.queue.submit([enc.finish()]);
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::read_rgba;
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn template_fonts_load_once_per_source_on_first_use() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use yunxin_core::{Clip, Color, Fps, Source};

        let ctx = GpuContext::new().expect("模板预览回归需要可用的 GPU");
        let tools = Tools { ffmpeg: PathBuf::new(), ffprobe: PathBuf::new() };
        let loads = Arc::new(AtomicUsize::new(0));
        let count = loads.clone();
        let ps = ProjectSource::new(&ctx, tools, move || {
            count.fetch_add(1, Ordering::Relaxed);
            let mut fonts = FontLib::new();
            fonts.load_system();
            fonts
        });
        let mut plain = Project::new(128, 128, Fps::new(30, 1));
        plain.tracks[0].clips.push(Clip::new("a".into(), Source::Solid { color: Color::WHITE }, 0, 0, 1_000_000));
        for dir in ["A", "B"] {
            ps.set_project(plain.clone(), Some(Path::new(dir)));
            assert_eq!(ps.quads_at(0).len(), 1);
            for (want, size) in [(Want::Still, 128), (Want::Play, 128), (Want::Scrub, 64)] {
                ps.frame_at(0, want, size, size).unwrap();
            }
        }
        assert_eq!(loads.load(Ordering::Relaxed), 1);

        let mut edited = plain.clone();
        let template = Source::Template { template: "text:rail".into(), params: json!({}), duration: None };
        edited.tracks[0].clips.push(Clip::new("b".into(), template, 1_000_000, 0, 2_000_000));
        ps.set_project(edited, None);
        ps.frame_at(0, Want::Play, 64, 64).unwrap();
        assert_eq!(loads.load(Ordering::Relaxed), 1);
        assert_eq!(ps.quads_at(1_500_000)[0].0.as_str(), "b");
        ps.frame_at(1_500_000, Want::Still, 128, 128).unwrap();
        assert_eq!(loads.load(Ordering::Relaxed), 2);
        for want in [Want::Play, Want::Reverse] {
            ps.frame_at(1_500_000, want, 64, 64).unwrap();
            assert_eq!(ps.last_error(), None);
        }
        assert_eq!(loads.load(Ordering::Relaxed), 3);
        ps.set_project(plain, None);
        assert!(ps.quads_at(1_500_000).is_empty());
    }

    #[test]
    fn small_window_keeps_the_stage_ratio_with_even_pixel_bounds() {
        for (w, h) in [(1080, 1920), (1920, 1080), (1080, 1440), (1080, 1080), (2560, 1080)] {
            let p = Project::new(w, h, yunxin_core::Fps::new(30, 1));
            for long in 100..=720 {
                let cap = if w <= h { (long*w/h, long) } else { (long, long*h/w) };
                let (x, y) = ProjectSource::output_size(&p, cap.0, cap.1);
                assert!(x > 0 && y > 0 && x <= cap.0 && y <= cap.1 && x % 2 == 0 && y % 2 == 0);
                assert!((y as f64 * w as f64 / (x * h) as f64 - 1.0).abs() < 0.01, "{w}×{h} {cap:?} -> {x}×{y}");
                assert!(x.max(y) >= long * 9 / 10);
            }
        }
        let p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        assert_eq!(ProjectSource::output_size(&p, 83, 148), (82, 146));
    }

    #[test]
    fn reverse_matches_forward_and_pool_stays_small() {
        let (Ok(tools), Ok(ctx)) = (Tools::locate(None), GpuContext::new()) else { return };
        let dir = std::env::temp_dir().join("yx-preview-project");
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("a.mp4");
        if !clip.exists() {
            assert!(std::process::Command::new(&tools.ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=180x320:rate=30:duration=2", "-pix_fmt", "yuv420p"])
                .arg(&clip)
                .status()
                .unwrap()
                .success());
        }
        let mut ed = yunxin_core::Editor::new(Project::new(180, 320, yunxin_core::Fps::new(30, 1)));
        let op: yunxin_core::Op = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000,
            "source": {"type": "video", "path": "a.mp4", "duration": 2_000_000}}}))
        .unwrap();
        ed.apply(&[op], "放视频").unwrap();
        let ps = ProjectSource::new(&ctx, tools, FontLib::new);
        ps.set_project(ed.project.clone(), Some(&dir));
        let small = ps.frame_at(0, Want::Play, 83, 148).unwrap();
        assert_eq!((small.width, small.height), (82, 146));
        assert!(ps.last_error().is_none());
        drop(small);
        let fps = yunxin_core::Fps::new(30, 1);
        let fwd: Vec<Vec<u8>> = (0..20).map(|n| read_rgba(&ctx, ps.frame_at(fps.time_of(n), Want::Play, 180, 320).unwrap().texture.as_ref().unwrap())).collect();
        for n in (0..20).rev() {
            let f = ps.frame_at(fps.time_of(n), Want::Reverse, 180, 320).unwrap();
            let b = read_rgba(&ctx, f.texture.as_ref().unwrap());
            let diff = b.iter().zip(&fwd[n as usize]).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
            assert!(diff <= 2, "第 {n} 帧倒放和正放不一样（差 {diff}）");
        }
        assert_ne!(fwd[5], fwd[6], "相邻帧本来就该不一样");
        assert!(ps.pool().created() <= 2, "帧丢了纹理就还回池里，不该一直新建：{}", ps.pool().created());
        assert!(ps.last_error().is_none(), "{:?}", ps.last_error());
    }

    #[test]
    fn templates_and_library_stickers_show_up() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/ui/src/api/mock-media");
        let (Ok(tools), Ok(ctx)) = (Tools::locate(None), GpuContext::new()) else { return eprintln!("没有 ffmpeg 或显卡，跳过") };
        if !samples.is_dir() {
            eprintln!("没有现版样片，跳过");
            return;
        }
        let dir = std::env::temp_dir().join(format!("yx-preview-tpl-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        let road = yunxin_templates::templates().into_iter().find(|x| x.id == "road").unwrap();
        let secs = road.beats * road.music.beat;
        let mut media = Vec::new();
        for (i, p) in road.samples.iter().enumerate() {
            let name = format!("assets/{i}-{p}.jpg");
            std::fs::copy(samples.join(format!("t{}.jpg", 5 + i % 4)), dir.join(&name)).unwrap();
            media.push(json!({ "path": name }));
        }
        let us = |s: f64| (s * 1e6).round() as i64;
        let project = |template: &str| {
            Project::from_json(
                &json!({ "version": 1, "stage": { "width": 360, "height": 640, "fps": { "num": 30, "den": 1 } }, "tracks": [
                    { "id": "t1", "kind": "video", "main": true, "clips": [
                        { "id": "c1", "start": 0, "src_in": 0, "src_out": us(secs), "source": { "type": "template", "template": template, "params": { "fill": { "media": media } }, "duration": us(secs) } }] },
                    { "id": "st", "kind": "sticker", "clips": [{ "id": "s1", "start": us(1.0), "src_in": 0, "src_out": us(5.0), "source": { "type": "sticker", "name": "yx-arrow" },
                        "visual": { "transform": { "x": 83, "y": 167, "scale_x": 0.6, "scale_y": 0.6 } } }] }] })
                .to_string(),
            )
            .unwrap_or_else(|e| panic!("{}", e.message))
        };
        let ps = Arc::new(ProjectSource::new(&ctx, tools, || {
            let mut f = FontLib::new();
            f.load_system();
            f
        }));
        ps.set_project(project("road"), Some(&dir));
        let rgba = |t: f64| read_rgba(&ctx, ps.frame_at(us(t), Want::Still, 360, 640).unwrap().texture.as_ref().unwrap());
        let px = rgba(3.0);
        let red = px.chunks_exact(4).enumerate().filter(|(i, c)| i % 360 >= 180 && i / 360 >= 320 && c[0] > 160 && c[1] < 90 && c[2] < 90).count();
        assert!(red > 250, "贴纸没画出来：红像素 {red}");
        let px = rgba(1.0);
        let green = px.chunks_exact(4).filter(|c| c[1] as i32 > c[0] as i32 + 40 && c[1] as i32 > c[2] as i32 + 20).count();
        assert!(green > 1200, "road 的路牌没画出来：绿像素 {green}");
        assert!(ps.last_error().is_none(), "{:?}", ps.last_error());

        ps.set_project(project("没有这个模板"), None);
        let cfg = crate::PlayerConfig { fps: yunxin_core::Fps::new(30, 1), full_size: (360, 640), preview_size: (360, 640), duration: us(secs), workers: 1, audio_device: false, ..Default::default() };
        let player = crate::Player::new(cfg, ps.clone(), crate::silence(), Arc::new(crate::NoSink));
        player.seek(us(2.0));
        let t0 = std::time::Instant::now();
        while player.status().error.is_none() {
            assert!(t0.elapsed().as_secs() < 10, "状态里没有报错");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let e = player.status().error.unwrap();
        assert!(e.contains("画不出来") && e.contains("没有这个模板"), "{e}");
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn proxy_for_scrub_and_reverse_original_when_settled() {
        let tools = Tools::locate(None).unwrap();
        let ctx = GpuContext::new().unwrap();
        let dir = std::env::temp_dir().join(format!("yx-preview-proxy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let geq = "geq=r='128+100*sin(X/200+T*6)':g='128+100*sin(Y/150+T*4)':b='128+100*sin((X+Y)/300+T*5)'";
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c=black:s=1280x720:r=30:d=2,{geq}"), "-c:v", "libx264", "-crf", "12", "-pix_fmt", "yuv420p"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"])
            .arg(dir.join("big.mp4"))
            .status()
            .unwrap()
            .success());
        let proxy = dir.join("big.proxy.mp4");
        let o = yunxin_media::ProxyOpts { short_side: 360, ..Default::default() };
        yunxin_media::make_proxy(&tools, &dir.join("big.mp4"), &proxy, &o, &std::sync::atomic::AtomicBool::new(false), |_| {}).unwrap();
        let mut ed = yunxin_core::Editor::new(Project::new(1280, 720, yunxin_core::Fps::new(30, 1)));
        let op: yunxin_core::Op = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000,
            "source": {"type": "video", "path": "big.mp4", "duration": 2_000_000}}}))
        .unwrap();
        ed.apply(&[op], "放视频").unwrap();
        let fps = yunxin_core::Fps::new(30, 1);
        let mean = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f64).sum::<f64>() / a.len() as f64;

        let plain = ProjectSource::new(&ctx, tools.clone(), FontLib::new);
        plain.set_project(ed.project.clone(), Some(&dir));
        let grab = |ps: &ProjectSource, n: i64, w: Want| read_rgba(&ctx, ps.frame_at(fps.time_of(n), w, 1280, 720).unwrap().texture.as_ref().unwrap());
        let orig: Vec<Vec<u8>> = (13..=21).map(|n| grab(&plain, n, Want::Still)).collect();
        let at = |n: i64| &orig[(n - 13) as usize];
        assert!(mean(&grab(&plain, 15, Want::Scrub), at(15)) < 0.5, "没代理时拖动应该还是原片");

        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ps = ProjectSource::new(&ctx, tools, FontLib::new);
        ps.set_project(ed.project.clone(), Some(&dir));
        let (a2, p2) = (asked.clone(), proxy.clone());
        ps.set_proxies(move |p| {
            a2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            (p == Path::new("big.mp4")).then(|| p2.clone())
        });
        for (n, want) in [(15, Want::Scrub), (20, Want::Reverse), (19, Want::Reverse), (14, Want::Scrub)] {
            let f = grab(&ps, n, want);
            let (here, before, after) = (mean(&f, at(n)), mean(&f, at(n - 1)), mean(&f, at(n + 1)));
            eprintln!("{want:?} 第 {n} 帧：同帧差 {here:.2}，前一帧 {before:.2}，后一帧 {after:.2}");
            assert!(here > 0.05, "{want:?} 第 {n} 帧没走代理（跟原片一模一样）");
            assert!(here < 2.0, "{want:?} 第 {n} 帧代理颜色差太多：{here:.2}");
            assert!(here < before / 2.0 && here < after / 2.0, "{want:?} 第 {n} 帧错位了：同帧 {here:.2} 前 {before:.2} 后 {after:.2}");
        }
        let still = ps.frame_at(fps.time_of(17), Want::Still, 1280, 720).unwrap();
        assert_eq!((still.width, still.height), (1280, 720));
        assert!(mean(&read_rgba(&ctx, still.texture.as_ref().unwrap()), at(17)) < 0.5, "停着的帧要是原片");
        assert!(mean(&grab(&ps, 18, Want::Play), at(18)) < 0.5, "正放用原片");
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 1, "代理查法应该只问一次（有缓存）");
        let stale = dir.join("old-hdr.proxy.mp4");
        assert!(std::process::Command::new(&ps.tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=30:d=2", "-c:v", "libx264", "-x264-params", "transfer=smpte2084"])
            .arg(&stale).status().unwrap().success());
        assert!(yunxin_media::probe(&ps.tools, &stale).unwrap().video.unwrap().color.hdr);
        ps.set_proxies(move |_| Some(stale.clone()));
        assert!(mean(&grab(&ps, 15, Want::Scrub), at(15)) < 0.5);
        assert_eq!(ps.last_error(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quads_for_video_and_text() {
        let (Ok(tools), Ok(ctx)) = (Tools::locate(None), GpuContext::new()) else { return };
        let dir = std::env::temp_dir().join(format!("yx-preview-quads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=1", "-pix_fmt", "yuv420p"])
            .arg(dir.join("v.mp4"))
            .status()
            .unwrap()
            .success());
        let p = Project::from_json(
            &json!({ "version": 1, "stage": { "width": 360, "height": 640, "fps": { "num": 30, "den": 1 } }, "tracks": [
                { "id": "t1", "kind": "video", "main": true, "clips": [{ "id": "v", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "video", "path": "v.mp4", "duration": 1_000_000 } }] },
                { "id": "t2", "kind": "text", "clips": [{ "id": "x", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "text", "text": "星河租车", "style": { "size": 48 } },
                    "visual": { "transform": { "y": -200 } } }] }] })
            .to_string(),
        )
        .unwrap_or_else(|e| panic!("{}", e.message));
        let ps = ProjectSource::new(&ctx, tools, || {
            let mut f = FontLib::new();
            f.load_system();
            f
        });
        ps.set_project(p, Some(&dir));
        let made = ps.pool().created();
        let q = ps.quads_at(500_000);
        let get = |id: &str| q.iter().find(|x| x.0 .0 == id).unwrap_or_else(|| panic!("没有 {id} 的框：{q:?}")).1;
        let v = get("v");
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0;
        assert!(near(v[0], [0.0, 218.75]) && near(v[1], [360.0, 218.75]) && near(v[2], [360.0, 421.25]) && near(v[3], [0.0, 421.25]), "视频框：{v:?}");
        let x = get("x");
        let (w, h) = (x[1][0] - x[0][0], x[3][1] - x[0][1]);
        assert!(w > 100.0 && w < 360.0 && h > 30.0 && h < 120.0, "字框大小：{x:?}");
        assert!(((x[0][0] + x[1][0]) / 2.0 - 180.0).abs() < 2.0, "字框没居中：{x:?}");
        assert!(((x[0][1] + x[3][1]) / 2.0 - 120.0).abs() < 15.0, "字框高度位置不对：{x:?}");
        assert_eq!(ps.pool().created(), made, "量框不该出纹理");
        assert!(ps.last_error().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compare_shows_ungraded_then_back() {
        let (Ok(tools), Ok(ctx)) = (Tools::locate(None), GpuContext::new()) else { return };
        let project = |adjust: serde_json::Value| {
            Project::from_json(
                &json!({ "version": 1, "stage": { "width": 64, "height": 64, "fps": { "num": 30, "den": 1 } }, "tracks": [
                    { "id": "t1", "kind": "video", "main": true, "clips": [{ "id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000,
                        "source": { "type": "solid", "color": "#C04020" }, "visual": { "adjust": adjust } }] }] })
                .to_string(),
            )
            .unwrap_or_else(|e| panic!("{}", e.message))
        };
        let graded = project(json!({ "brightness": -0.6, "saturation": -1.0 }));
        let dir = std::env::temp_dir();
        let reference = |p: Project| {
            let ps = ProjectSource::new(&ctx, tools.clone(), FontLib::new);
            ps.set_project(p, Some(&dir));
            read_rgba(&ctx, ps.frame_at(500_000, Want::Still, 64, 64).unwrap().texture.as_ref().unwrap())
        };
        let (want_graded, want_plain) = (reference(graded.clone()), reference(project(json!({}))));
        let mean = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f64).sum::<f64>() / a.len() as f64;
        assert!(mean(&want_graded, &want_plain) > 20.0, "调色要看得出来");

        #[derive(Default)]
        struct Last(Mutex<Option<Arc<Frame>>>);
        impl crate::FrameSink for Last {
            fn present(&self, f: &Arc<Frame>, _: Us, full: bool) -> bool {
                if full {
                    *self.0.lock().unwrap() = Some(f.clone());
                }
                true
            }
        }
        let ps = Arc::new(ProjectSource::new(&ctx, tools, FontLib::new));
        ps.set_project(graded, Some(&dir));
        let last = Arc::new(Last::default());
        let cfg = crate::PlayerConfig { fps: yunxin_core::Fps::new(30, 1), full_size: (64, 64), preview_size: (64, 64), duration: 2_000_000, workers: 1, audio_device: false, ..Default::default() };
        let player = crate::Player::new(cfg, ps.clone(), crate::silence(), last.clone());
        player.seek(500_000);
        let shows = |want: &[u8], what: &str| {
            let t0 = std::time::Instant::now();
            loop {
                let f = last.0.lock().unwrap().clone();
                if let Some(f) = f {
                    if mean(&read_rgba(&ctx, f.texture.as_ref().unwrap()), want) < 1.0 {
                        return;
                    }
                }
                assert!(t0.elapsed().as_secs() < 5, "等不到{what}");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        shows(&want_graded, "调过色的画面");
        ps.set_compare(Some(Compare::All));
        shows(&want_plain, "对比：没调色的画面");
        ps.set_compare(None);
        shows(&want_graded, "关掉对比后回到调过色的画面");
        ps.set_compare(Some(Compare::Clip(yunxin_core::Id("c1".into()))));
        shows(&want_plain, "只对比这个片段");
        drop(player);
    }

    #[test]
    fn uncrop_shows_the_whole_clip_while_cropping() {
        let (Ok(tools), Ok(ctx)) = (Tools::locate(None), GpuContext::new()) else { return };
        let p = Project::from_json(
            &json!({ "version": 1, "stage": { "width": 64, "height": 64, "fps": { "num": 30, "den": 1 } }, "tracks": [
                { "id": "t1", "kind": "video", "main": true, "clips": [{ "id": "c1", "start": 0, "src_in": 0, "src_out": 1_000_000,
                    "source": { "type": "solid", "color": "#C04020" }, "visual": { "crop": { "left": 0.5 } },
                    "keyframes": { "crop_left": [{ "at": 0, "value": 0.5 }] } }] }] })
            .to_string(),
        )
        .unwrap_or_else(|e| panic!("{}", e.message));
        let ps = ProjectSource::new(&ctx, tools, FontLib::new);
        ps.set_project(p.clone(), Some(&std::env::temp_dir()));
        let left = |ps: &ProjectSource| {
            let px = read_rgba(&ctx, ps.frame_at(500_000, Want::Still, 64, 64).unwrap().texture.as_ref().unwrap());
            px[(32 * 64 + 8) * 4]
        };
        let width = |ps: &ProjectSource| { let q = ps.quads_at(500_000)[0].1; q[1][0] - q[0][0] };
        assert!(left(&ps) < 30 && (width(&ps) - 32.0).abs() < 1.0, "裁过的：左半边黑、框宽 32");
        let v0 = ps.version();
        ps.set_uncrop(Some(yunxin_core::Id("c1".into())));
        assert!(ps.version() > v0, "换了画法，播放器的旧帧要作废");
        assert!(left(&ps) > 150 && (width(&ps) - 64.0).abs() < 1.0, "裁剪时整幅画出来、框是整块");
        assert_eq!(ps.project(), p, "草稿没动");
        ps.set_uncrop(None);
        assert!(left(&ps) < 30 && (width(&ps) - 32.0).abs() < 1.0, "收起裁剪框回到裁过的样子");
    }

    #[test]
    fn trial_draws_ops_without_touching_the_draft() {
        let (Ok(tools), Ok(ctx)) = (Tools::locate(None), GpuContext::new()) else { return };
        let p = Project::from_json(
            &json!({ "version": 1, "stage": { "width": 64, "height": 64, "fps": { "num": 30, "den": 1 } }, "tracks": [
                { "id": "t1", "kind": "video", "main": true, "clips": [{ "id": "c1", "start": 0, "src_in": 0, "src_out": 1_000_000,
                    "source": { "type": "solid", "color": "#C04020" } }] }] })
            .to_string(),
        )
        .unwrap_or_else(|e| panic!("{}", e.message));
        let ps = ProjectSource::new(&ctx, tools, FontLib::new);
        ps.set_project(p.clone(), Some(&std::env::temp_dir()));
        let px = |ps: &ProjectSource| read_rgba(&ctx, ps.frame_at(500_000, Want::Still, 64, 64).unwrap().texture.as_ref().unwrap());
        let before = px(&ps);
        let green = vec![yunxin_core::Op::Set { clip: yunxin_core::Id("c1".into()), path: "/source/color".into(), value: json!("#20C040") }];
        let v0 = ps.version();
        ps.set_trial(Some(green.clone())).unwrap();
        assert!(ps.version() > v0, "换了画法，播放器的旧帧要作废");
        let tried = px(&ps);
        assert!(tried[1] > 150 && tried[0] < 60, "试看的颜色没画出来：{:?}", &tried[..4]);
        assert_eq!(ps.project(), p, "试看不许动草稿");
        let mut q = p.clone();
        q.tracks[0].clips[0].visual.opacity = 0.5;
        ps.set_project(q.clone(), None);
        assert!(px(&ps)[1] > 60 && px(&ps)[0] < 40, "草稿改了以后试看没跟上");
        ps.set_project(p.clone(), None);
        ps.set_trial(None).unwrap();
        assert!(px(&ps) == before, "收起以后跟没试看时逐字节一样");
        let bad = vec![yunxin_core::Op::Set { clip: yunxin_core::Id("nope".into()), path: "/source/color".into(), value: json!("#20C040") }];
        assert!(ps.set_trial(Some(bad)).is_err());
        assert!(px(&ps) == before);
        ps.set_trial(Some(green)).unwrap();
        ps.set_project(p.clone(), Some(&std::env::temp_dir()));
        assert!(px(&ps) == before, "换草稿以后试看要收起");
    }
}
