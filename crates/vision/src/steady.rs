
use crate::ffmpeg::{Facts, Frames};
use crate::{Reporter, Result, Us, fail};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Move {
    pub dx: f64,
    pub dy: f64,
    pub a: f64,
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Least,
    Normal,
    Most,
}
impl Level {
    pub fn params(self) -> (f64, f64) {
        match self {
            Level::Least => (0.35, 1.06),
            Level::Normal => (0.7, 1.12),
            Level::Most => (1.8, 1.25),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub x: f64,
    pub y: f64,
    pub a: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LayerMove {
    pub offset: [f64; 2],
    pub rotation: f64,
    pub scale: f64,
}

impl Fix {
    pub fn layer_move(&self, zoom: f64, box_w: f64, box_h: f64) -> LayerMove {
        let (cx, cy, c, s) = (self.x * box_w, self.y * box_h, self.a.cos(), self.a.sin());
        LayerMove { offset: [-zoom * (c * cx + s * cy), -zoom * (-s * cx + c * cy)], rotation: -self.a.to_degrees(), scale: zoom }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SteadyPath {
    pub zoom: f64,
    pub fix: Vec<Fix>,
}

fn half(g: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (ww, hh) = (w / 2, h / 2);
    let mut out = vec![0u8; ww * hh];
    for y in 0..hh {
        for x in 0..ww {
            let i = 2 * y * w + 2 * x;
            out[y * ww + x] = ((g[i] as u32 + g[i + 1] as u32 + g[i + w] as u32 + g[i + w + 1] as u32 + 2) >> 2) as u8;
        }
    }
    (out, ww, hh)
}

#[allow(clippy::too_many_arguments)]
fn sad(a: &[u8], b: &[u8], w: usize, h: usize, x: i64, y: i64, bw: i64, bh: i64, dx: i64, dy: i64, skip: usize) -> f64 {
    if x + dx < 0 || y + dy < 0 || x + dx + bw > w as i64 || y + dy + bh > h as i64 || x < 0 || y < 0 {
        return f64::INFINITY;
    }
    let (mut s, mut n) = (0u64, 0u64);
    for j in (0..bh).step_by(skip) {
        let p = ((y + j) * w as i64 + x) as usize;
        let q = ((y + dy + j) * w as i64 + x + dx) as usize;
        for i in (0..bw as usize).step_by(skip) {
            s += a[p + i].abs_diff(b[q + i]) as u64;
            n += 1;
        }
    }
    if n == 0 { f64::INFINITY } else { s as f64 / n as f64 }
}

fn median(l: &[f64]) -> f64 {
    let mut v = l.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() >> 1]
}

pub fn move_of(a: &[u8], b: &[u8], w: usize, h: usize) -> Move {
    let (a1, w1, h1) = half(a, w, h);
    let (b1, _, _) = half(b, w, h);
    let (a2, w2, h2) = half(&a1, w1, h1);
    let (b2, _, _) = half(&b1, w1, h1);
    let r = 4.max((w2.max(h2) as f64 * 0.07).round() as i64);
    let (mut gx, mut gy, mut best) = (0i64, 0i64, f64::INFINITY);
    for dy in -r..=r {
        for dx in -r..=r {
            let (x0, y0) = (0.max(-dx), 0.max(-dy));
            let v = sad(&a2, &b2, w2, h2, x0, y0, w2 as i64 - dx.abs(), h2 as i64 - dy.abs(), dx, dy, 2) + 0.01 * ((dx * dx + dy * dy) as f64).sqrt();
            if v < best {
                best = v;
                gx = dx;
                gy = dy;
            }
        }
    }
    gx *= 4;
    gy *= 4;
    const B: i64 = 24;
    let (nx, ny) = (4.max(w / 40), 4.max(h / 40));
    let mut all: Vec<[f64; 4]> = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let x = ((i as f64 + 0.5) * (w as f64 / nx as f64) - B as f64 / 2.0).round() as i64;
            let y = ((j as f64 + 0.5) * (h as f64 / ny as f64) - B as f64 / 2.0).round() as i64;
            if x < 0 || y < 0 || x + B > w as i64 || y + B > h as i64 {
                continue;
            }
            let (mut gxx, mut gyy) = (0f64, 0f64);
            for q in (0..B - 1).step_by(2) {
                for p in (0..B - 1).step_by(2) {
                    let k = ((y + q) * w as i64 + x + p) as usize;
                    gxx += (a[k + 1] as f64 - a[k] as f64).powi(2);
                    gyy += (a[k + w] as f64 - a[k] as f64).powi(2);
                }
            }
            if gxx.min(gyy) < 144.0 * 9.0 {
                continue;
            }
            let (mut m, mut mx, mut my) = (f64::INFINITY, 0i64, 0i64);
            for dy in gy - 6..=gy + 6 {
                for dx in gx - 6..=gx + 6 {
                    let v = sad(a, b, w, h, x, y, B, B, dx, dy, 2);
                    if v < m {
                        m = v;
                        mx = dx;
                        my = dy;
                    }
                }
            }
            if m >= 25.0 || (mx - gx).abs() == 6 || (my - gy).abs() == 6 {
                continue;
            }
            let at = |dx: i64, dy: i64| sad(a, b, w, h, x, y, B, B, dx, dy, 1);
            let (c, l, rr, t, d) = (at(mx, my), at(mx - 1, my), at(mx + 1, my), at(mx, my - 1), at(mx, my + 1));
            let sub = |p: f64, q: f64| if (p + q).is_finite() && p + q - 2.0 * c > 1e-6 { ((p - q) / (2.0 * (p - c).max(q - c).max(1e-6))).clamp(-0.5, 0.5) } else { 0.0 };
            all.push([(x + B / 2) as f64 - w as f64 / 2.0, (y + B / 2) as f64 - h as f64 / 2.0, mx as f64 + sub(l, rr), my as f64 + sub(t, d)]);
        }
    }
    if all.len() < 6 {
        let ok = best < 12.0;
        return Move { dx: if ok { gx as f64 } else { 0.0 }, dy: if ok { gy as f64 } else { 0.0 }, a: 0.0, cut: best > 30.0 };
    }
    let mut mv = Move { dx: median(&all.iter().map(|p| p[2]).collect::<Vec<_>>()), dy: median(&all.iter().map(|p| p[3]).collect::<Vec<_>>()), a: 0.0, cut: false };
    let mut kept = all.len();
    for _ in 0..4 {
        let off: Vec<f64> = all.iter().map(|p| (p[2] - (mv.dx - mv.a * p[1])).hypot(p[3] - (mv.dy + mv.a * p[0]))).collect();
        let limit = 0.35f64.max(median(&off) * 2.0);
        let pts: Vec<&[f64; 4]> = all.iter().zip(&off).filter(|(_, o)| **o <= limit).map(|(p, _)| p).collect();
        kept = pts.len();
        if pts.len() < 4 {
            break;
        }
        let n = pts.len() as f64;
        let (cx, cy, ux, uy) = pts.iter().fold((0.0, 0.0, 0.0, 0.0), |s, p| (s.0 + p[0] / n, s.1 + p[1] / n, s.2 + p[2] / n, s.3 + p[3] / n));
        let (mut num, mut den) = (0.0, 1e-6);
        for p in &pts {
            let (x, y) = (p[0] - cx, p[1] - cy);
            num += x * (p[3] - uy) - y * (p[2] - ux);
            den += x * x + y * y;
        }
        let turn = num / den;
        mv = Move { dx: ux + turn * cy, dy: uy - turn * cx, a: turn, cut: false };
    }
    mv.cut = best > 30.0 && (kept as f64) < all.len() as f64 * 0.4;
    mv
}

fn blur(list: &[f64], sigma: f64) -> Vec<f64> {
    let r = (sigma * 3.0).ceil() as i64;
    let n = list.len() as i64;
    (0..n)
        .map(|i| {
            let (mut s, mut k) = (0.0, 0.0);
            for d in -r..=r {
                let g = (-(d * d) as f64 / (2.0 * sigma * sigma)).exp();
                let j = i + d;
                let v = if j < 0 {
                    2.0 * list[0] - list[(n - 1).min(-j) as usize]
                } else if j >= n {
                    2.0 * list[(n - 1) as usize] - list[0.max(2 * n - 2 - j) as usize]
                } else {
                    list[j as usize]
                };
                s += g * v;
                k += g;
            }
            s / k
        })
        .collect()
}

fn need(w: f64, h: f64, x: f64, y: f64, a: f64) -> f64 {
    let (c, s) = (a.cos().abs(), a.sin().abs());
    ((w * c + h * s) / (w - 2.0 * x.abs()).max(1.0)).max((w * s + h * c) / (h - 2.0 * y.abs()).max(1.0))
}

pub fn steady_path(moves: &[Move], w: usize, h: usize, fps: f64, level: Level) -> SteadyPath {
    let (smooth, most) = level.params();
    let (w, h) = (w as f64, h as f64);
    let mut fix: Vec<Fix> = Vec::with_capacity(moves.len());
    let mut from = 0;
    while from < moves.len() {
        let mut to = from + 1;
        while to < moves.len() && !moves[to].cut {
            to += 1;
        }
        let (mut px, mut py, mut pa) = (vec![], vec![], vec![]);
        let (mut x, mut y, mut a) = (0.0, 0.0, 0.0);
        for (k, m) in moves.iter().enumerate().take(to).skip(from) {
            if k > from {
                x += m.dx;
                y += m.dy;
                a += m.a;
            }
            px.push(x);
            py.push(y);
            pa.push(a);
        }
        let sigma = (smooth * fps).max(1.0);
        let (sx, sy, sa) = (blur(&px, sigma), blur(&py, sigma), blur(&pa, sigma));
        for k in 0..to - from {
            fix.push(Fix { x: px[k] - sx[k], y: py[k] - sy[k], a: pa[k] - sa[k] });
        }
        from = to;
    }
    let needs: Vec<f64> = fix.iter().map(|f| need(w, h, f.x, f.y, f.a)).collect();
    let mut sorted = needs.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let zoom = if sorted.is_empty() { 1.01 } else { most.min(1.01f64.max(sorted[((sorted.len() - 1) as f64 * 0.98) as usize] * 1.002)) };
    let keep: Vec<f64> = fix
        .iter()
        .zip(&needs)
        .map(|(f, &n)| {
            if n <= zoom {
                return 1.0;
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..20 {
                let q = (lo + hi) / 2.0;
                if need(w, h, f.x * q, f.y * q, f.a * q) <= zoom { lo = q } else { hi = q }
            }
            lo
        })
        .collect();
    let r = (fps / 2.0).round() as usize;
    let n = keep.len();
    let low: Vec<f64> = (0..n).map(|k| keep[k.saturating_sub(r)..(k + r + 1).min(n)].iter().cloned().fold(1.0, f64::min)).collect();
    let soft: Vec<f64> = (0..n)
        .map(|k| {
            let part = &low[k.saturating_sub(r >> 1)..(k + (r >> 1) + 1).min(n)];
            keep[k].min(part.iter().sum::<f64>() / part.len() as f64)
        })
        .collect();
    SteadyPath { zoom, fix: fix.iter().zip(&soft).map(|(f, s)| Fix { x: f.x * s / w, y: f.y * s / h, a: f.a * s }).collect() }
}

fn by_frame(list: &[f64], first: usize, n: &str) -> String {
    fn tree(list: &[f64], lo: usize, hi: usize, first: usize, n: &str) -> String {
        if hi - lo == 1 {
            return format!("{:.2}", list[lo]);
        }
        let mid = (lo + hi) >> 1;
        format!("if(lt({n},{}),{},{})", first + mid, tree(list, lo, mid, first, n), tree(list, mid, hi, first, n))
    }
    tree(list, 0, list.len(), first, n)
}

pub fn steady_filter(path: &SteadyPath, w: u32, h: u32) -> String {
    const STEP: usize = 120;
    let (w, h) = (w as f64, h as f64);
    let mut out = vec![];
    for from in (0..path.fix.len()).step_by(STEP) {
        let part = &path.fix[from..(from + STEP).min(path.fix.len())];
        let to = from + part.len() - 1;
        let last = to == path.fix.len() - 1;
        let mut opts = vec![];
        for (i, (sx, sy)) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].iter().enumerate() {
            let at: Vec<(f64, f64)> = part
                .iter()
                .map(|f| {
                    let (ux, uy, c, s) = (sx * w / 2.0 / path.zoom, sy * h / 2.0 / path.zoom, f.a.cos(), f.a.sin());
                    (w / 2.0 + f.x * w + ux * c - uy * s, h / 2.0 + f.y * h + ux * s + uy * c)
                })
                .collect();
            opts.push(format!("x{i}='{}'", by_frame(&at.iter().map(|p| p.0).collect::<Vec<_>>(), from, "in-1")));
            opts.push(format!("y{i}='{}'", by_frame(&at.iter().map(|p| p.1).collect::<Vec<_>>(), from, "in-1")));
        }
        let enable = if last { format!("gte(n,{from})") } else { format!("between(n,{from},{to})") };
        out.push(format!("perspective={}:interpolation=cubic:eval=frame:enable='{enable}'", opts.join(":")));
    }
    out.join(",")
}

pub fn probe_size(f: &Facts) -> (u32, u32) {
    let k = 360.0 / f.w.max(f.h) as f64;
    let even = |n: f64| 2u32.max(((n / 2.0).round() * 2.0) as u32);
    (even(f.w as f64 * k), even(f.h as f64 * k))
}

pub fn measure(file: &Path, from: Us, length: Option<Us>, f: &Facts, r: &Reporter) -> Result<(Vec<Move>, usize, usize)> {
    let (w, h) = probe_size(f);
    let total = length.map_or(0, |l| (crate::sec(l) * f.fps).round() as u64);
    let mut list = vec![];
    let mut last: Option<Vec<u8>> = None;
    for now in Frames::video(file, from, length, f, w, h, "gray")? {
        r.check()?;
        let now = now?;
        list.push(last.as_ref().map_or(Move::default(), |l| move_of(l, &now, w as usize, h as usize)));
        last = Some(now);
        r.report("看画面怎么抖", list.len() as u64, total, "");
    }
    if list.len() < 2 {
        return fail("这一段读不出画面");
    }
    Ok((list, w as usize, h as usize))
}

pub fn analyze(file: &Path, from: Us, length: Option<Us>, level: Level, r: &Reporter) -> Result<SteadyPath> {
    let f = crate::ffmpeg::facts(file)?;
    let (moves, w, h) = measure(file, from, length, &f, r)?;
    Ok(steady_path(&moves, w, h, f.fps, level))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(x: f64, y: f64) -> f64 {
        128.0 + 40.0 * (x * 0.31 + (y * 0.07).sin() * 3.0).sin() + 40.0 * (y * 0.37 + (x * 0.05).sin() * 4.0).sin() + 40.0 * (x * y * 0.003).sin()
    }
    fn at(w: usize, h: usize, dx: f64, dy: f64) -> Vec<u8> {
        (0..w * h).map(|i| pic((i % w) as f64 - dx, (i / w) as f64 - dy).clamp(0.0, 255.0) as u8).collect()
    }

    #[test]
    fn measures_shift_and_flattens_shaky_path() {
        let (w, h) = (200, 120);
        let m = move_of(&at(w, h, 0.0, 0.0), &at(w, h, 3.0, -2.0), w, h);
        assert!((m.dx - 3.0).abs() < 0.3 && (m.dy + 2.0).abs() < 0.3, "{m:?}");
        let moves: Vec<Move> = (0..90).map(|k| Move { dx: if k > 0 { 4.0 * (k as f64 * 1.3).cos() } else { 0.0 }, ..Default::default() }).collect();
        let path = steady_path(&moves, w, h, 30.0, Level::Normal);
        let mut x = 0.0;
        let seen: Vec<f64> = path.fix.iter().zip(&moves).map(|(f, m)| { x += m.dx; x - f.x * w as f64 }).skip(10).take(70).collect();
        let spread = seen.iter().cloned().fold(f64::MIN, f64::max) - seen.iter().cloned().fold(f64::MAX, f64::min);
        assert!(spread < 2.0, "还抖 {spread}");
        for f in &path.fix {
            assert!(f.x.abs() + 0.5 / path.zoom <= 0.5001, "露边了");
        }
    }

    #[test]
    fn levels_trade_crop_for_smoothness() {
        let moves: Vec<Move> = (0..150).map(|k| Move { dx: if k > 0 { 3.0 * (k as f64 * 0.9).sin() + 0.5 } else { 0.0 }, ..Default::default() }).collect();
        let z: Vec<f64> = [Level::Least, Level::Normal, Level::Most].iter().map(|l| steady_path(&moves, 200, 120, 30.0, *l).zoom).collect();
        assert!(z[0] <= 1.06 + 1e-9 && z[1] <= 1.12 + 1e-9 && z[2] <= 1.25 + 1e-9, "{z:?}");
        assert!(z[0] <= z[1] && z[1] <= z[2], "{z:?}");
    }

    #[test]
    fn layer_move_matches_sampling() {
        let f = Fix { x: 0.03, y: -0.02, a: 0.05 };
        let (zoom, bw, bh) = (1.1, 1920.0, 1080.0);
        let m = f.layer_move(zoom, bw, bh);
        for u in [(0.0, 0.0), (500.0, -300.0), (-900.0, 500.0)] {
            let (c, s) = (f.a.cos(), f.a.sin());
            let src = (f.x * bw + (c * u.0 - s * u.1) / zoom, f.y * bh + (s * u.0 + c * u.1) / zoom);
            let (t, k) = (m.rotation.to_radians(), m.scale);
            let p = (m.offset[0] + k * (t.cos() * src.0 - t.sin() * src.1), m.offset[1] + k * (t.sin() * src.0 + t.cos() * src.1));
            assert!((p.0 - u.0).abs() < 1e-6 && (p.1 - u.1).abs() < 1e-6, "{p:?} {u:?}");
        }
    }

    #[test]
    fn cut_splits_the_path() {
        let mut moves: Vec<Move> = (0..60).map(|_| Move { dx: 2.0, ..Default::default() }).collect();
        moves[0] = Move::default();
        moves[30].cut = true;
        let p = steady_path(&moves, 200, 120, 30.0, Level::Normal);
        assert!(p.fix[30].x.abs() < 0.05, "{:?}", p.fix[30]);
        assert!(steady_filter(&p, 1920, 1080).starts_with("perspective="));
    }
}
