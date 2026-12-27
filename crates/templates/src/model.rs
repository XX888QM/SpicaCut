
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;

pub type Us = i64;


#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Len {
    pub px: f32,
    pub pct: f32,
    pub em: f32,
    pub vw: f32,
    pub vh: f32,
}

impl Len {
    pub const fn px(v: f32) -> Len {
        Len { px: v, pct: 0.0, em: 0.0, vw: 0.0, vh: 0.0 }
    }
    pub const fn pct(v: f32) -> Len {
        Len { px: 0.0, pct: v, em: 0.0, vw: 0.0, vh: 0.0 }
    }
    pub const fn em(v: f32) -> Len {
        Len { px: 0.0, pct: 0.0, em: v, vw: 0.0, vh: 0.0 }
    }
    pub fn is_zero(&self) -> bool {
        *self == Len::default()
    }
    pub fn at(&self, base: f32, em: f32, stage: (f32, f32)) -> f32 {
        self.px + self.pct * base / 100.0 + self.em * em + self.vw * stage.0 / 100.0 + self.vh * stage.1 / 100.0
    }
    pub fn lerp(&self, b: &Len, k: f32) -> Len {
        let m = |x: f32, y: f32| x + (y - x) * k;
        Len { px: m(self.px, b.px), pct: m(self.pct, b.pct), em: m(self.em, b.em), vw: m(self.vw, b.vw), vh: m(self.vh, b.vh) }
    }
    pub fn add(&self, b: &Len) -> Len {
        Len { px: self.px + b.px, pct: self.pct + b.pct, em: self.em + b.em, vw: self.vw + b.vw, vh: self.vh + b.vh }
    }
    pub fn scale(&self, k: f32) -> Len {
        Len { px: self.px * k, pct: self.pct * k, em: self.em * k, vw: self.vw * k, vh: self.vh * k }
    }
}

fn num(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

impl fmt::Display for Len {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        for (v, u) in [(self.px, "px"), (self.pct, "%"), (self.em, "em"), (self.vw, "vw"), (self.vh, "vh")] {
            if v != 0.0 {
                if !out.is_empty() && v > 0.0 {
                    out.push('+');
                }
                out += &num(v);
                out += u;
            }
        }
        if out.is_empty() {
            out.push('0');
        }
        f.write_str(&out)
    }
}

impl std::str::FromStr for Len {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim();
        let mut out = Len::default();
        let b = s.as_bytes();
        let mut i = 0;
        if s.is_empty() {
            return Err("空的长度".into());
        }
        while i < b.len() {
            let start = i;
            if b[i] == b'+' || b[i] == b'-' {
                i += 1;
            }
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' || b[i] == b'e' && i + 1 < b.len() && b[i + 1].is_ascii_digit()) {
                i += 1;
            }
            let v: f32 = s[start..i].parse().map_err(|_| format!("看不懂的长度：{s}"))?;
            let us = i;
            while i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'%') {
                i += 1;
            }
            match &s[us..i] {
                "" | "px" => out.px += v,
                "%" => out.pct += v,
                "em" => out.em += v,
                "vw" => out.vw += v,
                "vh" => out.vh += v,
                u => return Err(format!("不认识的单位 {u}：{s}")),
            }
        }
        Ok(out)
    }
}

impl Serialize for Len {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.pct == 0.0 && self.em == 0.0 && self.vw == 0.0 && self.vh == 0.0 {
            s.serialize_f64((self.px as f64 * 1000.0).round() / 1000.0)
        } else {
            s.serialize_str(&self.to_string())
        }
    }
}

impl<'de> Deserialize<'de> for Len {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match serde_json::Value::deserialize(d)? {
            serde_json::Value::Number(n) => Ok(Len::px(n.as_f64().unwrap_or(0.0) as f32)),
            serde_json::Value::String(s) => s.parse().map_err(serde::de::Error::custom),
            v => Err(serde::de::Error::custom(format!("长度要写数字或字符串：{v}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Color {
    Rgba([u8; 4]),
    Var(String),
    Current,
}

impl Color {
    pub const CLEAR: Color = Color::Rgba([0, 0, 0, 0]);
    pub const WHITE: Color = Color::Rgba([255, 255, 255, 255]);
    pub const BLACK: Color = Color::Rgba([0, 0, 0, 255]);
    pub fn hex(s: &str) -> Option<Color> {
        let h = s.strip_prefix('#')?;
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok();
        Some(Color::Rgba(match h.len() {
            3 => [v(0, 1)? * 17, v(1, 1)? * 17, v(2, 1)? * 17, 255],
            4 => [v(0, 1)? * 17, v(1, 1)? * 17, v(2, 1)? * 17, v(3, 1)? * 17],
            6 => [v(0, 2)?, v(2, 2)?, v(4, 2)?, 255],
            8 => [v(0, 2)?, v(2, 2)?, v(4, 2)?, v(6, 2)?],
            _ => return None,
        }))
    }
    pub fn rgba(&self) -> Option<[u8; 4]> {
        match self {
            Color::Rgba(c) => Some(*c),
            _ => None,
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Color::Rgba([r, g, b, 255]) => write!(f, "#{r:02x}{g:02x}{b:02x}"),
            Color::Rgba([r, g, b, a]) => write!(f, "#{r:02x}{g:02x}{b:02x}{a:02x}"),
            Color::Var(n) => write!(f, "${n}"),
            Color::Current => f.write_str("currentColor"),
        }
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if s == "currentColor" {
            Ok(Color::Current)
        } else if let Some(v) = s.strip_prefix('$') {
            Ok(Color::Var(v.into()))
        } else {
            Color::hex(&s).ok_or_else(|| serde::de::Error::custom(format!("看不懂的颜色：{s}")))
        }
    }
}


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub group: String,
    #[serde(default)]
    pub about: String,
    pub stage: Size,
    pub music: Music,
    pub beats: f64,
    pub cover: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub talk: bool,
    pub themes: Vec<Theme>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placeholder: Vec<Color>,
    pub fields: Vec<Field>,
    pub slots: Vec<Slot>,
    pub clips: Vec<Clip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Music {
    pub id: String,
    pub file: String,
    pub license: String,
    pub beat: f64,
    pub from: f64,
}

impl Music {
    pub fn secs(&self, beats: f64) -> f64 {
        beats * self.beat
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub vars: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub default: String,
    pub max_len: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub label: String,
    pub start: f64,
    pub beats: f64,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default = "one", skip_serializing_if = "is_one_f64")]
    pub speed: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    #[default]
    Cover,
    Contain,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub track: u32,
    pub start: f64,
    pub beats: f64,
    pub name: String,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Body {
    Layer {
        root: Box<Node>,
    },
    Transition {
        id: String,
    },
    Effect {
        id: String,
    },
}


#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Node {
    pub kind: Kind,
    #[serde(skip_serializing_if = "Layout::is_default")]
    pub layout: Layout,
    #[serde(skip_serializing_if = "Look::is_default")]
    pub look: Look,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextStyle>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anims: Vec<Anim>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub class: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Box,
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
    },
    Vector {
        view_box: [f32; 4],
        #[serde(default, skip_serializing_if = "is_false")]
        stretch: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        slice: bool,
    },
    Path {
        d: String,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        #[serde(default)]
        rx: f32,
    },
    Polygon {
        points: Vec<[f32; 2]>,
    },
    Star {
        cx: f32,
        cy: f32,
        n: u32,
        outer: f32,
        inner: f32,
        #[serde(default)]
        rotate: f32,
    },
    Media {
        slot: usize,
        #[serde(default)]
        fit: Fit,
    },
    Sticker {
        id: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    #[serde(skip_serializing_if = "is_false")]
    pub abs: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Len>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<Len>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Len>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Len>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Len>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Len>,
    #[serde(skip_serializing_if = "is_zero4")]
    pub margin: [Len; 4],
    #[serde(skip_serializing_if = "is_zero4")]
    pub padding: [Len; 4],
    #[serde(skip_serializing_if = "Flow::is_block")]
    pub flow: Flow,
    #[serde(skip_serializing_if = "Len::is_zero")]
    pub gap: Len,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub justify: Option<Justify>,
    #[serde(skip_serializing_if = "is_false")]
    pub stretch_self: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub hug: bool,
    #[serde(skip_serializing_if = "is_zero_f")]
    pub grow: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_width: Option<Len>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<Len>,
}

fn is_zero4(v: &[Len; 4]) -> bool {
    v.iter().all(Len::is_zero)
}

impl Layout {
    fn is_default(&self) -> bool {
        *self == Layout::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    #[default]
    Block,
    Row,
    Column,
    Stack,
    Overlap,
}

impl Flow {
    fn is_block(&self) -> bool {
        *self == Flow::Block
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fill: Vec<Fill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Border>,
    #[serde(skip_serializing_if = "is_zero4")]
    pub radius: [Len; 4],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shadows: Vec<Shadow>,
    #[serde(skip_serializing_if = "is_one")]
    pub opacity: f32,
    #[serde(skip_serializing_if = "is_false")]
    pub clip_children: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<ClipShape>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mask: Vec<Fill>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blend: Option<String>,
    #[serde(skip_serializing_if = "is_zero2")]
    pub translate: [Len; 2],
    #[serde(skip_serializing_if = "is_zero_f")]
    pub rotate: f32,
    #[serde(skip_serializing_if = "is_one2")]
    pub scale: [f32; 2],
    #[serde(skip_serializing_if = "is_center")]
    pub origin: [Len; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matrix: Option<[f32; 6]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paint: Option<Paint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
}

fn is_one(v: &f32) -> bool {
    *v == 1.0
}
fn is_zero_f(v: &f32) -> bool {
    *v == 0.0
}
fn is_zero2(v: &[Len; 2]) -> bool {
    v[0].is_zero() && v[1].is_zero()
}
fn is_one2(v: &[f32; 2]) -> bool {
    *v == [1.0, 1.0]
}
fn is_center(v: &[Len; 2]) -> bool {
    *v == [Len::pct(50.0), Len::pct(50.0)]
}

impl Default for Look {
    fn default() -> Self {
        Look {
            fill: vec![],
            border: None,
            outline: None,
            radius: Default::default(),
            shadows: vec![],
            opacity: 1.0,
            clip_children: false,
            clip: None,
            mask: vec![],
            filters: vec![],
            blend: None,
            translate: Default::default(),
            rotate: 0.0,
            scale: [1.0, 1.0],
            origin: [Len::pct(50.0), Len::pct(50.0)],
            matrix: None,
            motion_path: None,
            paint: None,
            stroke: None,
        }
    }
}

impl Look {
    fn is_default(&self) -> bool {
        *self == Look::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub paint: Paint,
    #[serde(default, skip_serializing_if = "is_zero2")]
    pub pos: [Len; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[Len; 2]>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub tile: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Paint {
    Solid {
        color: Color,
    },
    Linear {
        angle: f32,
        stops: Vec<Stop>,
        #[serde(default, skip_serializing_if = "is_false")]
        repeat: bool,
    },
    Radial {
        #[serde(default, skip_serializing_if = "is_false")]
        circle: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<[Len; 2]>,
        at: [Len; 2],
        stops: Vec<Stop>,
        #[serde(default, skip_serializing_if = "is_false")]
        repeat: bool,
    },
    Conic {
        #[serde(default)]
        from: f32,
        at: [Len; 2],
        stops: Vec<Stop>,
        #[serde(default, skip_serializing_if = "is_false")]
        repeat: bool,
    },
}

impl Paint {
    pub fn solid(c: Color) -> Paint {
        Paint::Solid { color: c }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub color: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Len>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Border {
    pub width: [Len; 4],
    pub color: Color,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dashed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub x: Len,
    pub y: Len,
    #[serde(default, skip_serializing_if = "Len::is_zero")]
    pub blur: Len,
    #[serde(default, skip_serializing_if = "Len::is_zero")]
    pub spread: Len,
    pub color: Color,
    #[serde(default, skip_serializing_if = "is_false")]
    pub inset: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipShape {
    Inset {
        sides: [Len; 4],
        #[serde(default, skip_serializing_if = "Len::is_zero")]
        round: Len,
    },
    Circle {
        r: Len,
        at: [Len; 2],
    },
    Polygon {
        points: Vec<[Len; 2]>,
    },
    Path {
        d: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Filter {
    Blur {
        r: Len,
    },
    DropShadow {
        shadow: Shadow,
    },
    Saturate {
        v: f32,
    },
    Grayscale {
        v: f32,
    },
    Brightness {
        v: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Color,
    pub width: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dash: Vec<f32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cap: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub join: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fixed_width: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub under: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub font: String,
    pub size: Len,
    pub weight: u16,
    pub color: Color,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Paint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<(Len, Color)>,
    #[serde(skip_serializing_if = "is_false")]
    pub stroke_under: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shadows: Vec<Shadow>,
    #[serde(skip_serializing_if = "Len::is_zero")]
    pub spacing: Len,
    pub line_height: f32,
    #[serde(skip_serializing_if = "is_false")]
    pub vertical: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_w: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_h: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit_lines: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit_box: Option<f32>,
    #[serde(skip_serializing_if = "is_false")]
    pub balance: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub fit_parent: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font: "$font".into(),
            size: Len::px(50.0),
            weight: 400,
            color: Color::Var("ink".into()),
            gradient: None,
            stroke: None,
            stroke_under: false,
            shadows: vec![],
            spacing: Len::default(),
            line_height: 1.16,
            vertical: false,
            align: None,
            max_w: None,
            max_h: None,
            fit_lines: None,
            fit_box: None,
            balance: false,
            fit_parent: false,
        }
    }
}


#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct At {
    #[serde(default, skip_serializing_if = "is_zero64")]
    pub secs: f64,
    #[serde(default, skip_serializing_if = "is_zero64")]
    pub len: f64,
}

fn is_zero64(v: &f64) -> bool {
    *v == 0.0
}

impl At {
    pub fn secs(s: f64) -> At {
        At { secs: s, len: 0.0 }
    }
    pub fn of(&self, clip_len: f64) -> f64 {
        self.secs + self.len * clip_len
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anim {
    pub name: String,
    #[serde(default, skip_serializing_if = "At::is_zero")]
    pub delay: At,
    pub dur: At,
    pub ease: [f32; 4],
    #[serde(default = "one", skip_serializing_if = "is_one_f64")]
    pub count: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub forever: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub alternate: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hold_before: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hold_after: bool,
    pub keys: Vec<Key>,
}

fn one() -> f64 {
    1.0
}
fn is_one_f64(v: &f64) -> bool {
    *v == 1.0
}

impl At {
    fn is_zero(&self) -> bool {
        self.secs == 0.0 && self.len == 0.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub at: f32,
    #[serde(flatten)]
    pub props: Props,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Props {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translate: Option<[Len; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blur: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<ClipShape>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draw: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_pos: Option<[Len; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

pub mod ease {
    pub const LINEAR: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    pub const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.0];
    pub const IN: [f32; 4] = [0.42, 0.0, 1.0, 1.0];
    pub const OUT: [f32; 4] = [0.0, 0.0, 0.58, 1.0];
    pub const IN_OUT: [f32; 4] = [0.42, 0.0, 0.58, 1.0];
}
