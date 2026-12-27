
use crate::{Facts, Notes};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use yunxin_core::keyframe::sample;
use yunxin_core::model::{BlendMode, Crop};
use yunxin_core::{fmt_time, query, Background, Clip, Color, Ease, Fps, Project, Prop, Source, Speed, Track, TrackKind, Us};

pub(crate) const MAX_GAIN: f64 = 3.98109;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub base: u32,
    pub ntsc: bool,
}

impl Rate {
    pub(crate) fn num(self) -> i128 {
        self.base as i128 * if self.ntsc { 1000 } else { 1 }
    }
    pub(crate) fn den(self) -> i128 {
        if self.ntsc {
            1001
        } else {
            1
        }
    }
    pub fn fps(self) -> f64 {
        self.num() as f64 / self.den() as f64
    }
    pub fn frames(self, us: Us) -> i64 {
        div_round(us as i128 * self.num(), self.den() * 1_000_000)
    }
    pub fn convert(self, frames: i64, to: Rate) -> i64 {
        if self == to {
            return frames;
        }
        div_round(frames as i128 * to.num() * self.den(), to.den() * self.num())
    }
    pub fn of(fps: f64) -> Rate {
        let whole = fps.round();
        let ntsc = whole > 0.0 && (fps - whole).abs() > 0.001 && (fps - whole * 1000.0 / 1001.0).abs() < 0.01;
        Rate { base: (whole as u32).max(1), ntsc }
    }
    pub fn of_project(f: Fps) -> (Rate, bool) {
        let r = if f.den == 1001 && f.num.is_multiple_of(1000) && f.num > 0 { Rate { base: f.num / 1000, ntsc: true } } else { Rate::of(f.as_f64()) };
        (r, r.num() * f.den.max(1) as i128 == f.num as i128 * r.den())
    }
}

pub(crate) fn div_round(a: i128, b: i128) -> i64 {
    (2 * a + b).div_euclid(2 * b) as i64
}

pub(crate) fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

pub(crate) fn round6(n: f64) -> f64 {
    let r = (n * 1e6).round() / 1e6;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

pub(crate) struct File {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub frames: i64,
    measured: bool,
    pub video: Option<Pic>,
    pub audio: Option<(u32, u32)>,
    pub native: Option<Rate>,
}

pub(crate) struct Pic {
    pub w: u32,
    pub h: u32,
    pub alpha: bool,
}

pub(crate) struct Motion {
    pub scale: f64,
    pub h: f64,
    pub v: f64,
}

pub(crate) struct PClip {
    pub id: String,
    pub name: String,
    pub file: usize,
    pub start: i64,
    pub end: i64,
    pub src_in: i64,
    pub src_out: i64,
    pub enabled: bool,
    pub motion: Option<Motion>,
    pub gain: Option<f64>,
    pub speed: Option<f64>,
    pub levels: Vec<(i64, f64)>,
    pub link: Option<String>,
}

pub(crate) struct PTrack {
    pub name: String,
    pub enabled: bool,
    pub clips: Vec<PClip>,
    pub source: usize,
}

pub(crate) struct Cue {
    pub start: i64,
    pub end: i64,
    pub start_us: Us,
    pub end_us: Us,
    pub text: String,
}

pub(crate) struct PText {
    pub start: i64,
    pub end: i64,
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub enabled: bool,
    pub lane: usize,
    pub at: String,
}

pub(crate) struct PMarker {
    pub frame: i64,
    pub name: String,
    pub color: Option<Color>,
    pub id: String,
}

pub(crate) struct Overlay {
    pub clip: yunxin_core::Id,
    pub track: usize,
    pub start: i64,
    pub end: i64,
    pub path: PathBuf,
}

pub(crate) struct Plan {
    pub name: String,
    pub rate: Rate,
    pub width: u32,
    pub height: u32,
    pub frames: i64,
    pub video: Vec<PTrack>,
    pub audio: Vec<PTrack>,
    pub files: Vec<File>,
    pub markers: Vec<PMarker>,
    pub cues: Vec<Cue>,
    pub texts: Vec<PText>,
    pub overlays: Vec<Overlay>,
    pub base: Option<PathBuf>,
}

impl Plan {
    pub(crate) fn add_stems(&mut self, stems: Vec<(String, PathBuf)>) {
        for (source, (name, path)) in stems.into_iter().enumerate() {
            let file = self.files.len();
            self.files.push(File {
                id: format!("file-{}", file + 1),
                name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                path, frames: self.frames, measured: true, video: None, audio: Some((2, 48000)), native: None,
            });
            let clip = PClip {
                id: format!("stem-{}", source + 1), name: name.clone(), file, start: 0, end: self.frames,
                src_in: 0, src_out: self.frames, enabled: true, motion: None, gain: None, speed: None, levels: Vec::new(), link: None,
            };
            self.audio.push(PTrack { name, enabled: true, clips: vec![clip], source });
        }
    }

    pub(crate) fn number(&mut self, number: usize) {
        for f in &mut self.files {
            f.id = format!("tl{number}-{}", f.id);
        }
        for c in self.video.iter_mut().chain(&mut self.audio).flat_map(|t| &mut t.clips) {
            c.id = format!("tl{number}-{}", c.id);
        }
    }

    pub fn file(&self, c: &PClip) -> &File {
        &self.files[c.file]
    }
}

const VIDEO_CONVERT: &[&str] = &["webm", "mkv", "ogv", "flv"];
const STILL_COPY: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "psd"];
const AUDIO_COPY: &[&str] = &["wav", "aif", "aiff", "mp3", "m4a", "aac", "mp4", "mov", "m4v"];

const LEVEL_STEPS: i64 = 8;
const CURVE_STEPS: i64 = 16;

#[derive(Clone, Copy, PartialEq)]
enum Want {
    Video,
    Still,
    Audio,
}

type OwnSound = (usize, Span, usize, String);

struct Span {
    start: i64,
    end: i64,
    src_in: i64,
    src_out: i64,
    speed: f64,
}

struct Planner<'a> {
    p: &'a Project,
    rate: Rate,
    facts: &'a mut dyn FnMut(&Path) -> Option<Facts>,
    known: HashMap<PathBuf, Option<Facts>>,
    files: Vec<File>,
    by_path: HashMap<PathBuf, usize>,
    clip_seq: usize,
    notes: Notes,
    render_into: Option<PathBuf>,
    overlays: Vec<Overlay>,
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn prop_label(p: Prop) -> &'static str {
    match p {
        Prop::X | Prop::Y => "位置",
        Prop::ScaleX | Prop::ScaleY => "缩放",
        Prop::Rotation => "旋转",
        Prop::Opacity => "不透明度",
        Prop::Brightness => "亮度",
        Prop::Contrast => "对比度",
        Prop::Saturation => "饱和度",
        Prop::Exposure => "曝光",
        Prop::Highlights => "高光",
        Prop::Shadows => "阴影",
        Prop::Temperature => "色温",
        Prop::Tint => "色调",
        Prop::Sharpen => "锐化",
        Prop::Vignette => "暗角",
        Prop::Grain => "颗粒",
        Prop::Blur => "模糊",
        Prop::Glow => "发光",
        Prop::Hue => "色相",
        Prop::Grayscale => "黑白",
        Prop::Invert => "反色",
        Prop::CropLeft | Prop::CropTop | Prop::CropRight | Prop::CropBottom => "裁剪",
        Prop::MaskX | Prop::MaskY | Prop::MaskW | Prop::MaskH | Prop::MaskRotation | Prop::MaskFeather => "蒙版",
        _ => "其他",
    }
}

impl Planner<'_> {
    fn overlay(&mut self, c: &Clip, track: usize, enabled: bool) -> Option<PClip> {
        let dir = self.render_into.clone()?;
        let (start, end) = (self.rate.frames(c.start), self.rate.frames(c.end()));
        if end <= start {
            return None;
        }
        let name = query::display_name(c);
        let path = dir.join(format!("透明 {}.mov", c.id.as_str()));
        let file = self.files.len();
        self.files.push(File {
            id: format!("file-{}", file + 1),
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: path.clone(),
            frames: end - start,
            measured: true,
            video: Some(Pic { w: self.p.stage.width, h: self.p.stage.height, alpha: true }),
            audio: None,
            native: Some(self.rate),
        });
        self.overlays.push(Overlay { clip: c.id.clone(), track, start, end, path });
        Some(PClip { id: self.clip_id(), name, file, start, end, src_in: 0, src_out: end - start, enabled, motion: None, gain: None, speed: None, levels: Vec::new(), link: None })
    }

    fn facts_of(&mut self, path: &Path) -> Option<Facts> {
        if let Some(f) = self.known.get(path) {
            return f.clone();
        }
        let f = (self.facts)(path);
        if f.is_none() {
            self.notes.lose("素材文件读不到（那边会显示素材丢失，要在那边重新链接）", &path.display().to_string());
        }
        self.known.insert(path.to_path_buf(), f.clone());
        f
    }

    fn source_file(&mut self, path: &Path, want: Want, facts: Option<&Facts>, src: &Source, min_frames: i64) -> usize {
        if let Some(&i) = self.by_path.get(path) {
            return i;
        }
        let ext = ext_of(path);
        let stage = (self.p.stage.width, self.p.stage.height);
        let at = path.display().to_string();
        let file = if want == Want::Still {
            if !STILL_COPY.contains(&ext.as_str()) {
                self.notes.change("这几张图的格式那边可能读不了（webp、heic 这类），读不了就先转成 png 或 jpg", &at);
            }
            let (w, h) = facts.and_then(|f| f.size).unwrap_or(stage);
            File {
                id: String::new(),
                name: String::new(),
                path: path.to_path_buf(),
                frames: min_frames.max(1),
                measured: false,
                video: Some(Pic { w, h, alpha: !matches!(ext.as_str(), "jpg" | "jpeg" | "bmp") }),
                audio: None,
                native: None,
            }
        } else {
            let video = match facts {
                Some(f) => f.size.is_some(),
                None => want == Want::Video,
            };
            let audio = match facts {
                Some(f) => f.audio,
                None => src.has_audio().then_some((2, 48_000)),
            };
            if video && VIDEO_CONVERT.contains(&ext.as_str()) {
                self.notes.change("这几个视频的格式那边可能读不了（webm、mkv 这类），读不了就先转成 mp4 或 mov", &at);
            } else if !video && !AUDIO_COPY.contains(&ext.as_str()) {
                self.notes.change("这几个声音的格式那边可能读不了（ogg、flac 这类），读不了就先转成 wav 或 m4a", &at);
            }
            let duration = facts.and_then(|f| f.duration).or(src.duration());
            let (w, h) = facts.and_then(|f| f.size).unwrap_or(stage);
            File {
                id: String::new(),
                name: String::new(),
                path: path.to_path_buf(),
                frames: duration.map_or(min_frames.max(1), |d| self.rate.frames(d).max(1)),
                measured: duration.is_some(),
                video: video.then_some(Pic { w, h, alpha: facts.is_some_and(|f| f.alpha) }),
                audio,
                native: if video { facts.and_then(|f| f.fps).map(Rate::of) } else { None },
            }
        };
        let i = self.files.len();
        self.files.push(File {
            id: format!("file-{}", i + 1),
            name: path.file_name().map_or_else(|| at.clone(), |n| n.to_string_lossy().into_owned()),
            ..file
        });
        self.by_path.insert(path.to_path_buf(), i);
        i
    }

    fn reach(&mut self, file: usize, needed: i64) -> i64 {
        let f = &mut self.files[file];
        if !f.measured || needed - f.frames <= 1 {
            f.frames = f.frames.max(needed);
        }
        needed.min(f.frames)
    }

    fn clip_id(&mut self) -> String {
        self.clip_seq += 1;
        format!("clipitem-{}", self.clip_seq)
    }

    fn speed_of(&mut self, c: &Clip, at: &str) -> f64 {
        if !c.takes_speed() {
            return 1.0;
        }
        match &c.speed {
            Speed::Constant(s) => *s,
            Speed::Curve(_) => {
                self.notes.change("曲线变速（那边按平均速度放，长度不变）", at);
                round6(c.src_len() as f64 / c.len().max(1) as f64)
            }
        }
    }

    fn span(&mut self, c: &Clip, file_of: impl FnOnce(&mut Self, i64) -> usize, still: bool, at: &str) -> Option<(Span, usize)> {
        let (start, end) = (self.rate.frames(c.start), self.rate.frames(c.end()));
        let len = end - start;
        if len <= 0 {
            self.notes.lose("太短的片段（不到一帧）", at);
            return None;
        }
        let speed = if still { 1.0 } else { self.speed_of(c, at) };
        let src_in = if still { 0 } else { self.rate.frames(c.src_in) };
        let needed = src_in + js_round(len as f64 * speed);
        let file = file_of(self, needed);
        let src_out = self.reach(file, needed);
        let end = if src_out < needed { start + js_round((src_out - src_in) as f64 / speed) } else { end };
        if src_out <= src_in || end <= start {
            self.notes.lose("素材不够长、用不上的片段", at);
            return None;
        }
        if src_out < needed {
            self.notes.change("素材比片段短（那边这一段短一点）", at);
        }
        Some((Span { start, end, src_in, src_out, speed }, file))
    }

    fn motion(&mut self, c: &Clip, size: Option<(u32, u32)>, at: &str) -> Option<Motion> {
        let t = &c.visual.transform;
        if t.rotation.rem_euclid(360.0) != 0.0 {
            self.notes.lose("旋转（那边是正的）", at);
        }
        if t.flip_h || t.flip_v {
            self.notes.lose("镜像、翻转", at);
        }
        if (t.scale_x - t.scale_y).abs() > 1e-9 {
            self.notes.change("横竖缩放不一样（那边按横向的缩放，等比）", at);
        }
        let Some((w, h)) = size.filter(|(w, h)| *w > 0 && *h > 0) else {
            self.notes.change("素材大小没读到：画面的位置、大小没带过去（那边按素材原大小摆在正中间）", at);
            return None;
        };
        let (sw, sh) = (self.p.stage.width.max(1) as f64, self.p.stage.height.max(1) as f64);
        let fit = (sw / w as f64).min(sh / h as f64);
        let scale = round6(fit * t.scale_x * 100.0);
        let (ch, cv) = (round6(t.x / sw), round6(t.y / sh));
        if (scale - 100.0).abs() < 1e-4 && ch == 0.0 && cv == 0.0 {
            return None;
        }
        Some(Motion { scale, h: ch, v: cv })
    }

    fn look_notes(&mut self, c: &Clip, at: &str) {
        let v = &c.visual;
        let mut lose = |cond: bool, what: &str| {
            if cond {
                self.notes.lose(what, at);
            }
        };
        lose(v.crop != Crop::default(), "裁剪");
        lose(v.mask.is_some(), "蒙版");
        lose(v.blend != BlendMode::Normal, "混合模式");
        lose(v.corner_radius > 0.0, "圆角");
        lose(v.opacity < 1.0, "不透明度");
        lose(!v.hsl.is_plain() || !v.curves.is_plain() || !v.wheels.is_plain(), "HSL、曲线、色轮调色");
        lose(v.filter.is_some(), "滤镜、风格");
        lose(!v.legacy_filter.is_empty(), "旧版颜色滤镜");
        lose(v.lut.is_some(), "LUT 调色");
        lose(!v.effects.is_empty(), "片段上的特效（抠像、美颜、美型、模糊等）");
        lose(v.anim.enter.is_some() || v.anim.exit.is_some() || v.anim.looped.is_some(), "入场、出场、循环动画");
        lose(c.steady.is_some(), "防抖");
        lose(c.transition.is_some(), "转场（那边是直接切过去）");
        lose(c.face_mask.is_some(), "人脸打码（那边没有打码，发出去之前一定要在那边重新打码）");
        let a = &v.adjust;
        let adjusted: Vec<&str> = [
            ("亮度", a.brightness), ("对比度", a.contrast), ("饱和度", a.saturation), ("曝光", a.exposure), ("高光", a.highlights),
            ("阴影", a.shadows), ("色温", a.temperature), ("色调", a.tint), ("锐化", a.sharpen), ("暗角", a.vignette), ("颗粒", a.grain),
            ("模糊", a.blur), ("发光", a.glow), ("色相", a.hue), ("黑白", a.grayscale), ("反色", a.invert),
        ]
        .into_iter()
        .filter(|(_, x)| *x != 0.0)
        .map(|(n, _)| n)
        .collect();
        if !adjusted.is_empty() {
            self.notes.lose(format!("画面调节（{}）", adjusted.join("、")), at);
        }
        for &prop in c.keyframes.keys().filter(|p| **p != Prop::Volume) {
            self.notes.lose(format!("{}的关键帧", prop_label(prop)), at);
        }
        if c.reverse {
            self.notes.change("倒放（那边是正着放的，要在那边自己设倒放）", at);
        }
        if c.link.is_some() {
            self.notes.change("编组（那边各自单独）", at);
        }
    }

    fn sound_notes(&mut self, c: &Clip, at: &str) {
        if let Some(v) = c.audio.voice.as_deref() {
            self.notes.lose(if v.starts_with("enhance") { "人声增强" } else { "变声" }, at);
        }
        if c.audio.denoise {
            self.notes.lose("降噪", at);
        }
        if c.audio.volume > MAX_GAIN {
            self.notes.change("音量超过 +12 dB（那边最多 +12 dB）", at);
        }
    }

    fn sound_clip(&mut self, c: &Clip, sp: &Span, file: usize, enabled: bool, link: Option<String>, name: String) -> PClip {
        let volume = c.audio.volume.max(0.0);
        let level = volume.min(MAX_GAIN);
        let frames = sp.end - sp.start;
        let fps = self.rate.fps();
        let (fin, fout) = {
            let fin = frames.min(self.rate.frames(c.audio.fade_in.max(0)));
            (fin, (frames - fin).min(self.rate.frames(c.audio.fade_out.max(0))))
        };
        let keys = c.keyframes.get(&Prop::Volume).filter(|k| !k.is_empty());
        let levels = if let Some(keys) = keys {
            let secs = |m: Us| (m - c.src_in) as f64 / sp.speed / 1e6;
            let mut at: Vec<i64> = vec![0, frames];
            if fin > 0 {
                at.push(fin);
            }
            if fout > 0 {
                at.push(frames - fout);
            }
            for (i, k) in keys.iter().enumerate() {
                let from = secs(k.at) * fps;
                at.push(js_round(from));
                let Some(next) = keys.get(i + 1) else { continue };
                if next.value == k.value {
                    continue;
                }
                let steps = if k.ease != Ease::Linear { CURVE_STEPS } else { LEVEL_STEPS };
                for s in 1..steps {
                    at.push(js_round(from + (secs(next.at) * fps - from) * s as f64 / steps as f64));
                }
            }
            at.retain(|f| (0..=frames).contains(f));
            at.sort_unstable();
            at.dedup();
            let ramp = |f: i64| {
                let mut g: f64 = 1.0;
                if fin > 0 {
                    g = g.min(f as f64 / fin as f64);
                }
                if fout > 0 {
                    g = g.min((frames - f) as f64 / fout as f64);
                }
                g.clamp(0.0, 1.0)
            };
            let line = |f: i64| sample(keys, c.src_in + (f as f64 / fps * sp.speed * 1e6).round() as Us, Prop::Volume).unwrap_or(1.0);
            let all: Vec<(i64, f64)> = at.iter().map(|&f| (f, round6(level * ramp(f) * line(f)))).collect();
            (0..all.len()).filter(|&i| i == 0 || i == all.len() - 1 || !(all[i].1 == all[i - 1].1 && all[i].1 == all[i + 1].1)).map(|i| all[i]).collect()
        } else if fin > 0 || fout > 0 {
            let g = round6(level);
            let mut k = if fin > 0 { vec![(0, 0.0), (fin, g)] } else { vec![(0, g)] };
            if fout > 0 {
                if frames - fout > k.last().map_or(0, |x| x.0) {
                    k.push((frames - fout, g));
                }
                k.push((frames, 0.0));
            }
            k
        } else {
            Vec::new()
        };
        PClip {
            id: self.clip_id(),
            name,
            file,
            start: sp.start,
            end: sp.end,
            src_in: sp.src_in,
            src_out: sp.src_out,
            enabled: enabled && !c.audio.muted,
            motion: None,
            gain: ((volume - 1.0).abs() > 1e-6).then(|| round6(level)),
            speed: ((sp.speed - 1.0).abs() > 1e-6).then_some(sp.speed),
            levels,
            link,
        }
    }
}

pub(crate) fn plan(p: &Project, dir: &Path, facts: &mut dyn FnMut(&Path) -> Option<Facts>, render_into: Option<&Path>, stems: bool) -> (Plan, Notes) {
    let (rate, exact) = Rate::of_project(p.stage.fps);
    let mut b = Planner {
        p,
        rate,
        facts,
        known: HashMap::new(),
        files: Vec::new(),
        by_path: HashMap::new(),
        clip_seq: 0,
        notes: Notes::default(),
        render_into: render_into.map(Path::to_path_buf),
        overlays: Vec::new(),
    };
    if !exact {
        b.notes.change(format!("帧率 {:.3} 那边没有，按 {:.3} 算", p.stage.fps.as_f64(), rate.fps()), "");
    }
    if p.stage.background != (Background::Color { color: Color::BLACK }) {
        b.notes.lose("画布背景（那边是黑底）", "");
    }
    if p.cover.is_some() {
        b.notes.lose("封面设置", "");
    }
    if p.timelines.len() > 1 {
        b.notes.change(format!("草稿里有 {} 条时间线，只导了眼前这一条（别的切过去再导）", p.timelines.len()), "");
    }

    let mut video: Vec<PTrack> = Vec::new();
    let mut own_sound: Vec<(usize, Vec<OwnSound>)> = Vec::new();
    let (mut texts, mut text_lanes) = (Vec::new(), 0);
    for (ti, t) in p.tracks.iter().enumerate() {
        let name = t.display_name(ti);
        let at = |c: &Clip| format!("{name} {}", fmt_time(c.start));
        match t.kind {
            TrackKind::Video | TrackKind::Sticker => {}
            TrackKind::Text | TrackKind::Effect if b.render_into.is_some() => {
                let mut clips = Vec::new();
                for c in &t.clips {
                    let what = match (&t.kind, &c.source) {
                        (TrackKind::Effect, _) => "画面特效（特效轨）：画成了带透明的视频带过去，只带得过去特效自己画出来的（雪花、光斑……），作用在下面画面上的调色、模糊、抖动带不过去",
                        (_, Source::Template { .. }) => "模板文字（标题、人名条等包装）：画成了带透明的视频带过去（样子跟这边一样，字要改回这边改）",
                        _ => "文字（标题、花字）：画成了带透明的视频带过去（样子跟这边一样，字要改回这边改）",
                    };
                    if let Some(pc) = b.overlay(c, ti, !t.hidden && !c.disabled) {
                        b.notes.change(what, &at(c));
                        clips.push(pc);
                    }
                }
                if !clips.is_empty() {
                    video.push(PTrack { name: name.clone(), enabled: clips.iter().any(|c| c.enabled), clips, source: ti });
                }
                continue;
            }
            TrackKind::Text => {
                let lane = text_lanes;
                text_lanes += 1;
                for c in &t.clips {
                    let (start, end) = (rate.frames(c.start), rate.frames(c.end()));
                    match &c.source {
                        Source::Text(tc) if end > start && !tc.text.trim().is_empty() => {
                            let tr = &c.visual.transform;
                            let size = tc.style.size * tr.scale_x;
                            texts.push(PText { start, end, text: tc.text.clone(), x: tr.x, y: tr.y, size, enabled: !t.hidden && !c.disabled, lane, at: at(c) });
                        }
                        Source::Template { .. } => b.notes.lose("模板文字（标题、人名条等包装）", &at(c)),
                        _ => b.notes.lose("这一段文字", &at(c)),
                    }
                }
                continue;
            }
            TrackKind::Effect => {
                for c in &t.clips {
                    b.notes.lose("画面特效（特效轨）", &at(c));
                }
                continue;
            }
            TrackKind::Audio | TrackKind::Caption => continue,
        }
        let mut clips = Vec::new();
        let mut sounds = Vec::new();
        for (ci, c) in t.clips.iter().enumerate() {
            let at = at(c);
            let (rel, still) = match &c.source {
                Source::Video { path, .. } => (path, false),
                Source::Image { path } => (path, true),
                other => {
                    let what = match other {
                        Source::Template { .. } => "模板片段",
                        Source::Compound { .. } => "复合片段",
                        Source::Freeze { .. } => "定格画面",
                        Source::Solid { .. } => "纯色块",
                        Source::Sticker { .. } => "贴纸",
                        _ => "这一段画面",
                    };
                    match b.overlay(c, ti, !t.hidden && !c.disabled) {
                        Some(pc) => {
                            b.notes.change(format!("{what}：画成了带透明的视频带过去"), &at);
                            clips.push(pc);
                        }
                        None if matches!(other, Source::Template { .. } | Source::Compound { .. } | Source::Freeze { .. }) => b.notes.lose(format!("{what}（那边这一段是空的）"), &at),
                        None => b.notes.lose(what, &at),
                    }
                    continue;
                }
            };
            let path = dir.join(rel);
            let f = b.facts_of(&path);
            let want = if still { Want::Still } else { Want::Video };
            let Some((sp, file)) = b.span(c, |b, need| b.source_file(&path, want, f.as_ref(), &c.source, need), still, &at) else { continue };
            b.look_notes(c, &at);
            let motion = b.motion(c, f.as_ref().and_then(|f| f.size), &at);
            let link = (!still && !stems).then(|| format!("footage-{}", c.id.as_str()));
            let clip = PClip {
                id: b.clip_id(),
                name: query::display_name(c),
                file,
                start: sp.start,
                end: sp.end,
                src_in: sp.src_in,
                src_out: sp.src_out,
                enabled: !t.hidden && !c.disabled,
                motion,
                gain: None,
                speed: ((sp.speed - 1.0).abs() > 1e-6).then_some(sp.speed),
                levels: Vec::new(),
                link: link.clone(),
            };
            clips.push(clip);
            if !stems && !still && b.files[file].audio.is_some() {
                b.sound_notes(c, &at);
                sounds.push((ci, sp, file, link.unwrap_or_default()));
            }
        }
        if !clips.is_empty() {
            video.push(PTrack { name: name.clone(), enabled: clips.iter().any(|c| c.enabled), clips, source: ti });
        }
        if !sounds.is_empty() {
            own_sound.push((ti, sounds));
        }
    }

    let mut audio: Vec<PTrack> = Vec::new();
    let mut own = own_sound.into_iter().peekable();
    for (ti, t) in p.tracks.iter().enumerate().filter(|_| !stems) {
        let name = t.display_name(ti);
        let audible = query::track_audible(p, t);
        let mut clips = Vec::new();
        let track_name;
        if own.peek().is_some_and(|(i, _)| *i == ti) {
            let (_, sounds) = own.next().unwrap_or_default();
            for (ci, sp, file, link) in sounds {
                let c = &t.clips[ci];
                clips.push(b.sound_clip(c, &sp, file, audible && !c.disabled, Some(link), query::display_name(c)));
            }
            track_name = format!("{name} 原声");
        } else if t.kind == TrackKind::Audio {
            for c in &t.clips {
                let at = format!("{name} {}", fmt_time(c.start));
                let Source::Audio { path: rel, stream, .. } = &c.source else {
                    b.notes.lose("这一段声音", &at);
                    continue;
                };
                if stream.is_some_and(|s| s > 0) {
                    b.notes.change("多音轨素材的其他音轨（那边放的是第一条音轨）", &at);
                }
                let path = dir.join(rel);
                let f = b.facts_of(&path);
                let Some((sp, file)) = b.span(c, |b, need| b.source_file(&path, Want::Audio, f.as_ref(), &c.source, need), false, &at) else { continue };
                if b.files[file].audio.is_none() {
                    b.notes.lose("没有声音的素材", &at);
                    continue;
                }
                b.sound_notes(c, &at);
                if c.reverse {
                    b.notes.change("倒放（那边是正着放的，要在那边自己设倒放）", &at);
                }
                if c.link.is_some() {
                    b.notes.change("编组（那边各自单独）", &at);
                }
                clips.push(b.sound_clip(c, &sp, file, audible && !c.disabled, None, query::display_name(c)));
            }
            track_name = name;
        } else {
            continue;
        }
        if !clips.is_empty() {
            audio.push(PTrack { name: track_name, enabled: clips.iter().any(|c| c.enabled), clips, source: ti });
        }
    }

    let cues = cues(p, rate, &mut b.notes);
    let total = rate.frames(query::duration(p)).max(1);
    let frames = video.iter().chain(&audio).flat_map(|t| t.clips.iter().map(|c| c.end)).fold(total, i64::max);
    let markers = p
        .markers
        .iter()
        .map(|m| PMarker { frame: rate.frames(m.at).clamp(0, frames), name: if m.label.is_empty() { m.id.as_str().to_string() } else { m.label.clone() }, color: m.color, id: m.id.as_str().to_string() })
        .collect();
    let name = if p.name.trim().is_empty() { "SpicaCut".to_string() } else { p.name.clone() };
    let plan = Plan { name, rate, width: p.stage.width, height: p.stage.height, frames, video, audio, files: b.files, markers, cues, texts, overlays: b.overlays, base: None };
    (plan, b.notes)
}

fn cues(p: &Project, rate: Rate, notes: &mut Notes) -> Vec<Cue> {
    let mut all: Vec<(Us, Us, String)> = Vec::new();
    for (ti, t) in p.tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Caption) {
        let name = t.display_name(ti);
        if t.hidden {
            if !t.clips.is_empty() {
                notes.lose("隐藏的字幕轨", &name);
            }
            continue;
        }
        caption_notes(t, &name, notes);
        for c in t.clips.iter().filter(|c| !c.disabled) {
            if let Source::Cue(q) = &c.source {
                let text = match q.second.as_deref().map(str::trim) {
                    Some(s) if !s.is_empty() => format!("{}\n{s}", q.text.trim()),
                    _ => q.text.trim().to_string(),
                };
                if !text.is_empty() && !c.is_empty() {
                    all.push((c.start, c.end(), text));
                }
            }
        }
    }
    all.sort_by_key(|c| c.0);
    let mut out = Vec::new();
    for i in 0..all.len() {
        let (start, mut end, ref text) = all[i];
        if let Some(next) = all.get(i + 1) {
            end = end.min(next.0);
        }
        if end > start {
            out.push(Cue { start: rate.frames(start), end: rate.frames(end), start_us: start, end_us: end, text: text.clone() });
        }
    }
    out
}

fn caption_notes(t: &Track, name: &str, notes: &mut Notes) {
    let Some(style) = &t.caption_style else { return };
    if style.highlight.is_some() {
        notes.lose("逐字高亮（卡拉 OK 字幕）", name);
    }
    if style.anim.enter.is_some() || style.anim.exit.is_some() || style.anim.looped.is_some() {
        notes.lose("字幕动画", name);
    }
}
