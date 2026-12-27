
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const WHITE: Rgba = Rgba([255, 255, 255, 255]);
    pub const BLACK: Rgba = Rgba([0, 0, 0, 255]);
    pub const CLEAR: Rgba = Rgba([0, 0, 0, 0]);

    pub fn css(s: &str) -> Option<Rgba> {
        let s = s.trim();
        if s == "transparent" {
            return Some(Rgba::CLEAR);
        }
        if let Some(h) = s.strip_prefix('#') {
            let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
            let n = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|v| v * 17);
            return match h.len() {
                3 => Some(Rgba([n(0)?, n(1)?, n(2)?, 255])),
                6 => Some(Rgba([b(0)?, b(2)?, b(4)?, 255])),
                8 => Some(Rgba([b(0)?, b(2)?, b(4)?, b(6)?])),
                _ => None,
            };
        }
        let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.strip_suffix(')')?;
        let nums: Vec<f32> =
            inner.split([',', ' ', '/']).filter(|x| !x.is_empty()).map(|x| x.parse().ok()).collect::<Option<_>>()?;
        let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        match nums[..] {
            [r, g, b] => Some(Rgba([c(r), c(g), c(b), 255])),
            [r, g, b, a] => Some(Rgba([c(r), c(g), c(b), c(a * 255.0)])),
            _ => None,
        }
    }

    pub fn alpha(self, k: f32) -> Rgba {
        let [r, g, b, a] = self.0;
        Rgba([r, g, b, (a as f32 * k.clamp(0.0, 1.0)).round() as u8])
    }

    pub fn readable_on(self) -> Rgba {
        let [r, g, b, _] = self.0;
        if 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 150.0 {
            Rgba::BLACK
        } else {
            Rgba::WHITE
        }
    }

    pub(crate) fn skia(self) -> tiny_skia::Color {
        let [r, g, b, a] = self.0;
        tiny_skia::Color::from_rgba8(r, g, b, a)
    }
}

impl Serialize for Rgba {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let [r, g, b, a] = self.0;
        if a == 255 {
            s.collect_str(&format_args!("#{r:02X}{g:02X}{b:02X}"))
        } else {
            s.collect_str(&format_args!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
        }
    }
}
impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgba::css(&s).ok_or_else(|| serde::de::Error::custom(format!("颜色写法不对：{s}")))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    Solid(Rgba),
    Linear { angle: f32, stops: Vec<(f32, Rgba)> },
}

impl Paint {
    pub fn linear(angle: f32, stops: &[(&str, Option<f32>)]) -> Paint {
        let n = stops.len().max(2) - 1;
        let stops = stops
            .iter()
            .enumerate()
            .map(|(i, (c, at))| (at.unwrap_or(i as f32 / n as f32), Rgba::css(c).unwrap_or(Rgba::CLEAR)))
            .collect();
        Paint::Linear { angle, stops }
    }

    pub(crate) fn is_clear(&self) -> bool {
        match self {
            Paint::Solid(c) => c.0[3] == 0,
            Paint::Linear { stops, .. } => stops.iter().all(|s| s.1 .0[3] == 0),
        }
    }

    pub(crate) fn shader(&self, w: f32, h: f32, opacity: f32) -> tiny_skia::Shader<'static> {
        match self {
            Paint::Solid(c) => tiny_skia::Shader::SolidColor(c.alpha(opacity).skia()),
            Paint::Linear { angle, stops } => {
                let a = angle.to_radians();
                let (dx, dy) = (a.sin(), -a.cos());
                let half = (w * dx.abs() + h * dy.abs()) / 2.0;
                let (cx, cy) = (w / 2.0, h / 2.0);
                let p0 = tiny_skia::Point::from_xy(cx - dx * half, cy - dy * half);
                let p1 = tiny_skia::Point::from_xy(cx + dx * half, cy + dy * half);
                let st: Vec<_> =
                    stops.iter().map(|(at, c)| tiny_skia::GradientStop::new(*at, c.alpha(opacity).skia())).collect();
                tiny_skia::LinearGradient::new(
                    p0,
                    p1,
                    st,
                    tiny_skia::SpreadMode::Pad,
                    tiny_skia::Transform::identity(),
                )
                .unwrap_or(tiny_skia::Shader::SolidColor(stops.first().map(|s| s.1).unwrap_or(Rgba::CLEAR).skia()))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Rgba,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub color: Rgba,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub blur: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxStyle {
    pub paint: Paint,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub pad_x: f32,
    #[serde(default)]
    pub pad_y: f32,
}
fn one() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub families: Vec<String>,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub letter_spacing: f32,
    pub line_height: f32,
    pub align: Align,
    pub vertical: bool,
    pub fill: Paint,
    pub strokes: Vec<Stroke>,
    pub shadows: Vec<Shadow>,
    pub background: Option<BoxStyle>,
    pub underline: bool,
    pub runs: Vec<Run>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    pub from: usize,
    pub to: usize,
    pub family: Option<String>,
    pub size: Option<f32>,
    pub weight: Option<u16>,
    pub color: Option<Rgba>,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            families: vec!["Noto Sans SC".into()],
            size: 64.0,
            weight: 400,
            italic: false,
            letter_spacing: 0.0,
            line_height: 1.2,
            align: Align::Center,
            vertical: false,
            fill: Paint::Solid(Rgba::WHITE),
            strokes: Vec::new(),
            shadows: Vec::new(),
            background: None,
            underline: false,
            runs: Vec::new(),
        }
    }
}
