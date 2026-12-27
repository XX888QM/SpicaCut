
use crate::anim::{self, Base};
use crate::layout::{layout, Ctx, Placed};
use crate::model::{Border, ClipShape, Color, Fill, Filter, Fit, Kind, Len, Node, Paint, Shadow, Stop, TextStyle};
use crate::path;
use std::collections::BTreeMap;

pub type Mat = [f32; 6];

pub const IDENTITY: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

pub fn mul(a: &Mat, b: &Mat) -> Mat {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn translate(x: f32, y: f32) -> Mat {
    [1.0, 0.0, 0.0, 1.0, x, y]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub m: Mat,
    pub w: f32,
    pub h: f32,
    pub opacity: f32,
    pub blend: Option<String>,
    pub filters: Vec<FilterR>,
    pub clip: Option<Shape2>,
    pub mask: Vec<FillR>,
    pub clip_children: bool,
    pub shadows: Vec<ShadowR>,
    pub fills: Vec<FillR>,
    pub radius: [[f32; 2]; 4],
    pub border: Option<BorderR>,
    pub outline: Option<BorderR>,
    pub content: Content,
    pub kids: Vec<Layer>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    None,
    Text(TextR),
    Shape(ShapeR),
    Media {
        slot: usize,
        fit: Fit,
        rect: [f32; 4],
        radius: [[f32; 2]; 4],
    },
    Sticker {
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaintR {
    Solid([u8; 4]),
    Linear {
        p0: [f32; 2],
        p1: [f32; 2],
        stops: Vec<(f32, [u8; 4])>,
        repeat: bool,
    },
    Radial {
        c: [f32; 2],
        r: [f32; 2],
        stops: Vec<(f32, [u8; 4])>,
        repeat: bool,
    },
    Conic {
        c: [f32; 2],
        from: f32,
        stops: Vec<(f32, [u8; 4])>,
        repeat: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FillR {
    pub paint: PaintR,
    pub rect: [f32; 4],
    pub tile: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShadowR {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: [u8; 4],
    pub inset: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BorderR {
    pub width: [f32; 4],
    pub color: [u8; 4],
    pub dashed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilterR {
    Blur(f32),
    DropShadow(ShadowR),
    Saturate(f32),
    Grayscale(f32),
    Brightness(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape2 {
    Rect {
        rect: [f32; 4],
        r: f32,
    },
    Circle {
        c: [f32; 2],
        r: f32,
    },
    Polygon(Vec<[f32; 2]>),
    Path(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextR {
    pub font: String,
    pub weight: u16,
    pub size: f32,
    pub fill: PaintR,
    pub stroke: Option<(f32, [u8; 4])>,
    pub stroke_under: bool,
    pub shadows: Vec<ShadowR>,
    pub spacing: f32,
    pub runs: Vec<(String, f32, f32)>,
    pub lines: Vec<String>,
    pub area: [f32; 4],
    pub line_height: f32,
    pub vertical: bool,
    pub align: Option<crate::model::Align>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeR {
    pub geom: Geom,
    pub fill: Option<PaintR>,
    pub stroke: Option<StrokeR>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Geom {
    Path(String),
    Circle([f32; 3]),
    Ellipse([f32; 4]),
    Rect([f32; 5]),
    Polygon(Vec<[f32; 2]>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StrokeR {
    pub color: [u8; 4],
    pub width: f32,
    pub dash: Vec<f32>,
    pub cap: String,
    pub join: String,
    pub under: bool,
}

pub struct Env<'a> {
    pub ctx: Ctx<'a>,
    pub vars: &'a BTreeMap<String, String>,
}

impl Env<'_> {
    pub fn color(&self, c: &Color, current: &[u8; 4]) -> [u8; 4] {
        match c {
            Color::Rgba(v) => *v,
            Color::Current => *current,
            Color::Var(n) => self.vars.get(n).and_then(|v| Color::hex(v)).and_then(|c| c.rgba()).unwrap_or([0, 0, 0, 255]),
        }
    }
}

pub fn frame(root: &Node, t: f64, len: f64, env: &Env) -> Layer {
    let p = layout(root, env.ctx.stage, &env.ctx);
    build(&p, t, len, env, &[0, 0, 0, 255], 1.0)
}

struct Geo {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    em: f32,
    text: Option<crate::layout::TextLines>,
    kids: Vec<Geo>,
}

fn geo(p: &Placed) -> Geo {
    Geo { x: p.x, y: p.y, w: p.w, h: p.h, em: p.em, text: p.text.clone(), kids: p.kids.iter().map(geo).collect() }
}

fn attach<'a>(n: &'a Node, g: &Geo) -> Option<Placed<'a>> {
    if n.children.len() != g.kids.len() {
        return None;
    }
    let kids = n.children.iter().zip(&g.kids).map(|(c, k)| attach(c, k)).collect::<Option<Vec<_>>>()?;
    Some(Placed { node: n, x: g.x, y: g.y, w: g.w, h: g.h, em: g.em, text: g.text.clone(), kids })
}

#[derive(Default)]
pub struct LayoutCache {
    map: std::collections::HashMap<(usize, usize), Geo>,
}

impl LayoutCache {
    pub fn frame(&mut self, key: (usize, usize), root: &Node, t: f64, len: f64, env: &Env) -> Layer {
        if let Some(p) = self.map.get(&key).and_then(|g| attach(root, g)) {
            return build(&p, t, len, env, &[0, 0, 0, 255], 1.0);
        }
        let p = layout(root, env.ctx.stage, &env.ctx);
        self.map.insert(key, geo(&p));
        build(&p, t, len, env, &[0, 0, 0, 255], 1.0)
    }
    pub fn clear(&mut self) {
        self.map.clear();
    }
}

fn rlen(env: &Env, l: &Len, base: f32, em: f32) -> f32 {
    l.at(base, em, env.ctx.stage)
}

fn build(p: &Placed, t: f64, len: f64, env: &Env, current: &[u8; 4], vscale: f32) -> Layer {
    let n = p.node;
    let look = &n.look;
    let (w, h, em) = (p.w, p.h, p.em);
    let current = n.text.as_ref().map(|s| env.color(&s.color, current)).unwrap_or(*current);
    let base = Base {
        opacity: look.opacity,
        translate: look.translate,
        scale: look.scale,
        rotate: look.rotate,
        clip: look.clip.clone(),
        fill_pos: look.fill.first().map(|f| f.pos).unwrap_or_default(),
        fill_color: None,
    };
    let live = anim::sample(&n.anims, &base, t, len);
    let origin = [rlen(env, &look.origin[0], w, em), rlen(env, &look.origin[1], h, em)];
    let tr = live.translate.unwrap_or(look.translate);
    let mut tx = rlen(env, &tr[0], w, em);
    let mut ty = rlen(env, &tr[1], h, em);
    if let (Some(d), Some(k)) = (&look.motion_path, live.offset) {
        if let Some((x, y)) = path::parse(d).ok().and_then(|poly| poly.point_at(k)) {
            tx += x;
            ty += y;
        }
    }
    let rot = live.rotate.unwrap_or(look.rotate).to_radians();
    let sc = live.scale.unwrap_or(look.scale);
    let flip = live.flip.unwrap_or(0.0).to_radians().cos();
    let (s, c) = rot.sin_cos();
    let mut m = translate(p.x + origin[0] + tx, p.y + origin[1] + ty);
    m = mul(&m, &[c, s, -s, c, 0.0, 0.0]);
    m = mul(&m, &[sc[0] * flip, 0.0, 0.0, sc[1], 0.0, 0.0]);
    if let Some(mx) = look.matrix {
        m = mul(&m, &mx);
    }
    m = mul(&m, &translate(-origin[0], -origin[1]));

    let mut filters: Vec<FilterR> = look.filters.iter().map(|f| filter(env, f, em, &current)).filter(|f| !matches!(f, FilterR::Blur(r) if *r <= 0.0)).collect();
    if let Some(b) = live.blur.filter(|b| *b > 0.01) {
        filters.push(FilterR::Blur(b));
    }
    if let Some(b) = live.brightness.filter(|b| (*b - 1.0).abs() > 1e-3) {
        filters.push(FilterR::Brightness(b));
    }
    let clip = live.clip.as_ref().or(look.clip.as_ref()).map(|c| clip_shape(env, c, w, h, em));
    let mut fills: Vec<FillR> = look.fill.iter().map(|f| fill(env, f, w, h, em, &current)).collect();
    if let Some(pos) = live.fill_pos {
        let (dx, dy) = (rlen(env, &pos[0], w, em), rlen(env, &pos[1], h, em));
        if let Some(f) = fills.first_mut() {
            f.rect[0] = dx;
            f.rect[1] = dy;
        }
    }
    if let Some(col) = &live.fill_color {
        let rgba = env.color(col, &current);
        match fills.first_mut() {
            Some(f) => f.paint = PaintR::Solid(rgba),
            None => fills.push(FillR { paint: PaintR::Solid(rgba), rect: [0.0, 0.0, w, h], tile: false }),
        }
    }
    let radius = radii(env, &look.radius, w, h, em);
    let border = look.border.as_ref().map(|b| border_r(env, b, w, em, &current));
    let outline = look.outline.as_ref().map(|b| border_r(env, b, w, em, &current));
    let shadows = look.shadows.iter().map(|s| shadow(env, s, em, &current)).collect();
    let mask = look.mask.iter().map(|f| fill(env, f, w, h, em, &current)).collect();

    let mut kid_scale = vscale;
    let content = match &n.kind {
        Kind::Text { .. } => Content::Text(text(env, p, &current, live.color.as_ref())),
        Kind::Media { slot, fit } => {
            let pad = n.layout.padding.map(|l| rlen(env, &l, w, em));
            let bor = border.as_ref().map(|b| b.width).unwrap_or([0.0; 4]);
            let rect = [pad[3] + bor[3], pad[0] + bor[0], w - pad[1] - pad[3] - bor[1] - bor[3], h - pad[0] - pad[2] - bor[0] - bor[2]];
            let inner = radius.map(|[rx, ry]| [(rx - bor[3].max(pad[3])).max(0.0), (ry - bor[0].max(pad[0])).max(0.0)]);
            Content::Media { slot: *slot, fit: *fit, rect, radius: inner }
        }
        Kind::Sticker { id } => Content::Sticker { id: id.clone() },
        Kind::Vector { .. } | Kind::Box => Content::None,
        _ => Content::Shape(shape(env, n, &current, live.draw, vscale)),
    };
    if let Kind::Vector { view_box: [vx, vy, vw, vh], stretch, slice } = n.kind {
        let (sx, sy) = (w / vw.max(1e-6), h / vh.max(1e-6));
        let vb = if stretch {
            [sx, 0.0, 0.0, sy, -vx * sx, -vy * sy]
        } else {
            let k = if slice { sx.max(sy) } else { sx.min(sy) };
            [k, 0.0, 0.0, k, (w - vw * k) / 2.0 - vx * k, (h - vh * k) / 2.0 - vy * k]
        };
        kid_scale = ((vb[0] * vb[3]).abs()).sqrt();
        let kids = p.kids.iter().map(|k| {
            let mut l = build(k, t, len, env, &current, kid_scale);
            l.m = mul(&vb, &l.m);
            l
        });
        let kids = kids.collect();
        return Layer { m, w, h, opacity: live.opacity.unwrap_or(look.opacity), blend: look.blend.clone(), filters, clip, mask, clip_children: look.clip_children || slice, shadows, fills, radius, border, outline, content, kids };
    }
    let kids = p.kids.iter().map(|k| build(k, t, len, env, &current, kid_scale)).collect();
    Layer { m, w, h, opacity: live.opacity.unwrap_or(look.opacity), blend: look.blend.clone(), filters, clip, mask, clip_children: look.clip_children, shadows, fills, radius, border, outline, content, kids }
}

fn shadow(env: &Env, s: &Shadow, em: f32, current: &[u8; 4]) -> ShadowR {
    ShadowR {
        x: rlen(env, &s.x, 0.0, em),
        y: rlen(env, &s.y, 0.0, em),
        blur: rlen(env, &s.blur, 0.0, em),
        spread: rlen(env, &s.spread, 0.0, em),
        color: env.color(&s.color, current),
        inset: s.inset,
    }
}

fn filter(env: &Env, f: &Filter, em: f32, current: &[u8; 4]) -> FilterR {
    match f {
        Filter::Blur { r } => FilterR::Blur(rlen(env, r, 0.0, em)),
        Filter::DropShadow { shadow: s } => FilterR::DropShadow(shadow(env, s, em, current)),
        Filter::Saturate { v } => FilterR::Saturate(*v),
        Filter::Grayscale { v } => FilterR::Grayscale(*v),
        Filter::Brightness { v } => FilterR::Brightness(*v),
    }
}

fn border_r(env: &Env, b: &Border, w: f32, em: f32, current: &[u8; 4]) -> BorderR {
    BorderR { width: b.width.map(|l| rlen(env, &l, w, em)), color: env.color(&b.color, current), dashed: b.dashed }
}

fn radii(env: &Env, r: &[Len; 4], w: f32, h: f32, em: f32) -> [[f32; 2]; 4] {
    let mut out = r.map(|l| [rlen(env, &l, w, em), rlen(env, &l, h, em)]);
    let f = [w / (out[0][0] + out[1][0]), w / (out[3][0] + out[2][0]), h / (out[0][1] + out[3][1]), h / (out[1][1] + out[2][1])]
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(1.0f32, f32::min);
    if f < 1.0 {
        for c in &mut out {
            c[0] *= f;
            c[1] *= f;
        }
    }
    out
}

fn clip_shape(env: &Env, c: &ClipShape, w: f32, h: f32, em: f32) -> Shape2 {
    match c {
        ClipShape::Inset { sides, round } => {
            let [t, r, b, l] = [rlen(env, &sides[0], h, em), rlen(env, &sides[1], w, em), rlen(env, &sides[2], h, em), rlen(env, &sides[3], w, em)];
            Shape2::Rect { rect: [l, t, (w - l - r).max(0.0), (h - t - b).max(0.0)], r: rlen(env, round, w, em) }
        }
        ClipShape::Circle { r, at } => {
            let diag = ((w * w + h * h) / 2.0).sqrt();
            Shape2::Circle { c: [rlen(env, &at[0], w, em), rlen(env, &at[1], h, em)], r: rlen(env, r, diag, em).max(0.0) }
        }
        ClipShape::Polygon { points } => Shape2::Polygon(points.iter().map(|p| [rlen(env, &p[0], w, em), rlen(env, &p[1], h, em)]).collect()),
        ClipShape::Path { d } => Shape2::Path(d.clone()),
    }
}

pub fn fill(env: &Env, f: &Fill, w: f32, h: f32, em: f32, current: &[u8; 4]) -> FillR {
    let (fw, fh) = match &f.size {
        Some([a, b]) => (rlen(env, a, w, em), rlen(env, b, h, em)),
        None => (w, h),
    };
    let x = rlen(env, &f.pos[0], w - fw, em);
    let y = rlen(env, &f.pos[1], h - fh, em);
    FillR { paint: paint(env, &f.paint, fw, fh, em, current), rect: [x, y, fw, fh], tile: f.tile }
}

pub fn paint(env: &Env, p: &Paint, w: f32, h: f32, em: f32, current: &[u8; 4]) -> PaintR {
    match p {
        Paint::Solid { color } => PaintR::Solid(env.color(color, current)),
        Paint::Linear { angle, stops, repeat } => {
            let a = angle.to_radians();
            let (dx, dy) = (a.sin(), -a.cos());
            let len = (w * a.sin()).abs() + (h * a.cos()).abs();
            let (cx, cy) = (w / 2.0, h / 2.0);
            let p0 = [cx - dx * len / 2.0, cy - dy * len / 2.0];
            let p1 = [cx + dx * len / 2.0, cy + dy * len / 2.0];
            PaintR::Linear { p0, p1, stops: stops_r(env, stops, len, em, current), repeat: *repeat }
        }
        Paint::Radial { circle, size, at, stops, repeat } => {
            let c = [rlen(env, &at[0], w, em), rlen(env, &at[1], h, em)];
            let fx = c[0].max(w - c[0]);
            let fy = c[1].max(h - c[1]);
            let r = match size {
                Some([a, b]) => [rlen(env, a, w, em), rlen(env, b, h, em)],
                None if *circle => {
                    let r = (fx * fx + fy * fy).sqrt();
                    [r, r]
                }
                None => [fx * std::f32::consts::SQRT_2, fy * std::f32::consts::SQRT_2],
            };
            PaintR::Radial { c, r, stops: stops_r(env, stops, r[0], em, current), repeat: *repeat }
        }
        Paint::Conic { from, at, stops, repeat } => PaintR::Conic {
            c: [rlen(env, &at[0], w, em), rlen(env, &at[1], h, em)],
            from: *from,
            stops: stops_r(env, stops, 1.0, em, current),
            repeat: *repeat,
        },
    }
}

fn stops_r(env: &Env, stops: &[Stop], len: f32, em: f32, current: &[u8; 4]) -> Vec<(f32, [u8; 4])> {
    let n = stops.len();
    let mut pos: Vec<Option<f32>> = stops.iter().map(|s| s.at.map(|l| rlen(env, &l, len, em) / len.max(1e-6))).collect();
    if n == 0 {
        return vec![];
    }
    if pos[0].is_none() {
        pos[0] = Some(0.0);
    }
    if pos[n - 1].is_none() {
        pos[n - 1] = Some(1.0f32.max(pos.iter().flatten().fold(0.0, |a: f32, b| a.max(*b))));
    }
    let mut i = 0;
    while i < n {
        if pos[i].is_none() {
            let a = i - 1;
            let b = (i..n).find(|&j| pos[j].is_some()).unwrap_or(n - 1);
            let (pa, pb) = (pos[a].unwrap_or(0.0), pos[b].unwrap_or(1.0));
            for (k, slot) in pos.iter_mut().enumerate().take(b).skip(i) {
                *slot = Some(pa + (pb - pa) * (k - a) as f32 / (b - a) as f32);
            }
            i = b;
        }
        i += 1;
    }
    let mut last = f32::MIN;
    stops
        .iter()
        .zip(pos)
        .map(|(s, p)| {
            let p = p.unwrap_or(0.0).max(last);
            last = p;
            (p, env.color(&s.color, current))
        })
        .collect()
}

fn text(env: &Env, p: &Placed, current: &[u8; 4], color: Option<&Color>) -> TextR {
    let s: TextStyle = p.node.text.clone().unwrap_or_default();
    let t = p.text.as_ref().expect("文字图层排版时一定有字");
    let size = t.size;
    let font = env.ctx.font_of(&s);
    let (asc, desc) = env.ctx.measure.metrics(&font, s.weight);
    let em = size;
    let pad = p.node.layout.padding.map(|l| rlen(env, &l, p.w, em));
    let bor = p.node.look.border.as_ref().map(|b| b.width.map(|l| rlen(env, &l, p.w, em))).unwrap_or([0.0; 4]);
    let (x0, y0) = (pad[3] + bor[3], pad[0] + bor[0]);
    let cw = p.w - x0 - pad[1] - bor[1];
    let lh = s.line_height * size;
    let spacing = rlen(env, &s.spacing, 0.0, em);
    let mut runs = Vec::new();
    let base = (lh - (asc + desc) * size) / 2.0 + asc * size;
    if s.vertical {
        let colw = lh;
        let total = colw * t.lines.len() as f32;
        for (i, (line, _)) in t.lines.iter().enumerate() {
            let cx = x0 + total - (i as f32 + 0.5) * colw;
            for (j, ch) in line.chars().enumerate() {
                let one = ch.to_string();
                let cwid = env.ctx.measure.width(&font, s.weight, &one, size);
                let top = y0 + j as f32 * (size + spacing);
                runs.push((one, cx - cwid / 2.0, top + (size - (asc + desc) * size) / 2.0 + asc * size));
            }
        }
    } else {
        for (i, (line, lw)) in t.lines.iter().enumerate() {
            let x = match s.align {
                Some(crate::model::Align::Center) => x0 + (cw - lw) / 2.0,
                Some(crate::model::Align::End) => x0 + cw - lw,
                _ => x0,
            };
            runs.push((line.clone(), x, y0 + i as f32 * lh + base));
        }
    }
    let fill = match &s.gradient {
        Some(g) => paint(env, g, p.w, p.h, em, current),
        None => PaintR::Solid(env.color(color.unwrap_or(&s.color), current)),
    };
    TextR {
        font,
        weight: s.weight,
        size,
        fill,
        stroke: s.stroke.as_ref().map(|(w, c)| (rlen(env, w, 0.0, em), env.color(c, current))),
        stroke_under: s.stroke_under,
        shadows: s.shadows.iter().map(|sh| shadow(env, sh, em, current)).collect(),
        spacing,
        runs,
        lines: t.lines.iter().map(|l| l.0.clone()).collect(),
        area: [x0, y0, cw, p.h - y0 - pad[2] - bor[2]],
        line_height: s.line_height,
        vertical: s.vertical,
        align: s.align,
    }
}

fn shape(env: &Env, n: &Node, current: &[u8; 4], draw: Option<f32>, vscale: f32) -> ShapeR {
    let geom = match &n.kind {
        Kind::Path { d } => Geom::Path(d.clone()),
        Kind::Circle { cx, cy, r } => Geom::Circle([*cx, *cy, *r]),
        Kind::Ellipse { cx, cy, rx, ry } => Geom::Ellipse([*cx, *cy, *rx, *ry]),
        Kind::Rect { x, y, w, h, rx } => Geom::Rect([*x, *y, *w, *h, *rx]),
        Kind::Polygon { points } => Geom::Polygon(points.clone()),
        Kind::Star { cx, cy, n, outer, inner, rotate } => Geom::Polygon(
            (0..n * 2)
                .map(|i| {
                    let a = (rotate + i as f32 * 180.0 / *n as f32).to_radians();
                    let r = if i % 2 == 0 { *outer } else { *inner };
                    [cx + a.cos() * r, cy + a.sin() * r]
                })
                .collect(),
        ),
        _ => Geom::Polygon(vec![]),
    };
    let fill = n.look.paint.as_ref().map(|p| paint(env, p, 0.0, 0.0, 0.0, current));
    let stroke = n.look.stroke.as_ref().map(|s| {
        let mut dash = s.dash.clone();
        if let Some(k) = draw.filter(|k| *k < 0.999) {
            let total = geom_length(&geom);
            dash = vec![(total * k).max(0.0001), total + 1.0];
        }
        StrokeR {
            color: env.color(&s.color, current),
            width: if s.fixed_width { s.width / vscale.max(1e-6) } else { s.width },
            dash,
            cap: s.cap.clone(),
            join: s.join.clone(),
            under: s.under,
        }
    });
    ShapeR { geom, fill, stroke }
}

pub fn geom_length(g: &Geom) -> f32 {
    match g {
        Geom::Path(d) => path::parse(d).map(|p| p.length()).unwrap_or(0.0),
        Geom::Circle([_, _, r]) => std::f32::consts::TAU * r,
        Geom::Ellipse([_, _, rx, ry]) => std::f32::consts::PI * (3.0 * (rx + ry) - ((3.0 * rx + ry) * (rx + 3.0 * ry)).sqrt()),
        Geom::Rect([_, _, w, h, _]) => 2.0 * (w + h),
        Geom::Polygon(pts) => pts.iter().zip(pts.iter().cycle().skip(1)).map(|(a, b)| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Approx;
    use crate::model::Layout;

    #[test]
    fn 渐变和色标补齐() {
        let vars = BTreeMap::from([("a".to_string(), "#ff0000".to_string())]);
        let env = Env { ctx: Ctx { stage: (1080.0, 1920.0), measure: &Approx, font: "hei".into() }, vars: &vars };
        let p = Paint::Linear { angle: 90.0, stops: vec![Stop { color: Color::Var("a".into()), at: None }, Stop { color: Color::WHITE, at: Some(Len::pct(25.0)) }, Stop { color: Color::BLACK, at: None }], repeat: false };
        let PaintR::Linear { p0, p1, stops, .. } = paint(&env, &p, 200.0, 100.0, 0.0, &[0; 4]) else { panic!() };
        let r = |v: [f32; 2]| v.map(|x| x.round());
        assert_eq!((r(p0), r(p1)), ([0.0, 50.0], [200.0, 50.0]));
        assert_eq!(stops, vec![(0.0, [255, 0, 0, 255]), (0.25, [255; 4]), (1.0, [0, 0, 0, 255])]);
    }

    #[test]
    fn 方块位置和旋转() {
        let vars = BTreeMap::new();
        let env = Env { ctx: Ctx { stage: (1080.0, 1920.0), measure: &Approx, font: "hei".into() }, vars: &vars };
        let n = Node {
            layout: Layout { abs: true, left: Some(Len::px(100.0)), top: Some(Len::px(200.0)), width: Some(Len::px(40.0)), height: Some(Len::px(20.0)), ..Default::default() },
            look: crate::model::Look { rotate: 90.0, ..Default::default() },
            ..Default::default()
        };
        let root = Node { children: vec![n], ..Default::default() };
        let f = frame(&root, 0.0, 1.0, &env);
        let m = f.kids[0].m;
        let x = m[0] * 0.0 + m[2] * 0.0 + m[4];
        let y = m[1] * 0.0 + m[3] * 0.0 + m[5];
        assert!((x - 130.0).abs() < 1e-3 && (y - 190.0).abs() < 1e-3, "{x},{y}");
    }
}
