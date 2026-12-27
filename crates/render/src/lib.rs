
mod aces2;
mod bspline;
mod compose;
pub mod core_adapter;
pub mod css_filter;
pub mod face;
pub mod grading;
mod gpu;
mod matte;
pub mod motion_blur;
mod project;
pub mod harness;
pub mod lut;
pub mod reshape;

pub use compose::{Compositor, FrameBuilder};
pub use gpu::{Gpu, Image, ImageKind, YuvMatrix};
pub use lut::Lut;
pub use matte::CUTOUT_SOFTNESS;
pub use project::{Compare, FileSources, ProjectRenderer, Sources};

#[derive(Debug, Clone, PartialEq)]
pub struct Error(pub String);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
pub(crate) fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error(msg.into()))
}

pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub background: Background<'a>,
    pub layers: Vec<Layer<'a>>,
    pub seed: u32,
}
impl<'a> Frame<'a> {
    pub fn new(width: u32, height: u32) -> Self {
        Frame { width, height, background: Background::Color([0.0, 0.0, 0.0, 1.0]), layers: Vec::new(), seed: 0 }
    }
    pub fn with(mut self, layer: Layer<'a>) -> Self {
        self.layers.push(layer);
        self
    }
}

#[derive(Clone)]
pub enum Background<'a> {
    Color([f32; 4]),
    Image { image: &'a Image, blur: f32, regions: Vec<Region>, adjust: Adjust, lut: Option<(&'a Lut, f32)> },
}

#[derive(Clone, Copy)]
pub enum Source<'a> {
    Image(&'a Image),
    Solid([f32; 4]),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    #[default]
    Fill,
    Contain,
    Cover,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskShape {
    Linear,
    Mirror,
    Ellipse,
    Rect,
    Star,
    Heart,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mask {
    pub shape: MaskShape,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rotation: f32,
    pub feather: f32,
    pub radius: f32,
    pub invert: bool,
}
impl Mask {
    pub fn new(shape: MaskShape) -> Self {
        Mask { shape, x: 0.0, y: 0.0, w: 0.5, h: 0.5, rotation: 0.0, feather: 0.0, radius: 0.0, invert: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjust {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub exposure: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub temperature: f32,
    pub tint: f32,
    pub sharpen: f32,
    pub vignette: f32,
    pub grain: f32,
    pub hue: f32,
    pub grayscale: f32,
    pub invert: f32,
}
impl Adjust {
    fn any_tone(&self) -> bool {
        [self.brightness, self.contrast, self.saturation, self.exposure, self.highlights, self.shadows, self.temperature, self.tint]
            .iter()
            .any(|v| *v != 0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromaKey {
    pub color: [f32; 3],
    pub tolerance: f32,
    pub softness: f32,
    pub spill: f32,
}
impl Default for ChromaKey {
    fn default() -> Self {
        ChromaKey { color: [0.0, 1.0, 0.0], tolerance: 0.5, softness: 0.3, spill: 0.8 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beauty {
    pub smooth: f32,
    pub whiten: f32,
    pub sharpen: f32,
}
impl Default for Beauty {
    fn default() -> Self {
        Beauty { smooth: 0.4, whiten: 0.2, sharpen: 0.1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub rect: [f32; 4],
    pub ellipse: bool,
    pub feather: f32,
    pub kind: RegionKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RegionKind {
    Mosaic(f32),
    Blur(f32),
}

#[derive(Clone, Default)]
pub struct ClipLook<'a> {
    pub corner_radii: Option<[f32; 4]>,
    pub(crate) fill: Option<Background<'a>>,
    pub(crate) shadow: Option<yunxin_core::Shadow>,
    pub(crate) backdrop_blur: f32,
    pub(crate) ink: [[f32; 4]; 8],
}

#[derive(Clone)]
pub struct Layer<'a> {
    pub source: Source<'a>,
    pub size: [f32; 2],
    pub center: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub anchor: [f32; 2],
    pub flip_h: bool,
    pub flip_v: bool,
    pub fit: Fit,
    pub crop: [f32; 4],
    pub corner_radius: f32,
    pub opacity: f32,
    pub blend: BlendMode,
    pub mask: Option<Mask>,
    pub look: ClipLook<'a>,
    pub adjust: Adjust,
    pub lut: Option<(&'a Lut, f32)>,
    pub regions: Vec<Region>,
    pub blur: f32,
    pub clip: Option<(yunxin_render_fx::Clip, f32)>,
    pub rotate_y: f32,
    pub content: Option<([f32; 2], f32, f32)>,
    pub chroma_key: Option<ChromaKey>,
    pub beauty: Option<Beauty>,
    pub glow: f32,
}
impl<'a> Layer<'a> {
    pub fn new(source: Source<'a>, size: [f32; 2], center: [f32; 2]) -> Self {
        Layer {
            source,
            size,
            center,
            scale: [1.0, 1.0],
            rotation: 0.0,
            anchor: [0.0, 0.0],
            flip_h: false,
            flip_v: false,
            fit: Fit::Fill,
            crop: [0.0; 4],
            corner_radius: 0.0,
            opacity: 1.0,
            blend: BlendMode::Normal,
            mask: None,
            look: ClipLook::default(),
            adjust: Adjust::default(),
            lut: None,
            regions: Vec::new(),
            blur: 0.0,
            clip: None,
            rotate_y: 0.0,
            content: None,
            chroma_key: None,
            beauty: None,
            glow: 0.0,
        }
    }

    pub(crate) fn inverse(&self) -> ([f32; 4], [f32; 2]) {
        let (s, c) = self.rotation.to_radians().sin_cos();
        let fx = if self.flip_h { -1.0 } else { 1.0 };
        let fy = if self.flip_v { -1.0 } else { 1.0 };
        let sx = fx / nonzero(self.scale[0]);
        let sy = fy / nonzero(self.scale[1]);
        let m = [sx * c, sx * s, -sy * s, sy * c];
        let a = self.anchor;
        let t = [self.center[0] + a[0], self.center[1] + a[1]];
        let off = [fx * a[0] - (m[0] * t[0] + m[1] * t[1]), fy * a[1] - (m[2] * t[0] + m[3] * t[1])];
        (m, off)
    }

    pub(crate) fn forward(&self) -> ([f32; 4], [f32; 2]) {
        let (m, o) = self.inverse();
        let det = m[0] * m[3] - m[1] * m[2];
        let f = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
        (f, [-(f[0] * o[0] + f[1] * o[1]), -(f[2] * o[0] + f[3] * o[1])])
    }
}

fn nonzero(v: f32) -> f32 {
    if v.abs() < 1e-6 {
        1e-6_f32.copysign(v)
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_round_trip() {
        let img = Source::Solid([1.0; 4]);
        let mut l = Layer::new(img, [400.0, 300.0], [500.0, 600.0]);
        l.scale = [1.5, 0.75];
        l.rotation = 30.0;
        l.anchor = [50.0, -20.0];
        l.flip_h = true;
        let (m, o) = l.inverse();
        let (f, fo) = l.forward();
        let p = [l.center[0] + 50.0, l.center[1] - 20.0];
        let q = [m[0] * p[0] + m[1] * p[1] + o[0], m[2] * p[0] + m[3] * p[1] + o[1]];
        assert!((q[0] + 50.0).abs() < 1e-3 && (q[1] + 20.0).abs() < 1e-3, "{q:?}");
        let back = [f[0] * q[0] + f[1] * q[1] + fo[0], f[2] * q[0] + f[3] * q[1] + fo[1]];
        assert!((back[0] - p[0]).abs() < 1e-3 && (back[1] - p[1]).abs() < 1e-3);
    }
}
