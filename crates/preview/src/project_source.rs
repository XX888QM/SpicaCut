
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
