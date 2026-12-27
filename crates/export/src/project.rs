
use crate::job::{export, ExportJob};
use crate::settings::{Bitrate, Codec, Container, EncoderChoice, Fill, Fps, Resolution, VideoSettings};
use crate::{AudioProducer, AudioSettings, ExportError, FrameProducer, PixelFormat, Reporter, Result, Tools};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_core::{self as core, Project, Prop, Speed, TrackKind, Us};
use yunxin_media::{AudioOpts, FrameIter, FrameOpts, PixFmt};
use yunxin_render as gfx;
use yunxin_render_text::FontLib;

#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub out: PathBuf,
    pub resolution: Option<Resolution>,
    pub fps: Option<Fps>,
    pub codec: Codec,
    pub container: Container,
    pub bitrate: Bitrate,
    pub encoder: EncoderChoice,
    pub audio: Option<AudioSettings>,
    pub workers: usize,
    pub font_dirs: Vec<PathBuf>,
    pub range: Option<(Us, Us)>,
    pub frame: Option<(u32, u32)>,
    pub fill: Fill,
    pub dimensions: Option<(u32, u32)>,
    pub first_frame: Option<PathBuf>,
}

impl ExportOptions {
    pub fn new(out: impl Into<PathBuf>) -> ExportOptions {
        ExportOptions {
            out: out.into(),
            resolution: None,
            fps: None,
            codec: Codec::H264,
            container: Container::Mp4,
            bitrate: Bitrate::Recommended,
            encoder: EncoderChoice::Auto,
            audio: Some(AudioSettings::default()),
            workers: 0,
            font_dirs: Vec::new(),
            range: None,
            frame: None,
            fill: Fill::Contain,
            dimensions: None,
            first_frame: None,
        }
    }

    pub fn video_settings(&self, p: &Project) -> VideoSettings {
        let own = p.stage.fps;
        let fps = self.fps.unwrap_or(match own.as_f64() {
            f if own.num == 0 || own.den == 0 || f.is_nan() => Fps::new(30, 1),
            f if f > 120.0 => Fps::new(120, 1),
            f if f < 1.0 => Fps::new(1, 1),
            _ => own,
        });
        let (sw, sh) = (p.stage.width.max(2), p.stage.height.max(2));
        let (aw, ah) = self.frame.filter(|&(a, b)| a > 0 && b > 0).unwrap_or((sw, sh));
        let mut v = VideoSettings::preset(self.resolution.unwrap_or(Resolution::P1080), aw, ah, 30);
        v.fps = fps;
        match (self.resolution, self.frame) {
            (Some(_), _) => {}
            (None, None) => (v.width, v.height) = (sw & !1, sh & !1),
            (None, Some(_)) => {
                let even = |x: f64| ((x / 2.0).round() as u32 * 2).max(2);
                let short = sw.min(sh) as f64;
                (v.width, v.height) = if aw <= ah { (even(short), even(short * ah as f64 / aw as f64)) } else { (even(short * aw as f64 / ah as f64), even(short)) };
            }
        }
        if let Some((w, h)) = self.dimensions {
            (v.width, v.height) = (w, h);
        }
        (v.codec, v.container, v.bitrate, v.encoder, v.fill) = (self.codec, self.container, self.bitrate, self.encoder, self.fill);
        if matches!(self.bitrate, Bitrate::Cap(_)) {
            v.encoder = EncoderChoice::Software;
        }
        v
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Exported {
    pub file: PathBuf,
    pub warnings: Vec<String>,
}

pub type Notes = Arc<std::sync::Mutex<Vec<String>>>;

pub fn export_project(project: &Project, dir: &Path, o: &ExportOptions, r: &Reporter) -> Result<PathBuf> {
    export_project_full(project, dir, o, r).map(|e| e.file)
}

pub fn export_project_full(project: &Project, dir: &Path, o: &ExportOptions, r: &Reporter) -> Result<Exported> {
    let tools = Tools::locate(None)?;
    let total = core::duration(project);
    if total <= 0 {
        return Err(ExportError::Invalid("草稿是空的，没有东西可导".into()));
    }
    let (start, end) = o.range.unwrap_or((0, total));
    let end = end.min(total);
    if start < 0 || start >= end {
        return Err(ExportError::Invalid(format!("导出范围不对：{} – {}（片长 {}）", core::fmt_time(start), core::fmt_time(end), core::fmt_time(total))));
    }
    let dur = end - start;
    let video = o.video_settings(project);
    video.check()?;
    let mut key = format!("{} range={start}-{end} mask=2", content_key(project, dir));
    let first = if let Some(path) = &o.first_frame {
        use std::hash::{Hash, Hasher};
        if video.codec.rgba() {
            return Err(ExportError::Invalid("封面首帧只支持 H.264 和 HEVC".into()));
        }
        let src = yunxin_media::Source::open(&tools, path)?;
        let frame = src.frame_at(0.0, &FrameOpts { width: video.width, height: video.height, fps: None, format: PixFmt::Nv12, hw: false })?;
        if frame.data.len() != PixelFormat::Nv12.frame_len(video.width, video.height) {
            return Err(ExportError::Invalid("封面和成片的画面大小不一致".into()));
        }
        let mut hash = std::hash::DefaultHasher::new();
        frame.data.hash(&mut hash);
        key.push_str(&format!(" cover={:x}", hash.finish()));
        Some(Arc::new(frame.data))
    } else {
        None
    };
    let job = ExportJob {
        out: o.out.clone(),
        video: video.clone(),
        frames: frames_in(dur, video.fps),
        audio: if video.codec == Codec::Png { None } else { o.audio.clone() },
        key,
        workers: o.workers,
    };
    let mut shared = project.clone();
    if video.codec.alpha() {
        shared.stage.background = core::Background::Color { color: core::Color([0, 0, 0, 0]) };
    }
    let shared = Arc::new(shared);
    let gpu = gfx::Gpu::new().map_err(|e| ExportError::Invalid(format!("显卡用不了：{e}")))?;
    let notes = Notes::default();
    let make = || -> io::Result<Box<dyn FrameProducer>> {
        let mut frames = ProjectFrames::new(&tools, &gpu, shared.clone(), dir, &video, &o.font_dirs).starting_at(start).noting(notes.clone());
        frames.first = first.clone();
        Ok(Box::new(frames))
    };
    let mut audio = ProjectAudio::new(&tools, shared.clone(), dir).starting_at(start);
    export(&tools, &job, &make, Some(&mut audio), r)?;
    let warnings = notes.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(Exported { file: o.out.clone(), warnings })
}

pub(crate) fn frames_in(dur: Us, fps: Fps) -> u64 {
    let (num, den) = (fps.num.max(1) as i128, fps.den.max(1) as i128);
    ((dur.max(0) as i128 * num + den * 500_000) / (den * 1_000_000)).max(1) as u64
}

pub fn unpremultiply(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a == 0 {
            p[..3].fill(0);
        } else if a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

fn content_key(p: &Project, dir: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: &[u8]| {
        for &x in b {
            h = (h ^ x as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    eat(p.to_json().as_bytes());
    for path in media_paths(&p.tracks) {
        eat(path.as_bytes());
        if let Ok(m) = std::fs::metadata(dir.join(&path)) {
            eat(&m.len().to_le_bytes());
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
            eat(&t.to_le_bytes());
        }
    }
    format!("{h:016x}")
}

fn json_paths(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                match x {
                    serde_json::Value::String(s) if k == "path" => out.push(s.clone()),
                    _ => json_paths(x, out),
                }
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| json_paths(x, out)),
        _ => {}
    }
}

fn media_paths(tracks: &[core::Track]) -> Vec<String> {
    let mut out = Vec::new();
    for c in tracks.iter().flat_map(|t| &t.clips) {
        match &c.source {
            core::Source::Video { path, .. } | core::Source::Image { path } | core::Source::Audio { path, .. } | core::Source::Freeze { path, .. } => out.push(path.clone()),
            core::Source::Sticker { name } => out.push(name.clone()),
            core::Source::Compound { tracks } => out.extend(media_paths(tracks)),
            core::Source::Template { params, .. } => json_paths(params, &mut out),
            _ => {}
        }
        out.extend(c.visual.lut.clone());
    }
    out
}


const BACK_WINDOW: f64 = 0.5;

struct VideoDec {
    src: yunxin_media::Source,
    opts: FrameOpts,
    iter: Option<FrameIter>,
    cur: yunxin_media::Frame,
    window: Vec<yunxin_media::Frame>,
    window_until: f64,
    dur: f64,
    image: Option<Arc<gfx::Image>>,
    uploaded: f64,
    matrix: gfx::YuvMatrix,
    full: bool,
}

type Fail = std::result::Result<(), String>;

pub fn mask_rate_matches(v: &yunxin_media::VideoInfo, mask_fps: f64) -> bool {
    if !mask_fps.is_finite() || mask_fps <= 0.0 {
        return false;
    }
    (mask_fps - v.fps).abs() <= 1e-6 || [24_000, 30_000, 48_000, 60_000, 120_000].into_iter().any(|num| {
        let rate = num as f64 / 1001.0;
        let decimal = (rate * 1000.0).round() / 1000.0;
        let matches = |x: f64| (x - rate).abs() <= 1e-6 || (x - decimal).abs() <= 1e-6;
        matches(v.fps) && matches(mask_fps)
    })
}

fn check_mask(src: &yunxin_media::Source, m: Us, mask: Option<(f64, bool)>, decoded: Option<f64>) -> Fail {
    let Some((fps, scanned)) = mask else { return Ok(()) };
    let end = core::secs(src.video_duration());
    let frame = if decoded.is_some() { core::video_frame } else { core::still_frame };
    let wanted = frame(m, src.fps(), Some(end));
    if !src.info().video.as_ref().is_some_and(|v| mask_rate_matches(v, fps)) || frame(m, fps, Some(end)) != wanted {
        return Err("打码帧率跟素材对不上，请重新打码".into());
    }
    let held = decoded.is_some_and(|t| (t * src.fps()).round() < wanted);
    if !scanned && (held || (end > 0 && end < core::secs(src.info().duration) && m >= end)) {
        return Err("声音比画面长，停留的尾帧没扫过，请重新打码".into());
    }
    Ok(())
}

impl VideoDec {
    fn open(tools: &Tools, path: &Path, out: (u32, u32)) -> std::result::Result<VideoDec, String> {
        let src = yunxin_media::Source::open(tools, path).map_err(|e| format!("{}：{e}", path.display()))?;
        let v = src.info().video.as_ref().ok_or_else(|| format!("{}：没有画面", path.display()))?;
        let (w, h) = v.fit_within(out.0, out.1);
        let color = src.color();
        let matrix = match color.matrix {
            yunxin_media::Matrix::Bt601 => gfx::YuvMatrix::Bt601,
            yunxin_media::Matrix::Bt709 => gfx::YuvMatrix::Bt709,
            yunxin_media::Matrix::Bt2020 => gfx::YuvMatrix::Bt2020,
        };
        Ok(VideoDec {
            dur: src.video_duration(),
            src,
            opts: FrameOpts { width: w, height: h, fps: None, format: PixFmt::Nv12, hw: cfg!(target_os = "macos") },
            iter: None,
            cur: blank(w, h),
            window: Vec::new(),
            window_until: 0.0,
            image: None,
            uploaded: f64::NAN,
            matrix,
            full: color.full_range,
        })
    }

    fn seek(&mut self, m: f64) -> Fail {
        let fps = self.src.fps();
        let frame = core::video_frame(core::secs(m), fps, Some(core::secs(self.dur)));
        let m = frame / fps;
        let current = (self.cur.t * fps).round();
        if self.cur.t >= 0.0 && frame == current {
            return Ok(());
        }
        let past_end = self.window_until.is_infinite() && self.window.last().is_some_and(|f| (f.t * fps).round() <= frame);
        if past_end || (frame < current && m > self.cur.t - 2.0) {
            return self.seek_back(frame, fps);
        }
        let err = |e: yunxin_media::MediaError| e.to_string();
        if self.iter.is_none() || frame < current || m > self.cur.t + 2.0 {
            self.iter = Some(self.src.frames(m, self.dur.max((frame + 1.0) / fps), &self.opts).map_err(err)?);
            self.cur.t = -1.0;
        }
        let it = self.iter.as_mut().unwrap();
        loop {
            if !it.read_into(&mut self.cur).map_err(err)? {
                if !self.src.info().video_end_guessed {
                    return Err(format!("素材在 {m:.3} 秒没有画面"));
                }
                if self.cur.t >= 0.0 && (self.cur.t * fps).round() < frame {
                    return Ok(());
                }
                return self.seek_back(frame, fps);
            }
            if (self.cur.t * fps).round() == frame {
                return Ok(());
            }
        }
    }

    fn seek_back(&mut self, frame: f64, fps: f64) -> Fail {
        let loose = self.src.info().video_end_guessed;
        let covered = self.window.first().is_some_and(|f| (f.t * fps).round() <= frame) && frame <= self.window_until;
        if !covered {
            let err = |e: yunxin_media::MediaError| e.to_string();
            let (w, h) = (self.opts.width, self.opts.height);
            let mut back = BACK_WINDOW;
            loop {
                let first = (frame - (back * fps).floor()).max(0.0);
                let mut it = self.src.frames(first / fps, (frame + 1.0) / fps, &self.opts).map_err(err)?;
                let last_only = back > BACK_WINDOW;
                let mut n = 0;
                loop {
                    let slot = if last_only { n % 2 } else { n };
                    if slot == self.window.len() {
                        self.window.push(blank(w, h));
                    }
                    if !it.read_into(&mut self.window[slot]).map_err(err)? {
                        break;
                    }
                    n += 1;
                }
                if n > 0 || first == 0.0 || !loose {
                    self.window_until = if loose && (n as f64) < frame - first + 1.0 { f64::INFINITY } else { frame };
                    if last_only && n > 0 {
                        self.window.swap(0, (n - 1) % 2);
                        n = 1;
                    }
                    self.window.truncate(n);
                    break;
                }
                back *= 2.0;
            }
        }
        let f = self.window.iter().rev().find(|f| (f.t * fps).round() <= frame).filter(|f| loose || (f.t * fps).round() == frame).ok_or_else(|| format!("素材在 {:.3} 秒没有画面", frame / fps))?;
        self.cur.t = f.t;
        self.cur.data.clone_from(&f.data);
        self.iter = None;
        Ok(())
    }

    fn upload(&mut self, gpu: &gfx::Gpu) -> std::result::Result<Arc<gfx::Image>, String> {
        if self.uploaded != self.cur.t || self.image.is_none() {
            match &self.image {
                Some(img) => img.write_nv12(gpu, &self.cur.data).map_err(|e| e.0)?,
                None => self.image = Some(Arc::new(gfx::Image::from_nv12(gpu, self.cur.width, self.cur.height, &self.cur.data, self.matrix, self.full).map_err(|e| e.0)?)),
            }
            self.uploaded = self.cur.t;
        }
        Ok(self.image.clone().unwrap())
    }
}

fn blank(w: u32, h: u32) -> yunxin_media::Frame {
    yunxin_media::Frame { t: -1.0, width: w, height: h, format: PixFmt::Nv12, data: Vec::new() }
}

pub struct MediaSources {
    tools: Tools,
    dir: PathBuf,
    out: (u32, u32),
    videos: HashMap<String, VideoDec>,
    stills: HashMap<String, Arc<gfx::Image>>,
    used: Vec<String>,
    pub error: Option<String>,
}

impl MediaSources {
    pub fn new(tools: &Tools, dir: &Path, out: (u32, u32)) -> MediaSources {
        MediaSources { tools: tools.clone(), dir: dir.to_path_buf(), out, videos: HashMap::new(), stills: HashMap::new(), used: Vec::new(), error: None }
    }

    pub fn end_frame(&mut self) {
        let used = std::mem::take(&mut self.used);
        self.videos.retain(|k, _| used.contains(k));
    }

    fn fail<T>(&mut self, r: std::result::Result<T, String>) -> Option<T> {
        r.map_err(|e| {
            self.error.get_or_insert(e);
        })
        .ok()
    }

    fn video(&mut self, gpu: &gfx::Gpu, clip: &str, path: &str, m: Us, mask: Option<(f64, bool)>) -> std::result::Result<Arc<gfx::Image>, String> {
        let key = &format!("{clip}\n{path}");
        if !self.videos.contains_key(key) {
            let d = VideoDec::open(&self.tools, &self.dir.join(path), self.out)?;
            self.videos.insert(key.to_string(), d);
        }
        self.used.push(key.to_string());
        let d = self.videos.get_mut(key).unwrap();
        if let Err(e) = d.seek(core::to_secs(m)) {
            self.videos.remove(key);
            return Err(e);
        }
        check_mask(&d.src, m, mask, Some(d.cur.t))?;
        d.upload(gpu)
    }

    fn still(&mut self, gpu: &gfx::Gpu, path: &str, at: Option<Us>, mask: Option<(f64, bool)>) -> std::result::Result<Arc<gfx::Image>, String> {
        let key = format!("{path}@{at:?}:{mask:?}");
        if let Some(i) = self.stills.get(&key) {
            return Ok(i.clone());
        }
        let full = if Path::new(path).is_absolute() { PathBuf::from(path) } else { self.dir.join(path) };
        let src = yunxin_media::Source::open(&self.tools, &full).map_err(|e| format!("{}：{e}", full.display()))?;
        check_mask(&src, at.unwrap_or(0), mask, None)?;
        let (w, h) = src.info().video.as_ref().ok_or_else(|| format!("{}：没有画面", full.display()))?.fit_within(self.out.0, self.out.1);
        let seek = at.map_or(0.0, |m| core::still_frame(m, src.fps(), Some(core::secs(src.video_duration()))) / src.fps());
        let f = src.frame_at(seek, &FrameOpts { width: w, height: h, fps: None, format: PixFmt::Rgba, hw: false }).map_err(|e| e.to_string())?;
        let img = Arc::new(gfx::Image::from_rgba8(gpu, f.width, f.height, &f.data, false));
        self.stills.insert(key, img.clone());
        Ok(img)
    }
}

impl gfx::Sources for MediaSources {
    fn frame(&mut self, gpu: &gfx::Gpu, layer: &core::Layer) -> Option<Arc<gfx::Image>> {
        let mask = layer.mask_fps.map(|fps| (fps, layer.mask_scanned));
        let r = match &layer.source {
            core::Source::Video { path, .. } => self.video(gpu, &layer.clip.0, path, layer.source_time, mask),
            core::Source::Image { path } => self.still(gpu, path, None, None),
            core::Source::Freeze { path, at } => self.still(gpu, path, Some(*at), mask),
            core::Source::Sticker { name } => self.still(gpu, name, None, None),
            _ => return None,
        };
        self.fail(r)
    }
    fn image(&mut self, gpu: &gfx::Gpu, path: &str) -> Option<Arc<gfx::Image>> {
        let r = self.still(gpu, path, None, None);
        self.fail(r)
    }
    fn text_file(&mut self, path: &str) -> Option<String> {
        let r = std::fs::read_to_string(self.dir.join(path)).map_err(|e| format!("{path}：{e}"));
        self.fail(r)
    }
    fn matte(&mut self, gpu: &gfx::Gpu, layer: &core::Layer) -> Option<Arc<gfx::Image>> {
        let (file, at) = layer.matte.as_ref()?;
        if file.ends_with(".png") {
            return self.still(gpu, file, None, None).ok();
        }
        self.video(gpu, &format!("{}#matte", layer.clip.0), file, *at, None).ok()
    }
    fn face_points(&mut self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(path)).ok()
    }
    fn font_file(&mut self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(path)).ok()
    }
}

pub struct ProjectFrames {
    first: Option<Arc<Vec<u8>>>,
    project: Arc<Project>,
    fps: Fps,
    alpha: bool,
    rgba: bool,
    out: (u32, u32),
    pic: (u32, u32),
    render_size: Option<(u32, u32)>,
    fit: gfx::Fit,
    start: Us,
    renderer: gfx::ProjectRenderer,
    sources: yunxin_templates::gpu::TemplateSources<MediaSources>,
    notes: Notes,
}

impl ProjectFrames {
    pub fn new(tools: &Tools, gpu: &gfx::Gpu, project: Arc<Project>, dir: &Path, video: &VideoSettings, font_dirs: &[PathBuf]) -> ProjectFrames {
        let fonts = || {
            let mut f = FontLib::new();
            f.load_system();
            for d in font_dirs {
                f.load_dir(d, true);
            }
            f
        };
        let out = (video.width, video.height);
        let stage = (project.stage.width, project.stage.height);
        let pic = picture_size(stage, out, video.fill);
        let size = render_size(stage, pic);
        let fit = match video.fill {
            Fill::Contain => gfx::Fit::Contain,
            Fill::Cover => gfx::Fit::Cover,
        };
        let render_size = (size.0.max(size.1) <= gpu.device.limits().max_texture_dimension_2d).then_some(size);
        let size = render_size.unwrap_or(out);
        let sources = yunxin_templates::gpu::TemplateSources::new(MediaSources::new(tools, dir, size), gpu, fonts(), dir, size);
        let mut renderer = gfx::ProjectRenderer::new(gpu, fonts());
        renderer.set_frame_rate(Some(video.fps));
        ProjectFrames { first: None, project, fps: video.fps, alpha: video.codec.alpha(), rgba: video.codec.rgba(), out, pic, render_size, fit, start: 0, renderer, sources, notes: Notes::default() }
    }

    pub fn noting(mut self, notes: Notes) -> Self {
        self.notes = notes;
        self
    }

    pub fn warnings(&self) -> Vec<String> {
        self.notes.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn starting_at(mut self, start: Us) -> Self {
        self.start = start;
        self
    }

    fn draw(&mut self, index: u64, out: &mut [u8]) -> std::result::Result<(), String> {
        let t: Us = self.start + self.fps.time_of(index as i64);
        let size = self.render_size.ok_or("画面尺寸超出显卡上限")?;
        self.renderer.render_at(&self.project, t, size, &mut self.sources).map_err(|e| e.0)?;
        if !self.renderer.warnings().is_empty() {
            let mut n = self.notes.lock().unwrap_or_else(|e| e.into_inner());
            for w in self.renderer.warnings() {
                if !n.contains(w) {
                    n.push(w.clone());
                }
            }
        }
        self.sources.inner.end_frame();
        if let Some(e) = self.sources.error.take().or_else(|| self.sources.inner.error.take()) {
            return Err(format!("第 {index} 帧画不出来：{e}"));
        }
        let c = self.renderer.compositor();
        if size != self.pic {
            let image = gfx::Image::from_texture(c.output().ok_or("合成器没有输出画面")?.clone());
            let (w, h) = self.pic;
            let mut layer = gfx::Layer::new(gfx::Source::Image(&image), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
            layer.fit = self.fit;
            let mut frame = gfx::Frame::new(w, h).with(layer);
            if self.alpha {
                frame.background = gfx::Background::Color([0.0; 4]);
            }
            c.render(&frame).map_err(|e| e.0)?;
        }
        let px = if self.rgba { c.read_rgba() } else { c.read_nv12() }.map_err(|e| e.0)?;
        let fmt = if self.rgba { PixelFormat::Rgba } else { PixelFormat::Nv12 };
        if px.len() != fmt.frame_len(self.pic.0, self.pic.1) || out.len() != fmt.frame_len(self.out.0, self.out.1) {
            return Err(format!("合成器给的帧大小 {} 跟要的 {} 不一样", px.len(), out.len()));
        }
        if self.pic == self.out {
            out.copy_from_slice(&px);
        } else {
            place(&px, self.pic, out, self.out, fmt, self.alpha);
        }
        if self.alpha {
            unpremultiply(out);
        }
        Ok(())
    }
}

const ASPECT_TOLERANCE: f32 = 0.01;

fn matches_stage(stage: (u32, u32), size: (u32, u32)) -> bool {
    let k = size.0 as f32 / stage.0.max(1) as f32;
    (size.1 as f32 / stage.1.max(1) as f32 - k).abs() <= k * ASPECT_TOLERANCE
}

fn even(x: f64) -> u32 {
    (((x / 2.0).round() * 2.0) as u32 & !1).max(2)
}

pub fn render_size(stage: (u32, u32), pic: (u32, u32)) -> (u32, u32) {
    if matches_stage(stage, pic) {
        return pic;
    }
    let (sw, sh) = (stage.0.max(1) as f64, stage.1.max(1) as f64);
    let limit = (1.0 / ASPECT_TOLERANCE) as u32 + 2;
    for short in (pic.0.min(pic.1)..=limit).step_by(2) {
        let long = even(short as f64 * sw.max(sh) / sw.min(sh));
        let size = if sw >= sh { (long, short) } else { (short, long) };
        if size.0 >= pic.0 && size.1 >= pic.1 && matches_stage(stage, size) {
            return size;
        }
    }
    pic
}

pub fn picture_size(stage: (u32, u32), out: (u32, u32), fill: Fill) -> (u32, u32) {
    let (sw, sh) = (stage.0.max(1) as f64, stage.1.max(1) as f64);
    let (w, h) = (out.0 as f64, out.1 as f64);
    if matches_stage(stage, out) {
        return out;
    }
    let k = match fill {
        Fill::Contain => (w / sw).min(h / sh),
        Fill::Cover => (w / sw).max(h / sh),
    };
    (even(sw * k), even(sh * k))
}

fn place(src: &[u8], pic: (u32, u32), dst: &mut [u8], out: (u32, u32), fmt: PixelFormat, alpha: bool) {
    let (pw, ph, w, h) = (pic.0 as usize, pic.1 as usize, out.0 as usize, out.1 as usize);
    let off = |a: usize, b: usize| ((a.saturating_sub(b)) / 2) & !1;
    let (dx, dy, sx, sy) = (off(w, pw), off(h, ph), off(pw, w), off(ph, h));
    let (cw, ch) = (pw.min(w), ph.min(h));
    match fmt {
        PixelFormat::Rgba => {
            for p in dst.chunks_exact_mut(4) {
                p.copy_from_slice(&[0, 0, 0, if alpha { 0 } else { 255 }]);
            }
            for y in 0..ch {
                let s = ((sy + y) * pw + sx) * 4;
                let d = ((dy + y) * w + dx) * 4;
                dst[d..d + cw * 4].copy_from_slice(&src[s..s + cw * 4]);
            }
        }
        PixelFormat::Nv12 => {
            let (y_dst, uv_dst) = dst.split_at_mut(w * h);
            y_dst.fill(16);
            uv_dst.fill(128);
            let (y_src, uv_src) = src.split_at(pw * ph);
            for y in 0..ch {
                let s = (sy + y) * pw + sx;
                let d = (dy + y) * w + dx;
                y_dst[d..d + cw].copy_from_slice(&y_src[s..s + cw]);
            }
            for y in 0..ch / 2 {
                let s = (sy / 2 + y) * pw + sx;
                let d = (dy / 2 + y) * w + dx;
                uv_dst[d..d + cw].copy_from_slice(&uv_src[s..s + cw]);
            }
        }
    }
}

impl FrameProducer for ProjectFrames {
    fn format(&self) -> PixelFormat {
        if self.rgba {
            PixelFormat::Rgba
        } else {
            PixelFormat::Nv12
        }
    }
    fn frame(&mut self, index: u64, out: &mut [u8]) -> io::Result<()> {
        if index == 0 {
            if let Some(first) = &self.first {
                out.copy_from_slice(first);
                return Ok(());
            }
        }
        self.draw(index, out).map_err(io::Error::other)
    }
}


pub struct ProjectAudio {
    tools: Tools,
    project: Arc<Project>,
    dir: PathBuf,
    mixer: Option<yunxin_audio::mixer::Mixer>,
    offset: i64,
}

impl ProjectAudio {
    pub fn new(tools: &Tools, project: Arc<Project>, dir: &Path) -> ProjectAudio {
        ProjectAudio { tools: tools.clone(), project, dir: dir.to_path_buf(), mixer: None, offset: 0 }
    }

    pub fn starting_at(mut self, start: Us) -> Self {
        self.offset = yunxin_audio::frames_of(start, yunxin_audio::RATE);
        self
    }
}

impl AudioProducer for ProjectAudio {
    fn read(&mut self, at: u64, out: &mut [f32]) -> io::Result<()> {
        if self.mixer.is_none() {
            self.mixer = Some(build_mixer(&self.tools, &self.project, &self.dir).map_err(io::Error::other)?);
        }
        self.mixer.as_mut().unwrap().render(self.offset + at as i64, out);
        Ok(())
    }
}

#[derive(Default)]
pub struct AudioCache {
    pcm: HashMap<String, Arc<[f32]>>,
    has_audio: HashMap<String, bool>,
    made: usize,
}

impl AudioCache {
    pub fn len(&self) -> usize {
        self.pcm.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pcm.is_empty()
    }
    pub fn made(&self) -> usize {
        self.made
    }
}

fn file_print(file: &Path) -> String {
    let m = std::fs::metadata(file).ok();
    let t = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    format!("{}\n{}\n{t}", file.display(), m.map_or(0, |m| m.len()))
}

pub fn build_mixer(tools: &Tools, p: &Project, dir: &Path) -> std::result::Result<yunxin_audio::mixer::Mixer, String> {
    build_mixer_cached(tools, p, dir, &mut AudioCache::default())
}

pub fn build_mixer_cached(tools: &Tools, p: &Project, dir: &Path, cache: &mut AudioCache) -> std::result::Result<yunxin_audio::mixer::Mixer, String> {
    let mut used: Vec<String> = Vec::new();
    let m = mix_tracks(tools, &p.tracks, dir, cache, &mut used, 0)?;
    cache.pcm.retain(|k, _| used.contains(k));
    Ok(m)
}

type Raw<'a> = Box<dyn FnOnce() -> std::result::Result<Vec<f32>, String> + 'a>;

const MAX_NEST: usize = 8;

fn mix_tracks(tools: &Tools, tracks: &[core::Track], dir: &Path, cache: &mut AudioCache, used: &mut Vec<String>, depth: usize) -> std::result::Result<yunxin_audio::mixer::Mixer, String> {
    use yunxin_audio::{frames_of, mixer, RATE};
    let mut m = mixer::Mixer::new();
    let silent = Reporter::silent();
    let solo = tracks.iter().any(|t| t.solo);
    for track in tracks.iter().filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Audio) && !t.hidden && !t.muted && (!solo || t.solo)) {
        for c in track.clips.iter().filter(|c| !c.disabled && !c.audio.muted && c.audio.volume > 0.0) {
            let len = frames_of(c.len(), RATE).max(0) as usize;
            let speed = serde_json::to_string(&c.speed).unwrap_or_default();
            let how = format!("{}-{}\n{speed}\n{}\n{}\n{:?}\n{len}", c.src_in, c.src_out, c.reverse, c.audio.denoise, c.audio.voice);
            let (key, raw): (String, Raw) = match &c.source {
                core::Source::Video { path, .. } | core::Source::Audio { path, .. } => {
                    let stream = if let core::Source::Audio { stream, .. } = &c.source { *stream } else { None };
                    let file = dir.join(path);
                    let print = file_print(&file);
                    if !*cache.has_audio.entry(print.clone()).or_insert_with(|| yunxin_media::probe(tools, &file).map(|i| i.audio.is_some()).unwrap_or(false)) {
                        continue;
                    }
                    let mut o = AudioOpts::new(RATE, 2);
                    (o.from, o.to) = (c.src_in as f64 / 1e6, Some(c.src_out as f64 / 1e6));
                    (format!("{print}\n{stream:?}\n{how}"), Box::new(move || decode(tools, &file, &o, stream)))
                }
                core::Source::Compound { tracks: inner } if depth < MAX_NEST => {
                    let mark = used.len();
                    let sub = mix_tracks(tools, inner, dir, cache, used, depth + 1)?;
                    if sub.clips.is_empty() {
                        continue;
                    }
                    let inside = fnv(&[serde_json::to_string(inner).unwrap_or_default().as_bytes(), used[mark..].join("\u{1}").as_bytes()]);
                    let (from, n) = (frames_of(c.src_in, RATE), frames_of(c.src_len(), RATE).max(0) as usize);
                    let mut sub = sub;
                    (format!("复合片段 {inside}\n{how}"), Box::new(move || {
                        let mut x = vec![0f32; n * 2];
                        sub.render(from, &mut x);
                        Ok(x)
                    }))
                }
                _ => continue,
            };
            used.push(key.clone());
            let data = match cache.pcm.get(&key) {
                Some(d) => d.clone(),
                None => {
                    let d: Arc<[f32]> = clip_pcm(raw()?, c, len, &silent)?.into();
                    cache.made += 1;
                    cache.pcm.insert(key, d.clone());
                    d
                }
            };
            let mut clip = mixer::Clip::new(Box::new(mixer::Pcm { data, channels: 2 }), frames_of(c.start, RATE), 0, len);
            clip.gain = c.audio.volume as f32;
            (clip.fade_in, clip.fade_out) = (c.audio.fade_in, c.audio.fade_out);
            if let Some(keys) = c.keyframes.get(&Prop::Volume) {
                clip.keys = keys
                    .iter()
                    .filter_map(|kf| {
                        let t = c.time_of_moment(kf.at.clamp(c.src_in, c.src_out))?;
                        Some(yunxin_audio::envelope::Key { t: t - c.start, gain: kf.value as f32, ease: kf.ease })
                    })
                    .collect();
                clip.keys.sort_by_key(|k| k.t);
            }
            m.clips.push(clip);
        }
    }
    Ok(m)
}

fn fnv(parts: &[&[u8]]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in parts.iter().flat_map(|p| p.iter()) {
        h = (h ^ x as u64).wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

fn decode(tools: &Tools, file: &Path, o: &AudioOpts, stream: Option<u32>) -> std::result::Result<Vec<f32>, String> {
    match stream {
        Some(n) if n > 0 => decode_stream(tools, file, o, n),
        _ => yunxin_media::decode_audio(tools, file, o).map_err(|e| format!("{}：{e}", file.display())),
    }
}

fn clip_pcm(mut x: Vec<f32>, c: &core::Clip, len: usize, silent: &Reporter) -> std::result::Result<Vec<f32>, String> {
    use yunxin_audio::RATE;
    let plain = matches!(c.speed, Speed::Constant(s) if (s - 1.0).abs() < 1e-9) && !c.reverse;
    if !plain {
        let map = |f: f64| {
            let local = (f * 1e6 / RATE as f64).round() as Us;
            (c.moment_at(c.start + local) - c.src_in) as f64 * RATE as f64 / 1e6
        };
        x = yunxin_audio::stretch::stretch_map(&x, 2, RATE, len, map, silent).map_err(|e| e.message)?;
    }
    x.resize(len * 2, 0.0);
    if c.audio.denoise {
        x = yunxin_audio::denoise::denoise(&x, 2, 1.0, silent).map_err(|e| e.message)?;
    }
    if let Some(name) = c.audio.voice.as_deref() {
        let v = yunxin_audio::voice::Voice::from_id(name).ok_or_else(|| format!("不认得的变声：{name}"))?;
        x = yunxin_audio::voice::apply(v, &x, 2, RATE, silent).map_err(|e| e.message)?;
        x.resize(len * 2, 0.0);
    }
    Ok(x)
}

fn decode_stream(tools: &Tools, file: &Path, o: &AudioOpts, n: u32) -> std::result::Result<Vec<f32>, String> {
    let mut cmd = std::process::Command::new(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-ss", &format!("{:.6}", o.from)]);
    if let Some(to) = o.to {
        cmd.args(["-t", &format!("{:.6}", (to - o.from).max(0.0))]);
    }
    cmd.arg("-i").arg(file).args(["-map", &format!("0:a:{n}"), "-vn", "-f", "f32le", "-ac", "2", "-ar", "48000", "-"]);
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("{} 第 {n} 条音轨：{}", file.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeking_far_past_the_last_frame_keeps_only_that_frame() {
        let t = Tools::locate(None).unwrap();
        let d = std::env::temp_dir().join(format!("yx-export-far-tail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ok = std::process::Command::new(&t.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "nullsrc=s=64x64:r=30:d=2,geq=lum='16+3*N':cb=128:cr=128", "-f", "lavfi", "-i", "sine=d=12"])
            .args(["-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p", "-c:a", "aac"])
            .arg(d.join("tagged.mkv"))
            .status()
            .unwrap();
        assert!(ok.success());
        let mut bytes = std::fs::read(d.join("tagged.mkv")).unwrap();
        let mut renamed = 0;
        for i in 0..bytes.len() - 8 {
            if &bytes[i..i + 8] == b"DURATION" {
                bytes[i] = b'X';
                renamed += 1;
            }
        }
        assert!(renamed > 0);
        std::fs::write(d.join("untagged.mkv"), bytes).unwrap();
        let mut dec = VideoDec::open(&t, &d.join("untagged.mkv"), (64, 64)).unwrap();
        dec.seek(11.0).unwrap();
        let luma = dec.cur.data[..64 * 64].iter().map(|&v| v as f64).sum::<f64>() / 4096.0;
        assert_eq!((dec.cur.t * 30.0).round(), 59.0);
        assert!((luma - 193.0).abs() <= 5.0, "亮度 {luma:.1}，第 59 帧应约 193");
        assert!(dec.window.len() <= 16, "手上留了 {} 帧", dec.window.len());
        let _ = std::fs::remove_dir_all(&d);
    }
}
