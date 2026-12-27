
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use yunxin_core as core;
use yunxin_core::query::TransitionSide;
use yunxin_render_fx::filters::{Cube, CUBE_SIZE};
use yunxin_render_fx::layer::{Clip, LayerState};
use yunxin_render_fx::{anims, effects, filters, transitions, EffectParams, FxRenderer};
use yunxin_render_text::{FontLib, TextEngine, Xf};

use crate::core_adapter::{background, color, layer_scaled};
use crate::lut::{parse_cube, CubeData};
use crate::{err, BlendMode, Compositor, FrameBuilder, Gpu, Image, Layer, Lut, Result, Source};

pub trait Sources {
    fn frame(&mut self, gpu: &Gpu, layer: &core::Layer) -> Option<Arc<Image>>;
    fn image(&mut self, gpu: &Gpu, path: &str) -> Option<Arc<Image>>;
    fn text_file(&mut self, path: &str) -> Option<String>;
    fn handles_anim(&self, _layer: &core::Layer, _anim: &str) -> bool {
        false
    }
    fn matte(&mut self, gpu: &Gpu, layer: &core::Layer) -> Option<Arc<Image>> {
        let (file, at) = layer.matte.as_ref()?;
        if file.ends_with(".png") {
            return self.image(gpu, file);
        }
        let l = core::Layer { clip: core::Id(format!("{}#matte", layer.clip.0)), source: core::Source::Video { path: file.clone(), duration: None }, source_time: *at, ..Default::default() };
        self.frame(gpu, &l)
    }
    fn face_points(&mut self, path: &str) -> Option<String> {
        self.text_file(path)
    }
    fn font_file(&mut self, _path: &str) -> Option<Vec<u8>> {
        None
    }
}

pub struct ProjectRenderer {
    gpu: Gpu,
    comp: Compositor,
    fx: FxRenderer,
    text: TextEngine,
    luts: HashMap<String, Option<Arc<Lut>>>,
    texts: HashMap<core::Id, (u64, Arc<Image>)>,
    cutter: Option<crate::matte::Cutter>,
    reshaper: Option<crate::reshape::Reshaper>,
    face: Option<crate::face::FacePass>,
    compare: Option<Compare>,
    missing: Vec<(core::Id, &'static str, &'static str)>,
    warnings: Vec<String>,
    motion: Option<crate::motion_blur::MotionPass>,
    rate: Option<core::Fps>,
    motion_cap: Option<u32>,
    draft_fonts: HashSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Compare {
    All,
    Clip(core::Id),
}

fn ungraded(l: &mut core::Layer, c: &Compare) {
    if matches!(c, Compare::All) || matches!(c, Compare::Clip(id) if *id == l.clip) {
        l.visual.adjust = Default::default();
        l.visual.hsl = Default::default();
        l.visual.curves = Default::default();
        l.visual.wheels = Default::default();
        l.visual.filter = None;
        l.visual.lut = None;
        l.visual.legacy_filter.clear();
        l.visual.effects.retain(|e| e.name != "beauty");
    }
    l.children.iter_mut().for_each(|x| ungraded(x, c));
}

type TextPlace = ((f32, f32), Xf, (f32, f32));

struct Prep<'p> {
    l: &'p core::Layer,
    img: Option<Arc<Image>>,
    solid: Option<[f32; 4]>,
    text: Option<TextPlace>,
    lut: Option<Arc<Lut>>,
    look: Option<&'static effects::Effect>,
    effect: Option<(&'static effects::Effect, EffectParams)>,
    children: Vec<Prep<'p>>,
    handled: Vec<&'p str>,
    faced: bool,
    moves: Vec<(core::Layer, Option<TextPlace>)>,
}

#[derive(Clone, Copy)]
struct Ctx {
    out: [f32; 2],
    k: f32,
}

impl ProjectRenderer {
    pub fn new(gpu: &Gpu, fonts: FontLib) -> Self {
        ProjectRenderer {
            gpu: gpu.clone(),
            comp: Compositor::new(gpu),
            fx: FxRenderer::new(&gpu.device, wgpu::TextureFormat::Rgba16Float),
            text: TextEngine::new(fonts),
            luts: HashMap::new(),
            texts: HashMap::new(),
            cutter: None,
            reshaper: None,
            face: None,
            compare: None,
            missing: Vec::new(),
            warnings: Vec::new(),
            motion: None,
            rate: None,
            motion_cap: None,
            draft_fonts: HashSet::new(),
        }
    }

    pub fn set_frame_rate(&mut self, rate: Option<core::Fps>) {
        self.rate = rate;
    }

    pub fn set_motion_cap(&mut self, cap: Option<u32>) {
        self.motion_cap = cap;
    }

    pub fn reset_draft_fonts(&mut self, fonts: impl FnOnce() -> FontLib) {
        if !self.draft_fonts.is_empty() {
            self.text = TextEngine::new(fonts());
            self.draft_fonts.clear();
            self.texts.clear();
        }
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn lost(&self) -> Vec<(core::Id, &'static str)> {
        let mut v: Vec<(core::Id, &'static str)> = Vec::new();
        for (id, kind, _) in &self.missing {
            if !v.iter().any(|(i, k)| i == id && k == kind) {
                v.push((id.clone(), kind));
            }
        }
        v
    }

    pub fn set_compare(&mut self, compare: Option<Compare>) {
        self.compare = compare;
    }

    pub fn compositor(&mut self) -> &mut Compositor {
        &mut self.comp
    }

    fn load_draft_fonts(&mut self, p: &core::Project, src: &mut dyn Sources) -> Vec<String> {
        let mut lost = Vec::new();
        for f in &p.fonts {
            if self.draft_fonts.contains(&f.file) {
                continue;
            }
            match src.font_file(&f.file).map(|raw| self.text.fonts.load_bytes(&f.file, raw)) {
                Some(Ok(_)) => {
                    self.draft_fonts.insert(f.file.clone());
                    self.text.clear_cache();
                    self.texts.clear();
                }
                Some(Err(e)) => lost.push(format!("字体「{}」的文件读不懂（{e}），先用默认字体画", f.family)),
                None => lost.push(format!("字体「{}」的文件找不到了（{}），先用默认字体画", f.family, f.file)),
            }
        }
        lost
    }

    pub fn render_at(&mut self, p: &core::Project, t: core::Us, out: (u32, u32), src: &mut dyn Sources) -> Result<()> {
        let (sw, sh) = (p.stage.width as f32, p.stage.height as f32);
        if sw <= 0.0 || sh <= 0.0 {
            return err("舞台大小不对");
        }
        let k = out.0 as f32 / sw;
        if ((out.1 as f32 / sh) - k).abs() > k * 0.01 {
            return err(format!("输出 {}×{} 跟舞台 {}×{} 比例不一样", out.0, out.1, p.stage.width, p.stage.height));
        }
        let cx = Ctx { out: [out.0 as f32, out.1 as f32], k };
        self.missing.clear();
        let fonts_lost = self.load_draft_fonts(p, src);
        let mut layers = core::layers_at(p, t);
        if let Some(c) = &self.compare {
            layers.iter_mut().for_each(|l| ungraded(l, c));
        }
        let mut preps: Vec<Prep> = layers.iter().map(|l| self.prep(l, p, k, src)).collect();
        let times = crate::motion_blur::times(t, self.rate.unwrap_or(p.stage.fps), p.stage.motion_blur.as_ref(), self.motion_cap);
        if !times.is_empty() {
            let subs: Vec<Vec<core::Layer>> = times.iter().map(|&tk| core::layers_at(p, tk)).collect();
            let stage = (p.stage.width, p.stage.height);
            for pr in preps.iter_mut().filter(|x| x.effect.is_none()) {
                pr.moves = subs
                    .iter()
                    .map(|ls| {
                        let sl = ls.iter().find(|x| x.clip == pr.l.clip).cloned().unwrap_or_else(|| pr.l.clone());
                        let animated = !sl.anims.is_empty() || !pr.l.anims.is_empty();
                        let text = pr.text.map(|(anchor, block, size)| (anchor, if animated { self.text.draw_layer(&sl, stage, k).map_or(block, |d| d.block) } else { block }, size));
                        (sl, text)
                    })
                    .collect();
            }
            let gpu = self.gpu.clone();
            self.motion.get_or_insert_with(|| crate::motion_blur::MotionPass::new(&gpu));
        }
        let name = |id: &core::Id| core::query::find_clip(p, id).map_or_else(|| id.0.clone(), |(_, c)| core::query::display_name(c));
        self.warnings = self.missing.iter().map(|(id, _, what)| format!("『{}』的{what}", name(id))).collect();
        self.warnings.extend(fonts_lost);
        self.warnings.dedup();

        let main = p.tracks.iter().find(|x| x.main).map(|x| x.id.clone());
        let main = preps.iter().find(|x| Some(&x.l.track) == main.as_ref() && x.img.is_some()).or_else(|| preps.iter().find(|x| x.img.is_some()));
        let bg_img = match &p.stage.background {
            core::Background::Blur { .. } => main.and_then(|x| x.img.clone()),
            core::Background::Image { path } => src.image(&self.gpu, path),
            _ => None,
        };
        let bg = background(&p.stage.background, cx.out, bg_img.as_deref(), main.map(|x| x.l), main.and_then(|x| x.lut.as_deref()).map(|x| (x, 1.0)));
        let seed = (t / 1000).rem_euclid(1 << 20) as u32;

        let ProjectRenderer { comp, fx, motion, gpu, .. } = self;
        let mb = motion.as_ref().map(|m| (m, &*gpu));
        let mut b = comp.begin(out.0, out.1, &bg, seed)?;
        let mut used = HashSet::new();
        for (i, pr) in preps.iter().enumerate() {
            if used.contains(&i) {
                continue;
            }
            match &pr.l.transition {
                Some(ts) if ts.side == TransitionSide::Outgoing => {
                    let j = preps.iter().position(|x| x.l.clip == ts.other && x.l.transition.as_ref().is_some_and(|s| s.side == TransitionSide::Incoming));
                    if let Some(j) = j {
                        used.insert(j);
                    }
                    transition(&mut b, fx, cx, &ts.kind, ts.progress as f32, Some(pr), j.map(|j| &preps[j]), mb);
                }
                Some(ts) => transition(&mut b, fx, cx, &ts.kind, ts.progress as f32, None, Some(pr), mb),
                None => draw(&mut b, fx, cx, pr, None, mb),
            }
        }
        b.finish();
        Ok(())
    }

    pub fn quads_at(&mut self, p: &core::Project, t: core::Us, src: &mut dyn Sources) -> Vec<(core::Id, [[f32; 2]; 4])> {
        let cx = Ctx { out: [p.stage.width as f32, p.stage.height as f32], k: 1.0 };
        let layers = core::layers_at(p, t);
        let mut out = Vec::new();
        for l in &layers {
            let pr = self.prep(l, p, 1.0, src);
            let source = match (&pr.solid, &pr.img) {
                _ if pr.effect.is_some() => continue,
                (Some(c), _) => Source::Solid(*c),
                (_, Some(img)) => Source::Image(img),
                _ if !pr.children.is_empty() => Source::Solid([0.0; 4]),
                _ => continue,
            };
            let Some(lay) = build(&pr, source, cx) else { continue };
            if lay.opacity <= 0.0 {
                continue;
            }
            let (hx, hy) = (lay.size[0] / 2.0, lay.size[1] / 2.0);
            let c = lay.crop;
            let mut r = [-hx + c[0] * lay.size[0], -hy + c[1] * lay.size[1], hx - c[2] * lay.size[0], hy - c[3] * lay.size[1]];
            if let Some((_, _, (w, h))) = pr.text {
                let a = lay.anchor;
                r = [r[0].max(a[0] - w / 2.0), r[1].max(a[1] - h / 2.0), r[2].min(a[0] + w / 2.0), r[3].min(a[1] + h / 2.0)];
            }
            let (f, o) = lay.forward();
            let at = |x: f32, y: f32| [f[0] * x + f[1] * y + o[0], f[2] * x + f[3] * y + o[1]];
            out.push((l.clip.clone(), [at(r[0], r[1]), at(r[2], r[1]), at(r[2], r[3]), at(r[0], r[3])]));
        }
        out
    }

    fn prep<'p>(&mut self, l: &'p core::Layer, p: &core::Project, k: f32, src: &mut dyn Sources) -> Prep<'p> {
        let handled = l.anims.iter().filter(|a| src.handles_anim(l, &a.name)).map(|a| a.name.as_str()).collect();
        let mut pr = Prep { l, img: None, solid: None, text: None, lut: None, look: None, effect: None, children: Vec::new(), handled, faced: false, moves: Vec::new() };
        match &l.source {
            core::Source::Effect { name, params } => {
                let mut ps = EffectParams::from_map(params.iter());
                ps.intensity *= l.visual.opacity.clamp(0.0, 1.0) as f32;
                pr.effect = effects::find(name).map(|e| (e, ps));
                return pr;
            }
            core::Source::Solid { color: c } => pr.solid = Some(color(*c)),
            core::Source::Text(_) | core::Source::Cue(_) => {
                if let Some(d) = self.text.draw_layer(l, (p.stage.width, p.stage.height), k) {
                    if d.image.width() > 0 && d.image.height() > 0 {
                        let img = match self.texts.get(&l.clip) {
                            Some((key, img)) if *key == d.key => img.clone(),
                            _ => {
                                let img = Arc::new(Image::from_rgba8(&self.gpu, d.image.width(), d.image.height(), d.image.data(), true));
                                self.texts.insert(l.clip.clone(), (d.key, img.clone()));
                                img
                            }
                        };
                        pr.img = Some(img);
                        pr.text = Some((d.anchor, d.block, d.size));
                    }
                }
            }
            core::Source::Compound { .. } => pr.children = l.children.iter().map(|c| self.prep(c, p, k, src)).collect(),
            _ => {
                if let Some(img) = src.frame(&self.gpu, l).map(|img| self.cut(l, img, src)) {
                    let (img, faced) = self.reshape(l, img, src);
                    (pr.img, pr.faced) = (Some(img), faced);
                }
            }
        }
        pr.lut = self.bake(&l.visual, src);
        pr.look = l.visual.filter.as_ref().and_then(|f| filters::find_look(&f.name)).and_then(|lk| effects::find(lk.id));
        pr
    }

    fn cut(&mut self, l: &core::Layer, img: Arc<Image>, src: &mut dyn Sources) -> Arc<Image> {
        let Some(fx) = l.visual.effects.iter().find(|e| e.name == "cutout") else { return img };
        let matte = if fx.params.get("mode") == Some(&3.0) {
            img.clone()
        } else if l.matte.is_none() {
            return img;
        } else if let Some(matte) = src.matte(&self.gpu, l) {
            matte
        } else {
            self.missing.push((l.clip.clone(), "matte", "抠像数据找不到了，这次没抠"));
            return img;
        };
        let gpu = self.gpu.clone();
        self.cutter.get_or_insert_with(|| crate::matte::Cutter::new(&gpu)).cut(&gpu, &l.clip.0, &img, &matte, fx)
    }

    fn reshape(&mut self, l: &core::Layer, img: Arc<Image>, src: &mut dyn Sources) -> (Arc<Image>, bool) {
        let Some(path) = &l.face_points else { return (img, false) };
        let Some(look) = crate::face::Look::of(&l.visual.effects).filter(|x| x.any()) else { return (img, false) };
        let gpu = self.gpu.clone();
        let r = self.reshaper.get_or_insert_with(|| crate::reshape::Reshaper::new(&gpu));
        let Some(pts) = r.points(path, src) else {
            if look.slim > 0.0 || look.eyes > 0.0 || look.jaw > 0.0 || look.chin != 0.0 || look.nose > 0.0 {
                self.missing.push((l.clip.clone(), "face_points", "人脸数据找不到了，这次没做美型"));
            } else if look.needs_mesh() {
                self.missing.push((l.clip.clone(), "face_points", "人脸数据找不到了，这次没做美颜"));
            }
            return (img, false);
        };
        let m = match &l.source {
            core::Source::Freeze { at, .. } => *at,
            _ => l.source_time,
        };
        if pts.meshed(m) {
            let out = self.face.get_or_insert_with(|| crate::face::FacePass::new(&gpu)).apply(&gpu, &l.clip.0, img, &pts.at(m), &look);
            return (out, true);
        }
        (r.apply(&gpu, l, img, src), false)
    }

    fn bake(&mut self, v: &core::Visual, src: &mut dyn Sources) -> Option<Arc<Lut>> {
        let a = &v.adjust;
        let tone5 = [a.whites, a.blacks, a.brilliance, a.vibrance, a.fade];
        if v.filter.is_none() && v.lut.is_none() && v.hsl.is_plain() && v.curves.is_plain() && v.wheels.is_plain() && v.legacy_filter.is_empty() && tone5.iter().all(|x| *x == 0.0) {
            return None;
        }
        let key = format!("{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}", v.filter, v.lut, v.hsl, v.curves, v.wheels, v.legacy_filter, tone5);
        if let Some(x) = self.luts.get(&key) {
            return x.clone();
        }
        if self.luts.len() >= 64 {
            self.luts.clear();
        }
        let grade = v.filter.as_ref().and_then(|f| filters::grade_named(&f.name, f.intensity as f32));
        let base = v.lut.as_ref().and_then(|path| src.text_file(path)).and_then(|t| parse_cube(&t).ok());
        let data = match (base, grade) {
            (None, None) => None,
            (Some(c), None) => Some(c),
            (base, Some(g)) => {
                let cube = match base {
                    Some(c) => Cube { size: c.size, domain_min: c.domain_min, domain_max: c.domain_max, table: c.table }.then_grade(1.0, &g, CUBE_SIZE),
                    None => g.cube(CUBE_SIZE),
                };
                Some(CubeData { size: cube.size, domain_min: cube.domain_min, domain_max: cube.domain_max, table: cube.table })
            }
        };
        let data = match crate::grading::Grading::of(v) {
            None => data,
            Some(g) => {
                let mut table = g.table(CUBE_SIZE);
                if let Some(c) = data {
                    let after = Cube { size: c.size, domain_min: c.domain_min, domain_max: c.domain_max, table: c.table };
                    table.iter_mut().for_each(|x| *x = after.sample(*x));
                }
                Some(CubeData { size: CUBE_SIZE, domain_min: [0.0; 3], domain_max: [1.0; 3], table })
            }
        };
        let data = if v.legacy_filter.is_empty() {
            data
        } else {
            let before = data.map(|c| Cube { size: c.size, domain_min: c.domain_min, domain_max: c.domain_max, table: c.table });
            let n = crate::css_filter::SIZE;
            let at = |i: u32| i as f32 / (n - 1) as f32;
            let table = (0..n * n * n)
                .map(|i| {
                    let x = [at(i % n), at(i / n % n), at(i / (n * n))];
                    let x = before.as_ref().map_or(x, |c| c.sample(x));
                    crate::css_filter::apply(&v.legacy_filter, x.map(|v| v as f64)).map(|v| v as f32)
                })
                .collect();
            Some(CubeData { size: n, domain_min: [0.0; 3], domain_max: [1.0; 3], table })
        };
        let lut = data.map(|d| Arc::new(Lut::from_data(&self.gpu, &d)));
        self.luts.insert(key, lut.clone());
        lut
    }
}

fn fold(l: &mut Layer, s: &LayerState, c: [f32; 2], t: [f32; 2], min_side: f32) {
    let (sn, cs) = s.rotate.to_radians().sin_cos();
    let pa = [l.center[0] + l.anchor[0] - c[0], l.center[1] + l.anchor[1] - c[1]];
    let r = [cs * pa[0] - sn * pa[1], sn * pa[0] + cs * pa[1]];
    l.center = [c[0] + t[0] + s.scale * r[0] - l.anchor[0], c[1] + t[1] + s.scale * r[1] - l.anchor[1]];
    l.rotation += s.rotate;
    l.scale = [l.scale[0] * s.scale, l.scale[1] * s.scale];
    l.opacity *= s.opacity.clamp(0.0, 1.0);
    l.blur = l.blur.hypot(s.blur * min_side / 1080.0);
    l.rotate_y += s.rotate_y;
    if s.clip != Clip::None {
        l.clip = Some((s.clip, s.clip_k));
    }
    if (s.brightness - 1.0).abs() > 1e-4 {
        l.adjust.brightness = (1.0 + l.adjust.brightness) * s.brightness - 1.0;
    }
    if (s.saturate - 1.0).abs() > 1e-4 {
        l.adjust.saturation = (1.0 + l.adjust.saturation) * s.saturate - 1.0;
    }
}

fn build<'a>(pr: &'a Prep, source: Source<'a>, cx: Ctx) -> Option<Layer<'a>> {
    let l = pr.l;
    let mut out = layer_scaled(l, source, cx.out, cx.k, pr.lut.as_deref().map(|x| (x, 1.0)));
    if let (true, Some(b)) = (pr.faced, &mut out.beauty) {
        (b.smooth, b.whiten) = (0.0, 0.0);
    }
    if let (Some((anchor, block, _)), Source::Image(img)) = (pr.text, source) {
        let a = [anchor.0 - img.width as f32 / 2.0, anchor.1 - img.height as f32 / 2.0];
        out.anchor = a;
        out.center = [out.center[0] - a[0] + block.dx, out.center[1] - a[1] + block.dy];
        out.scale = [out.scale[0] * block.sx, out.scale[1] * block.sy];
        out.rotation += block.rotate;
        out.opacity *= block.opacity;
    }
    let named: Vec<(&str, f32)> = l.anims.iter().filter(|a| anims::find(&a.name).is_some() && !pr.handled.contains(&a.name.as_str())).map(|a| (a.name.as_str(), a.progress as f32)).collect();
    if !named.is_empty() {
        let s = anims::combined(named);
        if !s.visible {
            return None;
        }
        let (_, c) = out.forward();
        let t = [s.tx * out.size[0] * out.scale[0].abs(), s.ty * out.size[1] * out.scale[1].abs()];
        fold(&mut out, &s, c, t, cx.out[0].min(cx.out[1]));
    }
    Some(out)
}

type Motion<'m> = Option<(&'m crate::motion_blur::MotionPass, &'m Gpu)>;

fn draw(b: &mut FrameBuilder, fx: &FxRenderer, cx: Ctx, pr: &Prep, state: Option<&LayerState>, mb: Motion) {
    let size = b.size();
    if matches!(&pr.l.source, core::Source::Effect { name, .. } if name == "filter_layer") {
        if let Some(f) = &pr.l.visual.filter {
            let strength = (f.intensity * pr.l.visual.opacity).clamp(0.0, 1.0) as f32;
            if strength > 0.0 && (filters::find(&f.name).is_some() || filters::find_look(&f.name).is_some()) {
                b.apply(|enc, input, target| {
                    fx.filter_named(enc, &f.name, strength, pr.l.local as f32 / 1e6, input, target, size);
                });
            }
        }
        return;
    }
    if let Some((e, ps)) = &pr.effect {
        let t = pr.l.local as f32 / 1e6;
        b.apply(|enc, input, target| fx.effect(enc, e, t, ps, None, input, target, size));
        return;
    }
    let compound;
    let source = if let Some(c) = pr.solid {
        Source::Solid(c)
    } else if let Some(img) = &pr.img {
        Source::Image(img)
    } else if !pr.children.is_empty() {
        let layers = child_layers(&pr.children, cx);
        let (t, v) = b.isolated(2, &layers);
        compound = Image::wrap(t, v);
        Source::Image(&compound)
    } else {
        return;
    };
    let Some(mut l) = build(pr, source, cx) else { return };
    if let Some(s) = state {
        if !s.visible {
            return;
        }
        fold(&mut l, s, [cx.out[0] / 2.0, cx.out[1] / 2.0], [s.tx * cx.out[0], s.ty * cx.out[1]], cx.out[0].min(cx.out[1]));
    }
    match mb.map(|m| (m, blur_samples(pr, source, cx, state, &l))) {
        Some(((pass, gpu), samples)) if !samples.is_empty() => pass.draw(gpu, b, &samples, l.blend),
        _ => b.layer(&l),
    }
    if let (Some(e), Some(f)) = (pr.look, &pr.l.visual.filter) {
        let ps = EffectParams { intensity: (f.intensity as f32).clamp(0.0, 1.0), ..Default::default() };
        let t = pr.l.local as f32 / 1e6;
        b.apply(|enc, input, target| fx.effect(enc, e, t, &ps, None, input, target, size));
    }
}

fn blur_samples<'a>(pr: &Prep, source: Source<'a>, cx: Ctx, state: Option<&LayerState>, base: &Layer<'a>) -> Vec<Layer<'a>> {
    let out: Vec<Layer<'a>> = pr
        .moves
        .iter()
        .map(|(sl, text)| {
            let sp = Prep { l: sl, img: None, solid: None, text: *text, lut: pr.lut.clone(), look: None, effect: None, children: Vec::new(), handled: pr.handled.clone(), faced: pr.faced, moves: Vec::new() };
            match build(&sp, source, cx) {
                Some(mut x) => {
                    if let Some(s) = state {
                        fold(&mut x, s, [cx.out[0] / 2.0, cx.out[1] / 2.0], [s.tx * cx.out[0], s.ty * cx.out[1]], cx.out[0].min(cx.out[1]));
                    }
                    crate::motion_blur::at_sample(base, &x)
                }
                None => Layer { opacity: 0.0, ..base.clone() },
            }
        })
        .collect();
    if out.iter().any(|x| crate::motion_blur::moved(x, base)) {
        out
    } else {
        Vec::new()
    }
}

fn source_of<'a>(pr: &'a Prep) -> Option<Source<'a>> {
    pr.solid.map(Source::Solid).or_else(|| pr.img.as_deref().map(Source::Image))
}

fn child_layers<'a>(children: &'a [Prep<'a>], cx: Ctx) -> Vec<Layer<'a>> {
    let mut out = Vec::new();
    for c in children.iter().filter(|c| c.children.is_empty()) {
        let Some(s) = source_of(c) else { continue };
        let Some(mut lay) = build(c, s, cx) else { continue };
        if let Some(ts) = &c.l.transition {
            if let Some(tr) = transitions::find(&ts.kind).or_else(|| transitions::find("dissolve")) {
                let f = transitions::frame(tr, ts.progress as f32);
                let st = match ts.side {
                    TransitionSide::Outgoing => &f.a,
                    TransitionSide::Incoming => &f.b,
                };
                if !st.visible {
                    continue;
                }
                fold(&mut lay, st, [cx.out[0] / 2.0, cx.out[1] / 2.0], [st.tx * cx.out[0], st.ty * cx.out[1]], cx.out[0].min(cx.out[1]));
            }
        }
        out.push(lay);
    }
    out
}

fn plain(s: &LayerState) -> bool {
    !s.visible || ((s.saturate - 1.0).abs() < 1e-4 && s.rotate_y.abs() < 1e-4 && s.clip == Clip::None)
}

#[allow(clippy::too_many_arguments)]
fn transition(b: &mut FrameBuilder, fx: &FxRenderer, cx: Ctx, kind: &str, p: f32, a: Option<&Prep>, b_layer: Option<&Prep>, mb: Motion) {
    let Some(tr) = transitions::find(kind).or_else(|| transitions::find("dissolve")) else { return };
    let f = transitions::frame(tr, p);
    if f.sub == 0 && f.dip[3] <= 0.0 && plain(&f.a) && plain(&f.b) {
        if let Some(a) = a {
            draw(b, fx, cx, a, Some(&f.a), mb);
        }
        if let Some(bl) = b_layer {
            draw(b, fx, cx, bl, Some(&f.b), mb);
        }
        return;
    }
    let one = |b: &mut FrameBuilder, slot: usize, pr: Option<&Prep>| {
        let compound;
        let layers: Vec<Layer> = match pr {
            Some(x) if x.solid.is_none() && x.img.is_none() && !x.children.is_empty() => {
                let kids = child_layers(&x.children, cx);
                let (t, v) = b.isolated(2, &kids);
                compound = Image::wrap(t, v);
                build(x, Source::Image(&compound), cx).into_iter().collect()
            }
            Some(x) => source_of(x).and_then(|s| build(x, s, cx)).into_iter().collect(),
            None => Vec::new(),
        };
        b.isolated(slot, &layers)
    };
    let ta = one(b, 0, a);
    let tb = one(b, 1, b_layer);
    let sc = b.scratch(0);
    let size = b.size();
    fx.transition(b.encoder(), tr, p, 0, &ta.1, &tb.1, &sc.1, size);
    b.overlay(&sc.0, &sc.1, 1.0, BlendMode::Normal);
}

pub struct FileSources {
    pub dir: PathBuf,
    images: HashMap<String, Arc<Image>>,
    sizes: HashMap<String, (u32, u32)>,
}

impl FileSources {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        FileSources { dir: dir.into(), images: HashMap::new(), sizes: HashMap::new() }
    }

    fn still(&mut self, gpu: &Gpu, path: &str) -> Option<Arc<Image>> {
        if let Some(i) = self.images.get(path) {
            return Some(i.clone());
        }
        let full = self.dir.join(path);
        let (w, h, d) = if path.to_lowercase().ends_with(".png") { crate::harness::read_png(&full) } else { crate::harness::read_image_any(&full) }.ok()?;
        let img = Arc::new(Image::from_rgba8(gpu, w, h, &d, false));
        self.images.insert(path.to_string(), img.clone());
        Some(img)
    }
}

impl Sources for FileSources {
    fn frame(&mut self, gpu: &Gpu, layer: &core::Layer) -> Option<Arc<Image>> {
        match &layer.source {
            core::Source::Image { path } => self.still(gpu, path),
            core::Source::Sticker { name } => self.still(gpu, name),
            core::Source::Video { path, .. } | core::Source::Freeze { path, .. } => {
                let at = match &layer.source {
                    core::Source::Freeze { at, .. } => *at,
                    _ => layer.source_time,
                };
                let full = self.dir.join(path);
                let (w, h) = match self.sizes.get(path) {
                    Some(s) => *s,
                    None => {
                        let (w, h) = crate::harness::video_size(&full).ok()?;
                        self.sizes.insert(path.clone(), (w, h));
                        (w, h)
                    }
                };
                let data = crate::harness::video_frame_nv12_at(&full, at as f64 / 1e6, w, h).ok()?;
                Image::from_nv12(gpu, w, h, &data, crate::YuvMatrix::Bt709, false).ok().map(Arc::new)
            }
            _ => None,
        }
    }
    fn image(&mut self, gpu: &Gpu, path: &str) -> Option<Arc<Image>> {
        self.still(gpu, path)
    }
    fn text_file(&mut self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(path)).ok()
    }
    fn font_file(&mut self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(path)).ok()
    }
}
