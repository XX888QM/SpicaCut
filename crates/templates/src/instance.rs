
use crate::model::{Body, Color, Fit, Kind, Node, Template, Us};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Framing {
    pub fit: Fit,
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for Framing {
    fn default() -> Self {
        Framing { fit: Fit::Cover, x: 0.5, y: 0.5, zoom: 1.0 }
    }
}

pub const MAX_ZOOM: f32 = 3.0;

impl Framing {
    pub fn place(&self, b: [f32; 4], iw: f32, ih: f32) -> [f32; 4] {
        let (iw, ih) = (iw.max(1.0), ih.max(1.0));
        let k = match self.fit {
            Fit::Cover => (b[2] / iw).max(b[3] / ih),
            Fit::Contain => (b[2] / iw).min(b[3] / ih),
        } * self.zoom;
        let (w, h) = (iw * k, ih * k);
        [b[0] + (b[2] - w) * self.x, b[1] + (b[3] - h) * self.y, w, h]
    }

    fn check(&self) -> Result<(), String> {
        let unit = |v: f32| (0.0..=1.0).contains(&v);
        if !unit(self.x) || !unit(self.y) {
            return Err(format!("取景的位置要在 0–1 之间，现在 x {} y {}", self.x, self.y));
        }
        if !(1.0..=MAX_ZOOM).contains(&self.zoom) {
            return Err(format!("取景放大要在 1–{MAX_ZOOM} 倍之间，现在 {}", self.zoom));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaIn {
    pub path: String,
    #[serde(default)]
    pub video: bool,
    #[serde(default)]
    pub secs: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FillIn {
    pub media: Vec<MediaIn>,
    pub texts: BTreeMap<String, String>,
    pub theme: usize,
    pub vars: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub frames: BTreeMap<usize, Framing>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hide: Vec<usize>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub starts: BTreeMap<usize, f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub template: String,
    pub duration: Us,
    pub music: Option<(String, Us)>,
    pub vars: BTreeMap<String, String>,
    pub clips: Vec<PlacedClip>,
    #[serde(default)]
    pub slot_media: Vec<Option<MediaIn>>,
    #[serde(default)]
    pub beat: f64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub frames: BTreeMap<usize, Framing>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub starts: BTreeMap<usize, Us>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlacedClip {
    pub track: u32,
    pub start: Us,
    pub dur: Us,
    pub name: String,
    pub body: PlacedBody,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlacedBody {
    Layer {
        root: Node,
    },
    Media {
        slot: usize,
        path: Option<String>,
        video: bool,
        root: Node,
    },
    Transition {
        id: String,
    },
    Effect {
        id: String,
    },
}

fn us(s: f64) -> Us {
    (s * 1e6).round() as Us
}

pub fn media_slot(n: &Node) -> Option<usize> {
    if let Kind::Media { slot, .. } = n.kind {
        return Some(slot);
    }
    n.children.iter().find_map(media_slot)
}

fn put_texts(n: &mut Node, texts: &BTreeMap<String, String>) {
    if let Kind::Text { text, field: Some(f) } = &mut n.kind {
        if let Some(v) = texts.get(f) {
            *text = v.clone();
        }
    }
    for c in &mut n.children {
        put_texts(c, texts);
    }
}

impl Template {
    pub fn beat_secs(&self, fill: &FillIn) -> f64 {
        match (self.talk, fill.media.first().and_then(|m| m.secs)) {
            (true, Some(s)) if s > 0.0 => s / self.beats,
            _ => self.music.beat,
        }
    }

    pub fn beat_times(&self) -> Vec<f64> {
        (0..=self.beats.round() as usize).map(|i| i as f64 * self.music.beat).collect()
    }

    fn check_starts(&self, fill: &FillIn, beat: f64) -> Result<BTreeMap<usize, Us>, String> {
        let mut out = BTreeMap::new();
        for (slot, from) in &fill.starts {
            let s = self.slots.get(*slot).ok_or_else(|| format!("「{}」只有 {} 格素材，没有第 {slot} 格（从 0 数），设不了从第几秒开始放", self.name, self.slots.len()))?;
            let name = &s.label;
            let m = (!fill.media.is_empty()).then(|| &fill.media[slot % fill.media.len()]).filter(|m| m.video);
            let Some(m) = m else { return Err(format!("「{name}」放的不是视频，不能设从第几秒开始放")) };
            if !from.is_finite() || *from < 0.0 {
                return Err(format!("「{name}」从第几秒开始放要写 0 或正数，现在是 {from}"));
            }
            let Some(len) = m.secs.filter(|l| *l > 0.0) else { return Err(format!("「{name}」不知道这段视频多长，设不了从第几秒开始放")) };
            let need = s.beats * beat * s.speed;
            if *from >= len {
                return Err(format!("「{name}」的视频只有 {len:.1} 秒，不能从第 {from:.1} 秒开始放"));
            }
            if from + need > len + 1e-3 {
                return Err(format!("「{name}」要放 {need:.1} 秒，视频从第 {from:.1} 秒开始只剩 {:.1} 秒，最多从第 {:.1} 秒开始", len - from, (len - need).max(0.0)));
            }
            out.insert(*slot, us(*from));
        }
        Ok(out)
    }

    pub fn instantiate(&self, fill: &FillIn) -> Result<Instance, String> {
        for (k, v) in &fill.texts {
            let f = self.fields.iter().find(|f| &f.id == k).ok_or_else(|| format!("「{}」没有叫 {k} 的字", self.name))?;
            let n = v.chars().count();
            if n > f.max_len {
                return Err(format!("「{}」最多 {} 个字，现在 {n} 个", f.label, f.max_len));
            }
        }
        let theme = match self.themes.get(fill.theme) {
            Some(t) => t,
            None if fill.theme == 0 => return Err("模板没有配色".into()),
            None => return Err(format!("「{}」只有 {} 套配色，没有第 {} 套（从 0 数）", self.name, self.themes.len(), fill.theme)),
        };
        if let Some(k) = fill.vars.keys().find(|k| !self.themes.iter().any(|t| t.vars.contains_key(*k))) {
            let known: Vec<&String> = self.themes.iter().flat_map(|t| t.vars.keys()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            return Err(format!("「{}」没有叫 {k} 的变量，能改的：{}", self.name, known.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("、")));
        }
        for (k, v) in &fill.vars {
            if k != "font" && Color::hex(v).is_none() {
                return Err(format!("「{}」的颜色 {k} 要写成十六进制颜色，例如 #ff8800", self.name));
            }
        }
        for (slot, f) in &fill.frames {
            if *slot >= self.slots.len() {
                return Err(format!("「{}」只有 {} 格素材，没有第 {slot} 格（从 0 数）的取景", self.name, self.slots.len()));
            }
            f.check()?;
        }
        if let Some(i) = fill.hide.iter().find(|i| **i >= self.clips.len()) {
            return Err(format!("「{}」只有 {} 层，藏不了第 {i} 层（从 0 数）", self.name, self.clips.len()));
        }
        let mut vars = theme.vars.clone();
        vars.extend(fill.vars.clone());
        let beat = self.beat_secs(fill);
        let starts = self.check_starts(fill, beat)?;
        let clips = self
            .clips
            .iter()
            .enumerate()
            .filter(|(i, _)| !fill.hide.contains(i))
            .map(|(_, c)| {
                let body = match &c.body {
                    Body::Layer { root } => {
                        let mut root = (**root).clone();
                        put_texts(&mut root, &fill.texts);
                        match media_slot(&root) {
                            Some(slot) => {
                                let m = (!fill.media.is_empty()).then(|| &fill.media[slot % fill.media.len()]);
                                PlacedBody::Media { slot, path: m.map(|m| m.path.clone()), video: m.is_some_and(|m| m.video), root }
                            }
                            None => PlacedBody::Layer { root },
                        }
                    }
                    Body::Transition { id } => PlacedBody::Transition { id: id.clone() },
                    Body::Effect { id } => PlacedBody::Effect { id: id.clone() },
                };
                PlacedClip { track: c.track, start: us(c.start * beat), dur: us(c.beats * beat), name: c.name.clone(), body }
            })
            .collect();
        let slot_media = (0..self.slots.len()).map(|i| (!fill.media.is_empty()).then(|| fill.media[i % fill.media.len()].clone())).collect();
        Ok(Instance {
            slot_media,
            frames: fill.frames.clone(),
            starts,
            beat,
            template: self.id.clone(),
            duration: us(self.beats * beat),
            music: Some((self.music.file.clone(), us(self.music.from))),
            vars,
            clips,
        })
    }
}

pub const CAPTION_BAND: (f32, f32) = (0.72, 0.80);

fn lowest_text(l: &crate::frame::Layer, m: &crate::frame::Mat, op: f32, cut: f32, low: &mut f32) {
    let o = op * l.opacity;
    if o < 0.05 {
        return;
    }
    let mm = crate::frame::mul(m, &l.m);
    if let crate::frame::Content::Text(t) = &l.content {
        let [x, y, w, h] = t.area;
        for (a, b) in [(x, y + h), (x + w, y + h), (x, y), (x + w, y)] {
            *low = low.max((mm[1] * a + mm[3] * b + mm[5]).min(cut));
        }
    }
    let bottom = |r: [f32; 4]| [(r[0], r[1] + r[3]), (r[0] + r[2], r[1] + r[3])].iter().map(|(a, b)| mm[1] * a + mm[3] * b + mm[5]).fold(f32::MIN, f32::max);
    let mut cut = if l.clip_children { cut.min(bottom([0.0, 0.0, l.w, l.h])) } else { cut };
    if let Some(crate::frame::Shape2::Rect { rect, .. }) = &l.clip {
        cut = cut.min(bottom(*rect));
    }
    for k in &l.kids {
        lowest_text(k, &mm, o, cut, low);
    }
}

fn has_text(n: &Node) -> bool {
    matches!(n.kind, Kind::Text { .. }) || n.children.iter().any(has_text)
}

fn painted(l: &crate::frame::Layer, m: &crate::frame::Mat, b: &mut [f32; 4]) {
    use crate::frame::Content;
    if l.opacity < 0.05 {
        return;
    }
    let mm = crate::frame::mul(m, &l.m);
    if !l.fills.is_empty() || l.border.is_some() || matches!(l.content, Content::Media { .. } | Content::Shape(_) | Content::Sticker { .. }) {
        for (x, y) in [(0.0, 0.0), (l.w, 0.0), (0.0, l.h), (l.w, l.h)] {
            let (px, py) = (mm[0] * x + mm[2] * y + mm[4], mm[1] * x + mm[3] * y + mm[5]);
            *b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
        }
    }
    for k in &l.kids {
        painted(k, &mm, b);
    }
}

pub fn make_room(inst: &mut Instance, stage: (f32, f32)) -> f32 {
    use crate::frame::{frame, Env, IDENTITY};
    use crate::layout::{Approx, Ctx};
    let font = inst.vars.get("font").cloned().unwrap_or_else(|| "hei".into());
    let env = Env { ctx: Ctx { stage, measure: &Approx, font }, vars: &inst.vars };
    let mut low: f32 = 0.0;
    for c in &inst.clips {
        let root = match &c.body {
            PlacedBody::Layer { root } | PlacedBody::Media { root, .. } if has_text(root) => root,
            _ => continue,
        };
        let len = c.dur as f64 / 1e6;
        for k in 1..8 {
            lowest_text(&frame(root, len * k as f64 / 8.0, len, &env), &IDENTITY, 1.0, f32::MAX, &mut low);
        }
    }
    let top = stage.1 * CAPTION_BAND.0 - 12.0;
    if low <= top {
        return 1.0;
    }
    let k = top / low;
    let (w, h) = stage;
    let full = |b: [f32; 4]| b[0] <= w * 0.03 && b[2] >= w * 0.97 && (b[1] <= h * 0.03 || b[3] >= h * 0.97) && b[3] - b[1] >= h * 0.4;
    let shrink = |kids: Vec<Node>| {
        let mut wrap = Node { children: kids, ..Default::default() };
        wrap.layout.abs = true;
        wrap.layout.left = Some(crate::model::Len::px(0.0));
        wrap.layout.top = Some(crate::model::Len::px(0.0));
        wrap.layout.width = Some(crate::model::Len::px(w));
        wrap.layout.height = Some(crate::model::Len::px(h));
        wrap.look.scale = [k, k];
        wrap.look.origin = [crate::model::Len::pct(50.0), crate::model::Len::px(0.0)];
        wrap
    };
    for c in &mut inst.clips {
        let len = c.dur as f64 / 1e6;
        let root = match &mut c.body {
            PlacedBody::Layer { root } | PlacedBody::Media { root, .. } => root,
            _ => continue,
        };
        let f = frame(root, len * 0.5, len, &env);
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        painted(&f, &IDENTITY, &mut b);
        if !has_text(root) && full(b) {
            continue;
        }
        if f.kids.len() != root.children.len() {
            *root = Node { children: vec![shrink(vec![std::mem::take(root)])], ..Default::default() };
            continue;
        }
        let keep: Vec<bool> = root.children.iter().zip(&f.kids).map(|(n, l)| {
            let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            painted(l, &f.m, &mut b);
            !has_text(n) && full(b)
        }).collect();
        let mut out: Vec<Node> = Vec::new();
        let mut run: Vec<Node> = Vec::new();
        for (n, keep) in std::mem::take(&mut root.children).into_iter().zip(keep) {
            if keep {
                if !run.is_empty() {
                    out.push(shrink(std::mem::take(&mut run)));
                }
                out.push(n);
            } else {
                run.push(n);
            }
        }
        if !run.is_empty() {
            out.push(shrink(run));
        }
        root.children = out;
    }
    k
}
