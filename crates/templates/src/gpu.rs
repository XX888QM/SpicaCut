
use crate::frame::{mul, Content, Env, FilterR, Layer, Mat, PaintR, Shape2, TextR, IDENTITY};
use crate::instance::{Framing, Instance, PlacedBody};
pub use crate::source::{resolve, MakeParams, TemplateParams};
use crate::layout::{Ctx, Measure};
use crate::model::{Align, Template, Us};
use crate::svg::Svg;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use yunxin_core as core;
use yunxin_render as gfx;
use yunxin_render_fx as rfx;
use yunxin_render_text as rt;

pub fn families(key: &str) -> Vec<String> {
    let list: &[&str] = match key {
        "song" => &["Songti SC", "STSong", "Noto Serif SC", "Source Han Serif SC"],
        "kai" => &["Kaiti SC", "STKaiti", "LXGW WenKai"],
        "smiley" => &["Smiley Sans"],
        "kuaile" => &["ZCOOL KuaiLe"],
        "num" => &["DIN Alternate", "DIN Condensed", "Helvetica Neue", "Arial"],
        "serif" => &["Georgia", "Songti SC", "Noto Serif SC"],
        "sans" => &["Helvetica Neue", "Arial"],
        _ => &[],
    };
    let hei = ["PingFang SC", "Noto Sans SC", "Hiragino Sans GB", "Source Han Sans SC"];
    list.iter().chain(hei.iter()).map(|s| s.to_string()).collect()
}

pub fn chrome_weight(engine: &mut rt::TextEngine, cache: &mut HashMap<String, Vec<u16>>, key: &str, w: u16) -> u16 {
    if w < 600 {
        return w;
    }
    let have = cache
        .entry(key.to_string())
        .or_insert_with(|| {
            let fam = families(key).into_iter().find_map(|f| engine.fonts.resolve(&f));
            let Some(fam) = fam else { return vec![] };
            engine.fonts.families().into_iter().find(|f| f.family == fam).map(|f| f.weights).unwrap_or_default()
        })
        .clone();
    let bold: Vec<u16> = have.into_iter().filter(|x| *x >= 600).collect();
    if bold.is_empty() {
        return w;
    }
    bold.iter().copied().filter(|x| *x <= w).max().unwrap_or_else(|| bold.iter().copied().min().unwrap_or(w))
}

fn style(font: &str, weight: u16, size: f32) -> rt::TextStyle {
    rt::TextStyle { families: families(font), size, weight, letter_spacing: 0.0, line_height: 1.0, align: rt::Align::Left, ..Default::default() }
}

pub struct TextMeasure<'a> {
    pub engine: &'a RefCell<rt::TextEngine>,
    pub weights: &'a RefCell<HashMap<String, Vec<u16>>>,
    metrics: RefCell<HashMap<(String, u16), (f32, f32)>>,
}

impl<'a> TextMeasure<'a> {
    pub fn new(engine: &'a RefCell<rt::TextEngine>, weights: &'a RefCell<HashMap<String, Vec<u16>>>) -> Self {
        TextMeasure { engine, weights, metrics: RefCell::new(HashMap::new()) }
    }
    fn weight(&self, font: &str, w: u16) -> u16 {
        chrome_weight(&mut self.engine.borrow_mut(), &mut self.weights.borrow_mut(), font, w)
    }
}

impl Measure for TextMeasure<'_> {
    fn width(&self, font: &str, weight: u16, text: &str, size: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let w = self.weight(font, weight);
        self.engine.borrow_mut().layout(text, &style(font, w, size), rt::Fit::default()).width
    }
    fn metrics(&self, font: &str, weight: u16) -> (f32, f32) {
        let key = (font.to_string(), weight);
        if let Some(m) = self.metrics.borrow().get(&key) {
            return *m;
        }
        let w = self.weight(font, weight);
        let l = self.engine.borrow_mut().layout("国", &style(font, w, 100.0), rt::Fit::default());
        let m = l.glyphs.first().map(|g| (g.y / 100.0, 1.0 - g.y / 100.0)).unwrap_or((0.88, 0.12));
        self.metrics.borrow_mut().insert(key, m);
        m
    }
}

#[derive(Clone, Debug)]
struct Cut {
    m: Mat,
    shape: Shape2,
}

enum Item {
    Bake { key: u64, doc: String, px: (u32, u32), m: Mat, opacity: f32, blur: f32, brightness: f32, crop: Option<[f32; 4]>, cuts: Vec<Cut> },
    Text { t: Box<TextR>, m: Mat, opacity: f32, blur: f32, cuts: Vec<Cut> },
    Video { slot: usize, rect: [f32; 4], radii: [f32; 4], m: Mat, opacity: f32, blur: f32, cuts: Vec<Cut>, saturation: f32, brightness: f32 },
    Effect { id: String, t: f32 },
    Cover { id: String, p: f32 },
}

fn apply(m: &Mat, x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn invert(m: &Mat) -> Option<Mat> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-9 {
        return None;
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

fn has_skew(m: &Mat) -> bool {
    let dot = m[0] * m[2] + m[1] * m[3];
    let n = ((m[0] * m[0] + m[1] * m[1]) * (m[2] * m[2] + m[3] * m[3])).sqrt();
    dot.abs() > 1e-3 * n.max(1e-9)
}

fn mask_at(shape: gfx::MaskShape, c: (f32, f32), w: f32, h: f32) -> gfx::Mask {
    let mut mk = gfx::Mask::new(shape);
    mk.x = (c.0 - w / 2.0) / w;
    mk.y = (c.1 - h / 2.0) / h;
    mk
}

fn slant_mask(q: &[(f32, f32)], w: f32, h: f32) -> Option<gfx::Mask> {
    let n = q.len();
    let slanted: Vec<((f32, f32), (f32, f32))> = (0..n).map(|i| (q[i], q[(i + 1) % n])).filter(|(a, b)| (b.0 - a.0).abs() > 0.5 && (b.1 - a.1).abs() > 0.5).collect();
    let dir = |e: &((f32, f32), (f32, f32))| {
        let (dx, dy) = (e.1 .0 - e.0 .0, e.1 .1 - e.0 .1);
        let l = dx.hypot(dy).max(1e-6);
        (dx / l, dy / l)
    };
    let mid = |e: &((f32, f32), (f32, f32))| ((e.0 .0 + e.1 .0) / 2.0, (e.0 .1 + e.1 .1) / 2.0);
    match slanted.as_slice() {
        [e] => {
            let g = q.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / n as f32, a.1 + p.1 / n as f32));
            let d = dir(e);
            let mut ang = d.1.atan2(d.0);
            if -ang.sin() * (g.0 - e.0 .0) + ang.cos() * (g.1 - e.0 .1) < 0.0 {
                ang += std::f32::consts::PI;
            }
            let mut mk = mask_at(gfx::MaskShape::Linear, mid(e), w, h);
            mk.rotation = ang.to_degrees();
            Some(mk)
        }
        [a, b] => {
            let (d1, d2) = (dir(a), dir(b));
            if (d1.0 * d2.1 - d1.1 * d2.0).abs() > 0.01 {
                return None;
            }
            let dist = (d1.0 * (b.0 .1 - a.0 .1) - d1.1 * (b.0 .0 - a.0 .0)).abs();
            let (m1, m2) = (mid(a), mid(b));
            let mut mk = mask_at(gfx::MaskShape::Mirror, ((m1.0 + m2.0) / 2.0, (m1.1 + m2.1) / 2.0), w, h);
            mk.h = dist / w.min(h);
            mk.rotation = d1.1.atan2(d1.0).to_degrees();
            Some(mk)
        }
        _ => None,
    }
}

fn apply_cuts(l: &mut gfx::Layer, cuts: &[Cut], to_stage: &Mat, w: f32, h: f32) {
    let Some(inv) = invert(to_stage) else { return };
    let c0 = l.crop;
    let mut b = [c0[0] * w, c0[1] * h, w - c0[2] * w, h - c0[3] * h];
    let mut keep = |pts: &[(f32, f32)]| {
        let (x0, x1) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        b = [b[0].max(x0), b[1].max(y0), b[2].min(x1), b[3].min(y1)];
    };
    for c in cuts {
        let r = mul(&inv, &c.m);
        let k = (r[0] * r[3] - r[1] * r[2]).abs().sqrt();
        let axis = r[1].abs() < 1e-4 && r[2].abs() < 1e-4;
        match &c.shape {
            Shape2::Rect { rect: [x, y, rw, rh], r: rad } => {
                let pts = [apply(&r, *x, *y), apply(&r, x + rw, *y), apply(&r, *x, y + rh), apply(&r, x + rw, y + rh)];
                if axis {
                    keep(&pts);
                }
                if !axis || rad * k > 0.5 {
                    let (ex, ey) = ((r[0] * rw, r[1] * rw), (r[2] * rh, r[3] * rh));
                    let mut mk = mask_at(gfx::MaskShape::Rect, apply(&r, x + rw / 2.0, y + rh / 2.0), w, h);
                    mk.w = ex.0.hypot(ex.1) / w;
                    mk.h = ey.0.hypot(ey.1) / h;
                    mk.rotation = ex.1.atan2(ex.0).to_degrees();
                    mk.radius = rad * k / w.min(h);
                    l.mask = Some(mk);
                }
            }
            Shape2::Circle { c: [cx, cy], r: rad } => {
                let mut mk = mask_at(gfx::MaskShape::Ellipse, apply(&r, *cx, *cy), w, h);
                mk.w = 2.0 * rad * k / w;
                mk.h = 2.0 * rad * k / h;
                l.mask = Some(mk);
            }
            Shape2::Polygon(p) => {
                let q: Vec<(f32, f32)> = p.iter().map(|v| apply(&r, v[0], v[1])).collect();
                keep(&q);
                if let Some(mk) = slant_mask(&q, w, h) {
                    l.mask = Some(mk);
                }
            }
            Shape2::Path(_) => {}
        }
    }
    l.crop = [(b[0] / w).clamp(0.0, 1.0), (b[1] / h).clamp(0.0, 1.0), ((w - b[2]) / w).clamp(0.0, 1.0), ((h - b[3]) / h).clamp(0.0, 1.0)];
}

fn blur_of(fs: &[FilterR]) -> f32 {
    fs.iter().map(|f| if let FilterR::Blur(r) = f { *r } else { 0.0 }).fold(0.0, f32::max)
}
fn brightness_of(fs: &[FilterR]) -> f32 {
    fs.iter().map(|f| if let FilterR::Brightness(v) = f { *v } else { 1.0 }).product()
}

fn is_group(l: &Layer) -> bool {
    l.fills.is_empty()
        && l.border.is_none()
        && l.outline.is_none()
        && l.shadows.is_empty()
        && matches!(l.content, Content::None)
        && l.clip.is_none()
        && l.mask.is_empty()
        && l.filters.iter().all(|f| matches!(f, FilterR::Blur(_) | FilterR::Brightness(_)))
        && l.blend.is_none()
        && !(l.clip_children && l.radius.iter().any(|r| r[0] > 0.0))
        && !l.kids.iter().any(|k| matches!(k.content, Content::Shape(_)))
}

fn has_separate(l: &Layer) -> bool {
    l.kids.iter().any(|k| matches!(k.content, Content::Text(_) | Content::Media { .. }) || has_separate(k))
}

fn margin(l: &Layer) -> f32 {
    let mut m: f32 = 0.0;
    for s in &l.shadows {
        if !s.inset {
            m = m.max(s.blur * 1.5 + s.spread + s.x.abs().max(s.y.abs()));
        }
    }
    for f in &l.filters {
        match f {
            FilterR::DropShadow(s) => m = m.max(s.blur * 1.5 + s.x.abs().max(s.y.abs())),
            FilterR::Blur(r) => m = m.max(r * 3.0),
            _ => {}
        }
    }
    if let Some(o) = &l.outline {
        m = m.max(o.width[0]);
    }
    if let Content::Shape(s) = &l.content {
        m = m.max(s.stroke.as_ref().map(|s| s.width).unwrap_or(0.0));
    }
    if m > 0.0 { m + 2.0 } else { 0.0 }
}

fn extent(l: &Layer, m: &Mat, acc: &mut [f32; 4]) {
    if l.opacity <= 0.001 {
        return;
    }
    let m = mul(m, &l.m);
    let mg = margin(l);
    let mut corners = vec![(-mg, -mg), (l.w + mg, -mg), (-mg, l.h + mg), (l.w + mg, l.h + mg)];
    if let Content::Shape(s) = &l.content {
        let pts: Vec<(f32, f32)> = match &s.geom {
            crate::frame::Geom::Path(d) => crate::path::parse(d).map(|p| p.parts.into_iter().flatten().collect()).unwrap_or_default(),
            crate::frame::Geom::Circle([cx, cy, r]) => vec![(cx - r, cy - r), (cx + r, cy + r)],
            crate::frame::Geom::Ellipse([cx, cy, rx, ry]) => vec![(cx - rx, cy - ry), (cx + rx, cy + ry)],
            crate::frame::Geom::Rect([x, y, w, h, _]) => vec![(*x, *y), (x + w, y + h)],
            crate::frame::Geom::Polygon(p) => p.iter().map(|q| (q[0], q[1])).collect(),
        };
        let (x0, x1) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        if x0 <= x1 {
            corners = vec![(x0 - mg, y0 - mg), (x1 + mg, y0 - mg), (x0 - mg, y1 + mg), (x1 + mg, y1 + mg)];
        }
    }
    if l.w > 0.0 || l.h > 0.0 || matches!(l.content, Content::Shape(_)) {
        for (x, y) in corners {
            let (x, y) = apply(&m, x, y);
            acc[0] = acc[0].min(x);
            acc[1] = acc[1].min(y);
            acc[2] = acc[2].max(x);
            acc[3] = acc[3].max(y);
        }
    }
    if l.clip_children {
        return;
    }
    for k in &l.kids {
        extent(k, &m, acc);
    }
}

struct Lru<K> {
    map: HashMap<K, (Arc<gfx::Image>, u64, u64)>,
    bytes: u64,
    budget: u64,
    tick: u64,
}

impl<K: Hash + Eq + Clone> Lru<K> {
    fn new(budget_mb: u64) -> Self {
        Lru { map: HashMap::new(), bytes: 0, budget: budget_mb << 20, tick: 0 }
    }
    fn get(&mut self, k: &K) -> Option<Arc<gfx::Image>> {
        self.tick += 1;
        let t = self.tick;
        self.map.get_mut(k).map(|e| {
            e.2 = t;
            e.0.clone()
        })
    }
    fn put(&mut self, k: K, img: Arc<gfx::Image>) {
        self.tick += 1;
        let b = img.width as u64 * img.height as u64 * 16 / 3;
        if let Some(old) = self.map.insert(k.clone(), (img, b, self.tick)) {
            self.bytes -= old.1;
        }
        self.bytes += b;
        while self.bytes > self.budget && self.map.len() > 1 {
            let Some(oldest) = self.map.iter().filter(|(x, _)| **x != k).min_by_key(|(_, e)| e.2).map(|(x, _)| x.clone()) else { break };
            if let Some(e) = self.map.remove(&oldest) {
                self.bytes -= e.1;
            }
        }
    }
}

pub struct TemplateRenderer {
    gpu: gfx::Gpu,
    text: RefCell<rt::TextEngine>,
    weights: RefCell<HashMap<String, Vec<u16>>>,
    fx: rfx::FxRenderer,
    comps: Vec<(String, gfx::Compositor)>,
    bakes: Lru<u64>,
    texts: Lru<u64>,
    stickers: Lru<(String, u32, u32)>,
    resolved: HashMap<u64, Arc<(Template, Instance)>>,
    layouts: crate::frame::LayoutCache,
    dir: PathBuf,
    sizes: HashMap<String, Option<[f32; 2]>>,
}

fn hash_of(x: &impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

const MAX_COMPS: usize = 4;

impl TemplateRenderer {
    pub fn new(gpu: &gfx::Gpu, fonts: rt::FontLib, dir: impl Into<PathBuf>) -> Self {
        TemplateRenderer {
            gpu: gpu.clone(),
            text: RefCell::new(rt::TextEngine::new(fonts)),
            weights: RefCell::new(HashMap::new()),
            fx: rfx::FxRenderer::new(&gpu.device, wgpu::TextureFormat::Rgba16Float),
            comps: Vec::new(),
            bakes: Lru::new(768),
            texts: Lru::new(256),
            stickers: Lru::new(128),
            resolved: HashMap::new(),
            layouts: Default::default(),
            dir: dir.into(),
            sizes: HashMap::new(),
        }
    }

    fn resolved(&mut self, template: &str, params: &serde_json::Value) -> Result<Arc<(Template, Instance)>, String> {
        let key = hash_of(&(template, params.to_string()));
        if let Some(x) = self.resolved.get(&key) {
            return Ok(x.clone());
        }
        let x = Arc::new(resolve(template, params)?);
        if self.resolved.len() > 32 {
            self.resolved.clear();
            self.layouts.clear();
        }
        self.resolved.insert(key, x.clone());
        Ok(x)
    }

    pub fn render(&mut self, key: &str, template: &str, params: &serde_json::Value, t: Us, out: (u32, u32), media: &mut dyn gfx::Sources) -> Result<Arc<gfx::Image>, String> {
        let both = self.resolved(template, params)?;
        let (tpl, inst) = (&both.0, &both.1);
        let k = (out.0 as f32 / tpl.stage.w).min(out.1 as f32 / tpl.stage.h);
        let size = ((tpl.stage.w * k).round().max(2.0) as u32, (tpl.stage.h * k).round().max(2.0) as u32);
        let items = self.plan(tpl, inst, t, Arc::as_ptr(&both) as usize);
        let mut videos: HashMap<usize, Arc<gfx::Image>> = HashMap::new();
        for it in &items {
            if let Item::Video { slot, .. } = it {
                if videos.contains_key(slot) {
                    continue;
                }
                if let Some((path, local)) = self.video_at(inst, tpl, *slot, t) {
                    let l = core::Layer { clip: core::Id(format!("{key}#{slot}")), source: core::Source::Video { path, duration: None }, source_time: local, ..Default::default() };
                    if let Some(img) = media.frame(&self.gpu, &l) {
                        videos.insert(*slot, img);
                    }
                }
            }
        }
        let mut imgs: Vec<Option<(Arc<gfx::Image>, Mat)>> = Vec::with_capacity(items.len());
        for it in &items {
            imgs.push(match it {
                Item::Bake { key, doc, px, .. } => self.bake(*key, doc, *px, k).map(|i| (i, IDENTITY)),
                Item::Text { t, .. } => self.text_place(t, k),
                _ => None,
            });
        }
        let gpu = self.gpu.clone();
        let at = match self.comps.iter().position(|c| c.0 == key) {
            Some(i) => i,
            None => {
                if self.comps.len() >= MAX_COMPS {
                    self.comps.remove(0);
                }
                self.comps.push((key.to_string(), gfx::Compositor::new(&gpu)));
                self.comps.len() - 1
            }
        };
        let entry = self.comps.remove(at);
        self.comps.push(entry);
        let comp = &mut self.comps.last_mut().expect("刚放进去").1;
        let seed = (t / 1000).rem_euclid(1 << 20) as u32;
        let mut b = comp.begin(size.0, size.1, &gfx::Background::Color([0.0; 4]), seed).map_err(|e| e.0)?;
        let scale: Mat = [k, 0.0, 0.0, k, 0.0, 0.0];
        for (it, img) in items.iter().zip(&imgs) {
            match it {
                Item::Bake { px, m, opacity, blur, brightness, crop, cuts, .. } => {
                    let Some((img, _)) = img else { continue };
                    let s = px.0 as f32 / img.width.max(1) as f32;
                    let sy = px.1 as f32 / img.height.max(1) as f32;
                    let to_stage = mul(m, &[s, 0.0, 0.0, sy, 0.0, 0.0]);
                    let (w, h) = (img.width as f32, img.height as f32);
                    let mut l = place(gfx::Source::Image(img), [w, h], &mul(&scale, &to_stage));
                    finish(&mut l, *opacity, blur * k, *brightness - 1.0, 0.0);
                    l.crop = crop.unwrap_or_default();
                    apply_cuts(&mut l, cuts, &to_stage, w, h);
                    b.layer(&l);
                }
                Item::Text { m, opacity, blur, cuts, .. } => {
                    let Some((img, at)) = img else { continue };
                    let to_stage = mul(m, at);
                    let (w, h) = (img.width as f32, img.height as f32);
                    let mut l = place(gfx::Source::Image(img), [w, h], &mul(&scale, &to_stage));
                    finish(&mut l, *opacity, blur * k, 0.0, 0.0);
                    apply_cuts(&mut l, cuts, &to_stage, w, h);
                    b.layer(&l);
                }
                Item::Video { slot, rect, radii, m, opacity, blur, cuts, saturation, brightness } => {
                    let Some(img) = videos.get(slot) else { continue };
                    let to_stage = mul(m, &[1.0, 0.0, 0.0, 1.0, rect[0], rect[1]]);
                    let mut l = place(gfx::Source::Image(img), [rect[2], rect[3]], &mul(&scale, &to_stage));
                    l.fit = gfx::Fit::Cover;
                    if let Some(f) = inst.frames.get(slot) {
                        let [x, y, w, h] = f.place([0.0, 0.0, rect[2], rect[3]], img.width as f32, img.height as f32);
                        l.fit = if f.fit == crate::model::Fit::Contain { gfx::Fit::Contain } else { gfx::Fit::Cover };
                        l.content = Some(([x + (w - rect[2]) / 2.0, y + (h - rect[3]) / 2.0], 0.0, f.zoom));
                    }
                    let short = rect[2].min(rect[3]).max(1.0);
                    l.look.corner_radii = Some(radii.map(|r| r / short));
                    finish(&mut l, *opacity, blur * k, *brightness - 1.0, *saturation);
                    apply_cuts(&mut l, cuts, &to_stage, rect[2], rect[3]);
                    b.layer(&l);
                }
                Item::Effect { id, t } => {
                    if let Some(e) = rfx::effects::find(id) {
                        let fx = &self.fx;
                        let ps = rfx::EffectParams::default();
                        b.apply(|enc, input, target| fx.effect(enc, e, *t, &ps, None, input, target, size));
                    }
                }
                Item::Cover { id, p } => {
                    if let Some(tr) = rfx::transitions::find(id) {
                        let fx = &self.fx;
                        b.apply(|enc, input, target| fx.transition(enc, tr, *p, 0, input, input, target, size));
                    }
                }
            }
        }
        b.finish();
        let tex = comp.output().ok_or("模板没画出来")?.clone();
        Ok(Arc::new(gfx::Image::from_texture(tex)))
    }

    fn video_at(&self, inst: &Instance, tpl: &Template, slot: usize, t: Us) -> Option<(String, Us)> {
        let m = inst.slot_media.get(slot)?.as_ref().filter(|m| m.video)?;
        let s = tpl.slots.get(slot)?;
        let start = (s.start * inst.beat * 1e6) as Us;
        Some((m.path.clone(), (((t - start).max(0)) as f64 * s.speed) as Us + inst.starts.get(&slot).copied().unwrap_or(0)))
    }

    fn plan(&mut self, tpl: &Template, inst: &Instance, t: Us, tag: usize) -> Vec<Item> {
        let mut live: Vec<_> = inst.clips.iter().enumerate().filter(|(_, c)| c.start <= t && t < c.start + c.dur).collect();
        live.sort_by_key(|(_, c)| (std::cmp::Reverse(c.track), c.start));
        let mut stills = HashMap::new();
        let mut video_slots = std::collections::HashSet::new();
        for (slot, m) in inst.slot_media.iter().enumerate() {
            let Some(m) = m else { continue };
            if m.video {
                video_slots.insert(slot);
            } else {
                stills.insert(slot, self.dir.join(&m.path).to_string_lossy().into_owned());
            }
        }
        let mut frames = HashMap::new();
        for (slot, f) in &inst.frames {
            if let Some(size) = stills.get(slot).and_then(|p| self.image_size(p)) {
                frames.insert(*slot, (*f, size));
            }
        }
        let font = inst.vars.get("font").cloned().unwrap_or_else(|| "hei".into());
        let measure = TextMeasure::new(&self.text, &self.weights);
        let env = Env { ctx: Ctx { stage: (tpl.stage.w, tpl.stage.h), measure: &measure, font }, vars: &inst.vars };
        let mut p = Planner { items: Vec::new(), stills: &stills, videos: &video_slots, frames: &frames, placeholder: tpl.placeholder.iter().filter_map(|c| c.rgba()).collect(), stage: (tpl.stage.w, tpl.stage.h) };
        for (i, c) in live {
            let local = (t - c.start) as f64 / 1e6;
            let len = c.dur as f64 / 1e6;
            match &c.body {
                PlacedBody::Layer { root } | PlacedBody::Media { root, .. } => {
                    let f = self.layouts.frame((tag, i), root, local, len, &env);
                    p.walk(&f, &IDENTITY, 1.0, 0.0, 1.0, &[]);
                }
                PlacedBody::Effect { id } => p.items.push(Item::Effect { id: id.clone(), t: local as f32 }),
                PlacedBody::Transition { id } => p.items.push(Item::Cover { id: id.clone(), p: (local / len.max(1e-6)) as f32 }),
            }
        }
        p.items
    }

    fn image_size(&mut self, path: &str) -> Option<[f32; 2]> {
        *self.sizes.entry(path.to_string()).or_insert_with(|| {
            let doc = format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"{}\"/></svg>", crate::svg::esc(path));
            let tree = resvg::usvg::Tree::from_str(&doc, &resvg::usvg::Options::default()).ok()?;
            first_image(tree.root())
        })
    }

    fn bake(&mut self, key: u64, doc: &str, px: (u32, u32), k: f32) -> Option<Arc<gfx::Image>> {
        let s = k.min(4096.0 / px.0.max(px.1).max(1) as f32);
        let (w, h) = (((px.0 as f32 * s).ceil() as u32).max(1), ((px.1 as f32 * s).ceil() as u32).max(1));
        let key = hash_of(&(key, w, h));
        if let Some(i) = self.bakes.get(&key) {
            return Some(i);
        }
        let doc = doc.replacen("__W__", &w.to_string(), 1).replacen("__H__", &h.to_string(), 1);
        let pm = raster(&doc)?;
        let img = Arc::new(gfx::Image::from_rgba8(&self.gpu, pm.width(), pm.height(), pm.data(), true));
        self.bakes.put(key, img.clone());
        Some(img)
    }

    fn text_style(t: &TextR, k: f32, weight: u16) -> rt::TextStyle {
        let rgba = |c: [u8; 4]| rt::Rgba(c);
        let fill = match &t.fill {
            PaintR::Solid(c) => rt::Paint::Solid(rgba(*c)),
            PaintR::Linear { p0, p1, stops, .. } => {
                let angle = (p1[0] - p0[0]).atan2(-(p1[1] - p0[1])).to_degrees();
                rt::Paint::Linear { angle, stops: stops.iter().map(|(o, c)| (*o, rgba(*c))).collect() }
            }
            PaintR::Radial { stops, .. } | PaintR::Conic { stops, .. } => rt::Paint::Solid(rgba(stops.first().map(|s| s.1).unwrap_or([255; 4]))),
        };
        let em = t.size.max(1e-3);
        rt::TextStyle {
            families: families(&t.font),
            size: t.size * k,
            weight,
            italic: false,
            letter_spacing: t.spacing / em,
            line_height: t.line_height,
            align: match t.align {
                Some(Align::Center) => rt::Align::Center,
                Some(Align::End) => rt::Align::Right,
                _ => rt::Align::Left,
            },
            vertical: t.vertical,
            fill,
            strokes: t.stroke.map(|(w, c)| vec![rt::Stroke { color: rgba(c), width: w / 2.0 / em }]).unwrap_or_default(),
            shadows: t.shadows.iter().map(|s| rt::Shadow { color: rgba(s.color), x: s.x / em, y: s.y / em, blur: s.blur / em }).collect(),
            background: None,
            underline: false,
            runs: Vec::new(),
        }
    }

    fn text_place(&mut self, t: &TextR, k: f32) -> Option<(Arc<gfx::Image>, Mat)> {
        if t.lines.iter().all(|l| l.is_empty()) {
            return None;
        }
        let w = chrome_weight(&mut self.text.borrow_mut(), &mut self.weights.borrow_mut(), &t.font, t.weight);
        let st = Self::text_style(t, k, w);
        let d = self.text.borrow_mut().draw_text(&t.lines.join("\n"), &st, rt::Fit::default(), &[]);
        let aw = d.size.0 / k;
        let [x, y, w, _] = t.area;
        let bx = if t.vertical {
            x
        } else {
            match t.align {
                Some(Align::Center) => x + (w - aw) / 2.0,
                Some(Align::End) => x + w - aw,
                _ => x,
            }
        };
        let ox = d.anchor.0 - d.size.0 / 2.0;
        let oy = d.anchor.1 - d.size.1 / 2.0;
        let m = [1.0 / k, 0.0, 0.0, 1.0 / k, bx - ox / k, y - oy / k];
        let img = match self.texts.get(&d.key) {
            Some(i) => i,
            None => {
                if d.image.width() == 0 || d.image.height() == 0 {
                    return None;
                }
                let i = Arc::new(gfx::Image::from_rgba8(&self.gpu, d.image.width(), d.image.height(), d.image.data(), true));
                self.texts.put(d.key, i.clone());
                i
            }
        };
        Some((img, m))
    }

    pub fn sticker(&mut self, id: &str, progress: f32, px: u32) -> Option<Arc<gfx::Image>> {
        let s = crate::shelf::sticker(id)?;
        let step = if s.draw { (progress.clamp(0.0, 1.0) * 30.0).round() as u32 } else { 30 };
        let key = (s.id.clone(), step, px);
        if let Some(i) = self.stickers.get(&key) {
            return Some(i);
        }
        let svg = s.svg_drawn(step as f32 / 30.0).replacen("<svg ", &format!("<svg width=\"{px}\" height=\"{px}\" "), 1);
        let pm = raster(&svg)?;
        let img = Arc::new(gfx::Image::from_rgba8(&self.gpu, pm.width(), pm.height(), pm.data(), true));
        self.stickers.put(key, img.clone());
        Some(img)
    }
}

fn first_image(g: &resvg::usvg::Group) -> Option<[f32; 2]> {
    g.children().iter().find_map(|n| match n {
        resvg::usvg::Node::Image(i) => Some([i.size().width(), i.size().height()]),
        resvg::usvg::Node::Group(g) => first_image(g),
        _ => None,
    })
}

pub fn raster(doc: &str) -> Option<resvg::tiny_skia::Pixmap> {
    let tree = resvg::usvg::Tree::from_str(doc, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size().to_int_size();
    let mut pm = resvg::tiny_skia::Pixmap::new(size.width(), size.height())?;
    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pm.as_mut());
    Some(pm)
}

fn place<'a>(src: gfx::Source<'a>, size: [f32; 2], a: &Mat) -> gfx::Layer<'a> {
    let center = apply(a, size[0] / 2.0, size[1] / 2.0);
    let mut l = gfx::Layer::new(src, size, [center.0, center.1]);
    let sx = (a[0] * a[0] + a[1] * a[1]).sqrt();
    let det = a[0] * a[3] - a[1] * a[2];
    let mut sy = det / sx.max(1e-9);
    if sy < 0.0 {
        l.flip_v = true;
        sy = -sy;
    }
    l.scale = [sx, sy];
    l.rotation = a[1].atan2(a[0]).to_degrees();
    l
}

fn finish(l: &mut gfx::Layer, opacity: f32, blur: f32, brightness: f32, saturation: f32) {
    l.opacity = opacity.clamp(0.0, 1.0);
    l.blur = blur;
    l.adjust.brightness = brightness;
    l.adjust.saturation = saturation.max(0.0);
    l.adjust.grayscale = (-saturation).max(0.0);
}

struct Planner<'a> {
    items: Vec<Item>,
    stills: &'a HashMap<usize, String>,
    videos: &'a std::collections::HashSet<usize>,
    frames: &'a HashMap<usize, (Framing, [f32; 2])>,
    placeholder: Vec<[u8; 4]>,
    stage: (f32, f32),
}

fn own_paint(l: &Layer) -> bool {
    !l.fills.is_empty() || l.border.is_some() || l.outline.is_some() || !l.shadows.is_empty() || !l.mask.is_empty() || l.clip.is_some() || l.blend.is_some()
        || l.filters.iter().any(|f| !matches!(f, FilterR::Blur(_) | FilterR::Brightness(_)))
}

fn paints(l: &Layer) -> bool {
    !l.fills.is_empty() || l.border.is_some() || l.outline.is_some() || !l.shadows.is_empty() || !matches!(l.content, Content::None) || !l.kids.is_empty()
}

impl Planner<'_> {
    fn walk(&mut self, l: &Layer, m: &Mat, op: f32, blur: f32, bright: f32, cuts: &[Cut]) {
        let o = op * l.opacity;
        if o <= 0.002 {
            return;
        }
        let mm = mul(m, &l.m);
        let blur = blur.max(blur_of(&l.filters));
        let bright = bright * brightness_of(&l.filters);
        let mut kid_cuts = cuts.to_vec();
        if let Some(c) = &l.clip {
            kid_cuts.push(Cut { m: mm, shape: c.clone() });
        }
        if l.clip_children {
            let r = l.radius.iter().map(|r| r[0].min(r[1])).fold(f32::MAX, f32::min).max(0.0);
            let whole = r <= 0.0 && !has_skew(&mm) && mm[1].abs() < 1e-4 && {
                let (a, b) = (apply(&mm, 0.0, 0.0), apply(&mm, l.w, l.h));
                a.0.min(b.0) <= 0.5 && a.1.min(b.1) <= 0.5 && a.0.max(b.0) >= self.stage.0 - 0.5 && a.1.max(b.1) >= self.stage.1 - 0.5
            };
            if !whole {
                kid_cuts.push(Cut { m: mm, shape: Shape2::Rect { rect: [0.0, 0.0, l.w, l.h], r } });
            }
        }
        if let (Content::Text(t), false) = (&l.content, own_paint(l)) {
            self.items.push(Item::Text { t: Box::new(t.clone()), m: mm, opacity: o, blur, cuts: cuts.to_vec() });
            for k in &l.kids {
                self.walk(k, &mm, o, blur, bright, &kid_cuts);
            }
            return;
        }
        if is_group(l) {
            for k in &l.kids {
                self.walk(k, &mm, o, blur, bright, &kid_cuts);
            }
            return;
        }
        let video = matches!(&l.content, Content::Media { slot, .. } if self.videos.contains(slot));
        if !video && !has_separate(l) {
            self.bake_unit(l, &mm, o, blur, bright, cuts);
            if let Content::Text(t) = &l.content {
                self.items.push(Item::Text { t: Box::new(t.clone()), m: mm, opacity: o, blur, cuts: kid_cuts });
            }
            return;
        }
        let mut shell = l.clone();
        shell.kids.clear();
        if video || matches!(l.content, Content::Text(_)) {
            shell.content = Content::None;
        }
        if paints(&shell) {
            self.bake_unit(&shell, &mm, o, blur, bright, cuts);
        }
        match &l.content {
            Content::Media { slot, rect, radius, .. } if video => {
                let sat: f32 = l.filters.iter().map(|f| match f {
                    FilterR::Saturate(v) => v - 1.0,
                    FilterR::Grayscale(v) => -v,
                    _ => 0.0,
                }).sum();
                let mut own = cuts.to_vec();
                if let Some(c) = &l.clip {
                    own.push(Cut { m: mm, shape: c.clone() });
                }
                self.items.push(Item::Video { slot: *slot, rect: *rect, radii: radius.map(|r| r[0]), m: mm, opacity: o, blur, cuts: own, saturation: sat.clamp(-1.0, 1.0), brightness: bright });
            }
            Content::Text(t) => self.items.push(Item::Text { t: Box::new(t.clone()), m: mm, opacity: o, blur, cuts: kid_cuts.clone() }),
            _ => {}
        }
        for k in &l.kids {
            self.walk(k, &mm, o, blur, bright, &kid_cuts);
        }
    }

    fn bake_unit(&mut self, l: &Layer, m: &Mat, o: f32, blur: f32, bright: f32, cuts: &[Cut]) {
        let skew = has_skew(m);
        let mut c = l.clone();
        c.opacity = 1.0;
        c.filters.retain(|f| !matches!(f, FilterR::Blur(_) | FilterR::Brightness(_)));
        let own_rect = match &l.clip {
            Some(Shape2::Rect { rect, r }) if *r <= 0.0 && !skew => Some(*rect),
            _ => None,
        };
        if own_rect.is_some() {
            c.clip = None;
        }
        hide_videos(&mut c, self.videos);
        let lin: Mat = if skew { [m[0], m[1], m[2], m[3], 0.0, 0.0] } else { IDENTITY };
        c.m = lin;
        let mut ext = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        extent(&c, &IDENTITY, &mut ext);
        if ext[0] >= ext[2] || ext[1] >= ext[3] {
            return;
        }
        let (bx, by) = (ext[0].floor(), ext[1].floor());
        let (bw, bh) = ((ext[2] - bx).ceil().max(1.0), (ext[3] - by).ceil().max(1.0));
        let mut svg = Svg::bare();
        svg.media = self.stills.clone();
        svg.frames = self.frames.clone();
        svg.placeholder = self.placeholder.clone();
        c.m = mul(&[1.0, 0.0, 0.0, 1.0, -bx, -by], &lin);
        svg.layer(&c);
        let doc = svg.finish(bw, bh, 0, 0).replacen("width=\"0\" height=\"0\"", "width=\"__W__\" height=\"__H__\" preserveAspectRatio=\"none\"", 1);
        let key = hash_of(&doc);
        let crop = own_rect.map(|[x, y, w, h]| [((x - bx) / bw).clamp(0.0, 1.0), ((y - by) / bh).clamp(0.0, 1.0), ((bx + bw - x - w) / bw).clamp(0.0, 1.0), ((by + bh - y - h) / bh).clamp(0.0, 1.0)]);
        let pm = if skew { [1.0, 0.0, 0.0, 1.0, m[4] + bx, m[5] + by] } else { mul(m, &[1.0, 0.0, 0.0, 1.0, bx, by]) };
        self.items.push(Item::Bake { key, doc, px: (bw as u32, bh as u32), m: pm, opacity: o, blur, brightness: bright, crop, cuts: cuts.to_vec() });
    }
}

fn hide_videos(l: &mut Layer, videos: &std::collections::HashSet<usize>) {
    if let Content::Media { slot, .. } = &l.content {
        if videos.contains(slot) {
            l.content = Content::None;
        }
    }
    for k in &mut l.kids {
        hide_videos(k, videos);
    }
}

enum RendererState {
    Deferred { gpu: gfx::Gpu, fonts: Arc<dyn Fn() -> rt::FontLib + Send + Sync>, dir: PathBuf },
    Ready(Box<TemplateRenderer>),
}

impl RendererState {
    fn get(&mut self) -> &mut TemplateRenderer {
        if let Self::Deferred { gpu, fonts, dir } = self {
            *self = Self::Ready(Box::new(TemplateRenderer::new(gpu, fonts(), dir.as_path())));
        }
        let Self::Ready(renderer) = self else { unreachable!() };
        renderer
    }
}

pub struct TemplateSources<S> {
    pub inner: S,
    renderer: RendererState,
    out: (u32, u32),
    pub error: Option<String>,
}

impl<S> TemplateSources<S> {
    pub fn new(inner: S, gpu: &gfx::Gpu, fonts: rt::FontLib, dir: impl Into<PathBuf>, out: (u32, u32)) -> Self {
        TemplateSources { inner, renderer: RendererState::Ready(Box::new(TemplateRenderer::new(gpu, fonts, dir))), out, error: None }
    }
    pub fn new_lazy(inner: S, gpu: gfx::Gpu, fonts: Arc<dyn Fn() -> rt::FontLib + Send + Sync>, dir: impl Into<PathBuf>, out: (u32, u32)) -> Self {
        TemplateSources { inner, renderer: RendererState::Deferred { gpu, fonts, dir: dir.into() }, out, error: None }
    }
    pub fn renderer(&mut self) -> &mut TemplateRenderer {
        self.renderer.get()
    }
}

impl<S: gfx::Sources> gfx::Sources for TemplateSources<S> {
    fn handles_anim(&self, layer: &core::Layer, anim: &str) -> bool {
        let library = matches!(&layer.source, core::Source::Sticker { name } if crate::shelf::sticker(name).is_some());
        (library && anim.trim_start_matches("sticker-") == "draw") || self.inner.handles_anim(layer, anim)
    }
    fn frame(&mut self, gpu: &gfx::Gpu, layer: &core::Layer) -> Option<Arc<gfx::Image>> {
        match &layer.source {
            core::Source::Template { template, params, .. } => {
                let out = self.out;
                self.renderer.get().render(&layer.clip.0, template, params, layer.source_time, out, &mut self.inner).map_err(|e| self.error.get_or_insert(format!("模板 {template}：{e}"))).ok()
            }
            core::Source::Sticker { name } if crate::shelf::sticker(name).is_some() => {
                let p = layer.anims.iter().find(|a| a.name.trim_start_matches("sticker-") == "draw").map(|a| a.progress as f32).unwrap_or(1.0);
                let px = (self.out.0.min(self.out.1) / 2).max(64);
                self.renderer().sticker(name, p, px)
            }
            _ => self.inner.frame(gpu, layer),
        }
    }
    fn image(&mut self, gpu: &gfx::Gpu, path: &str) -> Option<Arc<gfx::Image>> {
        self.inner.image(gpu, path)
    }
    fn text_file(&mut self, path: &str) -> Option<String> {
        self.inner.text_file(path)
    }
    fn matte(&mut self, gpu: &gfx::Gpu, layer: &core::Layer) -> Option<Arc<gfx::Image>> {
        self.inner.matte(gpu, layer)
    }
    fn face_points(&mut self, path: &str) -> Option<String> {
        self.inner.face_points(path)
    }
    fn font_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.inner.font_file(path)
    }
}
