
use crate::model::{Anim, ClipShape, Color, Key, Len, Props};

pub fn bezier(c: [f32; 4], x: f32) -> f32 {
    let [x1, y1, x2, y2] = c;
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    if (x1, y1, x2, y2) == (0.0, 0.0, 1.0, 1.0) {
        return x;
    }
    let f = |t: f32, a: f32, b: f32| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if f(mid, x1, x2) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    f((lo + hi) / 2.0, y1, y2)
}

pub fn progress(a: &Anim, t: f64, clip_len: f64) -> Option<f64> {
    let delay = a.delay.of(clip_len);
    let dur = a.dur.of(clip_len).max(1e-6);
    let count = if a.forever { f64::INFINITY } else { a.count };
    let local = t - delay;
    if local < 0.0 {
        if !a.hold_before {
            return None;
        }
        return Some(direct(a, 0.0, 0));
    }
    let total = dur * count;
    if local >= total {
        if !a.hold_after {
            return None;
        }
        let n = count.ceil().max(1.0) as u64 - 1;
        let frac = if count.fract() == 0.0 { 1.0 } else { count.fract() };
        return Some(direct(a, frac, n));
    }
    let n = (local / dur).floor();
    Some(direct(a, local / dur - n, n as u64))
}

fn direct(a: &Anim, p: f64, n: u64) -> f64 {
    let back = a.reverse ^ (a.alternate && n % 2 == 1);
    if back {
        1.0 - p
    } else {
        p
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub opacity: Option<f32>,
    pub translate: Option<[Len; 2]>,
    pub scale: Option<[f32; 2]>,
    pub rotate: Option<f32>,
    pub flip: Option<f32>,
    pub blur: Option<f32>,
    pub brightness: Option<f32>,
    pub clip: Option<ClipShape>,
    pub draw: Option<f32>,
    pub offset: Option<f32>,
    pub fill_pos: Option<[Len; 2]>,
    pub fill_color: Option<Color>,
    pub color: Option<Color>,
}

#[derive(Clone, Debug)]
pub struct Base {
    pub opacity: f32,
    pub translate: [Len; 2],
    pub scale: [f32; 2],
    pub rotate: f32,
    pub clip: Option<ClipShape>,
    pub fill_pos: [Len; 2],
    pub fill_color: Option<Color>,
}

pub fn sample(anims: &[Anim], base: &Base, t: f64, clip_len: f64) -> Live {
    let mut out = Live::default();
    for a in anims {
        let Some(p) = progress(a, t, clip_len) else { continue };
        let p = p as f32;
        macro_rules! prop {
            ($f:ident, $base:expr, $lerp:expr) => {
                if let Some(v) = track(&a.keys, p, a.ease, |k| k.props.$f.clone(), $base, $lerp) {
                    out.$f = Some(v);
                }
            };
        }
        prop!(opacity, Some(base.opacity), |a: &f32, b: &f32, k| a + (b - a) * k);
        prop!(translate, Some(base.translate), |a: &[Len; 2], b: &[Len; 2], k| [a[0].lerp(&b[0], k), a[1].lerp(&b[1], k)]);
        prop!(scale, Some(base.scale), |a: &[f32; 2], b: &[f32; 2], k| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
        prop!(rotate, Some(base.rotate), |a: &f32, b: &f32, k| a + (b - a) * k);
        prop!(flip, Some(0.0), |a: &f32, b: &f32, k| a + (b - a) * k);
        prop!(blur, Some(0.0), |a: &f32, b: &f32, k| a + (b - a) * k);
        prop!(brightness, Some(1.0), |a: &f32, b: &f32, k| a + (b - a) * k);
        prop!(draw, Some(1.0), |a: &f32, b: &f32, k| a + (b - a) * k);
        prop!(offset, Some(0.0), |a: &f32, b: &f32, k| a + (b - a) * k);
        prop!(fill_pos, Some(base.fill_pos), |a: &[Len; 2], b: &[Len; 2], k| [a[0].lerp(&b[0], k), a[1].lerp(&b[1], k)]);
        prop!(clip, base.clip.clone().or_else(|| full_clip(&a.keys)), lerp_clip);
        prop!(fill_color, base.fill_color.clone(), lerp_color);
        prop!(color, None, lerp_color);
    }
    out
}

fn full_clip(keys: &[Key]) -> Option<ClipShape> {
    keys.iter().find_map(|k| k.props.clip.as_ref()).map(|c| match c {
        ClipShape::Inset { .. } => ClipShape::Inset { sides: Default::default(), round: Len::default() },
        ClipShape::Circle { at, .. } => ClipShape::Circle { r: Len::pct(150.0), at: *at },
        other => other.clone(),
    })
}

pub fn lerp_clip(a: &ClipShape, b: &ClipShape, k: f32) -> ClipShape {
    match (a, b) {
        (ClipShape::Inset { sides: s1, round: r1 }, ClipShape::Inset { sides: s2, round: r2 }) => ClipShape::Inset {
            sides: [s1[0].lerp(&s2[0], k), s1[1].lerp(&s2[1], k), s1[2].lerp(&s2[2], k), s1[3].lerp(&s2[3], k)],
            round: r1.lerp(r2, k),
        },
        (ClipShape::Circle { r: r1, at: a1 }, ClipShape::Circle { r: r2, at: a2 }) => {
            ClipShape::Circle { r: r1.lerp(r2, k), at: [a1[0].lerp(&a2[0], k), a1[1].lerp(&a2[1], k)] }
        }
        (ClipShape::Polygon { points: p1 }, ClipShape::Polygon { points: p2 }) if p1.len() == p2.len() => ClipShape::Polygon {
            points: p1.iter().zip(p2).map(|(a, b)| [a[0].lerp(&b[0], k), a[1].lerp(&b[1], k)]).collect(),
        },
        _ => {
            if k < 0.5 {
                a.clone()
            } else {
                b.clone()
            }
        }
    }
}

fn lerp_color(a: &Color, b: &Color, k: f32) -> Color {
    match (a.rgba(), b.rgba()) {
        (Some(x), Some(y)) => {
            let m = |i: usize| (x[i] as f32 + (y[i] as f32 - x[i] as f32) * k).round() as u8;
            Color::Rgba([m(0), m(1), m(2), m(3)])
        }
        _ => {
            if k < 0.5 {
                a.clone()
            } else {
                b.clone()
            }
        }
    }
}

fn track<T: Clone>(keys: &[Key], p: f32, ease: [f32; 4], get: impl Fn(&Key) -> Option<T>, base: Option<T>, lerp: impl Fn(&T, &T, f32) -> T) -> Option<T> {
    let mut pts: Vec<(f32, T)> = keys.iter().filter_map(|k| get(k).map(|v| (k.at, v))).collect();
    if pts.is_empty() {
        return None;
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    if pts[0].0 > 0.0 {
        let v = base.clone().unwrap_or_else(|| pts[0].1.clone());
        pts.insert(0, (0.0, v));
    }
    if pts[pts.len() - 1].0 < 1.0 {
        let v = base.unwrap_or_else(|| pts[pts.len() - 1].1.clone());
        pts.push((1.0, v));
    }
    let i = pts.iter().rposition(|(at, _)| *at <= p).unwrap_or(0);
    if i + 1 >= pts.len() {
        return Some(pts[i].1.clone());
    }
    let (a, b) = (&pts[i], &pts[i + 1]);
    let span = (b.0 - a.0).max(1e-6);
    Some(lerp(&a.1, &b.1, bezier(ease, (p - a.0) / span)))
}

pub fn from(name: &str, secs: f64, ease: [f32; 4], props: Props) -> Anim {
    Anim {
        name: name.into(),
        delay: Default::default(),
        dur: crate::model::At::secs(secs),
        ease,
        count: 1.0,
        forever: false,
        alternate: false,
        reverse: false,
        hold_before: true,
        hold_after: false,
        keys: vec![Key { at: 0.0, props }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ease, At};

    #[test]
    fn 贝塞尔两头和匀速() {
        assert_eq!(bezier(ease::EASE, 0.0), 0.0);
        assert_eq!(bezier(ease::EASE, 1.0), 1.0);
        assert!((bezier(ease::LINEAR, 0.3) - 0.3).abs() < 1e-6);
        assert!(bezier([0.16, 0.84, 0.3, 1.0], 0.5) > 0.85);
    }

    #[test]
    fn 从下往上浮出() {
        let mut a = from("up", 0.55, ease::LINEAR, Props { opacity: Some(0.0), translate: Some([Len::default(), Len::px(70.0)]), ..Default::default() });
        a.delay = At::secs(0.2);
        let base = Base { opacity: 1.0, translate: Default::default(), scale: [1.0, 1.0], rotate: 0.0, clip: None, fill_pos: Default::default(), fill_color: None };
        let before = sample(std::slice::from_ref(&a), &base, 0.0, 3.0);
        assert_eq!(before.opacity, Some(0.0));
        let mid = sample(std::slice::from_ref(&a), &base, 0.2 + 0.275, 3.0);
        assert!((mid.opacity.unwrap() - 0.5).abs() < 1e-3);
        assert!((mid.translate.unwrap()[1].px - 35.0).abs() < 1e-2);
        assert_eq!(sample(&[a], &base, 2.0, 3.0), Live::default());
    }

    #[test]
    fn 结束前退场和循环来回() {
        let bye = Anim {
            name: "bye".into(),
            delay: At { secs: -0.18, len: 1.0 },
            dur: At::secs(0.18),
            ease: ease::LINEAR,
            count: 1.0,
            forever: false,
            alternate: false,
            reverse: false,
            hold_before: false,
            hold_after: true,
            keys: vec![Key { at: 1.0, props: Props { opacity: Some(0.0), ..Default::default() } }],
        };
        let base = Base { opacity: 1.0, translate: Default::default(), scale: [1.0, 1.0], rotate: 0.0, clip: None, fill_pos: Default::default(), fill_color: None };
        assert_eq!(sample(std::slice::from_ref(&bye), &base, 1.0, 2.0).opacity, None);
        assert!((sample(std::slice::from_ref(&bye), &base, 1.91, 2.0).opacity.unwrap() - 0.5).abs() < 1e-3);
        assert_eq!(sample(&[bye], &base, 2.5, 2.0).opacity, Some(0.0));
        let sway = Anim { name: "sway".into(), delay: At::default(), dur: At::secs(1.0), ease: ease::LINEAR, count: 1.0, forever: true, alternate: true, reverse: false, hold_before: false, hold_after: false, keys: vec![Key { at: 0.0, props: Props { rotate: Some(-5.0), ..Default::default() } }, Key { at: 1.0, props: Props { rotate: Some(5.0), ..Default::default() } }] };
        assert!((sample(std::slice::from_ref(&sway), &base, 0.25, 9.0).rotate.unwrap() + 2.5).abs() < 1e-3);
        assert!((sample(&[sway], &base, 1.25, 9.0).rotate.unwrap() - 2.5).abs() < 1e-3);
    }
}
