
use crate::error::{Error, Result};
use crate::model::{Clip, Speed};
use crate::time::Us;

pub const SPEED_MIN: f64 = 0.1;
pub const SPEED_MAX: f64 = 100.0;
pub const CURVE_MIN: f64 = 0.1;
pub const CURVE_MAX: f64 = 10.0;
const STEPS: usize = 240;

pub fn curve_speed_at(points: &[[f64; 2]], u: f64) -> f64 {
    for w in points.windows(2) {
        let ([a, va], [b, vb]) = (w[0], w[1]);
        if u <= b {
            let x = ((u - a) / (b - a).max(1e-9)).clamp(0.0, 1.0);
            return va * (vb / va).powf(x * x * (3.0 - 2.0 * x));
        }
    }
    points.last().map_or(1.0, |p| p[1])
}

pub fn normalize_curve(points: &[[f64; 2]]) -> Result<Vec<[f64; 2]>> {
    let mut list: Vec<[f64; 2]> = points
        .iter()
        .filter(|p| p[0].is_finite() && p[1].is_finite() && p[1] > 0.0)
        .map(|p| [p[0].clamp(0.0, 1.0), p[1].clamp(CURVE_MIN, CURVE_MAX)])
        .collect();
    list.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let tail_v = list.last().map(|p| p[1]);
    list.dedup_by(|b, a| b[0] - a[0] < 0.0005);
    let Some(&first) = list.first() else {
        return Err(Error::invalid("曲线变速至少要一个点，点的格式是 [位置0到1, 倍速]"));
    };
    if first[0] > 0.0 {
        if first[0] < 0.0005 {
            list[0][0] = 0.0;
        } else {
            list.insert(0, [0.0, first[1]]);
        }
    }
    if let Some(&last) = list.last() {
        if last[0] >= 1.0 - 0.0005 {
            let v = tail_v.unwrap_or(last[1]);
            if list.len() == 1 {
                list.push([1.0, v]);
            } else if let Some(slot) = list.last_mut() {
                *slot = [1.0, v];
            }
        } else {
            list.push([1.0, tail_v.unwrap_or(last[1])]);
        }
    }
    Ok(list)
}

pub fn cut_curve(points: &[[f64; 2]], a: f64, b: f64) -> Vec<[f64; 2]> {
    if a <= 0.0 && b >= 1.0 {
        return points.to_vec();
    }
    let span = (b - a).max(1e-9);
    let mut mid: Vec<f64> = points
        .iter()
        .map(|p| (p[0] - a) / span)
        .filter(|u| u.is_finite() && *u > 1e-7 && *u < 1.0 - 1e-7)
        .collect();
    for w in points.windows(2) {
        let ([u0, v0], [u1, v1]) = (w[0], w[1]);
        let seg_len = u1 - u0;
        if seg_len <= 1e-9 || (v1 - v0).abs() <= 1e-9 {
            continue;
        }
        let sa = u0.max(a);
        let sb = u1.min(b);
        if sb <= sa {
            continue;
        }
        if sa > u0 || sb < u1 {
            let ua = (sa - a) / span;
            let ub = (sb - a) / span;
            for k in 0..STEPS {
                let u = (k as f64 + 0.5) / STEPS as f64;
                if u > ua && u < ub {
                    mid.push(u);
                }
            }
        }
    }
    mid.sort_by(f64::total_cmp);
    mid.dedup_by(|x, y| (*x - *y).abs() < 1e-7);
    let mut us = Vec::with_capacity(mid.len() + 2);
    us.push(0.0);
    us.extend(mid);
    us.push(1.0);
    us.into_iter()
        .map(|u| {
            let src_u = if u == 0.0 {
                a
            } else if u == 1.0 {
                b
            } else {
                a + u * span
            };
            [u, curve_speed_at(points, src_u).clamp(CURVE_MIN, CURVE_MAX)]
        })
        .collect()
}

pub(crate) fn curve_points_valid(pts: &[[f64; 2]]) -> bool {
    pts.len() >= 2
        && pts[0][0] == 0.0
        && pts[pts.len() - 1][0] == 1.0
        && pts.iter().all(|p| p[0].is_finite() && p[1].is_finite() && (CURVE_MIN..=CURVE_MAX).contains(&p[1]))
        && pts.windows(2).all(|w| w[0][0] <= w[1][0])
}

#[inline]
fn curve_speed_mono(points: &[[f64; 2]], u: f64, seg: &mut usize) -> f64 {
    if points.len() < 2 {
        return points.last().map_or(1.0, |p| p[1]);
    }
    while *seg + 1 < points.len() - 1 && u > points[*seg + 1][0] {
        *seg += 1;
    }
    let ([a, va], [b, vb]) = (points[*seg], points[*seg + 1]);
    if u <= b {
        let x = ((u - a) / (b - a).max(1e-9)).clamp(0.0, 1.0);
        va * (vb / va).powf(x * x * (3.0 - 2.0 * x))
    } else {
        points.last().map_or(1.0, |p| p[1])
    }
}

fn curve_raw_len(points: &[[f64; 2]], src_len: Us) -> f64 {
    let step = src_len as f64 / STEPS as f64;
    let mut y = 0.0;
    let mut seg = 0;
    for i in 0..STEPS {
        y += step / curve_speed_mono(points, (i as f64 + 0.5) / STEPS as f64, &mut seg);
    }
    y
}

pub(crate) fn curve_len_bounds(src_len: Us) -> (Us, Us) {
    if src_len <= 0 {
        return (0, 0);
    }
    let min_len = (curve_raw_len(&[[0.0, CURVE_MAX], [1.0, CURVE_MAX]], src_len).round() as Us).max(1);
    let max_len = (curve_raw_len(&[[0.0, CURVE_MIN], [1.0, CURVE_MIN]], src_len).round() as Us).max(min_len);
    (min_len, max_len)
}

pub(crate) fn curve_src_bounds(want_len: Us) -> (Us, Us) {
    if want_len <= 0 {
        return (0, 0);
    }
    let mut s_lo = ((want_len.saturating_add(9)) / 10).max(1);
    while s_lo > 1 && curve_len_bounds(s_lo - 1).1 >= want_len {
        s_lo -= 1;
    }
    while curve_len_bounds(s_lo).1 < want_len {
        s_lo += 1;
    }
    let mut s_hi = want_len.saturating_mul(10).saturating_add(5);
    while s_hi > 1 && curve_len_bounds(s_hi).0 > want_len {
        s_hi -= 1;
    }
    while s_hi < Us::MAX && curve_len_bounds(s_hi + 1).0 <= want_len {
        s_hi += 1;
    }
    (s_lo, s_hi)
}

fn fit_curve_len(pts: Vec<[f64; 2]>, src_len: Us, want_len: Us) -> Vec<[f64; 2]> {
    if src_len <= 0 || want_len <= 0 || pts.len() < 2 {
        return pts;
    }
    let target = want_len as f64;
    let scaled = |k: f64| -> Vec<[f64; 2]> {
        pts.iter().map(|&[u, v]| [u, (v * k).clamp(CURVE_MIN, CURVE_MAX)]).collect()
    };
    let y0 = curve_raw_len(&pts, src_len);
    if !y0.is_finite() || y0 <= 0.0 {
        return pts;
    }
    if (y0.round() as Us) == want_len
        && pts.iter().all(|p| (CURVE_MIN..=CURVE_MAX).contains(&p[1]))
    {
        return pts;
    }
    let direct = y0 / target;
    if direct.is_finite()
        && direct > 0.0
        && pts.iter().all(|p| (CURVE_MIN..=CURVE_MAX).contains(&(p[1] * direct)))
    {
        let cand: Vec<[f64; 2]> = pts.iter().map(|&[u, v]| [u, (v * direct).clamp(CURVE_MIN, CURVE_MAX)]).collect();
        if (curve_raw_len(&cand, src_len).round() as Us) == want_len {
            return cand;
        }
    }
    let slowest: Vec<[f64; 2]> = pts.iter().map(|&[u, _]| [u, CURVE_MIN]).collect();
    if (curve_raw_len(&slowest, src_len).round() as Us) <= want_len {
        return slowest;
    }
    let fastest: Vec<[f64; 2]> = pts.iter().map(|&[u, _]| [u, CURVE_MAX]).collect();
    if (curve_raw_len(&fastest, src_len).round() as Us) >= want_len {
        return fastest;
    }
    let (mut lo, mut hi) = ((0.5 * CURVE_MIN / CURVE_MAX).ln(), (2.0 * CURVE_MAX / CURVE_MIN).ln());
    let mut best = scaled(1.0);
    let mut best_y = curve_raw_len(&best, src_len);
    let mut best_err = (best_y - target).abs();
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        let cand = scaled(mid.exp());
        let y = curve_raw_len(&cand, src_len);
        let err = (y - target).abs();
        if err < best_err {
            best_err = err;
            best_y = y;
            best = cand;
        }
        if best_err < 1e-3 && (best_y.round() as Us) == want_len {
            return best;
        }
        if y > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    best
}

fn knots(points: &[[f64; 2]], src_len: Us) -> Vec<(f64, f64)> {
    let step = src_len as f64 / STEPS as f64;
    let mut out = Vec::with_capacity(STEPS + 1);
    out.push((0.0, 0.0));
    let mut y = 0.0;
    let mut seg = 0;
    for i in 0..STEPS {
        y += step / curve_speed_mono(points, (i as f64 + 0.5) / STEPS as f64, &mut seg);
        out.push(((i + 1) as f64 * step, y));
    }
    out
}

fn lookup(k: &[(f64, f64)], from: usize, v: f64) -> f64 {
    let col = |p: &(f64, f64), c: usize| if c == 0 { p.0 } else { p.1 };
    let i = k.partition_point(|p| col(p, from) <= v).clamp(1, k.len() - 1);
    let (a, b) = (&k[i - 1], &k[i]);
    let x = ((v - col(a, from)) / (col(b, from) - col(a, from)).max(1e-12)).clamp(0.0, 1.0);
    col(a, 1 - from) + (col(b, 1 - from) - col(a, 1 - from)) * x
}

pub fn timeline_len(speed: &Speed, src_len: Us) -> Us {
    match speed {
        Speed::Constant(1.0) => src_len,
        Speed::Constant(s) => (src_len as f64 / s).round() as Us,
        Speed::Curve(p) => curve_raw_len(p, src_len).round() as Us,
    }
}

pub fn src_offset(speed: &Speed, src_len: Us, local: Us) -> Us {
    match speed {
        Speed::Constant(1.0) => local,
        Speed::Constant(s) => (local as f64 * s).round() as Us,
        Speed::Curve(p) => lookup(&knots(p, src_len), 1, local as f64).round() as Us,
    }
}

pub fn local_of(speed: &Speed, src_len: Us, off: Us) -> Us {
    match speed {
        Speed::Constant(1.0) => off,
        Speed::Constant(s) => (off as f64 / s).round() as Us,
        Speed::Curve(p) => lookup(&knots(p, src_len), 0, off as f64).round() as Us,
    }
}

impl Clip {
    pub fn src_len(&self) -> Us {
        self.src_out.saturating_sub(self.src_in)
    }
    pub fn takes_speed(&self) -> bool {
        !self.source.is_still()
    }
    fn eff_speed(&self) -> Speed {
        if self.takes_speed() {
            self.speed.clone()
        } else {
            Speed::Constant(1.0)
        }
    }
    pub fn len(&self) -> Us {
        timeline_len(&self.eff_speed(), self.src_len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() <= 0
    }
    pub fn end(&self) -> Us {
        self.start.saturating_add(self.len())
    }
    pub fn moment_at(&self, t: Us) -> Us {
        let local = t.saturating_sub(self.start).clamp(0, self.len().max(0));
        let off = src_offset(&self.eff_speed(), self.src_len(), local).clamp(0, self.src_len().max(0));
        if self.reverse {
            self.src_out - off
        } else {
            self.src_in + off
        }
    }
    pub fn time_of_moment(&self, m: Us) -> Option<Us> {
        if m < self.src_in || m > self.src_out {
            return None;
        }
        let off = if self.reverse { self.src_out.checked_sub(m)? } else { m.checked_sub(self.src_in)? };
        self.start.checked_add(local_of(&self.eff_speed(), self.src_len(), off))
    }
    pub(crate) fn keep_view_for(&mut self, a: Us, b: Us, want_len: Option<Us>) {
        let len = self.src_len().max(1);
        let new_src_len = (b - a).max(0);
        if let Speed::Curve(p) = &self.speed {
            let cut = cut_curve(p, a as f64 / len as f64, b as f64 / len as f64);
            self.speed = Speed::Curve(match want_len {
                Some(w) if self.takes_speed() => fit_curve_len(cut, new_src_len, w),
                _ => cut,
            });
        } else if let Some(want) = want_len.filter(|&w| w > 0 && self.takes_speed()) {
            if timeline_len(&self.speed, new_src_len) != want {
                self.speed = Speed::Constant((new_src_len as f64 / want as f64).clamp(SPEED_MIN, SPEED_MAX));
            }
        }
        if self.reverse {
            let out = self.src_out;
            self.src_out = out - a;
            self.src_in = out - b;
        } else {
            let i = self.src_in;
            self.src_in = i + a;
            self.src_out = i + b;
        }
    }
    pub(crate) fn view_offset(&self, local: Us) -> Us {
        src_offset(&self.eff_speed(), self.src_len(), local.clamp(0, self.len())).clamp(0, self.src_len())
    }
    pub(crate) fn plan_curve_split(&self, want_left: Us) -> Option<(Us, Us)> {
        let Speed::Curve(pts) = &self.speed else { return None };
        if !self.takes_speed() || !curve_points_valid(pts) {
            return None;
        }
        let old_src = self.src_len();
        let old_len = self.len();
        if old_src < 2 || old_len < 2 || want_left <= 0 || want_left >= old_len {
            return None;
        }
        let ideal_off = self.view_offset(want_left).clamp(1, old_src - 1);
        let interval = |off: Us| -> Option<(Us, Us)> {
            if off < 1 || off >= old_src {
                return None;
            }
            let (l_min, l_max) = curve_len_bounds(off);
            let (r_min, r_max) = curve_len_bounds(old_src - off);
            let lo = 1.max(l_min).max(old_len - r_max);
            let hi = (old_len - 1).min(l_max).min(old_len - r_min);
            (lo <= hi).then_some((lo, hi))
        };

        let (l_s_lo, l_s_hi) = curve_src_bounds(want_left);
        let (r_s_lo, r_s_hi) = curve_src_bounds(old_len - want_left);
        let off_lo = 1.max(l_s_lo).max(old_src.saturating_sub(r_s_hi));
        let off_hi = (old_src - 1).min(l_s_hi).min(old_src.saturating_sub(r_s_lo));
        if off_lo <= off_hi {
            let off = ideal_off.clamp(off_lo, off_hi);
            if let Some((lo, hi)) = interval(off) {
                if want_left >= lo && want_left <= hi {
                    return Some((off, want_left));
                }
            }
        }

        let raw_lo = |off: Us| -> Us {
            let (l_min, _) = curve_len_bounds(off);
            let (_, r_max) = curve_len_bounds(old_src - off);
            1.max(l_min).max(old_len - r_max)
        };
        let raw_hi = |off: Us| -> Us {
            let (_, l_max) = curve_len_bounds(off);
            let (r_min, _) = curve_len_bounds(old_src - off);
            (old_len - 1).min(l_max).min(old_len - r_min)
        };

        let mut lo = 1;
        let mut hi = old_src - 1;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if raw_lo(mid) >= want_left {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let anchor_lo = lo;

        let mut lo = 1;
        let mut hi = old_src - 1;
        while lo < hi {
            let mid = lo + (hi - lo + 1) / 2;
            if raw_hi(mid) <= want_left {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let anchor_hi = lo;

        let anchors = [
            anchor_lo,
            anchor_hi,
            ideal_off,
            l_s_lo.clamp(1, old_src - 1),
            old_src.saturating_sub(r_s_lo).clamp(1, old_src - 1),
            1,
            old_src - 1,
        ];
        let mut best: Option<((Us, Us), Us, Us)> = None;
        for anchor in anchors {
            let start = anchor.saturating_sub(12).max(1);
            let end = anchor.saturating_add(12).min(old_src - 1);
            for off in start..=end {
                let Some((i_lo, i_hi)) = interval(off) else { continue };
                let left_len = want_left.clamp(i_lo, i_hi);
                let score = ((left_len - want_left).abs(), (off - ideal_off).abs());
                if best.is_none_or(|(b, _, _)| score < b) {
                    best = Some((score, off, left_len));
                }
            }
        }
        best.map(|(_, off, left_len)| (off, left_len))
    }
    pub(crate) fn plan_constant_split(&self, want_left: Us) -> Option<(Us, Us, Us)> {
        let speed = self.eff_speed();
        let Speed::Constant(s) = speed else { return None };
        let (n, len) = (self.src_len(), self.len());
        if n < 2 || len < 2 || want_left <= 0 || want_left >= len {
            return None;
        }
        let tl = |r: Us| timeline_len(&speed, r);
        let ideal = self.view_offset(want_left).clamp(1, n - 1);
        let reach = if s >= 1.0 { s.ceil() as Us + 2 } else { 2048 };
        let mut best: Option<((bool, Us, Us, Us), (Us, Us, Us))> = None;
        for o1 in (ideal - reach).max(1)..=ideal.saturating_add(reach).min(n - 1) {
            let left = tl(o1);
            if left < 1 || left >= len {
                continue;
            }
            let guess = ((len - left) as f64 * s).round() as Us;
            for r in [guess, guess - 1, guess.saturating_add(1)] {
                let o2 = n - r;
                if !(1..n).contains(&o2) || tl(r) != len - left {
                    continue;
                }
                let key = (left > want_left, (left - want_left).abs(), (o2 - o1).abs(), (o1 - ideal).abs());
                if best.is_none_or(|(k, _)| key < k) {
                    best = Some((key, (o1, o2, left)));
                }
            }
        }
        let aligned = best.map(|(_, v)| v);
        if s >= 1.0 || aligned.is_some_and(|(_, _, left)| left <= want_left) {
            return aligned;
        }
        let min_src = |t: Us| 1 + (t - 1) / 10;
        let lo = min_src(want_left);
        let hi = n - min_src(len - want_left);
        if lo > hi {
            return aligned;
        }
        let off = ideal.clamp(lo, hi);
        Some((off, off, want_left))
    }
    pub(crate) fn constant_src_for(&self, want_len: Us, cover: bool) -> Us {
        let speed = self.eff_speed();
        let s = if let Speed::Constant(s) = speed { s } else { 1.0 };
        let tl = |r: Us| timeline_len(&speed, r);
        if s == 1.0 {
            return want_len.max(1);
        }
        let guess = (want_len as f64 * s).round() as Us;
        let near = [guess, guess - 1, guess.saturating_add(1), guess - 2, guess.saturating_add(2)].into_iter().filter(|&r| r >= 1);
        near.clone()
            .find(|&r| tl(r) == want_len)
            .or_else(|| if cover { near.filter(|&r| tl(r) >= want_len).min() } else { near.filter(|&r| tl(r) <= want_len).max() })
            .unwrap_or(guess)
            .max(1)
    }
    pub(crate) fn plan_curve_trim(&self, trim_head: bool, want_len: Us) -> Option<(Us, Us)> {
        let Speed::Curve(pts) = &self.speed else { return None };
        if !self.takes_speed() || !curve_points_valid(pts) {
            return None;
        }
        let old_src = self.src_len();
        let old_len = self.len();
        if old_src <= 0 || want_len <= 0 || want_len > old_len {
            return None;
        }
        let (s_lo, s_hi) = curve_src_bounds(want_len);
        let min_src = 1.max(s_lo);
        let max_src = old_src.min(s_hi);
        if min_src > max_src {
            return None;
        }
        if trim_head {
            let cut_time = old_len - want_len;
            let ideal_off = self.view_offset(cut_time);
            let min_off = old_src - max_src;
            let max_off = old_src - min_src;
            let off = ideal_off.clamp(min_off, max_off);
            Some((off, old_src))
        } else {
            let ideal_new_src = self.view_offset(want_len);
            let new_src = ideal_new_src.clamp(min_src, max_src);
            Some((0, new_src))
        }
    }
    pub(crate) fn fit_curve_to(&mut self, want_len: Us) {
        if !self.takes_speed() {
            return;
        }
        let src_len = self.src_len();
        if let Speed::Curve(pts) = &self.speed {
            self.speed = Speed::Curve(fit_curve_len(pts.clone(), src_len, want_len));
        }
    }
}
