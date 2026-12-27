
use std::sync::OnceLock;

use yunxin_core as core;

use crate::aces2::Aces2;
use crate::bspline::{self, Fit, Kind};

fn f(x: f64) -> f64 {
    x as f32 as f64
}
fn round5(x: f64) -> f64 {
    (x * 1e5).round() / 1e5
}


const REC709_100: [f64; 9] = [100.0, 0.64, 0.33, 0.3, 0.6, 0.15, 0.06, 0.3127, 0.329];
const AP0_TO_AP1: [f64; 9] = [
    1.45143931614567, -0.23651074689374, -0.214928569251925, -0.0765537733960205, 1.17622969983357, -0.0996759264375522, 0.00831614842569772, -0.00603244979102103, 0.997716301365323,
];
const AP1_TO_AP0: [f64; 9] = [
    0.695452241357452, 0.140678696470294, 0.163869062172254, 0.0447945633720376, 0.859671118456422, 0.0955343181715404, -0.00552588255811354, 0.00402521030597866, 1.00150067225213,
];
const LOG_SLOPE: f64 = 0.0570776255707763;
const LOG_OFFSET: f64 = 0.554794520547945;
const LIN_BREAK: f64 = 0.0078125;

fn aces() -> &'static Aces2 {
    static A: OnceLock<Aces2> = OnceLock::new();
    A.get_or_init(|| Aces2::new(REC709_100))
}

fn cct_consts() -> (f64, f64, f64) {
    let linear_slope = LOG_SLOPE / (LIN_BREAK * std::f64::consts::LN_2);
    let log_break = LIN_BREAK.log2() * LOG_SLOPE + LOG_OFFSET;
    (linear_slope, log_break, log_break - linear_slope * LIN_BREAK)
}
fn lin_to_cct(x: f64) -> f64 {
    let (slope, _, offset) = cct_consts();
    if x < LIN_BREAK {
        slope * x + offset
    } else {
        x.max(f32::MIN_POSITIVE as f64).log2() * LOG_SLOPE + LOG_OFFSET
    }
}
fn cct_to_lin(y: f64) -> f64 {
    let (slope, brk, offset) = cct_consts();
    if y < brk {
        (y - offset) / slope
    } else {
        2f64.powf((y - LOG_OFFSET) / LOG_SLOPE)
    }
}
fn mul3(m: &[f64; 9], v: [f64; 3]) -> [f64; 3] {
    [m[0] * v[0] + m[1] * v[1] + m[2] * v[2], m[3] * v[0] + m[4] * v[1] + m[5] * v[2], m[6] * v[0] + m[7] * v[1] + m[8] * v[2]]
}
fn max0(x: f64) -> f64 {
    if x > 0.0 {
        x
    } else {
        0.0
    }
}
fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if x > lo {
        if x < hi {
            x
        } else {
            hi
        }
    } else {
        lo
    }
}

pub fn to_working(rgb: [f64; 3]) -> [f64; 3] {
    let g = f(2.4);
    let lin = rgb.map(|v| clamp(max0(v).powf(g), 0.0, 1.0));
    let aces = aces().inv(lin);
    mul3(&AP0_TO_AP1, aces).map(|v| lin_to_cct(clamp(v, 0.0, 1024.0)))
}

pub fn from_working(cct: [f64; 3]) -> [f64; 3] {
    let lin = cct.map(|v| clamp(cct_to_lin(v), 0.0, 1024.0));
    let shown = aces().fwd(mul3(&AP1_TO_AP0, lin));
    let g = f(1.0 / 2.4);
    shown.map(|v| max0(clamp(v, 0.0, 1.0)).powf(g))
}


type Zone = Box<dyn Fn(f64) -> f64 + Send + Sync>;

fn mids_curve(value: f64, start: f64, width: f64) -> Option<Zone> {
    let mut adj = clamp(f(value), f(0.01), f(1.99));
    if adj == 1.0 {
        return None;
    }
    let halo = f(0.4);
    let (x0, x5) = (0.0, 1.0);
    let width = clamp(f(width), f(0.01), f(f(x5 - x0) * f(0.95)));
    let center = clamp(f(start), f(x0 + f(width * f(0.51))), f(x5 - f(width * f(0.51))));
    let x1 = f(center - f(width * 0.5));
    let x4 = f(x1 + width);
    let x2 = f(x1 + f(f(x4 - x1) * 0.25));
    let x3 = f(x1 + f(f(x4 - x1) * 0.75));
    let (y0, m0, m5) = (x0, 1.0, 1.0);
    adj = f(f(adj - 1.0) * f(1.0 - f(0.1)));
    let m2 = f(1.0 + adj);
    let m3 = f(1.0 - adj);
    let mut m1 = f(1.0 + f(adj * halo));
    let mut m4 = f(1.0 - f(adj * halo));
    if center <= f(f(x5 + x0) * 0.5) {
        let area = f((x1 - x0) * (m1 - m0) * 0.5 + (x2 - x1) * (m1 - m0 + (m2 - m1) * 0.5) + (center - x2) * (m2 - m0) * 0.5);
        m4 = f((-0.5 * (x5 - x4) * m5 + (x4 - x3) * (0.5 * m3 - m5) + (x3 - center) * (m3 - m5) * 0.5 + area) / (-0.5 * (x5 - x3)));
    } else {
        let area = f((x5 - x4) * (m4 - m5) * 0.5 + (x4 - x3) * (m4 - m5 + (m3 - m4) * 0.5) + (x3 - center) * (m3 - m5) * 0.5);
        m1 = f((-0.5 * (x1 - x0) * m0 + (x2 - x1) * (0.5 * m2 - m0) + (center - x2) * (m2 - m0) * 0.5 + area) / (-0.5 * (x2 - x0)));
    }
    let y1 = f(y0 + (m0 + m1) * (x1 - x0) * 0.5);
    let y2 = f(y1 + (m1 + m2) * (x2 - x1) * 0.5);
    let y3 = f(y2 + (m2 + m3) * (x3 - x2) * 0.5);
    let y4 = f(y3 + (m3 + m4) * (x4 - x3) * 0.5);
    let y5 = f(y4 + (m4 + m5) * (x5 - x4) * 0.5);
    let piece = move |t: f64, xa: f64, xb: f64, ya: f64, ma: f64, mb: f64| {
        let u = (t - xa) / (xb - xa);
        u * (xb - xa) * (u * 0.5 * (mb - ma) + ma) + ya
    };
    Some(Box::new(move |t| {
        if t < x0 {
            y0 + (t - x0) * m0
        } else if t > x5 {
            y5 + (t - x5) * m5
        } else if t > x4 {
            piece(t, x4, x5, y4, m4, m5)
        } else if t > x3 {
            piece(t, x3, x4, y3, m3, m4)
        } else if t > x2 {
            piece(t, x2, x3, y2, m2, m3)
        } else if t < x1 {
            piece(t, x0, x1, y0, m0, m1)
        } else {
            piece(t, x1, x2, y1, m1, m2)
        }
    }))
}

fn highlight_shadow_curve(value: f64, is_shadow: bool, start: f64, pivot: f64) -> Option<Zone> {
    let mut val = f(value);
    if !is_shadow {
        val = f(2.0 - val);
    }
    if val == 1.0 {
        return None;
    }
    let x0 = if is_shadow { pivot } else { start };
    let x2 = if is_shadow { start } else { pivot };
    let (y0, y2) = (x0, x2);
    let x1 = f(x0 + f(f(x2 - x0) * 0.5));
    let soft = if val < 1.0 { f(0.01).max(val) } else { f(0.01).max(f(2.0 - val)) };
    let m0 = if is_shadow { soft } else { 1.0 };
    let m2 = if is_shadow { 1.0 } else { soft };
    let y1 = f((0.5 / (x2 - x0)) * ((2.0 * y0 + m0 * (x1 - x0)) * (x2 - x1) + (2.0 * y2 - m2 * (x2 - x1)) * (x1 - x0)));
    if val < 1.0 {
        return Some(Box::new(move |t| {
            if t < x0 {
                (t - x0) * m0 + y0
            } else if t >= x2 {
                (t - x2) * m2 + y2
            } else if t < x1 {
                let tl = (t - x0) / (x1 - x0);
                y0 * (1.0 - tl * tl) + y1 * tl * tl + m0 * (1.0 - tl) * tl * (x1 - x0)
            } else {
                let tr = (t - x1) / (x2 - x1);
                y1 * (1.0 - tr) * (1.0 - tr) + y2 * (2.0 - tr) * tr + m2 * (tr - 1.0) * tr * (x2 - x1)
            }
        }));
    }
    let bl = m0 * (x1 - x0);
    let al = y1 - y0 - m0 * (x1 - x0);
    let br = 2.0 * y2 - 2.0 * y1 - m2 * (x2 - x1);
    let ar = y1 - y2 + m2 * (x2 - x1);
    Some(Box::new(move |t| {
        if t < y0 {
            (t - y0) / m0 + x0
        } else if t >= y2 {
            (t - y2) / m2 + x2
        } else if t < y1 {
            let c = y0 - t;
            -2.0 * c / ((bl * bl - 4.0 * al * c).sqrt() + bl) * (x1 - x0) + x0
        } else {
            let c = y1 - t;
            -2.0 * c / ((br * br - 4.0 * ar * c).sqrt() + br) * (x2 - x1) + x1
        }
    }))
}

#[allow(clippy::too_many_arguments)]
fn faux_cubic(t: f64, x0: f64, x2: f64, y0: f64, y2: f64, m0: f64, m2: f64, x1: f64, rev: bool) -> f64 {
    let y1 = (0.5 / (x2 - x1 + (x1 - x0))) * ((2.0 * y0 + m0 * (x1 - x0)) * (x2 - x1) + (2.0 * y2 - m2 * (x2 - x1)) * (x1 - x0));
    if !rev {
        let (tl, tr) = ((t - x0) / (x1 - x0), (t - x1) / (x2 - x1));
        let fl = y0 * (1.0 - tl * tl) + y1 * tl * tl + m0 * (1.0 - tl) * tl * (x1 - x0);
        let fr = y1 * (1.0 - tr) * (1.0 - tr) + y2 * (2.0 - tr) * tr + m2 * (tr - 1.0) * tr * (x2 - x1);
        return if t < x0 { y0 + (t - x0) * m0 } else if t > x2 { y2 + (t - x2) * m2 } else if t < x1 { fl } else { fr };
    }
    let (cl, bl, al) = (y0 - t, m0 * (x1 - x0), y1 - y0 - m0 * (x1 - x0));
    let out_l = ((2.0 * cl) / (-(bl * bl - 4.0 * al * cl).sqrt() - bl)) * (x1 - x0) + x0;
    let (cr, br, ar) = (y1 - t, 2.0 * y2 - 2.0 * y1 - m2 * (x2 - x1), y1 - y2 + m2 * (x2 - x1));
    let out_r = ((2.0 * cr) / (-(br * br - 4.0 * ar * cr).sqrt() - br)) * (x2 - x1) + x1;
    if t < y0 {
        x0 + (t - y0) / m0
    } else if t > y2 {
        x2 + (t - y2) / m2
    } else if t < y1 {
        out_l
    } else {
        out_r
    }
}
fn highlight_fwd_eval(t: f64, start: f64, pivot: f64, val: f64) -> f64 {
    let x1 = start + (pivot - start) * 0.5;
    let val = 2.0 - val;
    if val <= 1.0 {
        faux_cubic(t, start, pivot, start, pivot, 1.0, val.max(0.01), x1, false)
    } else {
        faux_cubic(t, start, pivot, start, pivot, 1.0, (2.0 - val).max(0.01), x1, true)
    }
}
fn shadow_fwd_eval(t: f64, start: f64, pivot: f64, val: f64) -> f64 {
    let x1 = start + (pivot - start) * 0.5;
    if val <= 1.0 {
        faux_cubic(t, start, pivot, start, pivot, val.max(0.01), 1.0, x1, false)
    } else {
        faux_cubic(t, start, pivot, start, pivot, (2.0 - val).max(0.01), 1.0, x1, true)
    }
}

fn white_black_curve(val: f64, is_black: bool, start: f64, width: f64) -> Option<Zone> {
    let val = f(val);
    let x0 = if is_black { f(start - width) } else { start };
    let x1 = if is_black { start } else { f(x0 + width) };
    let mtest = if is_black { f(2.0 - val) } else { val };
    if mtest < 1.0 {
        let (m0, m1, y0, y1) = if !is_black {
            let m1 = f(0.01).max(val);
            (1.0, m1, x0, f(x0 + (1.0 + m1) * (x1 - x0) * 0.5))
        } else {
            let m0 = f(0.01).max(f(2.0 - val));
            (m0, 1.0, f(x1 - (m0 + 1.0) * (x1 - x0) * 0.5), x1)
        };
        return Some(Box::new(move |t| {
            if t < x0 {
                y0 + (t - x0) * m0
            } else if t >= x1 {
                y1 + (t - x1) * m1
            } else {
                let u = (t - x0) / (x1 - x0);
                u * (x1 - x0) * (u * 0.5 * (m1 - m0) + m0) + y0
            }
        }));
    }
    if mtest <= 1.0 {
        return None;
    }
    let m0 = if is_black { f(0.01).max(val) } else { 1.0 };
    let m1 = if is_black { 1.0 } else { f(0.01).max(f(2.0 - val)) };
    let y1 = x1;
    let y0 = if is_black { f(y1 - (m0 + m1) * (x1 - x0) * 0.5) } else { x0 };
    let gain = f((m0 + m1) * 0.5);
    let a = f(0.5 * (m1 - m0) * (x1 - x0));
    let b = f(m0 * (x1 - x0));
    let new_y1 = f((x1 - x0) / gain + x0);
    let xd = f(x0 + (x1 - x0) * f(0.99));
    let md = f(1.0 / f(m0 + ((xd - x0) * (m1 - m0)) / (x1 - x0)));
    let aa = f((0.5 * (1.0 / m1 - md)) / (x1 - xd));
    let bb = f(1.0 / m1 - 2.0 * aa * x1);
    let cc = f(new_y1 - bb * x1 - aa * x1 * x1);
    Some(Box::new(move |t| {
        let t = if is_black { (t - x1) * gain + x1 } else { (t - x0) * gain + x0 };
        let c = y0 - t;
        let mut res = if t < y0 { x0 + (t - y0) / m0 } else { ((-2.0 * c) / ((b * b - 4.0 * a * c).sqrt() + b)) * (x1 - x0) + x0 };
        if !is_black {
            res = (res - x0) / gain + x0;
            let u = (t - x0) / gain + x0;
            if u >= x1 {
                res = (aa * u + bb) * u + cc;
            }
            return res;
        }
        if t >= y1 {
            res = x1 + (t - y1) / m1;
        }
        (res - x1) / gain + x1
    }))
}

struct Tone(Vec<[Option<Zone>; 4]>);

const SHADOWS_LIMIT: (f64, f64) = (0.2, 1.8);
const MIDTONES_LIMIT: (f64, f64) = (0.1, 1.9);
const HIGHLIGHTS_LIMIT: (f64, f64) = (0.2, 1.8);

const WB_LIMIT: (f64, f64) = (0.1, 1.9);
const WB_SPAN: f64 = 0.9;
const BRILLIANCE_SPAN: f64 = 0.4;

impl Tone {
    fn of(w: &core::Wheels, a: &core::Adjust) -> Option<Tone> {
        if w.is_plain() && a.whites == 0.0 && a.blacks == 0.0 && a.brilliance == 0.0 {
            return None;
        }
        let gains = |z: &core::Wheel, (lo, hi): (f64, f64)| [z.r, z.g, z.b, z.level].map(|v| f(round5((1.0 + v).clamp(lo, hi))));
        let (sh, mut mid, hi) = (gains(&w.shadows, SHADOWS_LIMIT), gains(&w.midtones, MIDTONES_LIMIT), gains(&w.highlights, HIGHLIGHTS_LIMIT));
        mid[3] = f(round5((1.0 + w.midtones.level + BRILLIANCE_SPAN * a.brilliance).clamp(MIDTONES_LIMIT.0, MIDTONES_LIMIT.1)));
        let wb = |v: f64| f(round5((1.0 + WB_SPAN * v).clamp(WB_LIMIT.0, WB_LIMIT.1)));
        let (hi_pivot, hi_start) = (1.0, 0.3);
        let (sh_pivot, sh_start) = (0.0, 0.5);
        let whites_start = highlight_fwd_eval(0.4, hi_start, hi_pivot, hi[3]);
        let whites_width = highlight_fwd_eval(0.4 + 0.5, hi_start, hi_pivot, hi[3]) - whites_start;
        let blacks_start = shadow_fwd_eval(0.4, sh_pivot, sh_start, sh[3]);
        let blacks_width = blacks_start - shadow_fwd_eval(0.4 - 0.4, sh_pivot, sh_start, sh[3]);
        let only_master = |v: f64, is_black: bool, start: f64, width: f64| [None, None, None, white_black_curve(v, is_black, f(start), f(width))];
        let stages = vec![
            mid.map(|v| mids_curve(v, 0.4, 0.6)),
            hi.map(|v| highlight_shadow_curve(v, false, f(hi_start), f(hi_pivot))),
            only_master(wb(a.whites), false, whites_start, whites_width),
            sh.map(|v| highlight_shadow_curve(v, true, f(sh_start), f(sh_pivot))),
            only_master(wb(a.blacks), true, blacks_start, blacks_width),
        ];
        stages.iter().any(|s| s.iter().any(Option::is_some)).then_some(Tone(stages))
    }

    fn apply(&self, v: &mut [f64; 3]) {
        for s in &self.0 {
            for (c, x) in v.iter_mut().enumerate() {
                if let Some(own) = &s[c] {
                    *x = own(*x);
                }
            }
            if let Some(master) = &s[3] {
                v.iter_mut().for_each(|x| *x = master(*x));
            }
        }
        v.iter_mut().for_each(|x| *x = x.min(65504.0));
    }
}


fn curve_points(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = pts.iter().filter(|q| q[0].is_finite() && q[1].is_finite()).map(|q| q.map(|v| v.clamp(0.0, 1.0))).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if p.first().is_none_or(|q| q[0] > 0.0) {
        p.insert(0, [0.0, 0.0]);
    }
    if p.last().is_some_and(|q| q[0] < 1.0) {
        p.push([1.0, 1.0]);
    }
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(p.len());
    for q in p {
        match out.last() {
            Some(prev) if q[0] < prev[0] + 1e-3 => {}
            Some(prev) => out.push([q[0], q[1].max(prev[1])]),
            None => out.push(q),
        }
    }
    out.iter().map(|q| q.map(|v| f(round5(v)))).collect()
}

struct Curves {
    own: [Option<Fit>; 3],
    master: Option<Fit>,
}

impl Curves {
    fn of(c: &core::Curves) -> Option<Curves> {
        let fit = |p: &[[f64; 2]]| if p.is_empty() { None } else { bspline::fit(&curve_points(p), Kind::Rgb) };
        let out = Curves { own: [fit(&c.red), fit(&c.green), fit(&c.blue)], master: fit(&c.master) };
        (out.master.is_some() || out.own.iter().any(Option::is_some)).then_some(out)
    }

    fn apply(&self, v: &mut [f64; 3]) {
        for (c, x) in v.iter_mut().enumerate() {
            let y0 = bspline::eval(self.own[c].as_ref(), *x, *x);
            *x = bspline::eval(self.master.as_ref(), y0, y0);
        }
    }
}


const HSL_AT: [f64; 8] = [0.2, 0.28, 0.335, 0.42, 0.675, 0.83, 0.91, 0.972];
const HSL_LUM: f64 = 0.6;
const HSL_TOWARD: f64 = 0.45;
const HSL_TURN: f64 = 0.06;

fn hsl_gap(i: usize, dir: f64) -> f64 {
    let n = HSL_AT.len() as i64;
    let a = HSL_AT[i];
    let b = HSL_AT[((i as i64 + dir as i64 + n) % n) as usize];
    let d = ((b - a) * dir) % 1.0;
    HSL_TURN.min(HSL_TOWARD * ((d + 1.0) % 1.0))
}

struct Hues {
    hue_hue: Option<Fit>,
    hue_sat: Option<Fit>,
    hue_lum: Option<Fit>,
}

impl Hues {
    fn of(h: &core::Hsl) -> Option<Hues> {
        let bands = h.bands();
        let any = |k: fn(&core::HslBand) -> f64| bands.iter().any(|b| k(b) != 0.0);
        let curve = |y: &dyn Fn(&core::HslBand, usize) -> f64, kind: Kind| {
            let pts: Vec<[f64; 2]> = bands.iter().enumerate().map(|(i, b)| [f(HSL_AT[i]), f(round5(y(b, i)))]).collect();
            bspline::fit(&pts, kind)
        };
        let k = |x: f64| x.clamp(-1.0, 1.0);
        let out = Hues {
            hue_hue: if any(|b| b.hue) { curve(&|b, i| HSL_AT[i] + k(b.hue) * hsl_gap(i, if b.hue < 0.0 { -1.0 } else { 1.0 }), Kind::HueHue) } else { None },
            hue_sat: if any(|b| b.saturation) { curve(&|b, _| 1.0 + k(b.saturation), Kind::Periodic1) } else { None },
            hue_lum: if any(|b| b.lightness) { curve(&|b, _| 1.0 + k(b.lightness) * HSL_LUM, Kind::Periodic1) } else { None },
        };
        (out.hue_hue.is_some() || out.hue_sat.is_some() || out.hue_lum.is_some()).then_some(out)
    }

    fn apply(&self, v: &mut [f64; 3]) {
        rgb_to_hsy(v);
        let hue_sat_gain = max0(bspline::eval(self.hue_sat.as_ref(), v[0], 1.0));
        let mut hue_lum_gain = max0(bspline::eval(self.hue_lum.as_ref(), v[0], 1.0));
        v[0] = bspline::eval(self.hue_hue.as_ref(), v[0], v[0]);
        v[1] = max0(v[1]) * hue_sat_gain;
        hue_lum_gain = 1.0 - (1.0 - hue_lum_gain) * v[1].min(1.0);
        v[2] += (hue_lum_gain + 1.0 - 2.0) * 0.1;
        v[0] -= v[0].floor();
        hsy_to_rgb(v);
    }
}

fn rgb_to_hsy(v: &mut [f64; 3]) {
    let [r, g, b] = *v;
    let min = r.min(g).min(b);
    let max = r.max(g).max(b);
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let dist = (r - luma).abs() + (g - luma).abs() + (b - luma).abs();
    let mut hue = 0.0;
    if min != max {
        let delta = max - min;
        hue = if r == max {
            1.0 + (g - b) / delta
        } else if g == max {
            3.0 + (b - r) / delta
        } else {
            5.0 + (r - g) / delta
        };
        hue *= 1.0 / 6.0;
    }
    *v = [hue, dist * 4.0, luma];
}

fn hsy_to_rgb(v: &mut [f64; 3]) {
    let mut hue = v[0] - 1.0 / 6.0;
    let (sat, luma) = (v[1], v[2]);
    if luma < 0.0 {
        hue += 0.5;
    }
    hue = (hue - hue.floor()) * 6.0;
    let mut r = clamp((hue - 3.0).abs() - 1.0, 0.0, 1.0);
    let mut g = clamp(2.0 - (hue - 2.0).abs(), 0.0, 1.0);
    let mut b = clamp(2.0 - (hue - 4.0).abs(), 0.0, 1.0);
    let curr_y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    r *= luma / curr_y;
    g *= luma / curr_y;
    b *= luma / curr_y;
    let dist = (r - luma).abs() + (g - luma).abs() + (b - luma).abs();
    let gain = sat / (dist * 4.0).max(1e-10);
    *v = [luma + gain * (r - luma), luma + gain * (g - luma), luma + gain * (b - luma)];
}


const VIBRANCE: [[f64; 2]; 3] = [[0.1, 0.06], [0.3, 0.09], [0.6, 0.04]];

fn vibrance_of(a: f64) -> Option<Fit> {
    if a == 0.0 {
        return None;
    }
    let mut pts = vec![[0.0, 0.0]];
    pts.extend(VIBRANCE.iter().map(|&[x, d]| [f(x), f(round5(x + d * a.clamp(-1.0, 1.0)))]));
    pts.push([1.0, 1.0]);
    bspline::fit(&pts, Kind::Diagonal)
}

fn apply_vibrance(fit: &Fit, v: &mut [f64; 3]) {
    rgb_to_hsy(v);
    v[1] = max0(bspline::eval(Some(fit), v[1], v[1]));
    v[0] -= v[0].floor();
    hsy_to_rgb(v);
}

struct Fade {
    slope: f64,
    offset: f64,
    sat: f64,
}

impl Fade {
    fn of(fade: f64) -> Option<Fade> {
        let fade = fade.clamp(0.0, 1.0);
        let k = round5(fade * 0.6);
        (k != 0.0).then(|| Fade { slope: round5(1.0 - k), offset: round5(0.5 * k), sat: round5(1.0 - 0.2 * fade) })
    }

    fn apply(&self, v: &mut [f64; 3]) {
        v.iter_mut().for_each(|x| *x = *x * self.slope + self.offset);
        let luma = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
        v.iter_mut().for_each(|x| *x = luma + self.sat * (*x - luma));
    }
}


pub struct Grading {
    tone: Option<Tone>,
    curves: Option<Curves>,
    hues: Option<Hues>,
    vibrance: Option<Fit>,
    fade: Option<Fade>,
}

impl Grading {
    pub fn of(v: &core::Visual) -> Option<Grading> {
        let a = &v.adjust;
        let g = Grading { tone: Tone::of(&v.wheels, a), curves: Curves::of(&v.curves), hues: Hues::of(&v.hsl), vibrance: vibrance_of(a.vibrance), fade: Fade::of(a.fade) };
        (g.tone.is_some() || g.curves.is_some() || g.hues.is_some() || g.vibrance.is_some() || g.fade.is_some()).then_some(g)
    }

    pub fn apply_working(&self, mut v: [f64; 3]) -> [f64; 3] {
        if let Some(t) = &self.tone {
            t.apply(&mut v);
        }
        if let Some(c) = &self.curves {
            c.apply(&mut v);
        }
        if let Some(h) = &self.hues {
            h.apply(&mut v);
        }
        if let Some(s) = &self.vibrance {
            apply_vibrance(s, &mut v);
        }
        if let Some(x) = &self.fade {
            x.apply(&mut v);
        }
        v
    }

    pub fn apply(&self, rgb: [f64; 3]) -> [f64; 3] {
        from_working(self.apply_working(to_working(rgb)))
    }

    pub fn table(&self, n: u32) -> Vec<[f32; 3]> {
        working_grid(n).iter().map(|c| from_working(self.apply_working(*c)).map(|x| x as f32)).collect()
    }
}

type Grid = std::sync::Arc<Vec<[f64; 3]>>;
fn working_grid(n: u32) -> Grid {
    static GRIDS: OnceLock<std::sync::Mutex<Vec<(u32, Grid)>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(Default::default);
    if let Some((_, g)) = grids.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|g| g.0 == n) {
        return g.clone();
    }
    let k = (n.max(2) - 1) as f64;
    let mut out = Vec::with_capacity((n * n * n) as usize);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                out.push(to_working([r as f64 / k, g as f64 / k, b as f64 / k]));
            }
        }
    }
    let out = std::sync::Arc::new(out);
    grids.lock().unwrap_or_else(|e| e.into_inner()).push((n, out.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_space_round_trips() {
        for c in [[0.0, 0.0, 0.0], [0.5, 0.5, 0.5], [1.0, 1.0, 1.0], [0.8, 0.2, 0.2], [0.2, 0.3, 0.8], [1.0, 0.5, 0.0]] {
            let back = from_working(to_working(c));
            assert!(c.iter().zip(back).all(|(a, b)| (a - b).abs() < 5e-4), "{c:?} → {back:?}");
        }
        assert!((to_working([0.5; 3])[0] - 0.46220).abs() < 1e-4);
    }

    #[test]
    fn plain_settings_are_none() {
        let mut v = core::Visual::default();
        assert!(Grading::of(&v).is_none());
        v.curves.master = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
        assert!(Grading::of(&v).is_none(), "直线的曲线不该烤表");
        v.curves.master = vec![[0.5, 0.6]];
        assert!(Grading::of(&v).is_some());
    }
}
