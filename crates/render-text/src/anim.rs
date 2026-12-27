
use crate::layout::Layout;
use crate::raster::GlyphState;
use tiny_skia::Transform;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    In,
    Out,
    Loop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xf {
    pub dx: f32,
    pub dy: f32,
    pub sx: f32,
    pub sy: f32,
    pub rotate: f32,
    pub opacity: f32,
}

impl Default for Xf {
    fn default() -> Self {
        Xf { dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0, rotate: 0.0, opacity: 1.0 }
    }
}

impl Xf {
    pub fn then(self, o: Xf) -> Xf {
        Xf {
            dx: self.dx + o.dx,
            dy: self.dy + o.dy,
            sx: self.sx * o.sx,
            sy: self.sy * o.sy,
            rotate: self.rotate + o.rotate,
            opacity: self.opacity * o.opacity,
        }
    }
    pub fn matrix(&self, px: f32, py: f32) -> Transform {
        Transform::from_translate(px + self.dx, py + self.dy)
            .pre_rotate(self.rotate)
            .pre_scale(self.sx, self.sy)
            .pre_translate(-px, -py)
    }
    fn lerp(a: Xf, b: Xf, k: f32) -> Xf {
        let m = |x: f32, y: f32| x + (y - x) * k;
        Xf {
            dx: m(a.dx, b.dx),
            dy: m(a.dy, b.dy),
            sx: m(a.sx, b.sx),
            sy: m(a.sy, b.sy),
            rotate: m(a.rotate, b.rotate),
            opacity: m(a.opacity, b.opacity),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Whole,
    Line,
    Char,
}

pub fn parse(name: &str) -> (&str, Unit) {
    match name {
        "typewriter" => ("type", Unit::Char),
        _ => match name.rsplit_once(':') {
            Some((b, "char")) => (b, Unit::Char),
            Some((b, "line")) => (b, Unit::Line),
            _ => (name, Unit::Whole),
        },
    }
}

pub const NAMES: &[(&str, &str)] = &[
    ("fade", "渐显"),
    ("rise", "升起来"),
    ("drop", "落下来"),
    ("pop", "弹出"),
    ("zoom", "放大"),
    ("blur", "由虚变实"),
    ("slide-left", "从左滑入"),
    ("slide-right", "从右滑入"),
    ("wipe", "逐渐写出"),
    ("type", "打字机"),
    ("stamp", "盖章"),
    ("spin-in", "转进来"),
    ("flip-in", "翻进来"),
    ("bounce-in", "弹跳"),
    ("float", "漂浮"),
    ("pulse", "一大一小"),
    ("wiggle", "左右晃"),
    ("shake", "抖动"),
    ("breathe", "一明一暗"),
    ("swing", "摇摆"),
    ("flicker", "灯管闪"),
    ("bounce", "跳动"),
    ("fade-out", "渐隐"),
    ("sink", "沉下去"),
    ("lift", "飘上去"),
    ("shrink", "缩小"),
    ("blur-out", "由实变虚"),
    ("wipe-out", "擦掉"),
    ("zoom-out", "退远"),
];

pub const NAMES_EN: &[(&str, &str)] = &[
    ("fade", "Fade In"),
    ("rise", "Rise"),
    ("drop", "Drop"),
    ("pop", "Pop"),
    ("zoom", "Zoom"),
    ("blur", "Blur In"),
    ("slide-left", "Slide Left"),
    ("slide-right", "Slide Right"),
    ("wipe", "Write On"),
    ("type", "Typewriter"),
    ("stamp", "Stamp"),
    ("spin-in", "Spin In"),
    ("flip-in", "Flip In"),
    ("bounce-in", "Bounce In"),
    ("float", "Float"),
    ("pulse", "Pulse"),
    ("wiggle", "Wiggle"),
    ("shake", "Shake"),
    ("breathe", "Breathe"),
    ("swing", "Swing"),
    ("flicker", "Flicker"),
    ("bounce", "Hop"),
    ("fade-out", "Fade Out"),
    ("sink", "Sink"),
    ("lift", "Lift"),
    ("shrink", "Shrink"),
    ("blur-out", "Blur Out"),
    ("wipe-out", "Wipe Off"),
    ("zoom-out", "Zoom Out"),
];

fn keys(name: &str) -> Option<Vec<(f32, Xf)>> {
    let id = Xf::default();
    let x = |dx: f32, dy: f32, s: f32, r: f32, o: f32| Xf { dx, dy, sx: s, sy: s, rotate: r, opacity: o };
    Some(match name {
        "fade" | "blur" => vec![(0.0, x(0.0, 0.0, 1.0, 0.0, 0.0)), (1.0, id)],
        "rise" => vec![(0.0, x(0.0, 0.2, 1.0, 0.0, 0.0)), (1.0, id)],
        "drop" => vec![(0.0, x(0.0, -0.2, 1.0, 0.0, 0.0)), (1.0, id)],
        "pop" => vec![(0.0, x(0.0, 0.0, 0.4, 0.0, 0.0)), (0.7, x(0.0, 0.0, 1.04, 0.0, 1.0)), (1.0, id)],
        "zoom" => vec![(0.0, x(0.0, 0.0, 0.8, 0.0, 0.0)), (1.0, id)],
        "slide-left" => vec![(0.0, x(-0.2, 0.0, 1.0, 0.0, 0.0)), (1.0, id)],
        "slide-right" => vec![(0.0, x(0.2, 0.0, 1.0, 0.0, 0.0)), (1.0, id)],
        "stamp" => vec![(0.0, x(0.0, 0.0, 0.6, -3.0, 0.0)), (0.6, x(0.0, 0.0, 1.04, 0.0, 1.0)), (1.0, id)],
        "spin-in" => vec![(0.0, x(0.0, 0.0, 0.6, -6.0, 0.0)), (1.0, id)],
        "flip-in" => vec![(0.0, Xf { sy: 0.0, opacity: 0.0, ..id }), (1.0, id)],
        "bounce-in" => vec![
            (0.0, x(0.0, -0.2, 1.0, 0.0, 0.0)),
            (0.55, x(0.0, 0.06, 1.0, 0.0, 1.0)),
            (0.75, x(0.0, -0.03, 1.0, 0.0, 1.0)),
            (1.0, id),
        ],
        "float" => vec![(0.0, id), (0.5, x(0.0, -0.12, 1.0, 0.0, 1.0)), (1.0, id)],
        "pulse" => vec![(0.0, id), (0.5, x(0.0, 0.0, 1.04, 0.0, 1.0)), (1.0, id)],
        "wiggle" => vec![(0.0, id), (0.25, x(0.0, 0.0, 1.0, -2.0, 1.0)), (0.75, x(0.0, 0.0, 1.0, 2.0, 1.0)), (1.0, id)],
        "shake" => vec![
            (0.0, id),
            (0.2, x(-0.04, 0.0, 1.0, 0.0, 1.0)),
            (0.4, x(0.04, 0.0, 1.0, 0.0, 1.0)),
            (0.6, x(-0.03, 0.0, 1.0, 0.0, 1.0)),
            (0.8, x(0.03, 0.0, 1.0, 0.0, 1.0)),
            (1.0, id),
        ],
        "breathe" => vec![(0.0, id), (0.5, Xf { opacity: 0.55, ..id }), (1.0, id)],
        "swing" => vec![(0.0, id), (0.5, x(0.0, 0.0, 1.0, 2.0, 1.0)), (1.0, id)],
        "flicker" => vec![
            (0.0, id),
            (0.08, Xf { opacity: 0.4, ..id }),
            (0.1, id),
            (0.52, Xf { opacity: 0.7, ..id }),
            (0.54, id),
            (1.0, id),
        ],
        "bounce" => vec![(0.0, id), (0.3, x(0.0, -0.25, 1.0, 0.0, 1.0)), (0.6, id), (1.0, id)],
        "fade-out" | "blur-out" => vec![(0.0, id), (1.0, Xf { opacity: 0.0, ..id })],
        "sink" => vec![(0.0, id), (1.0, x(0.0, 0.2, 1.0, 0.0, 0.0))],
        "lift" => vec![(0.0, id), (1.0, x(0.0, -0.2, 1.0, 0.0, 0.0))],
        "shrink" => vec![(0.0, id), (1.0, x(0.0, 0.0, 0.4, 0.0, 0.0))],
        "zoom-out" => vec![(0.0, id), (1.0, x(0.0, 0.0, 0.8, 0.0, 0.0))],
        _ => return None,
    })
}

pub(crate) fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let f = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if f(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    f(y1, y2, (lo + hi) / 2.0)
}

fn ease(phase: Phase, k: f32) -> f32 {
    match phase {
        Phase::In => bezier(0.2, 0.8, 0.2, 1.0, k),
        Phase::Out => bezier(0.6, 0.0, 0.8, 0.2, k),
        Phase::Loop => bezier(0.42, 0.0, 0.58, 1.0, k),
    }
}

fn at(keys: &[(f32, Xf)], phase: Phase, p: f32, size: f32) -> Xf {
    let p = p.clamp(0.0, 1.0);
    let i = keys.iter().rposition(|k| k.0 <= p).unwrap_or(0).min(keys.len().saturating_sub(2));
    let (a, b) = (keys[i], keys[(i + 1).min(keys.len() - 1)]);
    let k = if b.0 > a.0 { ease(phase, (p - a.0) / (b.0 - a.0)) } else { 1.0 };
    let mut x = Xf::lerp(a.1, b.1, k);
    x.dx *= size;
    x.dy *= size;
    x
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimFrame {
    pub block: Xf,
    pub glyphs: Option<Vec<GlyphState>>,
}

pub fn sample(lay: &Layout, anims: &[(Phase, &str, f32)]) -> AnimFrame {
    let size = lay.size;
    let mut block = Xf::default();
    let mut per: Option<Vec<Xf>> = None;
    for &(phase, name, p) in anims {
        let (base, unit) = parse(name);
        let wipe = matches!(base, "wipe" | "wipe-out" | "type");
        let ks = keys(base);
        if ks.is_none() && !wipe {
            continue;
        }
        if unit == Unit::Whole && !wipe {
            block = block.then(at(ks.as_deref().unwrap_or(&[]), phase, p, size));
            continue;
        }
        let per = per.get_or_insert_with(|| vec![Xf::default(); lay.glyphs.len()]);
        if wipe {
            let total = if lay.vertical { lay.height } else { lay.width }.max(1.0);
            let pos = |i: usize| {
                let g = &lay.glyphs[i];
                if lay.vertical {
                    (g.center.1 - g.size / 2.0, g.advance)
                } else {
                    (g.x, g.advance.max(1.0))
                }
            };
            let n = lay.glyphs.len().max(1) as f32;
            for (i, x) in per.iter_mut().enumerate() {
                let o = match base {
                    "type" => {
                        if p > 0.0 && p * n >= i as f32 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    _ => {
                        let (s, w) = pos(i);
                        let line_off = if lay.vertical { 0.0 } else { lay.lines.get(lay.glyphs[i].line).map(|l| l.x).unwrap_or(0.0) };
                        let r = ((ease(phase, p) * total - (s - line_off)) / w).clamp(0.0, 1.0);
                        if base == "wipe-out" {
                            1.0 - r
                        } else {
                            r
                        }
                    }
                };
                x.opacity *= o;
            }
            continue;
        }
        let ks = ks.unwrap_or_default();
        let groups: Vec<usize> =
            lay.glyphs.iter().enumerate().map(|(i, g)| if unit == Unit::Line { g.line } else { i }).collect();
        let n = groups.iter().copied().max().map(|m| m + 1).unwrap_or(1);
        for (i, x) in per.iter_mut().enumerate() {
            let u = groups[i] as f32;
            let local = match phase {
                Phase::In | Phase::Out => {
                    let d = if n > 1 { 0.5 } else { 1.0 };
                    let start = if n > 1 { (1.0 - d) * u / (n - 1) as f32 } else { 0.0 };
                    ((p - start) / d).clamp(0.0, 1.0)
                }
                Phase::Loop => (p + 1.0 - (u * 0.1).fract()).fract(),
            };
            *x = x.then(at(&ks, phase, local, size));
        }
    }
    let by_line = anims.iter().any(|a| parse(a.1).1 == Unit::Line);
    let glyphs = per.map(|per| {
        per.iter()
            .enumerate()
            .map(|(i, x)| {
                let g = &lay.glyphs[i];
                let pivot = match lay.lines.get(g.line) {
                    Some(l) if by_line => (l.x + l.w / 2.0, l.y + l.h / 2.0),
                    _ => g.center,
                };
                GlyphState { transform: x.matrix(pivot.0, pivot.1), opacity: x.opacity, ..GlyphState::default() }
            })
            .collect()
    });
    AnimFrame { block, glyphs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse_and_have_keys() {
        assert!(NAMES.iter().zip(NAMES_EN).all(|(a, b)| a.0 == b.0) && NAMES.len() == NAMES_EN.len(), "NAMES_EN 要跟 NAMES 一一对应");
        assert_eq!(parse("rise:char"), ("rise", Unit::Char));
        assert_eq!(parse("typewriter"), ("type", Unit::Char));
        assert_eq!(parse("fade"), ("fade", Unit::Whole));
        for (n, _) in NAMES {
            assert!(keys(n).is_some() || matches!(*n, "wipe" | "wipe-out" | "type"), "{n}");
        }
    }

    #[test]
    fn easing_ends() {
        assert!((bezier(0.2, 0.8, 0.2, 1.0, 0.0)).abs() < 1e-3);
        assert!((bezier(0.2, 0.8, 0.2, 1.0, 1.0) - 1.0).abs() < 1e-3);
        assert!(bezier(0.2, 0.8, 0.2, 1.0, 0.5) > 0.8);
    }
}
