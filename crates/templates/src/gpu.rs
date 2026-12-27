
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

#[cfg(test)]
mod props_templates {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
        }
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn unit(&mut self) -> f32 {
            (self.next() >> 40) as f32 / (1u64 << 24) as f32
        }
        fn between(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.unit()
        }
    }

    #[test]
    fn slanted_band_follows_the_slant_angle_width_and_center() {
        for seed in 1..=4000u64 {
            let mut r = Rng::new(seed);
            let (w, h) = (r.between(200.0, 2000.0), r.between(200.0, 2000.0));
            let (x0, y0) = (r.between(0.0, w * 0.3), r.between(0.0, h * 0.3));
            let (bw, bh) = (r.between(20.0, w * 0.6), r.between(20.0, h * 0.6));
            let mut s = r.between(1.0, bw);
            if r.unit() < 0.5 {
                s = -s;
            }
            let mut q = vec![(x0 + s.max(0.0), y0), (x0 + bw + s.max(0.0), y0), (x0 + bw - s.min(0.0), y0 + bh), (x0 - s.min(0.0), y0 + bh)];
            if s < 0.0 {
                q = vec![(x0, y0), (x0 + bw, y0), (x0 + bw - s, y0 + bh), (x0 - s, y0 + bh)];
            }
            if r.unit() < 0.5 {
                q.reverse();
            }
            let mk = slant_mask(&q, w, h).unwrap_or_else(|| panic!("seed {seed}：平行四边形 {q:?} 没出蒙版"));
            assert_eq!(mk.shape, gfx::MaskShape::Mirror, "seed {seed}：{q:?}");
            let side = (-s, bh);
            let (sin, cos) = mk.rotation.to_radians().sin_cos();
            let cross = (cos * side.1 - sin * side.0).abs() / side.0.hypot(side.1);
            assert!(cross < 2e-3, "seed {seed}：带子方向不对（旋转 {}°，斜边 {side:?}）{q:?}", mk.rotation);
            if s.abs() / bh > 0.05 {
                assert!(sin.abs() < 0.9995, "seed {seed}：斜条变成竖条了（旋转 {}°，斜边 {side:?}）", mk.rotation);
            }
            let dist = bw * bh / s.abs().hypot(bh);
            let got = mk.h * w.min(h);
            assert!((got - dist).abs() < 1e-3 * dist.max(1.0) + 1e-2, "seed {seed}：带子宽 {got}，该是 {dist}");
            let c = q.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / 4.0, a.1 + p.1 / 4.0));
            assert!((mk.x * w + w / 2.0 - c.0).abs() < 0.05 && (mk.y * h + h / 2.0 - c.1).abs() < 0.05, "seed {seed}：中心不对 {} {} 该是 {c:?}", mk.x * w + w / 2.0, mk.y * h + h / 2.0);
        }
    }

    #[test]
    fn single_slanted_edge_keeps_the_side_with_the_polygon() {
        for seed in 1..=4000u64 {
            let mut r = Rng::new(seed ^ 0x55);
            let (w, h) = (r.between(200.0, 2000.0), r.between(200.0, 2000.0));
            let (x0, y0) = (r.between(0.0, w * 0.3), r.between(0.0, h * 0.3));
            let (bw, bh) = (r.between(30.0, w * 0.6), r.between(30.0, h * 0.6));
            let s = r.between(2.0, bw - 1.0);
            let mut q = vec![(x0, y0), (x0 + bw, y0), (x0 + bw, y0 + bh), (x0 + s, y0 + bh)];
            if r.unit() < 0.5 {
                q.reverse();
            }
            let rot = (r.next() % 4) as usize;
            q.rotate_left(rot);
            let mk = slant_mask(&q, w, h).unwrap_or_else(|| panic!("seed {seed}：{q:?} 没出蒙版"));
            assert_eq!(mk.shape, gfx::MaskShape::Linear, "seed {seed}");
            let (sin, cos) = mk.rotation.to_radians().sin_cos();
            let side = (s, bh);
            let cross = (cos * side.1 - sin * side.0).abs() / side.0.hypot(side.1);
            assert!(cross < 2e-3, "seed {seed}：线的方向不对（旋转 {}°）{q:?}", mk.rotation);
            let mid = (x0 + s / 2.0, y0 + bh / 2.0);
            assert!((mk.x * w + w / 2.0 - mid.0).abs() < 0.05 && (mk.y * h + h / 2.0 - mid.1).abs() < 0.05, "seed {seed}：线没过斜边中点");
            for p in &q {
                let side_of = -sin * (p.0 - mid.0) + cos * (p.1 - mid.1);
                assert!(side_of > -0.05, "seed {seed}：点 {p:?} 在被裁掉的一侧（{side_of}）旋转 {}°", mk.rotation);
            }
        }
    }

    #[test]
    fn no_slant_or_non_parallel_slants_make_no_mask() {
        for seed in 1..=2000u64 {
            let mut r = Rng::new(seed ^ 0x77);
            let (w, h) = (r.between(200.0, 2000.0), r.between(200.0, 2000.0));
            let (x0, y0, bw, bh) = (r.between(0.0, w * 0.3), r.between(0.0, h * 0.3), r.between(20.0, w * 0.6), r.between(20.0, h * 0.6));
            let rect = vec![(x0, y0), (x0 + bw, y0), (x0 + bw, y0 + bh), (x0, y0 + bh)];
            assert!(slant_mask(&rect, w, h).is_none(), "seed {seed}：方块出了蒙版");
            let apex = (x0 + r.between(5.0, bw - 5.0), y0 + bh);
            let tri = vec![(x0, y0), (x0 + bw, y0), apex];
            if (apex.0 - x0).abs() > 0.5 && (x0 + bw - apex.0).abs() > 0.5 {
                let cross = ((apex.0 - (x0 + bw)) * (apex.1 - y0) - (apex.1 - y0) * (apex.0 - x0)).abs();
                if cross > 1.0 {
                    assert!(slant_mask(&tri, w, h).is_none(), "seed {seed}：不平行的两条斜边出了蒙版 {tri:?}");
                }
            }
        }
    }

    #[test]
    fn invert_round_trips_and_skew_detection_is_right() {
        for seed in 1..=4000u64 {
            let mut r = Rng::new(seed ^ 0x99);
            let ang = r.between(0.0, 6.2831855);
            let (sx, sy) = (r.between(0.2, 5.0), r.between(0.2, 5.0));
            let (c, s) = (ang.cos(), ang.sin());
            let m: Mat = [c * sx, s * sx, -s * sy, c * sy, r.between(-500.0, 500.0), r.between(-500.0, 500.0)];
            assert!(!has_skew(&m), "seed {seed}：旋转加缩放被当成斜切 {m:?}");
            let inv = invert(&m).unwrap_or_else(|| panic!("seed {seed}：可逆的矩阵求不了逆 {m:?}"));
            let id = mul(&m, &inv);
            for (a, b) in id.iter().zip(IDENTITY.iter()) {
                assert!((a - b).abs() < 1e-3, "seed {seed}：乘回去不是单位矩阵 {id:?}");
            }
            let (x, y) = (r.between(-100.0, 100.0), r.between(-100.0, 100.0));
            let p = apply(&m, x, y);
            let q = apply(&inv, p.0, p.1);
            assert!((q.0 - x).abs() < 1e-2 && (q.1 - y).abs() < 1e-2, "seed {seed}：点转过去再转回来不是原点");
            let k = r.between(0.05, 2.0) * if r.unit() < 0.5 { -1.0 } else { 1.0 };
            let skewed: Mat = [m[0], m[1], m[2] + k * m[0], m[3] + k * m[1], m[4], m[5]];
            assert!(has_skew(&skewed), "seed {seed}：斜切 {k} 没被看出来 {skewed:?}");
            let flat: Mat = [m[0], m[1], m[0] * 2.0, m[1] * 2.0, 0.0, 0.0];
            assert!(invert(&flat).is_none(), "seed {seed}：奇异矩阵求出了逆");
        }
    }
}

#[cfg(test)]
mod props_rework_templates {
    use super::*;
    use crate::frame::FillR;
    use crate::instance::{FillIn, MediaIn};
    use crate::layout::Approx;
    use crate::make::{make_with, sets, Cue, Look, MakeInput, MakeMedia};
    use std::collections::{BTreeMap, HashSet};

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
        }
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn unit(&mut self) -> f32 {
            (self.next() >> 40) as f32 / (1u64 << 24) as f32
        }
        fn between(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.unit()
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    struct Case {
        label: String,
        tpl: Template,
        inst: Instance,
    }

    fn builtin_cases(video: bool) -> Vec<Case> {
        crate::builtin::templates()
            .into_iter()
            .map(|tpl| {
                let media = (0..tpl.slots.len().max(1)).map(|i| MediaIn { path: format!("m{i}.{}", if video { "mp4" } else { "jpg" }), video, secs: video.then_some(600.0) }).collect();
                let inst = tpl.instantiate(&FillIn { media, ..Default::default() }).unwrap();
                Case { label: format!("{}（{}）", tpl.id, if video { "全放视频" } else { "全放照片" }), tpl, inst }
            })
            .collect()
    }

    fn make_cases(video: bool) -> Vec<Case> {
        let text = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>();
        let photo = |i: usize| MakeMedia { path: format!("p{i}.{}", if video { "mp4" } else { "jpg" }), video, secs: if video { 60.0 } else { 0.0 }, width: 723, height: 1085 };
        let mut out = Vec::new();
        for s in sets() {
            let input = match s.id {
                "product" => MakeInput { texts: text(&[("name", "汉兰达七座"), ("tagline", "一家人出游正好"), ("price", "398元/天"), ("shop", "星河租车"), ("phone", "029-8888 8888")]), photos: (0..3).map(photo).collect(), points: vec!["七座大空间|行李也放得下".into(), "省油|百公里六个油".into(), "手续全".into()], ..Default::default() },
                "car" => MakeInput { texts: text(&[("name", "汉兰达 2026 款"), ("slogan", "七座大空间"), ("price", "398"), ("note", "押金可免"), ("brand", "星河租车"), ("phone", "138 0000 0000")]), photos: (0..3).map(photo).collect(), points: vec!["七座大空间|一家人坐得下".into(), "省油".into(), "手续全".into(), "车况透明".into(), "随时能取".into()], ..Default::default() },
                "promo" => MakeInput { texts: text(&[("title", "开业大酬宾"), ("was", "498"), ("now", "398"), ("deadline", "12月31日"), ("button", "马上预订"), ("brand", "星河租车"), ("phone", "029-8888 8888")]), photos: (0..2).map(photo).collect(), offers: vec!["新客首租八折".into(), "满三天送一天".into()], ..Default::default() },
                _ => MakeInput { texts: text(&[("title", "租车千万别踩坑|这三条先看完"), ("person", "王师傅"), ("role", "干了二十年"), ("brand", "星河租车")]), keywords: vec![Cue { at: 8.0, text: "合同先看免责".into(), sub: String::new() }], chapters: vec![Cue { at: 6.0, text: "第一条".into(), sub: String::new() }], from: 0.0, to: 16.0, ..Default::default() },
            };
            for (theme, _) in &s.themes {
                for look in [Look { wide: false, captions: false }, Look { wide: true, captions: false }, Look { wide: false, captions: true }] {
                    let made = make_with(s.id, theme, &input, look).unwrap();
                    let inst = made.template.instantiate(&FillIn { media: made.media.clone(), ..Default::default() }).unwrap();
                    out.push(Case { label: format!("make:{} 配色 {theme} {look:?}（{}）", s.id, if video { "全放视频" } else { "全放照片" }), tpl: made.template, inst });
                }
            }
        }
        out
    }

    fn every_case() -> Vec<Case> {
        builtin_cases(false).into_iter().chain(builtin_cases(true)).chain(make_cases(false)).chain(make_cases(true)).collect()
    }

    fn video_slots(inst: &Instance) -> HashSet<usize> {
        inst.slot_media.iter().enumerate().filter(|(_, m)| m.as_ref().is_some_and(|m| m.video)).map(|(i, _)| i).collect()
    }

    fn frames_live_at(tpl: &Template, inst: &Instance, t: Us) -> Vec<Layer> {
        let mut live: Vec<_> = inst.clips.iter().filter(|c| c.start <= t && t < c.start + c.dur).collect();
        live.sort_by_key(|c| (std::cmp::Reverse(c.track), c.start));
        let font = inst.vars.get("font").cloned().unwrap_or_else(|| "hei".into());
        let env = Env { ctx: Ctx { stage: (tpl.stage.w, tpl.stage.h), measure: &Approx, font }, vars: &inst.vars };
        live.into_iter()
            .filter_map(|c| match &c.body {
                PlacedBody::Layer { root } | PlacedBody::Media { root, .. } => Some(crate::frame::frame(root, (t - c.start) as f64 / 1e6, c.dur as f64 / 1e6, &env)),
                _ => None,
            })
            .collect()
    }

    fn plan_frames(tpl: &Template, inst: &Instance, frames_now: &[Layer]) -> Vec<Item> {
        let videos = video_slots(inst);
        let stills: HashMap<usize, String> = inst.slot_media.iter().enumerate().filter_map(|(i, m)| m.as_ref().filter(|m| !m.video).map(|m| (i, m.path.clone()))).collect();
        let framing = HashMap::new();
        let mut p = Planner { items: Vec::new(), stills: &stills, videos: &videos, frames: &framing, placeholder: tpl.placeholder.iter().filter_map(|c| c.rgba()).collect(), stage: (tpl.stage.w, tpl.stage.h) };
        for f in frames_now {
            p.walk(f, &IDENTITY, 1.0, 0.0, 1.0, &[]);
        }
        p.items
    }

    fn moments(inst: &Instance, r: &mut Rng) -> Vec<Us> {
        let mut out = Vec::new();
        for c in &inst.clips {
            for dt in [0, 110_000, c.dur / 4, c.dur / 2, c.dur - 110_000, c.dur - 1, (c.dur as f32 * r.unit()) as Us] {
                if dt >= 0 && dt < c.dur {
                    out.push(c.start + dt);
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    fn frame_box(it: &Item) -> Option<(&'static str, Mat, [f32; 2], &[Cut])> {
        match it {
            Item::Bake { px, m, cuts, .. } => Some(("烤好的位图", *m, [px.0 as f32, px.1 as f32], cuts)),
            Item::Text { t, m, cuts, .. } => Some(("字", mul(m, &[1.0, 0.0, 0.0, 1.0, t.area[0], t.area[1]]), [t.area[2].max(1.0), t.area[3].max(1.0)], cuts)),
            Item::Video { rect, m, cuts, .. } => Some(("视频", mul(m, &[1.0, 0.0, 0.0, 1.0, rect[0], rect[1]]), [rect[2], rect[3]], cuts)),
            _ => None,
        }
    }

    fn area_scale(a: &Mat) -> f32 {
        (a[0] * a[3] - a[1] * a[2]).abs()
    }

    fn compositor_puts(l: &gfx::Layer, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = l.rotation.to_radians().sin_cos();
        let fy = if l.flip_v { -1.0 } else { 1.0 };
        let (gx, gy) = ((x - l.size[0] / 2.0) * l.scale[0], (y - l.size[1] / 2.0) * l.scale[1] * fy);
        (l.center[0] + c * gx - s * gy, l.center[1] + s * gx + c * gy)
    }

    fn compositor_takes(l: &gfx::Layer, px: f32, py: f32) -> (f32, f32) {
        let (s, c) = l.rotation.to_radians().sin_cos();
        let fy = if l.flip_v { -1.0 } else { 1.0 };
        let (dx, dy) = (px - l.center[0], py - l.center[1]);
        let (gx, gy) = (c * dx + s * dy, -s * dx + c * dy);
        (gx / l.scale[0].max(1e-9) + l.size[0] / 2.0, gy / (l.scale[1].max(1e-9) * fy) + l.size[1] / 2.0)
    }

    fn axes_not_square(a: &Mat) -> bool {
        let cos = (a[0] * a[2] + a[1] * a[3]) / (a[0].hypot(a[1]) * a[2].hypot(a[3])).max(1e-9);
        cos.abs() > 0.02
    }

    fn painted_under_skew(l: &Layer, m: &Mat, op: f32) -> usize {
        let o = op * l.opacity;
        if o <= 0.002 {
            return 0;
        }
        let mm = mul(m, &l.m);
        let own = !l.fills.is_empty() || !matches!(l.content, Content::None);
        (own && area_scale(&mm) > 1e-6 && axes_not_square(&mm)) as usize + l.kids.iter().map(|k| painted_under_skew(k, &mm, o)).sum::<usize>()
    }

    #[test]
    fn every_planned_layer_lands_exactly_where_the_frame_tree_put_it_even_under_skew() {
        let (mut checked, mut skewed, mut bakes) = (0usize, 0usize, 0usize);
        for (n, case) in every_case().into_iter().enumerate() {
            let mut r = Rng::new(n as u64 + 1);
            for t in moments(&case.inst, &mut r) {
                let frames_now = frames_live_at(&case.tpl, &case.inst, t);
                skewed += frames_now.iter().map(|f| painted_under_skew(f, &IDENTITY, 1.0)).sum::<usize>();
                for it in plan_frames(&case.tpl, &case.inst, &frames_now) {
                    let Some((kind, a, size, _)) = frame_box(&it) else { continue };
                    if area_scale(&a) < 1e-6 {
                        continue;
                    }
                    let l = place(gfx::Source::Solid([0.0; 4]), size, &a);
                    for (x, y) in [(0.0, 0.0), (size[0], 0.0), (0.0, size[1]), (size[0], size[1])] {
                        let (want, got) = (apply(&a, x, y), compositor_puts(&l, x, y));
                        let off = (want.0 - got.0).hypot(want.1 - got.1);
                        assert!(off <= 0.5, "{} 第 {t} 微秒：{kind}（{size:?}）的角 ({x}, {y}) 该在 {want:?}，合成器摆在 {got:?}，差 {off} 像素；矩阵 {a:?}（带斜切的要先烤进位图，合成器摆不出斜切）", case.label);
                    }
                    checked += 1;
                    bakes += matches!(it, Item::Bake { .. }) as usize;
                }
            }
        }
        assert!(checked > 20000 && bakes > 10000 && skewed > 300, "生成器偏了：看了 {checked} 样东西（位图 {bakes}），其中带斜切画出来的层 {skewed} 个");
    }

    fn solid_box(w: f32, h: f32, m: Mat) -> Layer {
        Layer {
            m,
            w,
            h,
            opacity: 1.0,
            blend: None,
            filters: Vec::new(),
            clip: None,
            mask: Vec::new(),
            clip_children: false,
            shadows: Vec::new(),
            fills: vec![FillR { paint: PaintR::Solid([255, 0, 0, 255]), rect: [0.0, 0.0, w, h], tile: false }],
            radius: [[0.0; 2]; 4],
            border: None,
            outline: None,
            content: Content::None,
            kids: Vec::new(),
        }
    }

    fn plan_one(l: &Layer, parent: &Mat, videos: &HashSet<usize>) -> Vec<Item> {
        let (stills, framing) = (HashMap::new(), HashMap::new());
        let mut p = Planner { items: Vec::new(), stills: &stills, videos, frames: &framing, placeholder: Vec::new(), stage: (1080.0, 1920.0) };
        p.walk(l, parent, 1.0, 0.0, 1.0, &[]);
        p.items
    }

    fn nine_around(x: f32, y: f32, d: f32) -> [(f32, f32); 9] {
        [(x, y), (x + d, y), (x - d, y), (x, y + d), (x, y - d), (x + d, y + d), (x - d, y - d), (x + d, y - d), (x - d, y + d)]
    }

    #[test]
    fn a_solid_box_under_any_affine_matrix_is_baked_and_placed_to_cover_exactly_its_parallelogram() {
        let rad = |deg: f32| deg.to_radians();
        let skew_x = |deg: f32| -> Mat { [1.0, 0.0, rad(deg).tan(), 1.0, 0.0, 0.0] };
        let rot = |deg: f32| -> Mat { [rad(deg).cos(), rad(deg).sin(), -rad(deg).sin(), rad(deg).cos(), 0.0, 0.0] };
        let scale = |x: f32, y: f32| -> Mat { [x, 0.0, 0.0, y, 0.0, 0.0] };
        let shift = |x: f32, y: f32| -> Mat { [1.0, 0.0, 0.0, 1.0, x, y] };
        let (mut skewed, mut plain, mut inside_points, mut outside_points) = (0, 0, 0usize, 0usize);
        for seed in 0..=260u64 {
            let mut r = Rng::new(seed ^ 0xB014);
            let (w, h) = if seed == 0 { (216.0, 384.0) } else { (r.between(12.0, 260.0), r.between(12.0, 260.0)) };
            let m: Mat = match if seed == 0 { 0 } else { 1 + r.below(5) } {
                0 => mul(&shift(410.0, 20.0), &mul(&shift(w / 2.0, h / 2.0), &mul(&skew_x(-13.0), &shift(-w / 2.0, -h / 2.0)))),
                1 => mul(&shift(r.between(-300.0, 900.0), r.between(-300.0, 1500.0)), &skew_x(r.between(-40.0, 40.0))),
                2 => mul(&shift(r.between(0.0, 900.0), r.between(0.0, 1500.0)), &mul(&rot(r.between(0.0, 360.0)), &mul(&skew_x(r.between(-35.0, 35.0)), &scale(r.between(0.4, 2.0), r.between(0.4, 2.0))))),
                3 => mul(&shift(r.between(0.0, 900.0), r.between(0.0, 1500.0)), &mul(&scale(r.between(0.4, 2.0), r.between(0.4, 2.0)), &rot(r.between(0.0, 360.0)))),
                4 => mul(&shift(r.between(0.0, 900.0), r.between(0.0, 1500.0)), &mul(&rot(r.between(0.0, 360.0)), &scale(r.between(0.4, 2.0) * if r.unit() < 0.5 { -1.0 } else { 1.0 }, r.between(0.4, 2.0) * if r.unit() < 0.5 { -1.0 } else { 1.0 }))),
                _ => mul(&shift(r.between(0.0, 900.0), r.between(0.0, 1500.0)), &scale(r.between(0.4, 2.0), r.between(0.4, 2.0))),
            };
            let parent = if r.unit() < 0.5 { IDENTITY } else { mul(&shift(r.between(-50.0, 50.0), r.between(-50.0, 50.0)), &scale(r.between(0.6, 1.4), r.between(0.6, 1.4))) };
            let whole = mul(&parent, &m);
            if axes_not_square(&whole) {
                skewed += 1;
            } else {
                plain += 1;
            }
            let items = plan_one(&solid_box(w, h, m), &parent, &HashSet::new());
            let [Item::Bake { doc, px, m: pm, crop, cuts, .. }] = items.as_slice() else { panic!("seed {seed}：一个纯色方块该烤成正好一张位图，矩阵 {whole:?}") };
            assert!(crop.is_none() && cuts.is_empty(), "seed {seed}：没有裁形的方块不该带裁剪");
            let pixmap = raster(&doc.replacen("__W__", &px.0.to_string(), 1).replacen("__H__", &px.1.to_string(), 1)).unwrap_or_else(|| panic!("seed {seed}：位图画不出来"));
            let l = place(gfx::Source::Solid([0.0; 4]), [px.0 as f32, px.1 as f32], pm);
            let alpha_at = |sx: f32, sy: f32| -> u8 {
                let (bx, by) = compositor_takes(&l, sx, sy);
                if bx < 0.0 || by < 0.0 || bx >= pixmap.width() as f32 || by >= pixmap.height() as f32 {
                    return 0;
                }
                pixmap.data()[((by as u32 * pixmap.width() + bx as u32) * 4 + 3) as usize]
            };
            let inv = invert(&whole).unwrap();
            let in_box = |sx: f32, sy: f32| {
                let (x, y) = apply(&inv, sx, sy);
                x >= 0.0 && x <= w && y >= 0.0 && y <= h
            };
            let corners = [apply(&whole, 0.0, 0.0), apply(&whole, w, 0.0), apply(&whole, 0.0, h), apply(&whole, w, h)];
            let (x0, x1) = corners.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            let (y0, y1) = corners.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
            for gy in 0..=24 {
                for gx in 0..=24 {
                    let (sx, sy) = (x0 - 8.0 + (x1 - x0 + 16.0) * gx as f32 / 24.0, y0 - 8.0 + (y1 - y0 + 16.0) * gy as f32 / 24.0);
                    let around = nine_around(sx, sy, 2.5).map(|(x, y)| in_box(x, y));
                    if around.iter().any(|v| *v != around[0]) {
                        continue;
                    }
                    let a = alpha_at(sx, sy);
                    if around[0] {
                        inside_points += 1;
                        assert!(a >= 200, "seed {seed}：舞台上 ({sx}, {sy}) 在方块 {w}×{h} 按矩阵 {whole:?} 变成的平行四边形里面，画出来却是空的（不透明度 {a}）；位图 {px:?} 摆法 {pm:?}");
                    } else {
                        outside_points += 1;
                        assert!(a <= 30, "seed {seed}：舞台上 ({sx}, {sy}) 在方块 {w}×{h} 按矩阵 {whole:?} 变成的平行四边形外面，却画上了（不透明度 {a}）；位图 {px:?} 摆法 {pm:?}");
                    }
                }
            }
        }
        assert!(skewed > 80 && plain > 60 && inside_points > 20000 && outside_points > 20000, "生成器偏了：带斜切 {skewed} 个、不带 {plain} 个，里面的点 {inside_points}、外面的点 {outside_points}");
    }

    fn inside_shape(shape: &Shape2, x: f32, y: f32) -> bool {
        match shape {
            Shape2::Rect { rect: [rx, ry, rw, rh], r } => {
                let r = r.min(rw / 2.0).min(rh / 2.0).max(0.0);
                let (qx, qy) = ((x - rx - rw / 2.0).abs() - (rw / 2.0 - r), (y - ry - rh / 2.0).abs() - (rh / 2.0 - r));
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r <= 0.0
            }
            Shape2::Circle { c, r } => (x - c[0]).hypot(y - c[1]) <= *r,
            Shape2::Polygon(p) => {
                let mut inside = false;
                for i in 0..p.len() {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                        inside = !inside;
                    }
                }
                inside
            }
            Shape2::Path(d) => panic!("裁形是路径 {d}：合成器只会按外框裁，画出来跟照片不一样"),
        }
    }

    fn inside_all(clips: &[(Mat, Shape2)], sx: f32, sy: f32) -> bool {
        clips.iter().all(|(m, shape)| {
            let Some(inv) = invert(m) else { return false };
            let (x, y) = apply(&inv, sx, sy);
            inside_shape(shape, x, y)
        })
    }

    fn compositor_shows(l: &gfx::Layer, x: f32, y: f32) -> bool {
        let [w, h] = l.size;
        if x < l.crop[0] * w || x > w - l.crop[2] * w || y < l.crop[1] * h || y > h - l.crop[3] * h {
            return false;
        }
        let Some(mk) = &l.mask else { return true };
        let short = w.min(h);
        let (s, c) = mk.rotation.to_radians().sin_cos();
        let d = ((x - w / 2.0 - mk.x * w) / short, (y - h / 2.0 - mk.y * h) / short);
        let p = (c * d.0 + s * d.1, -s * d.0 + c * d.1);
        let (hw, hh) = (mk.w * w / short / 2.0, mk.h * h / short / 2.0);
        match mk.shape {
            gfx::MaskShape::Linear => p.1 >= 0.0,
            gfx::MaskShape::Mirror => p.1.abs() <= mk.h / 2.0,
            gfx::MaskShape::Ellipse => (p.0 / hw.max(1e-6)).powi(2) + (p.1 / hh.max(1e-6)).powi(2) <= 1.0,
            gfx::MaskShape::Rect => {
                let r = mk.radius.min(hw).min(hh).max(0.0);
                let (qx, qy) = (p.0.abs() - (hw - r), p.1.abs() - (hh - r));
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r <= 0.0
            }
            other => panic!("模板的裁剪用不到 {other:?} 蒙版"),
        }
    }

    fn wrong_points(l: &gfx::Layer, to_stage: &Mat, clips: &[(Mat, Shape2)], stage: (f32, f32), own_crop: [f32; 4]) -> (usize, Vec<String>) {
        let [w, h] = l.size;
        let d = 2.5 / area_scale(to_stage).sqrt().max(1e-3);
        let (mut sure, mut wrong) = (0, Vec::new());
        for gy in 0..=16 {
            for gx in 0..=16 {
                let (x, y) = (w * gx as f32 / 16.0, h * gy as f32 / 16.0);
                if x < own_crop[0] * w + d || x > w - own_crop[2] * w - d || y < own_crop[1] * h + d || y > h - own_crop[3] * h - d {
                    continue;
                }
                let on_stage = apply(to_stage, x, y);
                if on_stage.0 < 3.0 || on_stage.1 < 3.0 || on_stage.0 > stage.0 - 3.0 || on_stage.1 > stage.1 - 3.0 {
                    continue;
                }
                let want = nine_around(x, y, d).map(|(x, y)| {
                    let (sx, sy) = apply(to_stage, x, y);
                    inside_all(clips, sx, sy)
                });
                if want.iter().any(|v| *v != want[0]) {
                    continue;
                }
                sure += 1;
                if nine_around(x, y, d).iter().all(|(x, y)| compositor_shows(l, *x, *y) != want[0]) {
                    wrong.push(format!("框里 ({x:.0}, {y:.0})（舞台 {on_stage:?}）该{}", if want[0] { "露出来，却被裁掉了" } else { "裁掉，却露出来了" }));
                }
            }
        }
        (sure, wrong)
    }

    struct VideoBox {
        slot: usize,
        to_stage: Mat,
        size: [f32; 2],
        clips: Vec<(Mat, Shape2)>,
    }

    fn video_boxes_in_tree(l: &Layer, m: &Mat, op: f32, clips: &[(Mat, Shape2)], videos: &HashSet<usize>, out: &mut Vec<VideoBox>) {
        let o = op * l.opacity;
        if o <= 0.002 {
            return;
        }
        let mm = mul(m, &l.m);
        let mut mine = clips.to_vec();
        if let Some(c) = &l.clip {
            mine.push((mm, c.clone()));
        }
        if let Content::Media { slot, rect, .. } = &l.content {
            if videos.contains(slot) {
                out.push(VideoBox { slot: *slot, to_stage: mul(&mm, &[1.0, 0.0, 0.0, 1.0, rect[0], rect[1]]), size: [rect[2], rect[3]], clips: mine.clone() });
            }
        }
        if l.clip_children {
            let r = l.radius.iter().map(|r| r[0].min(r[1])).fold(f32::MAX, f32::min).max(0.0);
            mine.push((mm, Shape2::Rect { rect: [0.0, 0.0, l.w, l.h], r }));
        }
        for k in &l.kids {
            video_boxes_in_tree(k, &mm, o, &mine, videos, out);
        }
    }

    fn shape_name(s: &Shape2) -> &'static str {
        match s {
            Shape2::Rect { r, .. } if *r > 0.0 => "圆角方块",
            Shape2::Rect { .. } => "方块",
            Shape2::Circle { .. } => "圆",
            Shape2::Polygon(p) if p.len() == 4 => "四边形",
            Shape2::Polygon(_) => "多边形",
            Shape2::Path(_) => "路径",
        }
    }

    #[test]
    fn a_video_in_a_slot_shows_exactly_what_the_clip_shapes_in_the_frame_tree_allow_like_a_photo_does() {
        let (mut videos_seen, mut slanted_frames, mut rounded, mut sure_points) = (0usize, 0usize, 0usize, 0usize);
        for (n, case) in builtin_cases(true).into_iter().chain(make_cases(true)).enumerate() {
            let mut r = Rng::new(n as u64 + 77);
            let videos = video_slots(&case.inst);
            let stage = (case.tpl.stage.w, case.tpl.stage.h);
            for t in moments(&case.inst, &mut r) {
                let frames_now = frames_live_at(&case.tpl, &case.inst, t);
                let mut want = Vec::new();
                for f in &frames_now {
                    video_boxes_in_tree(f, &IDENTITY, 1.0, &[], &videos, &mut want);
                }
                let items = plan_frames(&case.tpl, &case.inst, &frames_now);
                let got: Vec<&Item> = items.iter().filter(|i| matches!(i, Item::Video { .. })).collect();
                assert_eq!(got.len(), want.len(), "{} 第 {t} 微秒：图层树里有 {} 个视频空位，要画的东西里却是 {} 个", case.label, want.len(), got.len());
                for (it, truth) in got.iter().zip(&want) {
                    let Item::Video { slot, rect, m, cuts, .. } = it else { unreachable!() };
                    let to_stage = mul(m, &[1.0, 0.0, 0.0, 1.0, rect[0], rect[1]]);
                    assert_eq!((*slot, [rect[2], rect[3]]), (truth.slot, truth.size), "{} 第 {t} 微秒：视频空位对不上", case.label);
                    for k in 0..6 {
                        assert!((to_stage[k] - truth.to_stage[k]).abs() <= 1e-3 * truth.to_stage[k].abs().max(1.0), "{} 第 {t} 微秒：第 {slot} 格视频的位置跟图层树不一样 {to_stage:?} / {:?}", case.label, truth.to_stage);
                    }
                    if area_scale(&to_stage) < 1e-6 {
                        continue;
                    }
                    let mut l = place(gfx::Source::Solid([0.0; 4]), truth.size, &to_stage);
                    apply_cuts(&mut l, cuts, &to_stage, truth.size[0], truth.size[1]);
                    let (sure, wrong) = wrong_points(&l, &to_stage, &truth.clips, stage, [0.0; 4]);
                    let shapes: Vec<&str> = truth.clips.iter().map(|c| shape_name(&c.1)).collect();
                    assert!(wrong.is_empty(), "{} 第 {t} 微秒：第 {slot} 格视频（框 {:?}，上面的裁形 {shapes:?}）露出来的范围跟裁形不一样（照片是按裁形裁的）：{} 个点不对，头几个：{:?}\n合成器的裁边 {:?} 蒙版 {:?}", case.label, truth.size, wrong.len(), &wrong[..wrong.len().min(4)], l.crop, l.mask);
                    videos_seen += 1;
                    sure_points += sure;
                    slanted_frames += shapes.contains(&"四边形") as usize;
                    rounded += shapes.contains(&"圆角方块") as usize;
                }
            }
        }
        assert!(videos_seen > 1500 && slanted_frames >= 20 && rounded > 200 && sure_points > 200_000, "生成器偏了：看了 {videos_seen} 个视频框，其中斜边框 {slanted_frames} 个、圆角框 {rounded} 个，{sure_points} 个点");
    }

    #[test]
    fn every_clip_handed_down_to_a_bitmap_or_text_is_reproduced_by_compositor_crop_and_mask() {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut sure_points = 0usize;
        for (n, case) in every_case().into_iter().enumerate() {
            let mut r = Rng::new(n as u64 + 33);
            let stage = (case.tpl.stage.w, case.tpl.stage.h);
            for t in moments(&case.inst, &mut r) {
                let frames_now = frames_live_at(&case.tpl, &case.inst, t);
                for it in plan_frames(&case.tpl, &case.inst, &frames_now) {
                    let Some((kind, a, size, cuts)) = frame_box(&it) else { continue };
                    if cuts.is_empty() || area_scale(&a) < 1e-6 || kind == "视频" {
                        continue;
                    }
                    let mut l = place(gfx::Source::Solid([0.0; 4]), size, &a);
                    if let Item::Bake { crop, .. } = &it {
                        l.crop = crop.unwrap_or_default();
                    }
                    let own_crop = l.crop;
                    apply_cuts(&mut l, cuts, &a, size[0], size[1]);
                    let clips: Vec<(Mat, Shape2)> = cuts.iter().map(|c| (c.m, c.shape.clone())).collect();
                    let (sure, wrong) = wrong_points(&l, &a, &clips, stage, own_crop);
                    let shapes: Vec<&str> = clips.iter().map(|c| shape_name(&c.1)).collect();
                    assert!(wrong.is_empty(), "{} 第 {t} 微秒：{kind}（框 {size:?}，上面传下来的裁形 {shapes:?}）露出来的范围跟裁形不一样：{} 个点不对，头几个：{:?}\n合成器的裁边 {:?} 蒙版 {:?}", case.label, wrong.len(), &wrong[..wrong.len().min(4)], l.crop, l.mask);
                    sure_points += sure;
                    for s in shapes {
                        *seen.entry(format!("{kind}·{s}")).or_default() += 1;
                    }
                }
            }
        }
        let n = |k: &str| seen.get(k).copied().unwrap_or(0);
        assert!(n("烤好的位图·方块") > 1000 && n("烤好的位图·圆角方块") > 300 && n("字·方块") > 1000 && n("字·四边形") >= 50 && n("烤好的位图·四边形") >= 10 && sure_points > 1_000_000, "生成器偏了：{seen:?}，{sure_points} 个点");
    }

    fn video_box_with_clip(w: f32, h: f32, clip: Shape2) -> Layer {
        Layer { fills: Vec::new(), content: Content::Media { slot: 0, fit: crate::model::Fit::Cover, rect: [0.0, 0.0, w, h], radius: [[0.0; 2]; 4] }, clip: Some(clip), ..solid_box(w, h, IDENTITY) }
    }

    #[test]
    fn a_video_under_any_parallelogram_or_single_slanted_edge_clip_shows_exactly_that_polygon() {
        let videos = HashSet::from([0usize]);
        let (mut bands, mut halves, mut insets, mut sure_points) = (0, 0, 0usize, 0usize);
        for seed in 0..=3000u64 {
            let mut r = Rng::new(seed ^ 0xB015);
            let (fw, fh) = if seed < 2 { (1080.0, 1340.0) } else { (r.between(60.0, 1400.0), r.between(60.0, 1400.0)) };
            let inset = seed >= 2 && r.unit() < 0.6;
            let (w, h) = if inset { (fw * r.between(0.5, 1.0), fh * r.between(0.5, 1.0)) } else { (fw, fh) };
            let (ox, oy) = (r.between(0.0, 1.0) * (fw - w), r.between(0.0, 1.0) * (fh - h));
            let (sx, sy) = (r.between(3.0, w * 0.45), r.between(3.0, h * 0.45));
            let mut q: Vec<[f32; 2]> = match if seed < 2 { 100 + seed } else { r.below(12) } {
                100 => vec![[0.0, h * 0.09], [w, 0.0], [w, h * 0.91], [0.0, h]],
                101 => vec![[0.0, 0.0], [w, h * 0.09], [w, h], [0.0, h * 0.91]],
                0 => vec![[sx, 0.0], [w, 0.0], [w - sx, h], [0.0, h]],
                1 => vec![[0.0, 0.0], [w - sx, 0.0], [w, h], [sx, h]],
                2 => vec![[0.0, sy], [w, 0.0], [w, h - sy], [0.0, h]],
                3 => vec![[0.0, 0.0], [w, sy], [w, h], [0.0, h - sy]],
                4 => vec![[sx, 0.0], [w, 0.0], [w, h], [0.0, h]],
                5 => vec![[0.0, 0.0], [w, 0.0], [w, h], [sx, h]],
                6 => vec![[0.0, 0.0], [w - sx, 0.0], [w, h], [0.0, h]],
                7 => vec![[0.0, 0.0], [w, 0.0], [w - sx, h], [0.0, h]],
                8 => vec![[0.0, sy], [w, 0.0], [w, h], [0.0, h]],
                9 => vec![[0.0, 0.0], [w, sy], [w, h], [0.0, h]],
                10 => vec![[0.0, 0.0], [w, 0.0], [w, h - sy], [0.0, h]],
                _ => vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h - sy]],
            };
            for p in &mut q {
                *p = [p[0] + ox, p[1] + oy];
            }
            if r.unit() < 0.5 {
                q.reverse();
            }
            let turn = r.below(4) as usize;
            q.rotate_left(turn);
            insets += inset as usize;
            let k = if seed < 2 { 1.0 } else { r.between(0.3, 2.5) };
            let parent: Mat = [k, 0.0, 0.0, k, r.between(-200.0, 600.0), r.between(-200.0, 900.0)];
            let items = plan_one(&video_box_with_clip(fw, fh, Shape2::Polygon(q.clone())), &parent, &videos);
            let [Item::Video { rect, m, cuts, .. }] = items.as_slice() else { panic!("seed {seed}：一个带裁形的视频框该出正好一样要画的东西") };
            let to_stage = mul(m, &[1.0, 0.0, 0.0, 1.0, rect[0], rect[1]]);
            let mut l = place(gfx::Source::Solid([0.0; 4]), [rect[2], rect[3]], &to_stage);
            apply_cuts(&mut l, cuts, &to_stage, rect[2], rect[3]);
            let (sure, wrong) = wrong_points(&l, &to_stage, &[(parent, Shape2::Polygon(q.clone()))], (f32::MAX, f32::MAX), [0.0; 4]);
            assert!(wrong.is_empty(), "seed {seed}：{fw}×{fh} 的视频框按多边形 {q:?} 裁（放大 {k}），露出来的范围不是这个多边形：{} 个点不对，头几个：{:?}\n合成器的裁边 {:?} 蒙版 {:?}", wrong.len(), &wrong[..wrong.len().min(4)], l.crop, l.mask);
            match l.mask.map(|m| m.shape) {
                Some(gfx::MaskShape::Mirror) => bands += 1,
                Some(gfx::MaskShape::Linear) => halves += 1,
                other => panic!("seed {seed}：斜边多边形 {q:?} 该变成带子或半边蒙版，现在是 {other:?}"),
            }
            sure_points += sure;
        }
        assert!(bands > 700 && halves > 1400 && insets > 1200 && sure_points > 500_000, "生成器偏了：带子 {bands}、半边 {halves}、比框小的多边形 {insets} 个、{sure_points} 个点");
    }
}
