
use yunxin_core as core;

use crate::{Adjust, Background, Beauty, BlendMode, ChromaKey, Image, Layer, Lut, Mask, MaskShape, Region, RegionKind, Source};

pub fn color(c: core::Color) -> [f32; 4] {
    c.0.map(|v| v as f32 / 255.0)
}

pub fn solid_source(l: &core::Layer) -> Option<Source<'static>> {
    match &l.source {
        core::Source::Solid { color: c } => Some(Source::Solid(color(*c))),
        _ => None,
    }
}

pub const MIN_FILL_BLUR: f32 = 0.8;

pub fn background<'a>(bg: &core::Background, stage: [f32; 2], image: Option<&'a Image>, main: Option<&core::Layer>, lut: Option<(&'a Lut, f32)>) -> Background<'a> {
    match (bg, image) {
        (core::Background::Color { color: c }, _) => Background::Color(color(*c)),
        (core::Background::Blur { amount }, Some(i)) => {
            let cover_w = i.width as f32 * (stage[0] / i.width as f32).max(stage[1] / i.height as f32);
            let regions = main.map(|l| mosaic(l, cover_w)).unwrap_or_default();
            let adjust = main.map(|l| adjust(&l.visual.adjust)).unwrap_or_default();
            Background::Image { image: i, blur: (*amount as f32).clamp(MIN_FILL_BLUR, 1.0) * stage[0].min(stage[1]) * 0.05, regions, adjust, lut }
        }
        (core::Background::Image { .. }, Some(i)) => Background::Image { image: i, blur: 0.0, regions: Vec::new(), adjust: Adjust::default(), lut: None },
        _ => Background::Color([0.0, 0.0, 0.0, 1.0]),
    }
}

fn mosaic(l: &core::Layer, box_w: f32) -> Vec<Region> {
    if l.mosaic_cell <= 0.0 {
        return Vec::new();
    }
    let cell = (l.mosaic_cell as f32 * box_w).max(2.0);
    l.mosaic.iter().map(|m| Region { rect: [m.x as f32, m.y as f32, m.w as f32, m.h as f32], ellipse: m.oval, feather: 0.0, kind: RegionKind::Mosaic(cell) }).collect()
}

pub fn layer<'a>(l: &core::Layer, source: Source<'a>, stage: [f32; 2], lut: Option<(&'a Lut, f32)>) -> Layer<'a> {
    layer_scaled(l, source, stage, 1.0, lut)
}

pub fn layer_scaled<'a>(l: &core::Layer, source: Source<'a>, out: [f32; 2], k: f32, lut: Option<(&'a Lut, f32)>) -> Layer<'a> {
    let stage = out;
    let v = &l.visual;
    let size = match (source, &l.source) {
        (Source::Image(i), core::Source::Text(_) | core::Source::Cue(_)) => [i.width as f32, i.height as f32],
        (Source::Image(_), core::Source::Compound { .. }) | (Source::Solid(_), _) => stage,
        (Source::Image(i), _) => {
            let (sx, sy) = (stage[0] / i.width as f32, stage[1] / i.height as f32);
            let s = if v.fill == Some(core::ClipFill::Cover) { sx.max(sy) } else { sx.min(sy) };
            [i.width as f32 * s, i.height as f32 * s]
        }
    };
    let t = &v.transform;
    let mut out = Layer::new(source, size, [stage[0] / 2.0 + t.x as f32 * k, stage[1] / 2.0 + t.y as f32 * k]);
    out.scale = [t.scale_x as f32, t.scale_y as f32];
    out.rotation = t.rotation as f32;
    out.flip_h = t.flip_h;
    out.flip_v = t.flip_v;
    out.crop = [v.crop.left, v.crop.top, v.crop.right, v.crop.bottom].map(|x| (x as f32).clamp(0.0, 1.0));
    out.corner_radius = v.corner_radius as f32;
    out.opacity = v.opacity as f32;
    out.blend = blend(v.blend);
    out.mask = v.mask.as_ref().map(mask);
    let look = &mut out.look;
    look.fill = match (v.fill, source) {
        (Some(core::ClipFill::Color { color: c }), _) => Some(Background::Color(color(c))),
        (Some(core::ClipFill::Blur), Source::Image(img)) => Some(background(&core::Background::Blur { amount: 0.8 }, stage, Some(img), Some(l), lut)),
        _ => None,
    };
    look.backdrop_blur = v.backdrop_blur as f32 * k;
    look.shadow = v.shadow.clone().map(|mut s| {
        s.x *= k as f64;
        s.y *= k as f64;
        s.blur *= k as f64;
        s
    });
    for (i, stroke) in [(0, &v.stroke), (2, &v.mask_stroke)] {
        if let Some(s) = stroke {
            let position = match s.position {
                core::StrokePosition::Inside => -0.5,
                core::StrokePosition::Center => 0.0,
                core::StrokePosition::Outside => 0.5,
            };
            let style = match s.style {
                core::StrokeStyle::Solid => 0.0,
                core::StrokeStyle::Dashed => 1.0,
                core::StrokeStyle::Dotted => 2.0,
            };
            look.ink[i] = [s.width as f32 * k, position, style, 0.0];
            look.ink[i + 1] = color(s.color);
        }
    }
    if let Some(s) = &v.inner_shadow {
        look.ink[4] = [s.x, s.y, s.blur, s.spread].map(|x| x as f32 * k);
        look.ink[5] = color(s.color);
    }
    if let Some(f) = &v.fade {
        look.ink[6] = [f.left, f.top, f.right, f.bottom].map(|on| if on { f.size as f32 * 0.01 } else { 0.0 });
    }
    out.adjust = adjust(&v.adjust);
    out.blur = (v.adjust.blur as f32).max(0.0) * k;
    out.glow = (v.adjust.glow as f32).max(0.0) * k;
    out.lut = lut;
    for e in &v.effects {
        let p = |k: &str, d: f32| e.params.get(k).map_or(d, |x| *x as f32);
        match e.name.as_str() {
            "chroma_key" => {
                let d = ChromaKey::default();
                let rgb = e.params.get("color_rgb").map_or(0x00ff00, |x| x.clamp(0.0, 16_777_215.0) as u32);
                let color = [rgb >> 16, rgb >> 8, rgb].map(|c| (c & 255) as f32 / 255.0);
                out.chroma_key = Some(ChromaKey { color, tolerance: p("tolerance", d.tolerance), softness: p("softness", d.softness), spill: p("spill", d.spill) });
            }
            "beauty" => {
                let d = Beauty::default();
                out.beauty = Some(Beauty { smooth: p("smooth", d.smooth), whiten: p("whiten", d.whiten), sharpen: p("sharpen", d.sharpen) });
            }
            _ => {}
        }
    }
    out.regions = mosaic(l, size[0]);
    if let Some(([x, y, a], zoom)) = l.steady {
        let (bw, bh) = (size[0] as f64, size[1] as f64);
        let (cx, cy, c, s) = (x * bw, y * bh, a.cos(), a.sin());
        let off = [(-zoom * (c * cx + s * cy)) as f32, (-zoom * (-s * cx + c * cy)) as f32];
        out.content = Some((off, -a.to_degrees() as f32, zoom.max(1.0) as f32));
    }
    out
}

pub fn cutout_softness(v: &core::Visual) -> Option<f32> {
    v.effects.iter().find(|e| e.name == "cutout").map(|e| e.params.get("softness").map_or(crate::CUTOUT_SOFTNESS, |x| *x as f32))
}

fn adjust(a: &core::Adjust) -> Adjust {
    Adjust {
        brightness: a.brightness as f32,
        contrast: a.contrast as f32,
        saturation: a.saturation as f32,
        exposure: a.exposure as f32,
        highlights: a.highlights as f32,
        shadows: a.shadows as f32,
        temperature: a.temperature as f32,
        tint: a.tint as f32,
        sharpen: a.sharpen as f32,
        vignette: a.vignette as f32,
        grain: a.grain as f32,
        hue: a.hue as f32,
        grayscale: a.grayscale as f32,
        invert: a.invert as f32,
    }
}

fn blend(b: core::BlendMode) -> BlendMode {
    use core::BlendMode as C;
    match b {
        C::Normal => BlendMode::Normal,
        C::Multiply => BlendMode::Multiply,
        C::Screen => BlendMode::Screen,
        C::Overlay => BlendMode::Overlay,
        C::Darken => BlendMode::Darken,
        C::Lighten => BlendMode::Lighten,
        C::ColorDodge => BlendMode::ColorDodge,
        C::ColorBurn => BlendMode::ColorBurn,
        C::HardLight => BlendMode::HardLight,
        C::SoftLight => BlendMode::SoftLight,
        C::Difference => BlendMode::Difference,
        C::Exclusion => BlendMode::Exclusion,
        C::Add => BlendMode::Add,
        C::Hue => BlendMode::Hue,
        C::Saturation => BlendMode::Saturation,
        C::Color => BlendMode::Color,
        C::Luminosity => BlendMode::Luminosity,
    }
}

fn mask(m: &core::Mask) -> Mask {
    use core::MaskShape as C;
    Mask {
        shape: match m.shape {
            C::Linear => MaskShape::Linear,
            C::Mirror => MaskShape::Mirror,
            C::Ellipse => MaskShape::Ellipse,
            C::Rect => MaskShape::Rect,
            C::Star => MaskShape::Star,
            C::Heart => MaskShape::Heart,
        },
        x: m.x as f32,
        y: m.y as f32,
        w: m.w as f32,
        h: m.h as f32,
        rotation: m.rotation as f32,
        feather: m.feather as f32,
        radius: m.radius as f32,
        invert: m.invert,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_on_a_project_timeline() {
        let p: core::Project = core::Project::from_json(
            r#"{"version":1,"stage":{"width":1080,"height":1920},"tracks":[{"id":"t1","kind":"video","clips":[
                {"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{"type":"video","path":"a.mp4"},
                 "visual":{"transform":{"x":100,"scale_x":1.5,"scale_y":1.5},"blend":"screen","mask":{"shape":"ellipse"}}}]}]}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let layers = core::layers_at(&p, 1_000_000);
        assert_eq!(layers.len(), 1);
        let gpu = crate::Gpu::new().unwrap();
        let img = Image::from_rgba8(&gpu, 1920, 1080, &vec![255; 1920 * 1080 * 4], true);
        let l = layer(&layers[0], Source::Image(&img), [1080.0, 1920.0], None);
        assert_eq!(l.size, [1080.0, 607.5]);
        assert_eq!(l.center, [640.0, 960.0]);
        assert_eq!(l.scale, [1.5, 1.5]);
        assert_eq!(l.blend, BlendMode::Screen);
        assert_eq!(l.mask.unwrap().shape, MaskShape::Ellipse);
        assert!(solid_source(&layers[0]).is_none());
    }
}
