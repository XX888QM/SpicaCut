
pub mod anim;
mod breaks;
pub mod caption;
pub mod core_style;
pub mod fonts;
pub mod layout;
pub mod presets;
mod raster;
pub mod style;

pub use anim::{AnimFrame, Phase, Unit, Xf};
pub use caption::{Caption, CaptionStyle, Cue, Karaoke, Place, Word};
pub use fonts::{FontFamily, FontLib};
pub use layout::{Fit, Glyph, Layout, Line};
pub use raster::{GlyphState, Mark};
pub use style::{Align, BoxStyle, Paint, Rgba, Shadow, Stroke, TextStyle};
pub use tiny_skia::{Pixmap, Rect, Transform};

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};
use swash::scale::ScaleContext;

#[derive(Clone, Debug)]
pub struct Drawn {
    pub image: Arc<Pixmap>,
    pub anchor: (f32, f32),
    pub size: (f32, f32),
    pub block: Xf,
    pub scale: f32,
    pub key: u64,
}

pub struct Prepared {
    pub key: u64,
    pub layout: Arc<Layout>,
    pub style: TextStyle,
    sprites: raster::Sprites,
    under: OnceLock<Pixmap>,
}

pub struct TextEngine {
    pub fonts: FontLib,
    ctx: ScaleContext,
    layouts: HashMap<u64, Arc<Layout>>,
    prepared: HashMap<u64, Arc<Prepared>>,
    frames: HashMap<u64, Drawn>,
}

const MAX_CACHE: usize = 512;

pub(crate) fn hash_of(x: &impl std::fmt::Debug) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{x:?}").hash(&mut h);
    h.finish()
}

fn put<V>(map: &mut HashMap<u64, V>, k: u64, v: V) {
    if map.len() >= MAX_CACHE {
        map.clear();
    }
    map.insert(k, v);
}

impl TextEngine {
    pub fn new(fonts: FontLib) -> Self {
        TextEngine {
            fonts,
            ctx: ScaleContext::new(),
            layouts: HashMap::new(),
            prepared: HashMap::new(),
            frames: HashMap::new(),
        }
    }

    pub fn clear_cache(&mut self) {
        self.layouts.clear();
        self.prepared.clear();
        self.frames.clear();
    }

    pub fn layout(&mut self, text: &str, style: &TextStyle, fit: Fit) -> Arc<Layout> {
        let k = hash_of(&(text, style, fit.max.map(f32::to_bits), fit.balance));
        if let Some(l) = self.layouts.get(&k) {
            return l.clone();
        }
        let l = Arc::new(layout::layout(&mut self.fonts, text, style, fit));
        put(&mut self.layouts, k, l.clone());
        l
    }

    pub fn prepare(&mut self, text: &str, style: &TextStyle, fit: Fit, highlight: Option<Rgba>) -> Arc<Prepared> {
        let k = hash_of(&(text, style, fit.max.map(f32::to_bits), fit.balance, highlight));
        if let Some(p) = self.prepared.get(&k) {
            return p.clone();
        }
        let layout = self.layout(text, style, fit);
        let sprites = raster::build(&mut self.fonts, &mut self.ctx, &layout, style, highlight);
        let p = Arc::new(Prepared { key: k, layout, style: style.clone(), sprites, under: OnceLock::new() });
        put(&mut self.prepared, k, p.clone());
        p
    }

    pub fn draw(&mut self, p: &Prepared, states: Option<&[GlyphState]>, marks: &[Mark]) -> Drawn {
        let q = |v: f32| (v * 256.0).round() as i32;
        let st: Option<Vec<[i32; 10]>> = states.map(|s| {
            s.iter()
                .map(|g| {
                    let t = g.transform;
                    [q(t.sx), q(t.kx), q(t.ky), q(t.sy), q(t.tx), q(t.ty), q(g.opacity), g.highlight.to_bits() as i32, q(g.tint), q(g.blur)]
                })
                .collect()
        });
        let k = hash_of(&(p.key, &st, marks));
        if let Some(d) = self.frames.get(&k) {
            return d.clone();
        }
        let margin = if states.is_some() { (p.style.size * 0.4).ceil() as i32 } else { 0 };
        let hl_only = states.filter(|s| {
            marks.is_empty()
                && (p.sprites.layers.len() > 1 || p.style.background.is_some())
                && s.iter().any(|g| g.highlight > 0.0)
                && s.iter().all(|g| g.transform.is_identity() && g.opacity == 1.0 && g.tint == 0.0 && g.blur == 0.0)
        });
        let under = hl_only.map(|_| &p.under);
        let (pix, (ox, oy)) =
            raster::compose(&p.sprites, &p.layout, &p.style, states, marks, margin, under);
        let (w, h) = (p.layout.width, p.layout.height);
        let d = Drawn {
            image: Arc::new(pix),
            anchor: (ox as f32 + w / 2.0, oy as f32 + h / 2.0),
            size: (w, h),
            block: Xf::default(),
            scale: 1.0,
            key: k,
        };
        put(&mut self.frames, k, d.clone());
        d
    }

    pub fn draw_text(&mut self, text: &str, style: &TextStyle, fit: Fit, anims: &[(Phase, &str, f32)]) -> Drawn {
        let p = self.prepare(text, style, fit, None);
        let a = anim::sample(&p.layout, anims);
        let mut d = self.draw(&p, a.glyphs.as_deref(), &[]);
        d.block = a.block;
        d
    }
}
