
use crate::{js_round, r3, Char, Range};

pub const RATE: usize = 16000;
pub const HOP: f64 = 0.01;
pub const LONG_PAUSE: f64 = 0.8;

fn volume(len: usize, at: impl Fn(usize) -> f32) -> Vec<f32> {
    let n = (RATE as f64 * HOP) as usize;
    (0..len / n)
        .map(|k| {
            let mut sum = 0f64;
            for i in k * n..(k + 1) * n {
                let x = at(i) as f64;
                sum += x * x;
            }
            (20.0 * ((sum / n as f64).sqrt() + 1e-6).log10()) as f32
        })
        .collect()
}

pub(crate) fn tenth(list: &[f64], q: f64, none: f64) -> f64 {
    if list.is_empty() {
        return none;
    }
    let mut v = list.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    v.get((v.len() as f64 * q).floor() as usize).copied().unwrap_or(none)
}

pub fn measure(x: &[f32]) -> Vec<i8> {
    let bands = [
        volume(x.len(), |i| x[i]),
        volume(x.len(), |i| if i > 1 { x[i] - 2.0 * x[i - 1] + x[i - 2] } else { 0.0 }),
    ];
    let mut out = vec![-60i8; bands[0].len()];
    for db in &bands {
        let real: Vec<f64> = db.iter().map(|&d| d as f64).filter(|&d| d > -100.0).collect();
        let floor = tenth(&real, 0.1, -60.0);
        let top = tenth(&real, 0.9, -20.0);
        let th = (floor + 10.0).min((floor + top) / 2.0);
        for (k, o) in out.iter_mut().enumerate() {
            let v = js_round(db[k] as f64 - th).clamp(-128.0, 60.0) as i8;
            *o = (*o).max(v);
        }
    }
    out
}

pub fn levels(x: &[f32]) -> Vec<i8> {
    volume(x.len(), |i| x[i]).iter().map(|&d| js_round((d as f64).max(-120.0)) as i8).collect()
}

pub fn unheard(db: &[i8], chars: &[Char]) -> Vec<Range> {
    let total = db.len() as f64 * HOP;
    let idx = |s: f64| (js_round(s / HOP).max(0.0) as usize).min(db.len());
    let part = |a: f64, b: f64| -> Vec<f64> {
        let (i, j) = (idx(a), idx(b));
        if i >= j { vec![] } else { db[i..j].iter().map(|&d| d as f64).collect() }
    };
    let mut gaps: Vec<Range> = vec![];
    let mut from = 0f64;
    for (s, e) in chars.iter().map(|c| (c.1, c.2)).chain([(total, total)]) {
        if s - from > 0.1 {
            gaps.push((from, s));
        }
        from = from.max(e);
    }
    let real = |l: Vec<f64>| -> Vec<f64> { l.into_iter().filter(|&d| d > -100.0).collect() };
    let speech = tenth(&real(chars.iter().flat_map(|c| part(c.1, c.2)).collect()), 0.6, -20.0);
    let small = real(
        gaps.iter().filter(|(a, b)| *a > 0.0 && b - a < LONG_PAUSE).flat_map(|&(a, b)| part(a + 0.05, b - 0.05)).collect(),
    );
    let floor = tenth(&real(db.iter().map(|&d| d as f64).collect()), 0.1, -90.0)
        .min(if small.len() >= 20 { tenth(&small, 0.1, -60.0) } else { 0.0 });
    let each: Vec<f64> =
        gaps.iter().filter(|(a, b)| b - a > 0.3).map(|&(a, b)| tenth(&part(a + 0.05, b - 0.05), 0.9, -60.0)).collect();
    let back = if each.len() >= 4 { tenth(&each, 0.5, -60.0) } else { -120.0 };
    if speech - floor < 10.0 || speech - back < 8.0 {
        return gaps.into_iter().filter(|(a, b)| b - a > LONG_PAUSE).collect();
    }
    let weak = (speech - 28.0).max(floor + 8.0).max(back + 3.0);
    let strong = (speech - 14.0).max((speech + floor) / 2.0).max(back + 4.0);
    let mut out = vec![];
    for &(a, b) in &gaps {
        let to = (((b - 0.05) / HOP).floor().max(0.0) as usize).min(db.len());
        let (mut s, mut last, mut loud) = (-1i64, -1i64, 0);
        let mut end = |s: &mut i64, loud: &mut i32, last: i64| {
            if *s >= 0 && (*loud >= 20 || last - *s >= 80) {
                out.push((r3(*s as f64 * HOP), r3((last + 1) as f64 * HOP)));
            }
            *s = -1;
            *loud = 0;
        };
        let start = if a > 0.0 { ((a + 0.05) / HOP).ceil() as usize } else { 0 };
        for (i, &d) in db.iter().enumerate().take(to).skip(start) {
            let d = d as f64;
            if d <= weak {
                if s >= 0 && i as i64 - last > 20 {
                    end(&mut s, &mut loud, last);
                }
                continue;
            }
            if s < 0 {
                s = i as i64;
            }
            last = i as i64;
            if d > strong {
                loud += 1;
            }
        }
        end(&mut s, &mut loud, last);
    }
    out
}

#[derive(Clone, Debug)]
pub struct Voice {
    pub m: Vec<i8>,
}

impl Voice {
    pub fn new(m: Vec<i8>) -> Self {
        Voice { m }
    }
    pub fn seconds(&self) -> f64 {
        self.m.len() as f64 * HOP
    }
    pub fn on(&self, a: f64, b: f64) -> f64 {
        let from = (a / HOP).floor().max(0.0) as usize;
        let to = ((b / HOP).ceil().max(0.0) as usize).min(self.m.len());
        (from..to).filter(|&i| self.m[i] > 0).count() as f64 * HOP
    }
    pub fn quiet(&self, a: f64, b: f64, min: f64) -> Vec<Range> {
        let mut out = vec![];
        let to = ((b / HOP + 1e-6).floor().max(0.0) as usize).min(self.m.len());
        let mut i = (a / HOP - 1e-6).ceil().max(0.0) as usize;
        while i < to {
            if self.m[i] > 0 {
                i += 1;
                continue;
            }
            let s = i;
            while i < to && self.m[i] <= 0 {
                i += 1;
            }
            if (i - s) as f64 * HOP >= min - 1e-9 {
                out.push((s as f64 * HOP, i as f64 * HOP));
            }
            i += 1;
        }
        out
    }
    pub fn quiet_default(&self, a: f64, b: f64) -> Vec<Range> {
        self.quiet(a, b, 0.06)
    }
    pub fn lowest(&self, a: f64, b: f64) -> f64 {
        let mut best = js_round(a / HOP).max(0.0) as usize;
        if best >= self.m.len() {
            return a.clamp(0.0, self.seconds());
        }
        let mut i = best;
        while i < self.m.len() && i as f64 <= b / HOP {
            if self.m[i] < self.m[best] {
                best = i;
            }
            i += 1;
        }
        (best as f64 + 0.5) * HOP
    }
}

pub fn refine(chars: &mut [Char], v: &Voice) {
    for c in chars.iter_mut() {
        let q = v.quiet(c.1, c.2, 0.15);
        if let Some(&(qa, qb)) = q.first() {
            if qa <= c.1 + 0.06 && qb < c.2 - 0.04 {
                c.1 = qb;
            }
        }
        if let Some(t) = v.quiet(c.1, c.2, 0.15).into_iter().find(|x| x.0 > c.1 + 0.06) {
            c.2 = t.0;
        }
    }
    for i in 0..chars.len() {
        let next = chars.get(i + 1).map_or(v.seconds(), |n| n.1);
        let stop = next.min(chars[i].2 + 0.35);
        chars[i].2 = v.quiet(chars[i].2, stop, 0.02).first().map_or(stop, |q| q.0);
    }
    for i in 0..chars.len() {
        let prev = (if i > 0 { chars[i - 1].2 } else { 0.0 }).max(chars[i].1 - 0.2);
        if prev < chars[i].1 {
            chars[i].1 = v.quiet(prev, chars[i].1, 0.02).last().map_or(prev, |q| q.1);
        }
        chars[i].1 = r3(chars[i].1);
        chars[i].2 = r3(chars[i].2.max(chars[i].1 + 0.02));
    }
}
