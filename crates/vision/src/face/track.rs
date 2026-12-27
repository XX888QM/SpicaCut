
use super::{FaceBox, Region};

pub fn iou(a: &FaceBox, b: &FaceBox) -> f64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w * h / (a.w * a.h + b.w * b.h - w * h) } else { 0.0 }
}
fn join2(a: &FaceBox, b: &FaceBox) -> FaceBox {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    FaceBox { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y, conf: a.conf.max(b.conf) }
}
fn inside(p: &FaceBox, b: &FaceBox) -> bool {
    let (x, y) = (p.x + p.w / 2.0, p.y + p.h / 2.0);
    x > b.x && x < b.x + b.w && y > b.y && y < b.y + b.h
}
pub fn grown(b: &FaceBox, k: f64) -> FaceBox {
    FaceBox { x: b.x - b.w * (k - 1.0) / 2.0, y: b.y - b.h * (k - 1.0) / 2.0, w: b.w * k, h: b.h * k, conf: b.conf }
}

fn overlap_of_smaller(a: &FaceBox, b: &FaceBox) -> f64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w * h / (a.w * a.h).min(b.w * b.h) } else { 0.0 }
}

pub fn merged(found: &[FaceBox]) -> Vec<FaceBox> {
    let mut sorted = found.to_vec();
    sorted.sort_by(|a, b| b.conf.total_cmp(&a.conf));
    let mut out: Vec<FaceBox> = vec![];
    'next: for mut b in sorted {
        let mut slot = out.len();
        while let Some(i) = out.iter().position(|o| iou(o, &b) > 0.35 || overlap_of_smaller(o, &b) > 0.7) {
            if b.conf == 0.0 {
                continue 'next;
            }
            b = join2(&out.remove(i), &b);
            slot = slot.min(i);
        }
        if b.conf == 0.0 && out.iter().any(|o| inside(o, &b) || inside(&b, o)) {
            continue;
        }
        out.insert(slot, b);
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub from: usize,
    pub to: usize,
    pub points: Vec<(usize, FaceBox)>,
}

pub fn face_tracks(frames: &[Vec<FaceBox>], fps: f64, cuts: &[usize], sure: f64) -> Vec<Track> {
    let mut starts = vec![0];
    starts.extend(cuts.iter().copied().filter(|&c| c > 0 && c < frames.len()));
    starts.push(frames.len());
    let mut out = vec![];
    for s in starts.windows(2) {
        let (a, z) = (s[0], s[1]);
        let mut tracks: Vec<Vec<(usize, FaceBox)>> = vec![];
        for (k, list) in frames.iter().enumerate().take(z).skip(a) {
            let mut free: Vec<usize> = (0..tracks.len()).filter(|&i| (k - tracks[i].last().unwrap().0) as f64 <= fps * 2.0).collect();
            for b in merged(list) {
                let mut best: Option<usize> = None;
                let mut near = f64::INFINITY;
                for (fi, &t) in free.iter().enumerate() {
                    let l = tracks[t].last().unwrap().1;
                    let (size, tall) = (l.w.max(b.w), l.h.max(b.h));
                    let d = ((l.x + l.w / 2.0 - b.x - b.w / 2.0) / size).hypot((l.y + l.h / 2.0 - b.y - b.h / 2.0) / tall);
                    if d < near && d < 1.2 {
                        near = d;
                        best = Some(fi);
                    }
                }
                match best {
                    Some(fi) => tracks[free.remove(fi)].push((k, b)),
                    None => tracks.push(vec![(k, b)]),
                }
            }
        }
        for t in tracks {
            let top = t.iter().map(|p| p.1.conf).fold(f64::MIN, f64::max);
            if t.len() < 3 && top < sure {
                continue;
            }
            out.push(Track { from: a, to: z, points: t });
        }
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ride {
    pub ahead: Vec<Option<FaceBox>>,
    pub behind: Vec<Option<FaceBox>>,
}

pub fn shots(count: usize, cuts: &[usize]) -> Vec<usize> {
    let mut s = 0;
    (0..count)
        .map(|k| {
            if k > 0 && cuts.contains(&k) {
                s += 1;
            }
            s
        })
        .collect()
}

pub fn oval(b: &FaceBox) -> Region {
    let (cx, cy, rx, ry) = (b.x + b.w / 2.0, b.y + b.h * 0.42, b.w * 0.92, b.h);
    Region { x: cx - rx, y: cy - ry, w: 2.0 * rx, h: 2.0 * ry, oval: true }
}

pub fn face_frames(count: usize, tracks: &[Track], fps: f64, cuts: &[usize], rides: &[Ride]) -> Vec<Vec<Region>> {
    let pad = (fps * 0.3).round() as usize;
    let shot = shots(count, cuts);
    let mut out = vec![vec![]; count];
    for (i, t) in tracks.iter().enumerate() {
        let mut mine: Vec<Vec<FaceBox>> = vec![vec![]; count];
        let ride = rides.get(i).cloned().unwrap_or_default();
        let (first, last) = (t.points[0], *t.points.last().unwrap());
        for (end, way, rows) in [(last, 1i64, &ride.ahead), (first, -1i64, &ride.behind)] {
            let mut n = 1usize;
            loop {
                let k = end.0 as i64 + way * n as i64;
                if k < t.from as i64 || k >= t.to as i64 {
                    break;
                }
                let k = k as usize;
                if n <= pad {
                    mine[k].push(grown(&end.1, 1.15));
                }
                match rows.get(n) {
                    Some(Some(r)) if r.conf >= 0.5 => mine[k].push(grown(&FaceBox { conf: 0.0, ..*r }, 1.1)),
                    _ if n > pad => break,
                    _ => {}
                }
                n += 1;
            }
        }
        for (j, &(k, b)) in t.points.iter().enumerate() {
            mine[k].push(b);
            if let Some(&(nk, nb)) = t.points.get(j + 1) {
                for (g, list) in mine.iter_mut().enumerate().take(nk).skip(k + 1) {
                    let u = (g - k) as f64 / (nk - k) as f64;
                    let m = |p: f64, q: f64| p + (q - p) * u;
                    list.push(grown(&FaceBox { x: m(b.x, nb.x), y: m(b.y, nb.y), w: m(b.w, nb.w), h: m(b.h, nb.h), conf: 0.0 }, 1.2));
                }
            }
        }
        for k in 0..count {
            let near = (k.saturating_sub(2)..(k + 3).min(count)).filter(|&j| shot[j] == shot[k]).flat_map(|j| mine[j].iter());
            if let Some(u) = near.copied().reduce(|a, b| join2(&a, &b)) {
                out[k].push(oval(&u));
            }
        }
    }
    out
}

pub fn mask_frame(w: usize, h: usize, regions: &[Region]) -> Vec<u8> {
    let mut m = vec![0u8; w * h];
    let (fw, fh) = (w as f64, h as f64);
    for r in regions {
        if r.oval {
            let (cx, cy, rx, ry) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 2.0, r.h / 2.0);
            let y0 = ((cy - ry) * fh).floor().max(0.0) as usize;
            let y1 = ((cy + ry) * fh).ceil().min(fh) as usize;
            for y in y0..y1 {
                let v = ((y as f64 + 0.5) / fh - cy) / ry;
                let half = rx * (1.0 - v * v).max(0.0).sqrt();
                let x0 = ((cx - half) * fw).floor().max(0.0) as usize;
                let x1 = ((cx + half) * fw).ceil().min(fw) as usize;
                if x1 > x0 {
                    m[y * w + x0..y * w + x1].fill(255);
                }
            }
        } else {
            let x0 = ((r.x * fw).floor() - 1.0).max(0.0) as usize;
            let x1 = ((r.x + r.w) * fw).ceil().add(1.0).min(fw) as usize;
            let y0 = ((r.y * fh).floor() - 1.0).max(0.0) as usize;
            let y1 = ((r.y + r.h) * fh).ceil().add(1.0).min(fh) as usize;
            for y in y0..y1 {
                if x1 > x0 {
                    m[y * w + x0..y * w + x1].fill(255);
                }
            }
        }
    }
    m
}
use std::ops::Add;

pub fn covered(m: &[u8], w: usize, h: usize, b: &FaceBox) -> bool {
    for u in [0.02, 0.5, 0.98] {
        for v in [0.02, 0.5, 0.98] {
            let (x, y) = (b.x + b.w * u, b.y + b.h * v);
            if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
                continue;
            }
            if m[(y * h as f64) as usize * w + (x * w as f64) as usize] == 0 {
                return false;
            }
        }
    }
    true
}
