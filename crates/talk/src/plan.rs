
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::marks::{deleted, Cut};
use crate::voice::Voice;
use crate::{r3, Char, Range};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rough {
    pub at: f64,
    pub char: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub ranges: Vec<Range>,
    pub rough: Vec<Rough>,
}

impl Plan {
    pub fn seconds(&self) -> f64 {
        self.ranges.iter().map(|(a, b)| b - a).sum()
    }
}

#[derive(Clone, Copy)]
struct Item {
    k: i64,
    c: Option<(f64, f64)>,
}

const fn mid(c: (f64, f64)) -> f64 {
    (c.0 + c.1) / 2.0
}

fn breath(q: Option<Range>, want: f64) -> f64 {
    let Some(q) = q else { return 0.0 };
    let g = q.1 - q.0;
    if g < 0.12 { g / 2.0 } else { (g - 0.06).min((want / 2.0).max(0.06)) }
}

pub fn plan_cuts(chars: &[Char], live: &[usize], cuts: &[Cut], v: &Voice, joined: impl Fn(usize, usize) -> bool, odd: &[Range]) -> Plan {
    let del = deleted(cuts);
    let mut pauses: HashMap<i64, f64> = HashMap::new();
    for c in cuts {
        if let Some(a) = c.after {
            pauses.insert(a, c.keep.unwrap_or(0.7));
        }
    }
    let mut odd: Vec<Range> = odd.to_vec();
    for c in cuts.iter().filter(|c| c.force) {
        let Some(after) = c.after else { continue };
        let a = if after >= 0 { chars.get(after as usize).map_or(0.0, |c| c.2) } else { 0.0 };
        let b = live.iter().find(|&&k| k as i64 > after).map_or(f64::INFINITY, |&k| chars[k].1);
        odd.retain(|r| r.1 <= a || r.0 >= b);
    }
    let span = |k: usize| (chars[k].1, chars[k].2);
    let mut plan = Plan::default();

    let mut edge = |p: Item, q: Item, run: &[usize]| {
        let (a0, b0, k, n) = (p.c, q.c, p.k, q.k);
        let keep = if k == -2 { None } else { pauses.get(&k).copied() };
        if run.is_empty()
            && (keep.is_none()
                || n == -2
                || (k >= 0 && n >= 0 && !joined(k as usize, n as usize))
                || odd.iter().any(|r| r.0 < b0.map_or(f64::INFINITY, |c| c.0) && r.1 > a0.map_or(0.0, |c| c.1)))
        {
            return;
        }
        let lo = match a0 { None => 0.0, Some(c) if k == -2 => c.1 - 0.05, Some(c) => mid(c) };
        let hi = match b0 { None => v.seconds(), Some(c) if n == -2 => c.0 + 0.05, Some(c) => mid(c) };
        let d1 = run.first().map(|&k| span(k));
        let d2 = run.last().map(|&k| span(k));
        let q1 = a0.and_then(|a| v.quiet_default(lo, d1.map_or(hi, mid)).into_iter().find(|x| x.1 >= a.1 - 0.05));
        let q2 = b0.and_then(|_| v.quiet_default(d2.map_or(lo, mid), hi).last().copied());
        if run.is_empty() && ((a0.is_some() && q1.is_none()) || (b0.is_some() && q2.is_none())) {
            return;
        }
        let gap = [q1, q2].iter().flatten().map(|x| x.1 - x.0).fold(if run.is_empty() { f64::INFINITY } else { 0.6 }, f64::min);
        let want = match keep { None => gap, Some(kp) if !run.is_empty() => kp.min(gap), Some(kp) => kp };
        let mut a = match (a0, q1) {
            (None, _) => 0.0,
            (Some(_), Some(q)) => q.0 + breath(Some(q), want),
            (Some(c), None) => v.lowest(c.1 - 0.04, d1.unwrap_or(c).0 + 0.04),
        };
        let mut b = match (b0, q2) {
            (None, _) => v.seconds(),
            (Some(_), Some(q)) => q.1 - breath(Some(q), want),
            (Some(c), None) => v.lowest(d2.unwrap_or(c).1 - 0.04, c.0 + 0.04),
        };
        if let (Some(first), Some(last)) = (d1, d2) {
            a = a.max(a0.map_or(0.0, |c| c.1)).min(first.0).max(lo);
            b = b.min(b0.map_or(v.seconds(), |c| c.0)).max(last.1).min(hi).min(v.seconds());
        } else if b - a < 0.04 {
            return;
        }
        a = r3(a);
        b = r3(b);
        if b <= a {
            return;
        }
        if k >= 0 && v.on(a - 0.03, a + 0.03) > 0.0 {
            plan.rough.push(Rough { at: a, char: k as usize });
        }
        if n >= 0 && v.on(b - 0.03, b + 0.03) > 0.0 {
            plan.rough.push(Rough { at: b, char: n as usize });
        }
        match plan.ranges.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => plan.ranges.push((a, b)),
        }
    };

    let gap_of = |r: &Range| live.iter().find(|&&k| chars[k].1 >= r.1 - 0.05).map_or(-1, |&k| k as i64);
    let kept: Vec<Range> = odd
        .iter()
        .filter(|r| odd.iter().filter(|o| gap_of(o) == gap_of(r)).map(|o| o.1 - o.0).sum::<f64>() >= 1.0)
        .copied()
        .collect();
    let mut seq: Vec<Item> = live.iter().map(|&k| Item { k: k as i64, c: Some(span(k)) }).collect();
    seq.extend(kept.iter().map(|r| Item { k: -2, c: Some(*r) }));
    seq.sort_by(|a, b| a.c.unwrap().0.total_cmp(&b.c.unwrap().0));
    seq.push(Item { k: -1, c: None });
    let mut was = Item { k: -1, c: None };
    let mut run: Vec<usize> = vec![];
    for i in seq {
        if i.k >= 0 && del.contains(&(i.k as usize)) {
            run.push(i.k as usize);
            continue;
        }
        edge(was, i, &run);
        was = i;
        run.clear();
    }
    plan
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub id: String,
    pub at: f64,
    pub end: f64,
    pub from: f64,
    pub to: f64,
    pub speed: f64,
}

pub fn film_ranges(ranges: &[Range], pieces: &[Piece]) -> Vec<Range> {
    film_ranges_with_chars(ranges, pieces, &[])
}

pub fn film_ranges_with_chars(ranges: &[Range], pieces: &[Piece], chars: &[Char]) -> Vec<Range> {
    let trim = |a: f64, b: f64| b - a < 0.05 && (b <= a || !chars.iter().any(|c| c.1 < b && c.2 > a));
    let mut all: Vec<Range> = pieces
        .iter()
        .flat_map(|p| {
            ranges.iter().filter_map(move |&(a, b)| {
                let (x, y) = (a.max(p.from), b.min(p.to));
                if y - x < 0.001 {
                    return None;
                }
                let s = if trim(p.from, x) { p.at } else { p.at + (x - p.from) / p.speed };
                let e = if trim(y, p.to) { p.end } else { p.at + (y - p.from) / p.speed };
                Some((s, e))
            })
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Range> = vec![];
    for r in all {
        match out.last_mut() {
            Some(l) if r.0 <= l.1 + 0.001 => l.1 = l.1.max(r.1),
            _ => out.push((r3(r.0), r3(r.1))),
        }
    }
    out
}

pub fn shift(cuts: &[Range], t: f64) -> f64 {
    cuts.iter().fold(t, |x, &(a, b)| x - (t.min(b) - a).max(0.0))
}
