
use crate::keyframe::{Keyframe, Prop};
use crate::time::{Fps, Us};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(pub String);

impl Id {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl From<&str> for Id {
    fn from(s: &str) -> Self {
        Id(s.to_string())
    }
}
impl From<String> for Id {
    fn from(s: String) -> Self {
        Id(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

impl Default for Color {
    fn default() -> Self {
        Color::BLACK
    }
}

impl Color {
    pub const BLACK: Color = Color([0, 0, 0, 255]);
    pub const WHITE: Color = Color([255, 255, 255, 255]);
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.strip_prefix('#')?;
        let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        match h.len() {
            3 => {
                let n = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|v| v * 17);
                Some(Color([n(0)?, n(1)?, n(2)?, 255]))
            }
            6 => Some(Color([byte(0)?, byte(2)?, byte(4)?, 255])),
            8 => Some(Color([byte(0)?, byte(2)?, byte(4)?, byte(6)?])),
            _ => None,
        }
    }
}
impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [r, g, b, a] = self.0;
        if a == 255 {
            write!(f, "#{r:02X}{g:02X}{b:02X}")
        } else {
            write!(f, "#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }
}
impl Serialize for Color {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("颜色写法不对：{s}，要 #RRGGBB")))
    }
}


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    #[serde(default)]
    pub name: String,
    pub stage: Stage,
    #[serde(default)]
    pub settings: EditSettings,
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<Cover>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub meta: BTreeMap<String, String>,
    #[serde(default)]
    pub next_id: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timelines: Vec<Timeline>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<DraftFont>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub id: Id,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Box<TimelineBody>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimelineBody {
    pub stage: Stage,
    #[serde(default)]
    pub settings: EditSettings,
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<Cover>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub fps: Fps,
    #[serde(default)]
    pub background: Background,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_blur: Option<MotionBlur>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionBlur {
    pub samples: u32,
    pub shutter: f64,
}
impl Default for MotionBlur {
    fn default() -> Self {
        MotionBlur { samples: 8, shutter: 0.5 }
    }
}
impl MotionBlur {
    pub fn check(&self) -> crate::Result<()> {
        if !(2..=64).contains(&self.samples) || !self.shutter.is_finite() || !(0.0..=1.0).contains(&self.shutter) {
            return Err(crate::Error::invalid(format!("运动模糊：samples 要 2–64、shutter 要 0–1（现在 {}、{}）", self.samples, self.shutter)));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    Color { color: Color },
    Blur { amount: f64 },
    Image { path: String },
}
impl Default for Background {
    fn default() -> Self {
        Background::Color { color: Color::BLACK }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditSettings {
    pub magnet: bool,
    pub linkage: bool,
}
impl Default for EditSettings {
    fn default() -> Self {
        EditSettings { magnet: true, linkage: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub id: Id,
    pub at: Us,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cover {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Us>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designs: Vec<CoverDesign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoverDesign {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub background: CoverBackground,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "plain_adjust")]
    pub adjust: Adjust,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<CoverLayer>,
}

fn plain_adjust(a: &Adjust) -> bool {
    *a == Adjust::default()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoverBackground {
    Frame { at: Us },
    Image { path: String },
    Color { color: Color },
    Gradient { preset: u8 },
}
impl Default for CoverBackground {
    fn default() -> Self {
        CoverBackground::Frame { at: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoverLayer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default = "half")]
    pub x: f64,
    #[serde(default = "half")]
    pub y: f64,
    #[serde(default = "one")]
    pub scale: f64,
}


#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    #[default]
    Video,
    Text,
    Sticker,
    Effect,
    Audio,
    Caption,
}

impl TrackKind {
    pub fn label(self) -> &'static str {
        match self {
            TrackKind::Video => "视频",
            TrackKind::Text => "文字",
            TrackKind::Sticker => "贴纸",
            TrackKind::Effect => "特效",
            TrackKind::Audio => "音频",
            TrackKind::Caption => "字幕",
        }
    }
    pub fn accepts(self, s: &Source) -> bool {
        use Source as S;
        match self {
            TrackKind::Video => matches!(
                s,
                S::Video { .. } | S::Image { .. } | S::Freeze { .. } | S::Solid { .. } | S::Template { .. } | S::Compound { .. }
            ),
            TrackKind::Text => matches!(s, S::Text(_) | S::Template { .. }),
            TrackKind::Sticker => matches!(s, S::Sticker { .. } | S::Image { .. }),
            TrackKind::Effect => matches!(s, S::Effect { .. }),
            TrackKind::Audio => matches!(s, S::Audio { .. }),
            TrackKind::Caption => matches!(s, S::Cue(_)),
        }
    }
    pub fn is_visual(self) -> bool {
        self != TrackKind::Audio
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub main: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u16>,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_style: Option<CaptionStyle>,
}

impl Track {
    pub fn new(id: Id, kind: TrackKind) -> Track {
        Track {
            id,
            kind,
            name: String::new(),
            main: false,
            locked: false,
            hidden: false,
            muted: false,
            solo: false,
            height: None,
            clips: Vec::new(),
            caption_style: (kind == TrackKind::Caption).then(CaptionStyle::default),
        }
    }
    pub fn display_name(&self, index: usize) -> String {
        if !self.name.is_empty() {
            self.name.clone()
        } else if self.main {
            "主轨".into()
        } else {
            format!("{} {}", self.kind.label(), index + 1)
        }
    }
}


#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    #[serde(default)]
    pub id: Id,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub source: Source,
    pub start: Us,
    #[serde(default)]
    pub src_in: Us,
    pub src_out: Us,
    #[serde(default, skip_serializing_if = "Speed::is_normal")]
    pub speed: Speed,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Id>,
    #[serde(default)]
    pub visual: Visual,
    #[serde(default)]
    pub audio: AudioProps,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keyframes: BTreeMap<Prop, Vec<Keyframe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_mask: Option<FaceMask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steady: Option<Steady>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matte: Vec<MattePart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_points: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_style: Option<CaptionStyle>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MattePart {
    pub from: Us,
    pub to: Us,
    pub file: String,
}

pub fn matte_at(parts: &[MattePart], m: Us) -> Option<(String, Us)> {
    parts.iter().find(|p| p.from <= m && m < p.to).map(|p| (p.file.clone(), m - p.from))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FaceMask {
    pub from: Us,
    pub fps: f64,
    pub cell: f64,
    pub frames: Vec<Vec<MaskRegion>>,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaks: Vec<Us>,
    #[serde(default = "yes")]
    pub faces: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picks: Vec<MaskPick>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MaskPick {
    pub at: Us,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MaskRegion {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub oval: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Steady {
    pub level: String,
    pub from: Us,
    pub fps: f64,
    pub zoom: f64,
    pub fix: Vec<[f64; 3]>,
}

pub fn still_frame(m: Us, fps: f64, duration: Option<Us>) -> f64 {
    let sec = crate::time::SECOND as f64;
    let last = duration.filter(|&d| d > 0).map_or(f64::INFINITY, |d| d as f64 - sec / fps);
    ((m as f64).min(last).max(0.0) * fps / sec).round()
}

const FACE_FRAME_EPS: f64 = 5e-4;

pub fn video_frame(m: Us, fps: f64, duration: Option<Us>) -> f64 {
    if m < 0 || !fps.is_finite() || fps <= 0.0 {
        return 0.0;
    }
    let frame = (m as f64 + 1.0) * fps / crate::time::SECOND as f64;
    if let Some(d) = duration.filter(|&d| d > 0) {
        let last = (d as f64 * fps / crate::time::SECOND as f64 - 1.0).max(0.0);
        if frame >= last {
            return still_frame(d, fps, duration);
        }
    }
    frame.floor()
}

impl FaceMask {
    pub fn regions_for_frame(&self, frame: f64, duration: Option<Us>, clamp: bool) -> Option<&[MaskRegion]> {
        if self.frames.is_empty() || !self.fps.is_finite() || self.fps <= 0.0 || !frame.is_finite() || frame < 0.0
            || self.from < 0 || duration.is_some_and(|d| d > 0 && self.from >= d)
        {
            return None;
        }
        let mut k = frame - still_frame(self.from, self.fps, duration);
        if clamp {
            k = k.clamp(0.0, (self.frames.len() - 1) as f64);
        }
        if k < 0.0 || k.fract() != 0.0 {
            return None;
        }
        self.frames.get(k as usize).map(Vec::as_slice)
    }

    fn frame_index(&self, m: Us, duration: Option<Us>) -> Option<f64> {
        if self.frames.is_empty() || !self.fps.is_finite() || self.fps <= 0.0 {
            return None;
        }
        let sec = crate::time::SECOND as f64;
        if let Some(d) = duration.filter(|&d| d > 0) {
            let last = (d as f64 - sec / self.fps).max(0.0);
            if m <= d && m as f64 >= last - FACE_FRAME_EPS * sec / self.fps {
                let k = (d.saturating_sub(self.from) as f64 * self.fps / sec - 1.0).round();
                return Some(if self.from < d { k.max(0.0) } else { k });
            }
        }
        Some((m.saturating_sub(self.from) as f64 * self.fps / sec + FACE_FRAME_EPS).floor())
    }

    fn index_of(&self, m: Us, duration: Option<Us>) -> Option<usize> {
        if m < self.from {
            return None;
        }
        let k = self.frame_index(m, duration)?;
        if k < 0.0 {
            return None;
        }
        let k = k as usize;
        (k < self.frames.len()).then_some(k)
    }

    pub fn at(&self, m: Us) -> &[MaskRegion] {
        self.at_for(m, None)
    }

    pub fn at_for(&self, m: Us, duration: Option<Us>) -> &[MaskRegion] {
        self.index_of(m, duration).map_or(&[], |k| self.frames[k].as_slice())
    }

    pub fn covers(&self, m: Us) -> bool {
        self.covers_for(m, None)
    }

    pub fn covers_for(&self, m: Us, duration: Option<Us>) -> bool {
        self.index_of(m, duration).is_some()
    }

    pub fn still_at(&self, m: Us, duration: Option<Us>) -> FaceMask {
        let sec = crate::time::SECOND as f64;
        let k = still_frame(m, self.fps, duration) - still_frame(self.from, self.fps, duration);
        let k = (!self.frames.is_empty() && self.fps.is_finite() && self.fps > 0.0 && k >= 0.0 && (k as usize) < self.frames.len()).then_some(k as usize);
        let leaked = k.is_some_and(|k| self.leaks.iter().any(|&l| (l.saturating_sub(self.from) as f64 * self.fps / sec).round() == k as f64));
        let frame = k.map(|k| self.frames[k].clone());
        FaceMask {
            from: m,
            fps: self.fps,
            cell: self.cell,
            picks: frame.iter().flatten().filter(|g| !g.oval).map(|g| MaskPick { at: m, x: g.x, y: g.y, w: g.w, h: g.h }).collect(),
            frames: frame.into_iter().collect(),
            ok: k.is_some() && (self.ok || !leaked),
            leaks: if leaked { vec![m] } else { Vec::new() },
            faces: self.faces,
        }
    }

    pub fn at_clamped(&self, m: Us) -> &[MaskRegion] {
        self.at_clamped_for(m, None)
    }

    pub fn at_clamped_for(&self, m: Us, duration: Option<Us>) -> &[MaskRegion] {
        let Some(k) = self.frame_index(m, duration) else {
            return &[];
        };
        let k = k.max(0.0) as usize;
        self.frames.get(k.min(self.frames.len() - 1)).map_or(&[], |v| v.as_slice())
    }
}

impl Steady {
    pub fn at(&self, m: Us) -> [f64; 3] {
        let k = ((m - self.from) as f64 * self.fps / crate::time::SECOND as f64).floor().max(0.0) as usize;
        self.fix.get(k.min(self.fix.len().saturating_sub(1))).copied().unwrap_or([0.0; 3])
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    Video {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<Us>,
    },
    Image { path: String },
    Audio {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<Us>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stream: Option<u32>,
    },
    Freeze { path: String, at: Us },
    Text(Box<TextContent>),
    Cue(CueContent),
    Sticker { name: String },
    Effect {
        name: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        params: BTreeMap<String, f64>,
    },
    Template {
        template: String,
        #[serde(default)]
        params: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<Us>,
    },
    Solid { color: Color },
    Compound { tracks: Vec<Track> },
}

impl Source {
    pub fn is_still(&self) -> bool {
        matches!(
            self,
            Source::Image { .. } | Source::Freeze { .. } | Source::Text(_) | Source::Cue(_) | Source::Sticker { .. } | Source::Effect { .. } | Source::Solid { .. }
        )
    }
    pub fn duration(&self) -> Option<Us> {
        match self {
            Source::Video { duration, .. } | Source::Audio { duration, .. } | Source::Template { duration, .. } => *duration,
            Source::Compound { tracks } => Some(crate::query::tracks_end(tracks)),
            _ => None,
        }
    }
    pub fn has_audio(&self) -> bool {
        matches!(self, Source::Video { .. } | Source::Audio { .. } | Source::Compound { .. })
    }
    pub fn path(&self) -> Option<&str> {
        match self {
            Source::Video { path, .. } | Source::Image { path } | Source::Audio { path, .. } | Source::Freeze { path, .. } => Some(path),
            _ => None,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Source::Video { .. } => "视频",
            Source::Image { .. } => "图片",
            Source::Audio { .. } => "音频",
            Source::Freeze { .. } => "定格",
            Source::Text(_) => "文字",
            Source::Cue(_) => "字幕",
            Source::Sticker { .. } => "贴纸",
            Source::Effect { .. } => "特效",
            Source::Template { .. } => "模板",
            Source::Solid { .. } => "色块",
            Source::Compound { .. } => "复合片段",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    Constant(f64),
    Curve(Vec<[f64; 2]>),
}
impl Default for Speed {
    fn default() -> Self {
        Speed::Constant(1.0)
    }
}
impl Speed {
    pub fn is_normal(&self) -> bool {
        matches!(self, Speed::Constant(s) if *s == 1.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: String,
    pub duration: Us,
}


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visual {
    pub transform: Transform,
    pub crop: Crop,
    pub corner_radius: f64,
    pub opacity: f64,
    pub blend: BlendMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<Mask>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<ClipStroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask_stroke: Option<ClipStroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner_shadow: Option<InnerShadow>,
    pub backdrop_blur: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fade: Option<EdgeFade>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<ClipFill>,
    pub adjust: Adjust,
    #[serde(skip_serializing_if = "Hsl::is_plain")]
    pub hsl: Hsl,
    #[serde(skip_serializing_if = "Curves::is_plain")]
    pub curves: Curves,
    #[serde(skip_serializing_if = "Wheels::is_plain")]
    pub wheels: Wheels,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<FilterRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lut: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_filter: Vec<(String, f64)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<EffectRef>,
    pub anim: Animations,
}
pub const LEGACY_FILTERS: [&str; 7] = ["brightness", "contrast", "saturate", "hue-rotate", "grayscale", "invert", "sepia"];

impl Default for Visual {
    fn default() -> Self {
        Visual {
            transform: Transform::default(),
            crop: Crop::default(),
            corner_radius: 0.0,
            opacity: 1.0,
            blend: BlendMode::Normal,
            mask: None,
            stroke: None,
            mask_stroke: None,
            shadow: None,
            inner_shadow: None,
            backdrop_blur: 0.0,
            fade: None,
            fill: None,
            adjust: Adjust::default(),
            hsl: Hsl::default(),
            curves: Curves::default(),
            wheels: Wheels::default(),
            filter: None,
            lut: None,
            legacy_filter: Vec::new(),
            effects: Vec::new(),
            anim: Animations::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipStroke {
    pub color: Color,
    pub width: f64,
    #[serde(default)]
    pub position: StrokePosition,
    #[serde(default)]
    pub style: StrokeStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokePosition {
    #[default]
    Inside,
    Center,
    Outside,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InnerShadow {
    pub color: Color,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub blur: f64,
    #[serde(default)]
    pub spread: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EdgeFade {
    pub size: f64,
    #[serde(default)]
    pub left: bool,
    #[serde(default)]
    pub top: bool,
    #[serde(default)]
    pub right: bool,
    #[serde(default)]
    pub bottom: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipFill {
    Color { color: Color },
    Blur,
    Cover,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transform {
    pub x: f64,
    pub y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation: f64,
    pub flip_h: bool,
    pub flip_v: bool,
}
impl Default for Transform {
    fn default() -> Self {
        Transform { x: 0.0, y: 0.0, scale_x: 1.0, scale_y: 1.0, rotation: 0.0, flip_h: false, flip_v: false }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Add,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskShape {
    Linear,
    Mirror,
    #[default]
    Ellipse,
    Rect,
    Star,
    Heart,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub shape: MaskShape,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default = "half")]
    pub w: f64,
    #[serde(default = "half")]
    pub h: f64,
    #[serde(default)]
    pub rotation: f64,
    #[serde(default)]
    pub feather: f64,
    #[serde(default)]
    pub radius: f64,
    #[serde(default)]
    pub invert: bool,
}
fn half() -> f64 {
    0.5
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjust {
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub exposure: f64,
    pub highlights: f64,
    pub shadows: f64,
    pub temperature: f64,
    pub tint: f64,
    pub sharpen: f64,
    pub vignette: f64,
    pub grain: f64,
    pub blur: f64,
    pub glow: f64,
    pub hue: f64,
    pub grayscale: f64,
    pub invert: f64,
    pub vibrance: f64,
    pub whites: f64,
    pub blacks: f64,
    pub brilliance: f64,
    pub fade: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HslBand {
    pub hue: f64,
    pub saturation: f64,
    pub lightness: f64,
}
impl HslBand {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hsl {
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub red: HslBand,
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub orange: HslBand,
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub yellow: HslBand,
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub green: HslBand,
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub cyan: HslBand,
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub blue: HslBand,
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub purple: HslBand,
    #[serde(skip_serializing_if = "HslBand::is_plain")]
    pub magenta: HslBand,
}
impl Hsl {
    pub const NAMES: [&'static str; 8] = ["red", "orange", "yellow", "green", "cyan", "blue", "purple", "magenta"];
    pub fn bands(&self) -> [&HslBand; 8] {
        [&self.red, &self.orange, &self.yellow, &self.green, &self.cyan, &self.blue, &self.purple, &self.magenta]
    }
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub master: Vec<[f64; 2]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub red: Vec<[f64; 2]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub green: Vec<[f64; 2]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blue: Vec<[f64; 2]>,
}
impl Curves {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheel {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub level: f64,
}
impl Wheel {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheels {
    #[serde(skip_serializing_if = "Wheel::is_plain")]
    pub shadows: Wheel,
    #[serde(skip_serializing_if = "Wheel::is_plain")]
    pub midtones: Wheel,
    #[serde(skip_serializing_if = "Wheel::is_plain")]
    pub highlights: Wheel,
}
impl Wheels {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FilterRef {
    pub name: String,
    #[serde(default = "one")]
    pub intensity: f64,
}
fn one() -> f64 {
    1.0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EffectRef {
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Animations {
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub enter: Option<Anim>,
    #[serde(rename = "out", skip_serializing_if = "Option::is_none")]
    pub exit: Option<Anim>,
    #[serde(rename = "loop", skip_serializing_if = "Option::is_none")]
    pub looped: Option<Anim>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Anim {
    pub name: String,
    pub duration: Us,
}


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioProps {
    pub volume: f64,
    pub fade_in: Us,
    pub fade_out: Us,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    pub denoise: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub muted: bool,
}
impl Default for AudioProps {
    fn default() -> Self {
        AudioProps { volume: 1.0, fade_in: 0, fade_out: 0, voice: None, denoise: false, muted: false }
    }
}


#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextContent {
    pub text: String,
    #[serde(default)]
    pub style: TextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_art: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<TextRun>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextRun {
    pub from: usize,
    pub to: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DraftFont {
    pub family: String,
    pub file: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub font: String,
    pub size: f64,
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub align: TextAlign,
    pub vertical: bool,
    pub letter_spacing: f64,
    pub line_height: f64,
    pub fill: Paint,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<Stroke>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shadows: Vec<Shadow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<TextBox>,
}
impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font: String::new(),
            size: 64.0,
            weight: 400,
            italic: false,
            underline: false,
            align: TextAlign::Center,
            vertical: false,
            letter_spacing: 0.0,
            line_height: 1.2,
            fill: Paint::Solid(Color::WHITE),
            strokes: Vec::new(),
            shadows: Vec::new(),
            background: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    Solid(Color),
    Linear { angle: f64, stops: Vec<(f64, Color)> },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Color,
    pub width: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub color: Color,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub blur: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextBox {
    pub paint: Paint,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default)]
    pub radius: f64,
    #[serde(default)]
    pub pad_x: f64,
    #[serde(default)]
    pub pad_y: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CueContent {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<WordTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WordTime {
    pub text: String,
    pub start: Us,
    pub end: Us,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Karaoke {
    #[default]
    Sung,
    Word,
    Box,
    Pop,
    Color,
    Reveal,
    Fade,
    Rise,
    PopIn,
    Blur,
    Grow,
    Bump,
    Mark,
    Underline,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionStyle {
    pub text: TextStyle,
    pub transform: Transform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Color>,
    pub karaoke: Karaoke,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second: Option<TextStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f64>,
    pub balance: bool,
    pub anim: Animations,
}
impl Default for CaptionStyle {
    fn default() -> Self {
        let text = TextStyle { size: 56.0, weight: 700, strokes: vec![Stroke { color: Color::BLACK, width: 0.08 }], ..TextStyle::default() };
        CaptionStyle {
            text,
            transform: Transform::default(),
            highlight: None,
            karaoke: Karaoke::Sung,
            second: None,
            max_width: None,
            balance: true,
            anim: Animations::default(),
        }
    }
}


impl Default for Project {
    fn default() -> Self {
        Project::new(1080, 1920, crate::time::Fps::default())
    }
}
impl Default for Stage {
    fn default() -> Self {
        Stage { width: 1080, height: 1920, fps: crate::time::Fps::default(), background: Background::default(), motion_blur: None }
    }
}
impl Default for Source {
    fn default() -> Self {
        Source::Solid { color: Color::BLACK }
    }
}
impl Default for Mask {
    fn default() -> Self {
        Mask { shape: MaskShape::Ellipse, x: 0.0, y: 0.0, w: 0.5, h: 0.5, rotation: 0.0, feather: 0.0, radius: 0.0, invert: false }
    }
}
impl Default for FilterRef {
    fn default() -> Self {
        FilterRef { name: String::new(), intensity: 1.0 }
    }
}
impl Default for Paint {
    fn default() -> Self {
        Paint::Solid(Color::WHITE)
    }
}
impl Default for TextBox {
    fn default() -> Self {
        TextBox { paint: Paint::Solid(Color::BLACK), opacity: 1.0, radius: 0.0, pad_x: 0.0, pad_y: 0.0 }
    }
}
