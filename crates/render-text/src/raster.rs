
use crate::fonts::FontLib;
use crate::layout::{Glyph, Layout};
use crate::style::{Paint, Rgba, TextStyle};
use cosmic_text::fontdb;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform as ZTransform, Verb, Vector};
use tiny_skia::{
    FillRule, FilterQuality, LineJoin, Paint as SkPaint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, Rect, SpreadMode,
    Transform,
};

pub(crate) struct Sprite {
    pub pix: Pixmap,
    pub x: i32,
    pub y: i32,
}

pub(crate) struct Sprites {
    pub layers: Vec<Vec<Option<Sprite>>>,
    pub hl: Vec<Option<Sprite>>,
    pub bounds: [i32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphState {
    pub transform: Transform,
    pub opacity: f32,
    pub highlight: f32,
    pub tint: f32,
    pub blur: f32,
}

impl Default for GlyphState {
    fn default() -> Self {
        GlyphState { transform: Transform::identity(), opacity: 1.0, highlight: 0.0, tint: 0.0, blur: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub rect: Rect,
    pub radius: f32,
    pub color: Rgba,
}

enum Shape {
    Path(Path),
    Color(Sprite),
}

fn glyph_shape(fonts: &mut FontLib, ctx: &mut ScaleContext, g: &Glyph, underline: bool) -> Option<Shape> {
    let font = fonts.sys.get_font(g.font, fontdb::Weight(g.weight))?;
    let sw = font.as_swash();
    let wght = swash::tag_from_bytes(b"wght");
    let mut b = ctx.builder(sw).size(g.size).hint(false);
    if let Some(v) = sw.variations().find_by_tag(wght) {
        b = b.normalized_coords(sw.variations().normalized_coords([(wght, (g.weight as f32).clamp(v.min_value(), v.max_value()))]));
    }
    let mut scaler = b.build();
    if scaler.has_color_bitmaps() || scaler.has_color_outlines() {
        let (fx, fy) = (g.x.floor(), g.y.floor());
        let img = Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline])
            .format(Format::Alpha)
            .offset(Vector::new(g.x - fx, g.y - fy))
            .render(&mut scaler, g.id)?;
        let p = img.placement;
        let mut pix = Pixmap::new(p.width.max(1), p.height.max(1))?;
        let color = img.content == swash::scale::image::Content::Color;
        for (i, px) in pix.pixels_mut().iter_mut().enumerate() {
            let (r, gg, bb, a) = if color {
                let d = &img.data[i * 4..i * 4 + 4];
                (d[0], d[1], d[2], d[3])
            } else {
                (255, 255, 255, img.data[i])
            };
            let m = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
            *px = tiny_skia::PremultipliedColorU8::from_rgba(m(r), m(gg), m(bb), a).unwrap_or(*px);
        }
        return Some(Shape::Color(Sprite { pix, x: fx as i32 + p.left, y: fy as i32 - p.top }));
    }
    let mut ol = scaler.scale_outline(g.id)?;
    if g.fake_bold {
        let s = g.size * 0.022;
        ol.embolden(s, s);
    }
    if g.fake_italic {
        ol.transform(&ZTransform::skew(Angle::from_degrees(14.0), Angle::from_degrees(0.0)));
    }
    let mut pb = PathBuilder::new();
    let pts = ol.points();
    let mut k = 0;
    let p = |i: usize| (g.x + pts[i].x, g.y - pts[i].y);
    for v in ol.verbs() {
        match v {
            Verb::MoveTo => {
                let (x, y) = p(k);
                pb.move_to(x, y);
                k += 1;
            }
            Verb::LineTo => {
                let (x, y) = p(k);
                pb.line_to(x, y);
                k += 1;
            }
            Verb::QuadTo => {
                let ((x1, y1), (x, y)) = (p(k), p(k + 1));
                pb.quad_to(x1, y1, x, y);
                k += 2;
            }
            Verb::CurveTo => {
                let ((x1, y1), (x2, y2), (x, y)) = (p(k), p(k + 1), p(k + 2));
                pb.cubic_to(x1, y1, x2, y2, x, y);
                k += 3;
            }
            Verb::Close => pb.close(),
        }
    }
    if underline {
        if let Some(r) = Rect::from_xywh(g.x, g.y + 0.1 * g.size, g.advance, 0.06 * g.size) {
            pb.push_rect(r);
        }
    }
    pb.finish().map(Shape::Path)
}

fn sprite_for(path: &Path, margin: f32, dx: f32, dy: f32, draw: impl FnOnce(&mut Pixmap, Transform)) -> Option<Sprite> {
    let b = path.bounds();
    let x = (b.left() + dx - margin).floor() as i32;
    let y = (b.top() + dy - margin).floor() as i32;
    let w = (b.right() + dx + margin).ceil() as i32 - x;
    let h = (b.bottom() + dy + margin).ceil() as i32 - y;
    let mut pix = Pixmap::new(w.max(1) as u32, h.max(1) as u32)?;
    draw(&mut pix, Transform::from_translate(dx - x as f32, dy - y as f32));
    Some(Sprite { pix, x, y })
}

fn paint(shader: tiny_skia::Shader<'static>) -> SkPaint<'static> {
    SkPaint { shader, anti_alias: true, ..SkPaint::default() }
}

fn stroke(width: f32) -> tiny_skia::Stroke {
    tiny_skia::Stroke { width, line_join: LineJoin::Round, ..Default::default() }
}

pub(crate) fn build(
    fonts: &mut FontLib,
    ctx: &mut ScaleContext,
    lay: &Layout,
    style: &TextStyle,
    hl: Option<Rgba>,
) -> Sprites {
    let size = style.size;
    let (w, h) = (lay.width.max(1.0), lay.height.max(1.0));
    let mut strokes = style.strokes.clone();
    strokes.sort_by(|a, b| b.width.total_cmp(&a.width));
    let outer = strokes.first().map(|s| s.width * size).unwrap_or(0.0);
    let nl = style.shadows.len() + strokes.len() + 1;
    let mut layers: Vec<Vec<Option<Sprite>>> = (0..nl).map(|_| Vec::with_capacity(lay.glyphs.len())).collect();
    let mut hls = Vec::new();
    for g in &lay.glyphs {
        let shape = glyph_shape(fonts, ctx, g, style.underline);
        let mut li = 0;
        for s in style.shadows.iter().rev() {
            let sp = match &shape {
                Some(Shape::Path(p)) => {
                    let radius = blur_radius(s.blur * size / 2.0);
                    sprite_for(p, outer + radius as f32 * 3.0 + 1.0, s.x * size, s.y * size, |pix, t| {
                        let pt = paint(tiny_skia::Shader::SolidColor(s.color.skia()));
                        pix.fill_path(p, &pt, FillRule::Winding, t, None);
                        if outer > 0.0 {
                            pix.stroke_path(p, &pt, &stroke(outer * 2.0), t, None);
                        }
                        blur(pix, radius);
                    })
                }
                _ => None,
            };
            layers[li].push(sp);
            li += 1;
        }
        for s in &strokes {
            let sp = match &shape {
                Some(Shape::Path(p)) => sprite_for(p, s.width * size + 1.0, 0.0, 0.0, |pix, t| {
                    pix.stroke_path(p, &paint(tiny_skia::Shader::SolidColor(s.color.skia())), &stroke(s.width * size * 2.0), t, None);
                }),
                _ => None,
            };
            layers[li].push(sp);
            li += 1;
        }
        let fill_with = |p: &Path, pt: &Paint| {
            sprite_for(p, 1.0, 0.0, 0.0, |pix, t| {
                pix.fill_path(p, &paint(pt.shader(w, h, 1.0)), FillRule::Winding, t, None);
            })
        };
        let (fill, hsp) = match shape {
            Some(Shape::Path(p)) => (
                match g.color {
                    Some(c) => fill_with(&p, &Paint::Solid(c)),
                    None => (!style.fill.is_clear()).then(|| fill_with(&p, &style.fill)).flatten(),
                },
                hl.and_then(|c| fill_with(&p, &Paint::Solid(c))),
            ),
            Some(Shape::Color(s)) => (Some(s), None),
            None => (None, None),
        };
        layers[li].push(fill);
        hls.push(hsp);
    }
    let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for s in layers.iter().flatten().flatten().chain(hls.iter().flatten()) {
        bounds = [
            bounds[0].min(s.x),
            bounds[1].min(s.y),
            bounds[2].max(s.x + s.pix.width() as i32),
            bounds[3].max(s.y + s.pix.height() as i32),
        ];
    }
    if let Some(b) = &style.background {
        let (px, py) = (b.pad_x * size, b.pad_y * size);
        bounds = [
            bounds[0].min((-px).floor() as i32),
            bounds[1].min((-py).floor() as i32),
            bounds[2].max((w + px).ceil() as i32),
            bounds[3].max((h + py).ceil() as i32),
        ];
    }
    if bounds[0] > bounds[2] {
        bounds = [0, 0, w.ceil() as i32, h.ceil() as i32];
    }
    Sprites { layers, hl: hls, bounds }
}

pub(crate) fn round_rect(r: Rect, radius: f32) -> Option<Path> {
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    if rad <= 0.0 {
        return Some(PathBuilder::from_rect(r));
    }
    let k = rad * 0.552_284_8;
    let (l, t, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(l + rad, t);
    pb.line_to(rr - rad, t);
    pb.cubic_to(rr - rad + k, t, rr, t + rad - k, rr, t + rad);
    pb.line_to(rr, b - rad);
    pb.cubic_to(rr, b - rad + k, rr - rad + k, b, rr - rad, b);
    pb.line_to(l + rad, b);
    pb.cubic_to(l + rad - k, b, l, b - rad + k, l, b - rad);
    pb.line_to(l, t + rad);
    pb.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t);
    pb.close();
    pb.finish()
}

pub(crate) fn compose(
    spr: &Sprites,
    lay: &Layout,
    style: &TextStyle,
    states: Option<&[GlyphState]>,
    marks: &[Mark],
    margin: i32,
    under: Option<&std::sync::OnceLock<Pixmap>>,
) -> (Pixmap, (i32, i32)) {
    let [l, t, r, b] = centered(spr.bounds, lay.width / 2.0, lay.height / 2.0);
    let (ox, oy) = (margin - l, margin - t);
    let cached = under.and_then(|u| u.get());
    let only_hl = cached.is_some();
    let mut pm = match cached {
        Some(u) => u.clone(),
        None => Pixmap::new((r - l + 2 * margin).max(1) as u32, (b - t + 2 * margin).max(1) as u32)
            .unwrap_or_else(|| Pixmap::new(1, 1).expect("1x1")),
    };
    let base = Transform::from_translate(ox as f32, oy as f32);
    let size = style.size;
    if let (Some(bx), false) = (&style.background, only_hl) {
        let (px, py) = (bx.pad_x * size, bx.pad_y * size);
        let (bw, bh) = (lay.width + 2.0 * px, lay.height + 2.0 * py);
        if let Some(path) = Rect::from_xywh(0.0, 0.0, bw, bh).and_then(|rc| round_rect(rc, bx.radius * size)) {
            let pt = paint(bx.paint.shader(bw, bh, bx.opacity));
            pm.fill_path(&path, &pt, FillRule::Winding, base.pre_translate(-px, -py), None);
        }
    }
    for m in marks.iter().filter(|_| !only_hl) {
        if let Some(path) = round_rect(m.rect, m.radius) {
            pm.fill_path(&path, &paint(tiny_skia::Shader::SolidColor(m.color.skia())), FillRule::Winding, base, None);
        }
    }
    let last = spr.layers.len().saturating_sub(1);
    let none = GlyphState::default();
    for (li, layer) in spr.layers.iter().enumerate() {
        if only_hl && li != last {
            continue;
        }
        if li == last {
            if let Some(base) = under {
                base.get_or_init(|| pm.clone());
            }
        }
        for (gi, sp) in layer.iter().enumerate() {
            let st = states.and_then(|s| s.get(gi)).unwrap_or(&none);
            if st.opacity <= 0.0 {
                continue;
            }
            let t = base.pre_concat(st.transform);
            let still = st.transform.is_identity();
            let pp = PixmapPaint {
                opacity: st.opacity.min(1.0),
                quality: if still { FilterQuality::Nearest } else { FilterQuality::Bilinear },
                ..PixmapPaint::default()
            };
            let hl = if li == last { spr.hl.get(gi).and_then(|h| h.as_ref()) } else { None };
            let soft = sp.as_ref().filter(|_| st.blur >= 0.3).map(|s| blurred(s, st.blur));
            let sp = soft.as_ref().or(sp.as_ref());
            match (sp, hl) {
                (_, Some(h)) if st.highlight >= 1.0 => {
                    put_sprite(&mut pm, h, &pp, still, t, (ox, oy));
                }
                (sp, h) => {
                    if let Some(sp) = sp {
                        put_sprite(&mut pm, sp, &pp, still, t, (ox, oy));
                    }
                    if let (Some(h), true) = (h, st.highlight > 0.0) {
                        wipe(&mut pm, h, &lay.glyphs[gi], lay.vertical, st, t);
                    }
                    if let (Some(h), true) = (h, st.tint > 0.0) {
                        let tp = PixmapPaint { opacity: (st.opacity * st.tint).min(1.0), ..pp };
                        put_sprite(&mut pm, h, &tp, still, t, (ox, oy));
                    }
                }
            }
        }
    }
    (pm, (ox, oy))
}

fn wipe(pm: &mut Pixmap, h: &Sprite, g: &Glyph, vertical: bool, st: &GlyphState, t: Transform) {
    let (x, y, w, hh) = (h.x as f32, h.y as f32, h.pix.width() as f32, h.pix.height() as f32);
    let rect = if vertical {
        let top = g.center.1 - g.size / 2.0;
        let cut = (top + g.advance * st.highlight - y).clamp(0.0, hh);
        Rect::from_xywh(x, y, w, cut)
    } else {
        let cut = (g.x + g.advance * st.highlight - x).clamp(0.0, w);
        Rect::from_xywh(x, y, cut, hh)
    };
    let Some(rect) = rect else { return };
    let pat = Pattern::new(h.pix.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, st.opacity, Transform::from_translate(x, y));
    pm.fill_rect(rect, &SkPaint { shader: pat, anti_alias: false, ..SkPaint::default() }, t, None);
}

fn blurred(sp: &Sprite, sigma: f32) -> Sprite {
    let radius = blur_radius(sigma);
    let pad = (radius as f32 * 3.0) as i32;
    let Some(mut pix) = Pixmap::new(sp.pix.width() + 2 * pad as u32, sp.pix.height() + 2 * pad as u32) else {
        return Sprite { pix: sp.pix.clone(), x: sp.x, y: sp.y };
    };
    blit(&mut pix, &sp.pix, pad, pad);
    blur(&mut pix, radius);
    Sprite { pix, x: sp.x - pad, y: sp.y - pad }
}

fn blur(pix: &mut Pixmap, r: usize) {
    if r == 0 {
        return;
    }
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let data = pix.data_mut();
    let mut tmp = vec![0u8; data.len()];
    for _ in 0..3 {
        box_pass(data, &mut tmp, h, w, r, w * 4, 4);
        box_pass(&tmp, data, w, h, r, 4, w * 4);
    }
}

fn blur_radius(sigma: f32) -> usize {
    if sigma < 0.3 {
        return 0;
    }
    ((((12.0 * sigma * sigma / 3.0) + 1.0).sqrt() - 1.0) / 2.0).round().max(1.0) as usize
}

fn box_pass(src: &[u8], dst: &mut [u8], lines: usize, len: usize, r: usize, stride: usize, step: usize) {
    let div = (2 * r + 1) as u32;
    for ln in 0..lines {
        let base = ln * stride;
        for c in 0..4 {
            let at = |i: isize| -> u32 {
                if i < 0 || i >= len as isize {
                    0
                } else {
                    src[base + i as usize * step + c] as u32
                }
            };
            let mut sum: u32 = (0..=r as isize).map(at).sum();
            for i in 0..len as isize {
                dst[base + i as usize * step + c] = ((sum + div / 2) / div) as u8;
                sum += at(i + r as isize + 1);
                sum -= at(i - r as isize);
            }
        }
    }
}

pub(crate) fn centered([l, t, r, b]: [i32; 4], cx: f32, cy: f32) -> [i32; 4] {
    let hw = (cx - l as f32).max(r as f32 - cx);
    let hh = (cy - t as f32).max(b as f32 - cy);
    let (l2, t2) = ((cx - hw).floor() as i32, (cy - hh).floor() as i32);
    [l2, t2, l2 + (2.0 * hw).ceil() as i32, t2 + (2.0 * hh).ceil() as i32]
}

pub(crate) fn blit(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32) {
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, x1) = (x.max(0), (x + sw).min(dw));
    if x0 >= x1 {
        return;
    }
    let s = src.data();
    let d = dst.data_mut();
    for row in y.max(0)..(y + sh).min(dh) {
        let so = (((row - y) * sw + (x0 - x)) * 4) as usize;
        let doff = ((row * dw + x0) * 4) as usize;
        let n = ((x1 - x0) * 4) as usize;
        for (dp, sp) in d[doff..doff + n].chunks_exact_mut(4).zip(s[so..so + n].chunks_exact(4)) {
            let inv = 255 - sp[3] as u32;
            if inv == 255 {
                continue;
            }
            for c in 0..4 {
                dp[c] = (sp[c] as u32 + (dp[c] as u32 * inv + 127) / 255) as u8;
            }
        }
    }
}

fn put_sprite(pm: &mut Pixmap, sp: &Sprite, pp: &PixmapPaint, still: bool, t: Transform, (ox, oy): (i32, i32)) {
    if still && pp.opacity >= 1.0 {
        blit(pm, &sp.pix, ox + sp.x, oy + sp.y);
    } else {
        pm.draw_pixmap(0, 0, sp.pix.as_ref(), pp, t.pre_translate(sp.x as f32, sp.y as f32), None);
    }
}
