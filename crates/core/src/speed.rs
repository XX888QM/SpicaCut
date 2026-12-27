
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_speed_maps_both_ways() {
        let s = Speed::Constant(2.0);
        assert_eq!(timeline_len(&s, 10_000_000), 5_000_000);
        assert_eq!(src_offset(&s, 10_000_000, 1_000_000), 2_000_000);
        assert_eq!(local_of(&s, 10_000_000, 2_000_000), 1_000_000);
    }

    #[test]
    fn curve_maps_both_ways_and_is_monotonic() {
        let pts = normalize_curve(&[[0.0, 1.0], [0.5, 4.0], [1.0, 1.0]]).unwrap();
        let s = Speed::Curve(pts.clone());
        let src = 10_000_000;
        let total = timeline_len(&s, src);
        assert!(total < src && total > src / 4, "曲线加速后变短：{total}");
        assert_eq!(timeline_len(&Speed::Curve(vec![[0.0, 1.0], [1.0, 1.0]]), src), src);
        let mut last = -1;
        for i in 0..=100 {
            let local = total * i / 100;
            let off = src_offset(&s, src, local);
            assert!(off >= last);
            last = off;
            assert!((local_of(&s, src, off) - local).abs() <= 2, "来回换算误差");
        }
        assert_eq!(src_offset(&s, src, total), src);
        assert!((curve_speed_at(&[[0.0, 1.0], [1.0, 4.0]], 0.5) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn cut_curve_keeps_shape() {
        let pts = vec![[0.0, 1.0], [0.5, 4.0], [1.0, 1.0]];
        let half = cut_curve(&pts, 0.0, 0.5);
        assert_eq!(half.first().unwrap()[1], 1.0);
        assert!((half.last().unwrap()[1] - 4.0).abs() < 1e-9);
        assert!(normalize_curve(&[]).is_err());
    }

    #[test]
    fn splitting_and_trimming_curve_clip_next_to_neighbor_never_drifts_or_overlaps() {
        use crate::{apply, model::*, time::Fps, Op};
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings.magnet = false;
        let mut pip = Track::new(Id("pip".into()), TrackKind::Video);
        let curve = normalize_curve(&[[0.0, 0.5], [0.35, 3.8], [0.7, 0.4], [1.0, 2.5]]).unwrap();
        let mut c1 = Clip::new(Id("c1".into()), Source::Video { path: "a.mp4".into(), duration: Some(20_000_000) }, 0, 0, 10_000_000);
        c1.speed = Speed::Curve(curve);
        let total = c1.len();
        let c2 = Clip::new(Id("c2".into()), Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) }, total, 0, 3_000_000);
        pip.clips = vec![c1, c2];
        p.tracks.push(pip);

        let cut1 = total / 3;
        let cut2 = total * 2 / 3;
        p = apply(&p, &[Op::Split { clip: Id("c1".into()), at: cut1 }]).unwrap().project;
        let right_id = p.tracks[1].clips[1].id.clone();
        assert_eq!(p.tracks[1].clips[0].end() + p.tracks[1].clips[1].len(), total);
        p = apply(&p, &[Op::Split { clip: right_id, at: cut2 }]).unwrap().project;
        assert_eq!(p.tracks[1].clips[2].end(), total);
        p = apply(&p, &[Op::CutRange { start: cut1 + 50_000, end: cut2 - 50_000 }]).unwrap().project;
        assert!(p.tracks[1].clips.windows(2).all(|w| w[0].end() <= w[1].start));
    }

    #[test]
    fn fast_ends_preset_and_extreme_curve_splits_preserve_endpoint_duration_and_transition() {
        use crate::{apply, model::*, time::Fps, Op};

        let presets: &[&[[f64; 2]]] = &[
            &[[0.0, 4.0], [0.25, 0.6], [0.75, 0.6], [1.0, 4.0]],
            &[[0.0, 0.6], [0.18, 0.6], [0.32, 4.0], [0.46, 4.0], [0.58, 0.5], [0.7, 0.5], [0.82, 3.0], [1.0, 3.0]],
            &[[0.0, 1.0], [0.2, 5.0], [0.36, 5.0], [0.46, 0.4], [0.62, 0.4], [0.72, 5.0], [0.86, 5.0], [1.0, 1.0]],
            &[[0.0, 10.0], [0.25, 0.1], [0.75, 0.1], [1.0, 10.0]],
            &[[0.0, 0.1], [0.5, 10.0], [1.0, 0.1]],
        ];

        for (pi, raw) in presets.iter().enumerate() {
            let curve = normalize_curve(raw).unwrap();
            let mut base = Project::new(1080, 1920, Fps::new(30, 1));
            base.settings.magnet = false;
            let mut track = Track::new(Id("v2".into()), TrackKind::Video);
            let mut c1 = Clip::new(
                Id("c1".into()),
                Source::Video { path: "a.mp4".into(), duration: Some(20_000_000) },
                0,
                0,
                10_000_000,
            );
            c1.speed = Speed::Curve(curve);
            let total = c1.len();
            let mut c2 = Clip::new(
                Id("c2".into()),
                Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) },
                total,
                0,
                3_000_000,
            );
            c2.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
            track.clips = vec![c1, c2];
            base.tracks.push(track);

            let mut cuts: Vec<Us> = (1..200).map(|k| total * k / 200).collect();
            cuts.extend([1, 5, 50, total - 50, total - 5, total - 1]);
            for at in cuts {
                if at <= 0 || at >= total {
                    continue;
                }
                let after = apply(&base, &[Op::Split { clip: Id("c1".into()), at }])
                    .unwrap_or_else(|e| panic!("预设 #{pi} 在 at={at}/{total} 分割失败：{e}"))
                    .project;
                let clips = &after.tracks[1].clips;
                assert_eq!(clips.len(), 3);
                assert_eq!(
                    clips[0].len() + clips[1].len(),
                    total,
                    "预设 #{pi} 在 at={at}/{total} 分割后总时长发生漂移：left={} right={} total={total}",
                    clips[0].len(),
                    clips[1].len()
                );
                assert_eq!(clips[1].end(), clips[2].start, "右半段结尾必须仍紧贴下一段开头");
                assert!(
                    clips[2].transition.is_some(),
                    "预设 #{pi} 在 at={at}/{total} 分割后下一段转场丢失"
                );
            }
        }
    }

    fn assert_valid_curve(speed: &Speed) {
        let Speed::Curve(pts) = speed else { panic!("期望曲线变速，实际：{speed:?}") };
        assert!(pts.len() >= 2, "曲线至少需要 2 个控制点");
        assert_eq!(pts[0][0], 0.0, "起点控制点必须是 0.0");
        assert_eq!(pts[pts.len() - 1][0], 1.0, "终点控制点必须是 1.0");
        for p in pts {
            assert!(p[0].is_finite() && p[1].is_finite(), "曲线点必须是有限数：{p:?}");
            assert!(
                (CURVE_MIN..=CURVE_MAX).contains(&p[1]),
                "曲线倍速越界：{p:?}（允许 {CURVE_MIN}..={CURVE_MAX}）"
            );
        }
        assert!(pts.windows(2).all(|w| w[0][0] <= w[1][0]), "曲线控制点位置必须非递减");
    }

    fn build_non_magnet_curve_project(
        curve_pts: &[[f64; 2]],
        src_in: Us,
        src_out: Us,
        duration: Us,
        start: Us,
        reverse: bool,
    ) -> (crate::model::Project, Us, Us) {
        use crate::model::*;
        use crate::time::Fps;

        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings.magnet = false;
        let mut c1 = Clip::new(
            Id("c1".into()),
            Source::Video { path: "a.mp4".into(), duration: Some(duration) },
            start,
            src_in,
            src_out,
        );
        c1.speed = Speed::Curve(normalize_curve(curve_pts).unwrap());
        c1.reverse = reverse;
        let total = c1.len();
        let end = c1.end();
        let mut c2 = Clip::new(
            Id("c2".into()),
            Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) },
            end,
            0,
            3_000_000,
        );
        c2.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
        let far_start = end + 10_000_000;
        let c3 = Clip::new(
            Id("c3".into()),
            Source::Video { path: "c.mp4".into(), duration: Some(10_000_000) },
            far_start,
            0,
            2_000_000,
        );
        p.tracks[0].clips = vec![c1, c2, c3];
        (p, total, far_start)
    }

    #[test]
    fn slow_tail_curve_split_at_20s_preserves_end_and_transition() {
        use crate::{apply, model::Id, Op};

        for reverse in [false, true] {
            let (base, total, far_start) = build_non_magnet_curve_project(
                &[[0.0, 1.0], [0.25, 0.1], [1.0, 0.1]],
                0,
                10_000_000,
                10_000_000,
                0,
                reverse,
            );
            assert_eq!(total, 85_666_564, "基准原长应为 85666564us");

            let after = apply(&base, &[Op::Split { clip: Id("c1".into()), at: 20_000_000 }])
                .unwrap_or_else(|e| panic!("reverse={reverse} 在 20s 分割失败：{e}"))
                .project;
            let clips = &after.tracks[0].clips;
            assert_eq!(clips.len(), 4);
            let (left, right, next, far) = (&clips[0], &clips[1], &clips[2], &clips[3]);
            assert_eq!(left.start, 0);
            assert_eq!(left.len(), 20_000_000, "reverse={reverse} 左段应精确为 20s");
            assert_eq!(right.start, 20_000_000);
            assert_eq!(right.len(), 65_666_564, "reverse={reverse} 右段应精确为 65666564us");
            assert_eq!(left.len() + right.len(), total);
            assert_eq!(right.end(), total);
            assert_eq!(next.start, total, "不能挪动后续片段");
            assert_eq!(
                next.transition.as_ref().map(|t| t.duration),
                Some(500_000),
                "reverse={reverse} 后续 0.5s 叠化转场不能丢失"
            );
            assert_eq!(far.start, far_start, "不能悄悄挪动远处片段");
            assert_eq!(left.src_len() + right.src_len(), 10_000_000, "源素材总长守恒");
            if reverse {
                assert_eq!(left.src_out, 10_000_000);
                assert_eq!(left.src_in, right.src_out, "倒放源素材必须连续");
                assert_eq!(right.src_in, 0);
            } else {
                assert_eq!(left.src_in, 0);
                assert_eq!(left.src_out, right.src_in, "正放源素材必须连续");
                assert_eq!(right.src_out, 10_000_000);
            }
            assert_valid_curve(&left.speed);
            assert_valid_curve(&right.speed);

            let right_id = right.id.clone();
            let right_start = right.start;
            for delta in [1, 66_667, right.len() - 1] {
                let again = apply(&after, &[Op::Split { clip: right_id.clone(), at: right_start + delta }])
                    .unwrap_or_else(|e| panic!("reverse={reverse} 二次分割 delta={delta} 失败：{e}"))
                    .project;
                let cs = &again.tracks[0].clips;
                assert_eq!(cs.len(), 5);
                assert_eq!(cs[0].len() + cs[1].len() + cs[2].len(), total);
                assert_eq!(cs[0].end(), cs[1].start);
                assert_eq!(cs[1].end(), cs[2].start);
                assert_eq!(cs[2].end(), total);
                assert_eq!(cs[3].start, total);
                assert!(cs[3].transition.is_some(), "二次分割后转场不能丢失");
                assert_eq!(cs[4].start, far_start);
                assert_eq!(cs[0].src_len() + cs[1].src_len() + cs[2].src_len(), 10_000_000);
                if reverse {
                    assert_eq!(cs[0].src_in, cs[1].src_out);
                    assert_eq!(cs[1].src_in, cs[2].src_out);
                } else {
                    assert_eq!(cs[0].src_out, cs[1].src_in);
                    assert_eq!(cs[1].src_out, cs[2].src_in);
                }
                assert_valid_curve(&cs[1].speed);
                assert_valid_curve(&cs[2].speed);
            }
        }
    }

    #[test]
    fn flat_extreme_curves_split_at_substep_points_preserve_end_and_transition() {
        use crate::{apply, model::Id, Op};

        for reverse in [false, true] {
            let (base, total, far_start) = build_non_magnet_curve_project(
                &[[0.0, 0.1], [1.0, 0.1]],
                0,
                10_000_000,
                10_000_000,
                0,
                reverse,
            );
            assert_eq!(total, 100_000_000);

            for &(at, expect_cut) in &[
                (66_667, 66_670),
                (66_663, 66_660),
                (33_333, 33_330),
                (1, 10),
                (total - 1, total - 10),
            ] {
                let after = apply(&base, &[Op::Split { clip: Id("c1".into()), at }])
                    .unwrap_or_else(|e| panic!("0.1x reverse={reverse} at={at} 分割失败：{e}"))
                    .project;
                let clips = &after.tracks[0].clips;
                assert_eq!(clips.len(), 4);
                let (left, right, next, far) = (&clips[0], &clips[1], &clips[2], &clips[3]);
                assert_eq!(left.start, 0);
                assert_eq!(left.end(), expect_cut, "0.1x reverse={reverse} at={at} 应落到最近可达微秒切点");
                assert_eq!(right.start, expect_cut);
                assert_eq!(left.len() + right.len(), total);
                assert_eq!(right.end(), total);
                assert_eq!(next.start, total);
                assert_eq!(far.start, far_start);
                assert!(
                    next.transition.is_some(),
                    "0.1x reverse={reverse} at={at} 分割后转场丢失"
                );
                assert_eq!(left.src_len() + right.src_len(), 10_000_000);
                if reverse {
                    assert_eq!(left.src_in, right.src_out);
                } else {
                    assert_eq!(left.src_out, right.src_in);
                }
                assert_valid_curve(&left.speed);
                assert_valid_curve(&right.speed);
            }
        }

        for reverse in [false, true] {
            let (base, total, far_start) = build_non_magnet_curve_project(
                &[[0.0, 10.0], [1.0, 10.0]],
                0,
                10_000_000,
                10_000_000,
                0,
                reverse,
            );
            assert_eq!(total, 1_000_000);
            for at in [1, 33_333, 66_667, total - 66_667, total - 1] {
                let after = apply(&base, &[Op::Split { clip: Id("c1".into()), at }])
                    .unwrap_or_else(|e| panic!("10x reverse={reverse} at={at} 分割失败：{e}"))
                    .project;
                let clips = &after.tracks[0].clips;
                let (left, right, next, far) = (&clips[0], &clips[1], &clips[2], &clips[3]);
                assert_eq!(left.end(), at, "10x 任意微秒切点均精确可达");
                assert_eq!(right.end(), total);
                assert_eq!(left.len() + right.len(), total);
                assert_eq!(next.start, total);
                assert_eq!(far.start, far_start);
                assert!(next.transition.is_some());
                assert_eq!(left.src_len() + right.src_len(), 10_000_000);
                assert_valid_curve(&left.speed);
                assert_valid_curve(&right.speed);
            }
        }

        for &(src_len, v) in &[(2, 0.1), (15, 10.0), (24, 10.0), (29, 10.0), (30, 10.0)] {
            let (base, total, far_start) = build_non_magnet_curve_project(
                &[[0.0, v], [1.0, v]],
                0,
                src_len,
                src_len,
                0,
                false,
            );
            for at in 1..total {
                let after = apply(&base, &[Op::Split { clip: Id("c1".into()), at }])
                    .unwrap_or_else(|e| panic!("极短 src={src_len} v={v} at={at}/{total} 分割失败：{e}"))
                    .project;
                let clips = &after.tracks[0].clips;
                let (left, right, next, far) = (&clips[0], &clips[1], &clips[2], &clips[3]);
                assert_eq!(left.len() + right.len(), total);
                assert_eq!(right.end(), total);
                assert_eq!(left.src_len() + right.src_len(), src_len);
                assert_eq!(left.src_out, right.src_in);
                assert_eq!(next.start, total);
                assert_eq!(far.start, far_start);
                assert_valid_curve(&left.speed);
                assert_valid_curve(&right.speed);
            }
        }
    }

    #[test]
    fn curve_trim_head_tail_extend_and_reverse_preserve_end_and_transition() {
        use crate::{apply, model::Id, Edge, Op};

        let cases: &[(&[[f64; 2]], &[Us])] = &[
            (&[[0.0, 0.1], [1.0, 0.1]], &[1, 9, 10, 66_667, 100_000_000 - 33_333]),
            (&[[0.0, 1.0], [0.25, 0.1], [1.0, 0.1]], &[1, 66_667, 20_000_000, 85_666_564 - 33_333]),
            (&[[0.0, 10.0], [1.0, 10.0]], &[1, 66_667, 1_000_000 - 33_333]),
        ];
        for &(pts, tos) in cases {
            for reverse in [false, true] {
                let (base, total, far_start) = build_non_magnet_curve_project(
                    pts,
                    0,
                    10_000_000,
                    10_000_000,
                    0,
                    reverse,
                );
                for &to in tos {
                    let after = apply(
                        &base,
                        &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to, ripple: false }],
                    )
                    .unwrap_or_else(|e| panic!("裁头失败 pts={pts:?} reverse={reverse} to={to}: {e}"))
                    .project;
                    let clips = &after.tracks[0].clips;
                    let (c1, c2, c3) = (&clips[0], &clips[1], &clips[2]);
                    assert_eq!(c1.start, to);
                    assert_eq!(c1.end(), total, "裁头必须保原末端 pts={pts:?} reverse={reverse} to={to}");
                    assert_eq!(c2.start, total);
                    assert!(
                        c2.transition.is_some(),
                        "裁头后转场丢失 pts={pts:?} reverse={reverse} to={to}"
                    );
                    assert_eq!(c3.start, far_start, "不能挪动远处片段");
                    assert_valid_curve(&c1.speed);
                }

                for &cut_tail in &[1, 66_667, total - 33_333] {
                    let to = total - cut_tail;
                    if to < 33_333 {
                        continue;
                    }
                    let after_nr = apply(
                        &base,
                        &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to, ripple: false }],
                    )
                    .unwrap_or_else(|e| panic!("非波纹裁尾失败 reverse={reverse} to={to}: {e}"))
                    .project;
                    assert_eq!(after_nr.tracks[0].clips[0].start, 0);
                    assert_eq!(after_nr.tracks[0].clips[0].end(), to);
                    assert_eq!(after_nr.tracks[0].clips[1].start, total);
                    assert_eq!(after_nr.tracks[0].clips[2].start, far_start);
                    assert_valid_curve(&after_nr.tracks[0].clips[0].speed);

                    let after_r = apply(
                        &base,
                        &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to, ripple: true }],
                    )
                    .unwrap_or_else(|e| panic!("波纹裁尾失败 reverse={reverse} to={to}: {e}"))
                    .project;
                    assert_eq!(after_r.tracks[0].clips[0].end(), to);
                    assert_eq!(after_r.tracks[0].clips[1].start, to);
                    assert!(after_r.tracks[0].clips[1].transition.is_some(), "波纹裁尾应保留转场");
                    assert_valid_curve(&after_r.tracks[0].clips[0].speed);
                }
            }
        }

        for reverse in [false, true] {
            let (base, total, far_start) = build_non_magnet_curve_project(
                &[[0.0, 0.1], [1.0, 0.1]],
                1_000_000,
                9_000_000,
                10_000_000,
                10_000_000,
                reverse,
            );
            let old_end = 10_000_000 + total;
            for &ext in &[1, 66_663, 66_667] {
                let after = apply(
                    &base,
                    &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to: 10_000_000 - ext, ripple: false }],
                )
                .unwrap_or_else(|e| panic!("拉长片头失败 reverse={reverse} ext={ext}: {e}"))
                .project;
                let (c1, c2, c3) = (&after.tracks[0].clips[0], &after.tracks[0].clips[1], &after.tracks[0].clips[2]);
                assert_eq!(c1.start, 10_000_000 - ext);
                assert_eq!(c1.end(), old_end, "拉长片头必须保原末端");
                assert_eq!(c2.start, old_end);
                assert!(c2.transition.is_some(), "拉长片头不能丢后续转场");
                assert_eq!(c3.start, far_start);
                assert_valid_curve(&c1.speed);

                let after_end = apply(
                    &base,
                    &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to: old_end + ext, ripple: true }],
                )
                .unwrap_or_else(|e| panic!("波纹拉长片尾失败 reverse={reverse} ext={ext}: {e}"))
                .project;
                assert_eq!(after_end.tracks[0].clips[0].end(), old_end + ext);
                assert_eq!(after_end.tracks[0].clips[1].start, old_end + ext);
                assert!(after_end.tracks[0].clips[1].transition.is_some());
                assert_valid_curve(&after_end.tracks[0].clips[0].speed);
            }
        }

        {
            use crate::model::*;
            use crate::time::Fps;

            let (base, total, _) = build_non_magnet_curve_project(
                &[[0.0, 0.1], [1.0, 0.1]],
                0,
                10_000_000,
                10_000_000,
                0,
                false,
            );
            let trimmed = apply(&base, &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to: 1, ripple: false }])
                .unwrap()
                .project;
            let restored = apply(&trimmed, &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to: 0, ripple: false }])
                .unwrap()
                .project;
            assert_eq!(restored.tracks[0].clips[0].start, 0);
            assert_eq!(restored.tracks[0].clips[0].end(), total);
            assert!(restored.tracks[0].clips[1].transition.is_some());

            let mut p = Project::new(1080, 1920, Fps::new(30, 1));
            p.settings.magnet = false;
            let c0 = Clip::new(Id("c0".into()), Source::Video { path: "p.mp4".into(), duration: Some(10_000_000) }, 0, 0, 2_000_000);
            let mut c1 = Clip::new(Id("c1".into()), Source::Video { path: "a.mp4".into(), duration: Some(10_000_000) }, 2_000_000, 0, 10_000_000);
            c1.speed = Speed::Curve(vec![[0.0, 0.1], [1.0, 0.1]]);
            c1.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
            let c1_end = c1.end();
            let mut c2 = Clip::new(Id("c2".into()), Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) }, c1_end, 0, 3_000_000);
            c2.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
            p.tracks[0].clips = vec![c0, c1, c2];

            let q = apply(&p, &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to: 2_000_000 + 66_667, ripple: true }])
                .unwrap()
                .project;
            assert_eq!(q.tracks[0].clips[1].start, 2_000_000);
            assert_eq!(q.tracks[0].clips[1].end(), q.tracks[0].clips[2].start);
            assert!(q.tracks[0].clips[1].transition.is_some(), "波纹裁头应保留前段转场");
            assert!(q.tracks[0].clips[2].transition.is_some(), "波纹裁头应保留后段转场");

            let q = apply(&p, &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to: c1_end - 66_667, ripple: false }])
                .unwrap()
                .project;
            assert_eq!(q.tracks[0].clips[1].start, 2_000_000);
            assert_eq!(q.tracks[0].clips[1].end(), c1_end - 66_667);
            assert!(q.tracks[0].clips[1].transition.is_some(), "非波纹裁尾应保留前段转场");
            assert_eq!(q.tracks[0].clips[2].start, c1_end);
        }
    }

    #[test]
    fn montage_near_full_head_trim_preserves_moment_mapping() {
        use crate::{apply, model::Id, Edge, Op};

        let montage: &[[f64; 2]] = &[
            [0.0, 0.6], [0.18, 0.6], [0.32, 4.0], [0.46, 4.0],
            [0.58, 0.5], [0.7, 0.5], [0.82, 3.0], [1.0, 3.0],
        ];
        for reverse in [false, true] {
            let (base, total, far_start) = build_non_magnet_curve_project(
                montage,
                0,
                60_000_000,
                60_000_000,
                0,
                reverse,
            );
            let orig = &base.tracks[0].clips[0];
            let probes: [Us; 7] = [
                1_000_000,
                6_000_000,
                12_000_000,
                18_000_000,
                24_000_000,
                30_000_000,
                total - 1_000_000,
            ];

            for &(to, max_drift) in &[(1, 10), (33_334, 500)] {
                let after = apply(
                    &base,
                    &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to, ripple: false }],
                )
                .unwrap_or_else(|e| panic!("蒙太奇 reverse={reverse} 裁头 to={to} 失败：{e}"))
                .project;
                let clips = &after.tracks[0].clips;
                let (c1, c2, c3) = (&clips[0], &clips[1], &clips[2]);
                assert_eq!(c1.start, to);
                assert_eq!(c1.end(), total, "蒙太奇裁头必须保原末端");
                assert_eq!(c2.start, total);
                assert!(c2.transition.is_some(), "蒙太奇裁头后转场不能丢失");
                assert_eq!(c3.start, far_start);
                assert_valid_curve(&c1.speed);

                for &t in &probes {
                    let before_m = orig.moment_at(t);
                    let after_m = c1.moment_at(t);
                    let diff = (after_m - before_m).abs();
                    assert!(
                        diff <= max_drift,
                        "蒙太奇 reverse={reverse} to={to} 在 t={t} 处 moment_at 漂移过大：before={before_m} after={after_m} diff={diff} (上限 {max_drift})"
                    );
                }
            }
        }
    }

    #[test]
    fn ramp_curve_trim_has_no_threshold_jump_and_tracks_original_moments() {
        use crate::{apply, model::Id, Edge, Op};

        let ramp: &[[f64; 2]] = &[[0.0, 1.0], [0.5, 4.0], [1.0, 1.0]];
        for reverse in [false, true] {
            let (base, total, far_start) = build_non_magnet_curve_project(
                ramp,
                0,
                60_000_000,
                60_000_000,
                0,
                reverse,
            );
            let orig = &base.tracks[0].clips[0];
            if !reverse {
                assert_eq!(orig.moment_at(17_000_000), 30_787_926);
            }
            let probes = [5_000_000, 12_000_000, 17_000_000, 22_000_000, total - 2_000_000];

            let head_tos = [1, 33_333, 33_334, 566_667, 599_643, 599_644, 2_000_000, 10_000_000];
            let mut prev_step: Option<(Us, Vec<Us>)> = None;
            for to in head_tos {
                let after = apply(
                    &base,
                    &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to, ripple: false }],
                )
                .unwrap_or_else(|e| panic!("斜坡曲线 reverse={reverse} 裁头 to={to} 失败：{e}"))
                .project;
                let clips = &after.tracks[0].clips;
                let (c1, c2, c3) = (&clips[0], &clips[1], &clips[2]);
                assert_eq!(c1.start, to);
                assert_eq!(c1.end(), total);
                assert_eq!(c2.start, total);
                assert!(c2.transition.is_some());
                assert_eq!(c3.start, far_start);
                assert_valid_curve(&c1.speed);

                let mut vals = Vec::with_capacity(probes.len());
                for &t in &probes {
                    if t <= to {
                        continue;
                    }
                    let before_m = orig.moment_at(t);
                    let after_m = c1.moment_at(t);
                    let diff = (after_m - before_m).abs();
                    assert!(
                        diff <= 2_500,
                        "斜坡曲线 reverse={reverse} 裁头 to={to} 在 t={t} 偏移过大：before={before_m} after={after_m} diff={diff}"
                    );
                    vals.push(after_m);
                }
                if let Some((prev_to, prev_vals)) = &prev_step {
                    if to - prev_to == 1 {
                        for (i, (a, b)) in prev_vals.iter().zip(vals.iter()).enumerate() {
                            let jump = (b - a).abs();
                            assert!(
                                jump <= 100,
                                "斜坡曲线 reverse={reverse} 1us 裁头({prev_to}->{to})在探针 #{i} 出现突变：a={a} b={b} jump={jump}"
                            );
                        }
                    }
                }
                prev_step = Some((to, vals));
            }

            let mut prev_tail: Option<(Us, Vec<Us>)> = None;
            for &cut_tail in &[1, 33_333, 33_334, 566_667, 599_643, 599_644, 2_000_000] {
                let to = total - cut_tail;
                let after = apply(
                    &base,
                    &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to, ripple: true }],
                )
                .unwrap_or_else(|e| panic!("斜坡曲线 reverse={reverse} 裁尾 cut={cut_tail} 失败：{e}"))
                .project;
                let clips = &after.tracks[0].clips;
                let (c1, c2) = (&clips[0], &clips[1]);
                assert_eq!((c1.start, c1.end()), (0, to));
                assert_eq!(c2.start, to);
                assert!(c2.transition.is_some());
                assert_valid_curve(&c1.speed);

                let mut vals = Vec::new();
                for &t in &probes {
                    if t >= to {
                        continue;
                    }
                    let before_m = orig.moment_at(t);
                    let after_m = c1.moment_at(t);
                    let diff = (after_m - before_m).abs();
                    assert!(
                        diff <= 2_500,
                        "斜坡曲线 reverse={reverse} 裁尾 cut={cut_tail} 在 t={t} 偏移过大：before={before_m} after={after_m} diff={diff}"
                    );
                    vals.push(after_m);
                }
                if let Some((prev_cut, prev_vals)) = &prev_tail {
                    if cut_tail - prev_cut == 1 {
                        for (i, (a, b)) in prev_vals.iter().zip(vals.iter()).enumerate() {
                            let jump = (b - a).abs();
                            assert!(
                                jump <= 100,
                                "斜坡曲线 reverse={reverse} 1us 裁尾({prev_cut}->{cut_tail})在探针 #{i} 出现突变：a={a} b={b} jump={jump}"
                            );
                        }
                    }
                }
                prev_tail = Some((cut_tail, vals));
            }
        }
    }
}
