
pub mod follow;
pub mod mesh;
pub mod points;
pub mod track;
pub mod yunet;

use crate::ffmpeg::{Facts, Frames, cuts_in, facts};
use crate::{Ctx, Error, Reporter, Result, Us, fail, sec};
use follow::Thumbs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use track::{Ride, covered, face_frames, face_tracks, grown, mask_frame, merged};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FaceBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub conf: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub oval: bool,
}

pub const SURE: f64 = 0.6;

pub trait FaceDetector {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> Result<Vec<FaceBox>>;
    fn detect_turned(&mut self, _bgr: &[u8], _w: usize, _h: usize) -> Result<Vec<FaceBox>> {
        Ok(vec![])
    }
    fn sure(&self) -> f64 {
        SURE
    }
    fn zooms(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FacePlan {
    pub rate: String,
    pub fps: f64,
    pub count: usize,
    pub w: u32,
    pub h: u32,
    pub cuts: Vec<usize>,
    pub regions: Vec<Vec<Region>>,
    pub cell: u32,
    pub found: Vec<Vec<FaceBox>>,
    pub bigger: f64,
    #[serde(default)]
    pub picked: Vec<Vec<Region>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    pub at: Us,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PickReport {
    pub at: Us,
    pub from: Option<usize>,
    pub to: Option<usize>,
    pub lost: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MaskSpec {
    pub faces: bool,
    #[serde(default)]
    pub picks: Vec<Pick>,
}

impl MaskSpec {
    pub fn add_pick(&mut self, p: Pick) {
        let near = |q: &Pick| (q.at - p.at).abs() <= 200_000 && (q.x + q.w / 2.0 - p.x - p.w / 2.0).abs() <= p.w / 2.0 && (q.y + q.h / 2.0 - p.y - p.h / 2.0).abs() <= p.h / 2.0;
        self.picks.retain(|q| !near(q));
        self.picks.push(p);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeakReport {
    pub ok: bool,
    pub frames: usize,
    pub fps: f64,
    pub masked: usize,
    pub bad: Vec<usize>,
    pub bad_times: Vec<Us>,
    pub rounds: usize,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub picks: Vec<PickReport>,
}

pub fn look_size(w: u32, h: u32) -> (usize, usize) {
    let k = (1280.0 / w.max(h) as f64).min(1.0);
    let four = |n: f64| 4usize.max((n / 4.0).round() as usize * 4);
    (four(w as f64 * k), four(h as f64 * k))
}

fn dots(bgr: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 * 36 * 3);
    for gy in 0..36 {
        for gx in 0..64 {
            let (x0, x1, y0, y1) = (gx * w / 64, ((gx + 1) * w / 64).max(gx * w / 64 + 1), gy * h / 36, ((gy + 1) * h / 36).max(gy * h / 36 + 1));
            let mut s = [0u32; 3];
            let mut n = 0;
            for y in (y0..y1).step_by(2) {
                for x in (x0..x1).step_by(2) {
                    let p = (y * w + x) * 3;
                    for c in 0..3 {
                        s[c] += bgr[p + c] as u32;
                    }
                    n += 1;
                }
            }
            out.extend(s.map(|v| (v / n.max(1)) as u8));
        }
    }
    out
}

pub fn to_look(rgba: &[u8], w: usize, h: usize, lw: usize, lh: usize) -> Vec<u8> {
    if (w, h) == (lw, lh) {
        return crate::ffmpeg::from_rgba(rgba, "bgr24");
    }
    let mut out = vec![0u8; lw * lh * 3];
    let (sx, sy) = (w as f64 / lw as f64, h as f64 / lh as f64);
    let xs: Vec<(usize, usize, f32)> = (0..lw)
        .map(|x| {
            let f = ((x as f64 + 0.5) * sx - 0.5).clamp(0.0, (w - 1) as f64);
            (f as usize * 4, (f as usize + 1).min(w - 1) * 4, (f - f.floor()) as f32)
        })
        .collect();
    for y in 0..lh {
        let f = ((y as f64 + 0.5) * sy - 0.5).clamp(0.0, (h - 1) as f64);
        let (r0, r1, fy) = (&rgba[f as usize * w * 4..], &rgba[(f as usize + 1).min(h - 1) * w * 4..], (f - f.floor()) as f32);
        for (x, &(a, b, fx)) in xs.iter().enumerate() {
            for c in 0..3 {
                let v = (r0[a + c] as f32 * (1.0 - fx) + r0[b + c] as f32 * fx) * (1.0 - fy) + (r1[a + c] as f32 * (1.0 - fx) + r1[b + c] as f32 * fx) * fy;
                out[(y * lw + x) * 3 + 2 - c] = v.round() as u8;
            }
        }
    }
    out
}

struct Looker {
    k: usize,
    w: usize,
    h: usize,
    sure: f64,
    last: Option<Vec<u8>>,
    diff: Vec<f64>,
    small: usize,
    tiny: usize,
}

const SMALL_FACE: f64 = 32.0;
const SMALL_HOLD: usize = 15;
const TINY_EVERY: usize = 30;

fn tiny_look(det: &mut dyn FaceDetector, bgr: &[u8], w: usize, h: usize) -> Result<Vec<FaceBox>> {
    let (cw, ch) = (w * 3 / 5, h * 3 / 5);
    let (zw, zh) = (cw * 2, ch * 2);
    let mut out = vec![];
    for (x0, y0) in [(0, 0), (w - cw, 0), (0, h - ch), (w - cw, h - ch)] {
        let at = |v: f64, len: usize| {
            let f = v.clamp(0.0, (len - 1) as f64);
            (f as usize, (f as usize + 1).min(len - 1), f - f.floor())
        };
        let xs: Vec<_> = (0..zw).map(|x| at(x0 as f64 + (x as f64 + 0.5) / 2.0 - 0.5, w)).collect();
        let mut zoom = vec![0u8; zw * zh * 3];
        for y in 0..zh {
            let (r0, r1, fy) = at(y0 as f64 + (y as f64 + 0.5) / 2.0 - 0.5, h);
            for (x, &(a, c, fx)) in xs.iter().enumerate() {
                for k in 0..3 {
                    let p = |row: usize, col: usize| bgr[(row * w + col) * 3 + k] as f64;
                    let v = (p(r0, a) * (1.0 - fx) + p(r0, c) * fx) * (1.0 - fy) + (p(r1, a) * (1.0 - fx) + p(r1, c) * fx) * fy;
                    zoom[(y * zw + x) * 3 + k] = v.round() as u8;
                }
            }
        }
        for b in det.detect(&zoom, zw, zh, true)? {
            out.push(FaceBox { x: (x0 as f64 + b.x * cw as f64) / w as f64, y: (y0 as f64 + b.y * ch as f64) / h as f64, w: b.w * cw as f64 / w as f64, h: b.h * ch as f64 / h as f64, conf: b.conf });
        }
    }
    Ok(out)
}

const AGAIN: usize = 640;
const TINY_ROOMS: [f64; 2] = [6.0, 3.0];

#[derive(Clone, Copy, PartialEq)]
enum CloseView {
    Turned,
    Tiny,
    Preview,
}

fn look_again(det: &mut dyn FaceDetector, bgr: &[u8], w: usize, h: usize, b: &FaceBox, sure: f64, view: CloseView) -> Result<Option<f64>> {
    let short = w.min(h) as f64;
    let (mut best, mut last): (Option<f64>, f64) = (None, 0.0);
    let rooms = if view == CloseView::Tiny { TINY_ROOMS } else { [1.9, 1.5] };
    let minimum = if view == CloseView::Preview { 1.0 } else { short.min(64.0) };
    for room in rooms {
        let side = ((b.w * w as f64).max(b.h * h as f64) * room).clamp(minimum, short);
        if side == last || best.is_some_and(|c| c >= sure) {
            break;
        }
        last = side;
        let corner = |c: f64, len: usize| (c - side / 2.0).clamp(0.0, len as f64 - side);
        let (x0, y0) = (corner((b.x + b.w / 2.0) * w as f64, w), corner((b.y + b.h / 2.0) * h as f64, h));
        let s = side / AGAIN as f64;
        let at = |v: f64, len: usize| {
            let f = v.clamp(0.0, (len - 1) as f64);
            (f as usize, (f as usize + 1).min(len - 1), f - f.floor())
        };
        let xs: Vec<_> = (0..AGAIN).map(|x| at(x0 + (x as f64 + 0.5) * s - 0.5, w)).collect();
        let mut crop = vec![0u8; AGAIN * AGAIN * 3];
        for y in 0..AGAIN {
            let (r0, r1, fy) = at(y0 + (y as f64 + 0.5) * s - 0.5, h);
            for (x, &(a, c, fx)) in xs.iter().enumerate() {
                for ch in 0..3 {
                    let p = |row: usize, col: usize| bgr[(row * w + col) * 3 + ch] as f64;
                    let v = (p(r0, a) * (1.0 - fx) + p(r0, c) * fx) * (1.0 - fy) + (p(r1, a) * (1.0 - fx) + p(r1, c) * fx) * fy;
                    crop[(y * AGAIN + x) * 3 + ch] = v.round() as u8;
                }
            }
        }
        let mut local = det.detect_turned(&crop, AGAIN, AGAIN)?;
        if view != CloseView::Turned {
            local.extend(det.detect(&crop, AGAIN, AGAIN, false)?);
        }
        for r in local {
            if view == CloseView::Preview {
                return Ok(Some(r.conf));
            }
            let at = FaceBox { x: (x0 + r.x * side) / w as f64, y: (y0 + r.y * side) / h as f64, w: r.w * side / w as f64, h: r.h * side / h as f64, conf: r.conf };
            if track::iou(&at, b) > 0.3 {
                best = Some(best.map_or(r.conf, |c| c.max(r.conf)));
            }
        }
    }
    Ok(best)
}

fn flat_center(bgr: &[u8], w: usize, h: usize, b: &FaceBox) -> bool {
    let (bw, bh) = (b.w * w as f64, b.h * h as f64);
    let margin = bw.max(bh) * TINY_ROOMS[0] / 2.0;
    if !(12.0..=SMALL_FACE).contains(&bw.min(bh)) || bw.max(bh) > SMALL_FACE || bw.max(bh) > 2.0 * bw.min(bh)
        || !(margin..=w as f64 - margin).contains(&(b.x * w as f64 + bw / 2.0))
        || !(margin..=h as f64 - margin).contains(&(b.y * h as f64 + bh / 2.0)) {
        return false;
    }
    uniform_center(bgr, w, h, b)
}

fn uniform_center(bgr: &[u8], w: usize, h: usize, b: &FaceBox) -> bool {
    let (bw, bh) = (b.w * w as f64, b.h * h as f64);
    let middle = |at: f64, size: f64| (at + size / 3.0).round() as usize..(at + 2.0 * size / 3.0).round() as usize;
    let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
    for y in middle(b.y * h as f64, bh) {
        for x in middle(b.x * w as f64, bw) {
            for c in 0..3 {
                let v = bgr[(y * w + x) * 3 + c];
                lo[c] = lo[c].min(v);
                hi[c] = hi[c].max(v);
                if hi[c] - lo[c] > 8 {
                    return false;
                }
            }
        }
    }
    true
}

impl Looker {
    fn new(w: usize, h: usize, sure: f64) -> Looker {
        Looker { k: 0, w, h, sure, last: None, diff: vec![], small: 0, tiny: 0 }
    }
    fn see(&mut self, bgr: &[u8], det: Option<&mut dyn FaceDetector>) -> Result<Vec<FaceBox>> {
        let d = dots(bgr, self.w, self.h);
        let mut local_change = false;
        let change = self.last.as_ref().map_or(0.0, |last| {
            let mut sum = 0u32;
            for (before, after) in last.iter().zip(&d) {
                let delta = before.abs_diff(*after);
                local_change |= delta >= 24;
                sum += u32::from(delta);
            }
            sum as f64 / last.len() as f64 / 255.0
        });
        self.diff.push(change);
        self.last = Some(d);
        let k = self.k;
        self.k += 1;
        let Some(det) = det else { return Ok(vec![]) };
        let close = k == 0 || self.small > 0 || change * 255.0 >= 5.0 || local_change || k.is_multiple_of(3);
        let mut found = det.detect(bgr, self.w, self.h, close)?;
        let zoomed = if det.zooms() && (self.tiny > 0 || k.is_multiple_of(TINY_EVERY)) {
            tiny_look(det, bgr, self.w, self.h)?
        } else {
            Vec::new()
        };
        let tiny_only = zoomed.iter().any(|z| z.conf >= self.sure && !found.iter().any(|f| f.conf >= self.sure && track::iou(f, z) > 0.3));
        let mut turned = det.detect_turned(bgr, self.w, self.h)?;
        for (i, z) in zoomed.iter().enumerate() {
            if z.conf >= self.sure && z.conf < self.sure + 0.1
                && flat_center(bgr, self.w, self.h, z)
                && !found.iter().chain(&turned).chain(&zoomed[i + 1..]).any(|f| track::iou(f, z) > 0.3)
                && look_again(det, bgr, self.w, self.h, z, self.sure, CloseView::Tiny)?.is_none() {
                continue;
            }
            found.push(*z);
        }
        turned.sort_by(|a, b| b.conf.total_cmp(&a.conf));
        let (mut looked, mut kept): (Vec<(FaceBox, Option<f64>)>, Vec<FaceBox>) = (vec![], vec![]);
        for b in turned {
            let conf = if found.iter().any(|f| f.conf >= self.sure && track::iou(f, &b) > 0.3) {
                Some(b.conf)
            } else if let Some(l) = looked.iter().find(|l| track::iou(&l.0, &b) > 0.5) {
                l.1.map(|_| b.conf)
            } else {
                let c = look_again(det, bgr, self.w, self.h, &b, self.sure, CloseView::Turned)?;
                looked.push((b, c));
                c.map(|c| b.conf.max(c))
            };
            kept.extend(conf.map(|conf| FaceBox { conf, ..b }));
        }
        found.extend(kept);
        self.small = if found.iter().any(|b| b.conf >= self.sure && b.w * self.w as f64 <= SMALL_FACE) { SMALL_HOLD } else { self.small.saturating_sub(1) };
        self.tiny = if tiny_only { SMALL_HOLD } else { self.tiny.saturating_sub(1) };
        Ok(found)
    }
}

fn build(plan: &mut FacePlan, thumbs: &mut Thumbs, sure: f64, early: usize) -> Result<()> {
    let tracks = face_tracks(&plan.found, plan.fps, &plan.cuts, sure);
    let (fps, least) = (plan.fps, (plan.fps * 0.4).ceil() as usize);
    let mut rides = vec![];
    for t in &tracks {
        let budget = |room: usize| if t.points.len() < 3 { 0 } else { ((fps * if t.points.len() < 10 { 3.0 } else { 10.0 }).round() as usize).min(room) };
        let (first, last) = (t.points[0], *t.points.last().unwrap());
        let ahead = follow::follow(thumbs, last.0 + early, last.1, 1, budget(t.to - 1 - last.0), t.from + early, t.to + early, 0.5, least)?;
        let behind = follow::follow(thumbs, first.0 + early, first.1, -1, budget(first.0 - t.from), t.from + early, t.to + early, 0.5, least)?;
        rides.push(Ride { ahead, behind });
    }
    plan.regions = face_frames(plan.count, &tracks, fps, &plan.cuts, &rides);
    let widest = plan.regions.iter().flatten().map(|r| r.w / 1.84 * plan.w as f64).fold(0.0, f64::max);
    let tallest = plan.picked.iter().flatten().map(|r| (r.w * plan.w as f64).min(r.h * plan.h as f64)).fold(0.0, f64::max);
    for (k, p) in plan.picked.iter().enumerate() {
        plan.regions[k].extend(p.iter().copied());
    }
    plan.cell = (10f64.max((widest / 5.0).max(tallest / 2.5).max(plan.w.min(plan.h) as f64 / 60.0) * plan.bigger)).round() as u32;
    Ok(())
}

fn follow_pick(thumbs: &mut Thumbs, pick: &Pick, lo: Us, fps: f64, early: usize, count: usize, cuts: &[usize]) -> Result<(Vec<Vec<Region>>, PickReport)> {
    let total = thumbs.n;
    let at = (((sec(pick.at - lo)) * fps).round().max(0.0) as usize).min(total.saturating_sub(1));
    let a = cuts.iter().copied().filter(|&c| c <= at).fold(early, usize::max);
    let z = cuts.iter().copied().filter(|&c| c > at).fold(early + count, usize::min);
    let (x, y) = (pick.x.max(0.0), pick.y.max(0.0));
    let b = FaceBox { x, y, w: (pick.x + pick.w).min(1.0) - x, h: (pick.y + pick.h).min(1.0) - y, conf: 1.0 };
    let mut out: Vec<Vec<FaceBox>> = vec![vec![]; count];
    let (mut lost, mut first, mut last): (Option<usize>, Option<usize>, Option<usize>) = (None, None, None);
    for way in [1i64, -1] {
        let room = if way > 0 { z.saturating_sub(at + 1) } else { at.saturating_sub(a) };
        let rows = if (way > 0 && at < z) || (way < 0 && at >= a) { follow::follow(thumbs, at, b, way, room, 0, total, -1.0, usize::MAX)? } else { vec![] };
        let (mut sure, mut away) = (b, 0usize);
        for (n, row) in rows.iter().enumerate() {
            let k = (at as i64 + way * n as i64) as usize;
            match row {
                Some(r) if r.conf >= 0.3 && r.w > 0.0 && r.h > 0.0 => {
                    sure = *r;
                    away = 0;
                }
                _ => away += 1,
            }
            if k < early || k >= early + count {
                continue;
            }
            let mine = k - early;
            out[mine].push(grown(&sure, 1.25 + (away as f64 / fps * 0.75).min(0.75)));
            first = Some(first.map_or(mine, |f| f.min(mine)));
            last = Some(last.map_or(mine, |l| l.max(mine)));
            if away as f64 > fps * 0.5 && lost.is_none_or(|l| mine < l) {
                lost = Some(mine);
            }
        }
    }
    let seg_cuts: Vec<usize> = cuts.iter().filter(|&&c| c > early && c < early + count).map(|c| c - early).collect();
    let shot = track::shots(count, &seg_cuts);
    let regions = (0..count)
        .map(|k| {
            let near = (k.saturating_sub(2)..(k + 3).min(count)).filter(|&j| shot[j] == shot[k]).flat_map(|j| out[j].iter());
            near.copied().reduce(|p, q| {
                let (x, y) = (p.x.min(q.x), p.y.min(q.y));
                FaceBox { x, y, w: (p.x + p.w).max(q.x + q.w) - x, h: (p.y + p.h).max(q.y + q.h) - y, conf: 0.0 }
            })
            .map(|u| Region { x: u.x, y: u.y, w: u.w, h: u.h, oval: false })
            .into_iter()
            .collect()
        })
        .collect();
    Ok((regions, PickReport { at: pick.at, from: first, to: last, lost }))
}

fn re<'b>(d: &'b mut Option<&mut dyn FaceDetector>) -> Option<&'b mut dyn FaceDetector> {
    match d {
        Some(d) => Some(&mut **d),
        None => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn each(file: &Path, from: Us, length: Option<Us>, f: &Facts, task: &str, total: u64, r: &Reporter, see: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<usize> {
    let (w, h) = look_size(f.w, f.h);
    let frames = Frames::video(file, from, length, f, w as u32, h as u32, "bgr24")?;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Vec<u8>>>(4);
    std::thread::scope(|sc| {
        sc.spawn(move || {
            for fr in frames {
                if tx.send(fr).is_err() {
                    break;
                }
            }
        });
        let mut n = 0;
        for fr in rx {
            r.check()?;
            see(&fr?)?;
            n += 1;
            if !task.is_empty() {
                r.report(task, n as u64, total, "");
            }
        }
        Ok(n)
    })
}

fn start(file: &Path, from: Us, length: Option<Us>, spec: &MaskSpec, mut det: Option<&mut dyn FaceDetector>, r: &Reporter) -> Result<(FacePlan, Thumbs, usize, Vec<PickReport>)> {
    let src = yunxin_media::Source::open(&crate::ffmpeg::tools()?, file).ctx("读不出视频信息")?;
    let Some(video) = src.info().video.as_ref() else { return fail("这个文件里没有画面") };
    let (w, h) = video.display_size();
    let f = Facts { w, h, fps: src.fps(), rate: src.fps().to_string() };
    let (w, h) = look_size(f.w, f.h);
    let sure = det.as_ref().map_or(SURE, |d| d.sure());
    let mut thumbs = Thumbs::new(w / 4, h / 4)?;
    let mut looker = Looker::new(w, h, sure);
    let frame = (1e6 / f.fps).round() as Us;
    let lo = spec.picks.iter().map(|p| p.at).fold(from, Us::min).max(0);
    let mut found = vec![];
    if lo < from {
        each(file, lo, Some(from - lo), &f, "", 0, r, &mut |bgr| {
            thumbs.push_bgr(bgr, w, h)?;
            looker.see(bgr, None).map(drop)
        })?;
    }
    let early = thumbs.n;
    let total = length.map_or(0, |l| (sec(l) * f.fps).round() as u64);
    let count = each(file, from, length, &f, if spec.faces { "找人脸" } else { "看画面" }, total, r, &mut |bgr| {
        thumbs.push_bgr(bgr, w, h)?;
        found.push(looker.see(bgr, if spec.faces { re(&mut det) } else { None })?);
        Ok(())
    })?;
    if count == 0 {
        return fail("这一段读不出画面");
    }
    let end = from + (count as f64 / f.fps * 1e6).round() as Us;
    if let Some(hi) = spec.picks.iter().map(|p| p.at + frame).max().filter(|&hi| hi > end) {
        each(file, end, Some(hi - end), &f, "", 0, r, &mut |bgr| {
            thumbs.push_bgr(bgr, w, h)?;
            looker.see(bgr, None).map(drop)
        })?;
    }
    let all_cuts = cuts_in(&looker.diff, 0.09);
    let cuts: Vec<usize> = all_cuts.iter().filter(|&&c| c > early && c < early + count).map(|c| c - early).collect();
    let mut picked: Vec<Vec<Region>> = vec![vec![]; count];
    let mut reports = vec![];
    for p in &spec.picks {
        r.report("跟框", reports.len() as u64, spec.picks.len() as u64, "");
        let (regions, rep) = follow_pick(&mut thumbs, p, lo, f.fps, early, count, &all_cuts)?;
        for (k, list) in regions.into_iter().enumerate() {
            picked[k].extend(list);
        }
        reports.push(rep);
    }
    let mut plan = FacePlan { rate: f.rate.clone(), fps: f.fps, count, w: f.w, h: f.h, cuts, regions: vec![], cell: 10, found, bigger: 1.0, picked };
    build(&mut plan, &mut thumbs, sure, early)?;
    Ok((plan, thumbs, early, reports))
}

pub fn plan_faces(file: &Path, from: Us, length: Option<Us>, det: &mut dyn FaceDetector, r: &Reporter) -> Result<FacePlan> {
    Ok(start(file, from, length, &MaskSpec { faces: true, picks: vec![] }, Some(det), r)?.0)
}

pub fn find_leaks(plan: &FacePlan, after: &[Vec<FaceBox>], sure: f64) -> (Vec<(usize, FaceBox)>, Vec<usize>) {
    let k = (640.0 / plan.w.max(plan.h) as f64).min(1.0);
    let (mw, mh) = ((plan.w as f64 * k).round().max(2.0) as usize, (plan.h as f64 * k).round().max(2.0) as usize);
    let (mut miss, mut still) = (vec![], vec![]);
    for k in 0..plan.count {
        let m = mask_frame(mw, mh, &plan.regions[k]);
        for b in merged(&plan.found[k]) {
            if b.conf >= sure && !covered(&m, mw, mh, &b) {
                miss.push((k, b));
            }
        }
        for b in merged(after.get(k).map_or(&[][..], |v| &v[..])) {
            if b.conf < sure {
                continue;
            }
            if covered(&m, mw, mh, &grown(&b, 0.6)) {
                still.push(k);
            } else {
                miss.push((k, b));
            }
        }
    }
    (miss, still)
}

pub type Sink<'a> = dyn FnMut(&[u8], u32, u32) -> Result<()> + 'a;

pub fn mask_checked(file: &Path, from: Us, length: Option<Us>, spec: &MaskSpec, mut det: Option<&mut dyn FaceDetector>, render: &mut dyn FnMut(&FacePlan, &mut Sink) -> Result<()>, r: &Reporter) -> Result<(FacePlan, LeakReport)> {
    if spec.faces && det.is_none() {
        return Err(Error::invalid("挡人脸要给找脸的工具"));
    }
    let sure = det.as_ref().map_or(SURE, |d| d.sure());
    let (mut plan, mut thumbs, early, picks) = start(file, from, length, spec, re(&mut det), r)?;
    let masked = |p: &FacePlan| p.regions.iter().filter(|r| !r.is_empty()).count();
    if plan.regions.iter().all(|r| r.is_empty()) {
        let report = LeakReport { ok: true, frames: plan.count, fps: plan.fps, masked: 0, bad: vec![], bad_times: vec![], rounds: 0, checked: spec.faces, picks };
        return Ok((plan, report));
    }
    let Some(det) = det.filter(|_| spec.faces) else {
        let report = LeakReport { ok: true, frames: plan.count, fps: plan.fps, masked: masked(&plan), bad: vec![], bad_times: vec![], rounds: 0, checked: false, picks };
        return Ok((plan, report));
    };
    let (lw, lh) = look_size(plan.w, plan.h);
    for round in 0.. {
        r.check()?;
        let mut looker = Looker::new(lw, lh, sure);
        let mut after: Vec<Vec<FaceBox>> = Vec::with_capacity(plan.count);
        let count = plan.count as u64;
        render(&plan, &mut |rgba: &[u8], w: u32, h: u32| {
            r.check()?;
            if rgba.len() != (w * h * 4) as usize {
                return fail("交回来的画面大小不对");
            }
            if after.len() < plan.count {
                after.push(looker.see(&to_look(rgba, w as usize, h as usize, lw, lh), Some(&mut *det))?);
                r.report("逐帧复查", after.len() as u64, count, "");
            }
            Ok(())
        })?;
        if after.len() < plan.count {
            return fail(format!("复查的画面数不对（{} / {}），没有打码", after.len(), plan.count));
        }
        let (miss, still) = find_leaks(&plan, &after, sure);
        let mut bad: Vec<usize> = miss.iter().map(|m| m.0).chain(still.iter().copied()).collect();
        bad.sort_unstable();
        bad.dedup();
        if bad.is_empty() || round == 3 {
            let report = LeakReport { ok: bad.is_empty(), frames: plan.count, fps: plan.fps, masked: masked(&plan), bad_times: bad.iter().map(|k| (*k as f64 / plan.fps * 1e6).round() as Us).collect(), bad, rounds: round + 1, checked: true, picks };
            return Ok((plan, report));
        }
        r.report("打码", round as u64 + 1, 4, &format!("还有 {} 帧认得出脸，补上重画", bad.len()));
        if !still.is_empty() {
            plan.bigger *= 1.5;
        }
        for (k, b) in miss {
            for j in k.saturating_sub(1)..=(k + 1).min(plan.count - 1) {
                plan.found[j].push(FaceBox { conf: 1.0, ..grown(&b, 1.2) });
            }
        }
        build(&mut plan, &mut thumbs, sure, early)?;
    }
    unreachable!("第 4 遍一定返回")
}

pub fn mask(file: &Path, from: Us, length: Option<Us>, spec: &MaskSpec, det: Option<&mut dyn FaceDetector>, render: &mut dyn FnMut(&FacePlan, &mut Sink) -> Result<()>, r: &Reporter) -> Result<Option<(FacePlan, LeakReport)>> {
    let (plan, report) = mask_checked(file, from, length, spec, det, render, r)?;
    if plan.regions.iter().all(|r| r.is_empty()) {
        return Ok(None);
    }
    Ok(Some((plan, report)))
}

pub fn mask_faces(file: &Path, from: Us, length: Option<Us>, det: &mut dyn FaceDetector, render: &mut dyn FnMut(&FacePlan) -> Result<PathBuf>, r: &Reporter) -> Result<Option<(FacePlan, LeakReport)>> {
    mask(
        file,
        from,
        length,
        &MaskSpec { faces: true, picks: vec![] },
        Some(det),
        &mut |plan, sink| {
            let out = render(plan)?;
            let mut of = facts(&out)?;
            of.rate = plan.rate.clone();
            of.fps = plan.fps;
            let (lw, lh) = look_size(plan.w, plan.h);
            for frame in Frames::video(&out, 0, None, &of, lw as u32, lh as u32, "rgba")? {
                sink(&frame?, lw as u32, lh as u32)?;
            }
            Ok(())
        },
        r,
    )
}

pub fn check_video(file: &Path, from: Us, length: Option<Us>, det: &mut dyn FaceDetector, r: &Reporter) -> Result<Vec<usize>> {
    let f = facts(file)?;
    let (w, h) = look_size(f.w, f.h);
    let sure = det.sure();
    let mut looker = Looker::new(w, h, sure);
    let mut bad = vec![];
    let total = length.map_or(0, |l| (sec(l) * f.fps).round() as u64);
    each(file, from, length, &f, "复查成片里的脸", total, r, &mut |bgr| {
        let k = looker.k;
        if looker.see(bgr, Some(&mut *det))?.iter().any(|b| b.conf >= sure) {
            bad.push(k);
        }
        Ok(())
    })?;
    Ok(bad)
}

pub fn faces_in(rgba: &[u8], w: usize, h: usize, det: &mut dyn FaceDetector) -> Result<Vec<FaceBox>> {
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return fail("要找脸的画面大小不对");
    }
    let (lw, lh) = look_size(w as u32, h as u32);
    let sure = det.sure();
    let found = Looker::new(lw, lh, sure).see(&to_look(rgba, w, h, lw, lh), Some(det))?;
    Ok(found.into_iter().filter(|b| b.conf >= sure).collect())
}

pub fn cover_preview_doubts(rgba: &mut [u8], width: usize, height: usize, faces: &[FaceBox], det: &mut dyn FaceDetector) -> Result<bool> {
    if !(1..=8).contains(&faces.len()) || !det.zooms() || width.min(height) < 32 || width.max(height) > 800 || rgba.len() != width * height * 4 {
        return Ok(false);
    }
    let (w, h) = look_size(width as u32, height as u32);
    let bgr = to_look(rgba, width, height, w, h);
    let sure = det.sure();
    let mut areas: Vec<[usize; 4]> = Vec::new();
    for b in faces {
        let (bw, bh) = (b.w * w as f64, b.h * h as f64);
        let margin = bw.max(bh);
        if !(sure..0.8).contains(&b.conf) || !(5.0..=16.0).contains(&bw) || !(5.0..=16.0).contains(&bh)
            || margin > 2.0 * bw.min(bh)
            || !(margin..=w as f64 - margin).contains(&(b.x * w as f64 + bw / 2.0))
            || !(margin..=h as f64 - margin).contains(&(b.y * h as f64 + bh / 2.0))
            || !uniform_center(&bgr, w, h, b) {
            return Ok(false);
        }
        let bounds = |v: f64, len: f64, n: usize| (((v - len / 2.0) * n as f64).floor() as usize, ((v + len * 1.5) * n as f64).ceil() as usize);
        let (mut left, mut right) = bounds(b.x, b.w, width);
        let (mut top, mut bottom) = bounds(b.y, b.h, height);
        while let Some(i) = areas.iter().position(|&[x, y, r, d]| left < r && top < d && x < right && y < bottom) {
            let [x, y, r, d] = areas.swap_remove(i);
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(r), bottom.max(d));
        }
        if right >= width || bottom >= height || left == 0 || top == 0 || (right - left).max(bottom - top) > 48 {
            return Ok(false);
        }
        areas.push([left, top, right, bottom]);
    }
    if areas.len() > 4 || areas.iter().map(|[x, y, r, d]| (r - x) * (d - y)).sum::<usize>() > width * height / 50
        || !det.detect(&bgr, w, h, true)?.is_empty() || !det.detect_turned(&bgr, w, h)?.is_empty() {
        return Ok(false);
    }
    let zoomed = tiny_look(det, &bgr, w, h)?;
    if !zoomed.iter().filter(|z| z.conf >= sure).eq(faces) {
        return Ok(false);
    }
    for b in faces {
        if look_again(det, &bgr, w, h, b, sure, CloseView::Preview)?.is_some() {
            return Ok(false);
        }
    }
    for [left, top, right, bottom] in areas {
        for y in top..bottom {
            for x in left..right {
                let i = (y * width + x) * 4;
                let border = x == left || y == top || x + 1 == right || y + 1 == bottom;
                rgba[i..i + 4].copy_from_slice(if border { &[191, 195, 202, 255] } else { &[43, 47, 54, 255] });
            }
        }
    }
    Ok(true)
}

pub fn faces_quick(rgba: &[u8], w: usize, h: usize, det: &mut dyn FaceDetector) -> Result<Vec<FaceBox>> {
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return fail("要找脸的画面大小不对");
    }
    let (lw, lh) = look_size(w as u32, h as u32);
    let sure = det.sure();
    Ok(det.detect(&to_look(rgba, w, h, lw, lh), lw, lh, false)?.into_iter().filter(|b| b.conf >= sure).collect())
}

pub struct Watch {
    looker: Looker,
    w: usize,
    h: usize,
}

impl Watch {
    pub fn new(w: usize, h: usize, det: &dyn FaceDetector) -> Watch {
        let (lw, lh) = look_size(w as u32, h as u32);
        Watch { looker: Looker::new(lw, lh, det.sure()), w, h }
    }

    pub fn faces(&mut self, rgba: &[u8], det: &mut dyn FaceDetector) -> Result<Vec<FaceBox>> {
        if rgba.len() < self.w * self.h * 4 {
            return fail("要找脸的画面大小不对");
        }
        let (lw, lh, sure) = (self.looker.w, self.looker.h, self.looker.sure);
        self.looker.small = self.looker.small.max(1);
        let found = self.looker.see(&to_look(rgba, self.w, self.h, lw, lh), Some(det))?;
        Ok(found.into_iter().filter(|b| b.conf >= sure).collect())
    }
}

fn read_frame(r: &mut impl std::io::Read, buf: &mut [u8]) -> std::io::Result<bool> {
    let mut read = 0;
    while read < buf.len() {
        match r.read(&mut buf[read..]) {
            Ok(0) => {
                return if read == 0 {
                    Ok(false)
                } else {
                    Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "半帧截断"))
                };
            }
            Ok(n) => read += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

const MAX_SELECT_SPANS: usize = 32;

fn merge_frame_ranges(ranges: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut spans: Vec<(u64, u64)> = ranges.iter().copied().filter(|&(lo, hi)| lo < hi).collect();
    if spans.is_empty() {
        return spans;
    }
    spans.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::with_capacity(spans.len());
    for (lo, hi) in spans {
        if let Some(last) = merged.last_mut().filter(|last| lo <= last.1) {
            last.1 = last.1.max(hi);
        } else {
            merged.push((lo, hi));
        }
    }
    merged
}

fn bounded_decode_spans(merged: &[(u64, u64)], max_spans: usize) -> Vec<(u64, u64)> {
    if merged.len() <= max_spans || max_spans == 0 {
        return merged.to_vec();
    }
    if max_spans == 1 {
        return vec![(merged[0].0, merged[merged.len() - 1].1)];
    }
    let mut gaps: Vec<(u64, usize)> = (0..merged.len() - 1)
        .map(|i| (merged[i + 1].0 - merged[i].1, i))
        .collect();
    gaps.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut cuts: Vec<usize> = gaps.into_iter().take(max_spans - 1).map(|(_, i)| i).collect();
    cuts.sort_unstable();
    let mut out = Vec::with_capacity(max_spans);
    let mut start_idx = 0;
    for cut in cuts {
        out.push((merged[start_idx].0, merged[cut].1));
        start_idx = cut + 1;
    }
    out.push((merged[start_idx].0, merged[merged.len() - 1].1));
    out
}

pub fn check_video_frame_ranges(file: &Path, ranges: &[(u64, u64)], det: &mut dyn FaceDetector, r: &Reporter) -> Result<Vec<u64>> {
    Ok(check_video_frame_ranges_boxes(file, ranges, det, r)?.into_iter().map(|(n, _)| n).collect())
}

pub fn check_video_frame_ranges_boxes(file: &Path, ranges: &[(u64, u64)], det: &mut dyn FaceDetector, r: &Reporter) -> Result<Vec<(u64, Vec<FaceBox>)>> {
    r.check()?;
    let merged = merge_frame_ranges(ranges);
    if merged.is_empty() {
        return Ok(vec![]);
    }
    let target_total = merged
        .iter()
        .map(|&(lo, hi)| hi - lo)
        .try_fold(0u64, u64::checked_add)
        .ok_or_else(|| Error::invalid("复查帧数溢出"))?;
    let decode_spans = bounded_decode_spans(&merged, MAX_SELECT_SPANS);
    let decode_total = decode_spans
        .iter()
        .map(|&(lo, hi)| hi - lo)
        .try_fold(0u64, u64::checked_add)
        .ok_or_else(|| Error::invalid("复查帧数溢出"))?;

    let f = facts(file)?;
    let (w, h) = look_size(f.w, f.h);
    let select_expr = decode_spans
        .iter()
        .map(|&(lo, hi)| format!("between(n\\,{lo}\\,{})", hi - 1))
        .collect::<Vec<_>>()
        .join("+");
    let vf = format!("select='{select_expr}',scale={w}:{h}:flags=bilinear,format=bgr24");
    let tools = crate::ffmpeg::tools()?;
    let mut child = std::process::Command::new(&tools.ffmpeg)
        .args(["-hide_banner", "-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args(["-an", "-sn", "-dn", "-vf", &vf, "-fps_mode", "passthrough", "-frames:v"])
        .arg(decode_total.to_string())
        .args(["-f", "rawvideo", "pipe:1"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .ctx("ffmpeg 跑不起来")?;
    let mut stdout = child.stdout.take().expect("stdout");
    let mut stderr = child.stderr.take().expect("stderr");
    let frame_len = w * h * 3;
    let sure = det.sure();
    let mut looker = Looker::new(w, h, sure);
    let mut bad = vec![];
    let mut got_targets = 0u64;
    let mut run_err: Option<Error> = None;

    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(u64, bool, Vec<u8>)>>(4);
    let (status, err_tail, decoded) = std::thread::scope(|sc| {
        struct Decoder(std::process::Child);
        impl Drop for Decoder {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
        }
        let mut decoder = Decoder(child);
        let err_h = sc.spawn(move || {
            use std::io::Read;
            let mut tail = Vec::new();
            let mut buf = [0u8; 1024];
            while let Ok(n) = stderr.read(&mut buf) {
                if n == 0 {
                    break;
                }
                tail.extend_from_slice(&buf[..n]);
                if tail.len() > 4096 {
                    let drop_n = tail.len() - 2048;
                    tail.drain(..drop_n);
                }
            }
            String::from_utf8_lossy(&tail).into_owned()
        });
        let merged_ref = &merged;
        let decode_ref = &decode_spans;
        let reader_h = sc.spawn(move || -> u64 {
            let mut decoded = 0u64;
            let mut mi = 0usize;
            let mut skip_buf = Vec::new();
            'outer: for &(dlo, dhi) in decode_ref {
                for abs_frame in dlo..dhi {
                    if r.is_cancelled() {
                        break 'outer;
                    }
                    while mi < merged_ref.len() && merged_ref[mi].1 <= abs_frame {
                        mi += 1;
                    }
                    let want = mi < merged_ref.len() && abs_frame >= merged_ref[mi].0 && abs_frame < merged_ref[mi].1;
                    if want {
                        let mut buf = vec![0u8; frame_len];
                        match read_frame(&mut stdout, &mut buf) {
                            Ok(true) => {
                                decoded += 1;
                                let new_span = abs_frame == merged_ref[mi].0;
                                if tx.send(Ok((abs_frame, new_span, buf))).is_err() {
                                    break 'outer;
                                }
                            }
                            Ok(false) => break 'outer,
                            Err(e) => {
                                let _ = tx.send(fail(format!("画面读不出来：{e}")));
                                break 'outer;
                            }
                        }
                    } else {
                        skip_buf.resize(frame_len, 0);
                        match read_frame(&mut stdout, &mut skip_buf) {
                            Ok(true) => {
                                decoded += 1;
                            }
                            Ok(false) => break 'outer,
                            Err(e) => {
                                let _ = tx.send(fail(format!("画面读不出来：{e}")));
                                break 'outer;
                            }
                        }
                    }
                }
            }
            decoded
        });

        loop {
            if let Err(e) = r.check() {
                run_err = Some(e);
                break;
            }
            match rx.recv_timeout(std::time::Duration::from_millis(50)) {
                Ok(Ok((abs_frame, new_span, bgr))) => {
                    if let Err(e) = r.check() {
                        run_err = Some(e);
                        break;
                    }
                    if new_span {
                        looker = Looker::new(w, h, sure);
                    }
                    match looker.see(&bgr, Some(&mut *det)) {
                        Ok(found) => {
                            looker.diff.clear();
                            let sure_faces: Vec<FaceBox> = found.into_iter().filter(|b| b.conf >= sure).collect();
                            if !sure_faces.is_empty() {
                                bad.push((abs_frame, sure_faces));
                            }
                            got_targets += 1;
                            r.report("复查成片里的脸", got_targets, target_total, "");
                            if got_targets == target_total {
                                break;
                            }
                        }
                        Err(e) => {
                            run_err = Some(e);
                            break;
                        }
                    }
                }
                Ok(Err(e)) => {
                    run_err = Some(e);
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        drop(rx);
        if run_err.is_some() || r.is_cancelled() {
            let _ = decoder.0.kill();
        }
        let status = decoder.0.wait();
        let decoded = reader_h.join().unwrap_or(0);
        let tail = err_h.join().unwrap_or_default();
        (status, tail, decoded)
    });

    if let Some(e) = run_err {
        return Err(e);
    }
    r.check()?;
    let status = status.ctx("ffmpeg 没跑完")?;
    if !status.success() {
        let msg = err_tail.trim().lines().last().unwrap_or("");
        return fail(if msg.is_empty() {
            format!("成片复查解码失败（{status}）")
        } else {
            format!("成片复查解码失败：{msg}")
        });
    }
    if decoded < decode_total || got_targets < target_total {
        return fail(format!("成片复查读取帧数不足（{got_targets} / {target_total}）"));
    }
    Ok(bad)
}

pub fn check_video_frames(file: &Path, start_frame: u64, count: u64, det: &mut dyn FaceDetector, r: &Reporter) -> Result<Vec<usize>> {
    r.check()?;
    if count == 0 {
        return Ok(vec![]);
    }
    let end = start_frame.checked_add(count).ok_or_else(|| Error::invalid("复查帧范围溢出"))?;
    let abs = check_video_frame_ranges(file, &[(start_frame, end)], det, r)?;
    Ok(abs.into_iter().map(|n| (n - start_frame) as usize).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan_with(found: Vec<Vec<FaceBox>>) -> FacePlan {
        let count = found.len();
        let tracks = face_tracks(&found, 30.0, &[], SURE);
        let regions = face_frames(count, &tracks, 30.0, &[], &[]);
        FacePlan { rate: "30/1".into(), fps: 30.0, count, w: 1280, h: 720, cuts: vec![], regions, cell: 10, found, bigger: 1.0, picked: vec![vec![]; count] }
    }
    fn b(x: f64) -> FaceBox {
        FaceBox { x, y: 0.3, w: 0.1, h: 0.15, conf: 0.9 }
    }

    #[test]
    fn repick_same_spot_replaces() {
        let mut s = MaskSpec::default();
        let p = Pick { at: 1_000_000, x: 0.2, y: 0.2, w: 0.1, h: 0.1 };
        s.add_pick(p);
        s.add_pick(Pick { x: 0.21, ..p });
        assert_eq!(s.picks.len(), 1);
        assert_eq!(s.picks[0].x, 0.21);
        s.add_pick(Pick { x: 0.6, y: 0.6, ..p });
        s.add_pick(Pick { at: 2_000_000, ..p });
        assert_eq!(s.picks.len(), 3);
    }

    #[test]
    fn leaks_named_exposed_and_still_recognisable() {
        let plan = plan_with((0..30).map(|_| vec![b(0.2)]).collect());
        let mut after = vec![vec![]; 30];
        after[5] = vec![b(0.2)];
        after[9] = vec![b(0.7)];
        let (miss, still) = find_leaks(&plan, &after, SURE);
        assert_eq!(still, vec![5]);
        assert_eq!(miss.iter().map(|m| m.0).collect::<Vec<_>>(), vec![9]);
        let (miss, still) = find_leaks(&plan, &vec![vec![]; 30], SURE);
        assert!(miss.is_empty() && still.is_empty());
    }

    #[test]
    fn source_face_outside_mask_is_a_miss() {
        let mut plan = plan_with((0..10).map(|_| vec![b(0.2)]).collect());
        plan.found[4].push(b(0.6));
        plan.regions = plan_with((0..10).map(|_| vec![b(0.2)]).collect()).regions;
        let (miss, _) = find_leaks(&plan, &vec![vec![]; 10], SURE);
        assert_eq!(miss.len(), 1);
        assert_eq!(miss[0].0, 4);
    }

    #[derive(Default)]
    struct Painted(usize, usize);
    fn blocks(bgr: &[u8], w: usize, h: usize) -> Vec<(char, FaceBox)> {
        let mut out: Vec<(char, [usize; 4])> = vec![];
        for (i, p) in bgr.chunks_exact(3).enumerate() {
            let (b, g, r) = (p[0], p[1], p[2]);
            let kind = if r > 180 && g > 180 && b < 80 {
                'y'
            } else if r > 180 && b > 180 && g < 80 {
                'm'
            } else if g > 180 && r < 80 && b < 80 {
                'g'
            } else if r > 180 && g < 80 && b < 80 {
                'r'
            } else if b > 180 && r < 80 && g < 80 {
                'b'
            } else if (110..=150).contains(&r) && g < 50 && b < 50 {
                'R'
            } else if (110..=150).contains(&b) && r < 50 && g < 50 {
                'B'
            } else {
                continue;
            };
            let (x, y) = (i % w, i / w);
            match out.iter_mut().find(|o| o.0 == kind) {
                Some(o) => o.1 = [o.1[0].min(x), o.1[1].min(y), o.1[2].max(x + 1), o.1[3].max(y + 1)],
                None => out.push((kind, [x, y, x + 1, y + 1])),
            }
        }
        out.into_iter().map(|(k, q)| (k, FaceBox { x: q[0] as f64 / w as f64, y: q[1] as f64 / h as f64, w: (q[2] - q[0]) as f64 / w as f64, h: (q[3] - q[1]) as f64 / h as f64, conf: 0.0 })).collect()
    }
    impl FaceDetector for Painted {
        fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _: bool) -> Result<Vec<FaceBox>> {
            Ok(blocks(bgr, w, h).into_iter().filter(|o| o.0 == 'g').map(|o| FaceBox { conf: 0.9, ..o.1 }).collect())
        }
        fn detect_turned(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<FaceBox>> {
            let near = w == AGAIN;
            if near { self.1 += 1 } else { self.0 += 1 }
            let mut out = vec![];
            for (k, b) in blocks(bgr, w, h) {
                let (far, close) = match k {
                    'g' => (0.7, Some(0.7)),
                    'r' => (0.8, Some(0.9)),
                    'R' => (0.55, Some(0.92)),
                    'm' => (0.55, Some(0.55)),
                    'y' => (0.8, (b.w >= 0.6).then_some(0.9)),
                    'b' => (0.8, None),
                    _ => (0.55, None),
                };
                let whole = b.x > 0.0 && b.y > 0.0 && b.x + b.w < 1.0 && b.y + b.h < 1.0;
                let conf = if !near { far } else if let Some(c) = close.filter(|_| whole) { c } else { continue };
                out.extend([FaceBox { conf, ..b }, FaceBox { x: b.x + 0.002, conf: conf - 0.01, ..b }]);
            }
            Ok(out)
        }
    }

    #[test]
    fn turned_boxes_judged_per_spot_by_two_close_views() {
        let (red, weak_red, faint, yellow, green, blue, weak_blue) = ([0, 0, 255], [0, 0, 130], [255, 0, 255], [0, 255, 255], [0, 255, 0], [255, 0, 0], [130, 0, 0]);
        let (left, wide, right, big, small) = ([40, 40, 70, 70], [30, 30, 80, 80], [200, 90, 250, 140], [100, 50, 180, 110], [128, 68, 152, 92]);
        let look = |paint: &[([u8; 3], [usize; 4])]| {
            let mut det = Painted::default();
            let found = Looker::new(320, 180, SURE).see(&canvas(paint), Some(&mut det)).unwrap();
            (found, det.1)
        };
        let at = |found: &[FaceBox], q: [usize; 4]| found.iter().filter(|f| track::iou(f, &rect(q, 1.0)) > 0.5).map(|f| f.conf).collect::<Vec<_>>();
        let sure = |c: &[f64]| c.iter().filter(|c| **c >= SURE).count();
        let (f, n) = look(&[(red, left)]);
        assert!(sure(&at(&f, left)) > 0 && n == 1, "真横脸 1.9 倍近看就认得出");
        let (f, n) = look(&[(weak_red, left)]);
        assert!(at(&f, left).len() == 2 && sure(&at(&f, left)) == 1 && n == 1, "远看弱、近看清楚：近看过的框按近看算，照搬的框不抬分");
        let (f, n) = look(&[(faint, left)]);
        assert!(at(&f, left).len() == 2 && sure(&at(&f, left)) == 0 && n == 1, "远近都弱：留着当弱框（1.5 倍跟 1.9 倍夹成一样大，不重看）");
        let (f, n) = look(&[(yellow, wide)]);
        assert!(sure(&at(&f, wide)) > 0 && n == 2, "1.9 倍没认出，换 1.5 倍认出来，照脸算");
        let (f, n) = look(&[(blue, right)]);
        assert!(at(&f, right).is_empty() && n == 2, "衣服下摆两种近看都找不到，不算");
        let (f, n) = look(&[(weak_blue, right)]);
        assert!(at(&f, right).is_empty() && n == 2, "弱分的衣服下摆一样判，连不成一条");
        let (f, n) = look(&[(green, left), (blue, right)]);
        assert!(!at(&f, left).is_empty() && at(&f, right).is_empty() && n == 2, "有正脸照样判衣服，正脸那处不近看");
        let (f, n) = look(&[(red, left), (blue, right)]);
        assert!(!at(&f, left).is_empty() && at(&f, right).is_empty() && n == 3, "同一帧的真脸和衣服各判各的");
        let (f, n) = look(&[(blue, big), (red, small)]);
        assert!(!at(&f, small).is_empty() && at(&f, big).is_empty() && n == 3, "大框里套着真小脸：小脸留着，大框不算");
    }

    fn canvas(paint: &[([u8; 3], [usize; 4])]) -> Vec<u8> {
        let mut bgr = vec![90u8; 320 * 180 * 3];
        for (c, q) in paint {
            for y in q[1]..q[3] {
                for x in q[0]..q[2] {
                    bgr[(y * 320 + x) * 3..][..3].copy_from_slice(c);
                }
            }
        }
        bgr
    }
    fn rect(q: [usize; 4], conf: f64) -> FaceBox {
        FaceBox { x: q[0] as f64 / 320.0, y: q[1] as f64 / 180.0, w: (q[2] - q[0]) as f64 / 320.0, h: (q[3] - q[1]) as f64 / 180.0, conf }
    }
    struct Fixed(Vec<FaceBox>);
    impl FaceDetector for Fixed {
        fn detect(&mut self, _: &[u8], _: usize, _: usize, _: bool) -> Result<Vec<FaceBox>> {
            Ok(vec![])
        }
        fn detect_turned(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<FaceBox>> {
            if w == AGAIN { Painted::default().detect_turned(bgr, w, h) } else { Ok(self.0.clone()) }
        }
    }

    #[test]
    fn verdicts_are_borrowed_only_from_boxes_actually_rechecked() {
        let boxes = (0..3).map(|i| FaceBox { x: 0.2 + 0.06 * i as f64, y: 0.3, w: 0.2, h: 0.3, conf: 0.8 }).collect();
        let found = Looker::new(320, 180, SURE).see(&canvas(&[([0, 0, 255], [114, 61, 154, 101])]), Some(&mut Fixed(boxes))).unwrap();
        let xs: Vec<f64> = found.iter().map(|b| (b.x * 100.0).round() / 100.0).collect();
        assert_eq!(xs, vec![0.32], "只有第三个框是脸：{found:?}");
    }

    #[test]
    fn close_look_needs_evidence_aligned_with_the_box_and_strong_boxes_go_first() {
        let see = |paint: &[([u8; 3], [usize; 4])], boxes: Vec<FaceBox>| Looker::new(320, 180, SURE).see(&canvas(paint), Some(&mut Fixed(boxes))).unwrap();
        let (red, yellow, b) = ([0, 0, 255], [0, 255, 255], [150, 100, 210, 150]);
        assert!(see(&[(red, [160, 82, 200, 122])], vec![rect(b, 0.83)]).is_empty(), "错位的近看证据不算");
        let f = see(&[(red, [160, 108, 208, 148])], vec![rect(b, 0.83)]);
        assert!(f.len() == 1 && f[0].conf >= SURE, "偏一点、小一点但对得上：算脸");
        let (strong, weak) = (rect([140, 70, 180, 110], 0.83), rect([134, 64, 186, 116], 0.55));
        for boxes in [vec![weak, strong], vec![strong, weak]] {
            let f = see(&[(yellow, [140, 70, 180, 110])], boxes);
            assert!(f.iter().any(|b| b.conf >= SURE && track::iou(b, &strong) > 0.9), "分高的框不跟着分低的框不算：{f:?}");
        }
    }

    fn painted_clip(path: &Path, frames: usize, layers: &[(&str, [u32; 4], [u8; 3])]) {
        let pick = |c: usize| layers.iter().rev().fold("128".to_string(), |rest, (when, q, rgb)| format!("if(({when})*between(X,{},{})*between(Y,{},{}),{},{rest})", q[0], q[2] - 1, q[1], q[3] - 1, rgb[c]));
        let src = format!("color=c=gray:s=64x64:r=30/1,geq=r='{}':g='{}':b='{}'", pick(0), pick(1), pick(2));
        let st = std::process::Command::new(&crate::ffmpeg::tools().unwrap().ffmpeg)
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i", &src, "-frames:v", &frames.to_string(), "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"])
            .arg(path)
            .status()
            .unwrap();
        assert!(st.success());
    }

    #[test]
    fn export_recheck_names_turned_faces_on_unsampled_low_change_frames() {
        let dir = std::env::temp_dir().join(format!("yx-vision-turned-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mp4 = dir.join("turned.mp4");
        let layers = [("eq(N,35)+eq(N,37)+eq(N,44)+gte(N,80)", [20, 20, 28, 28], [255, 0, 0]), ("eq(N,38)", [8, 44, 16, 52], [130, 0, 0]), ("eq(N,5)+between(N,72,74)", [44, 44, 52, 52], [0, 0, 255])];
        painted_clip(&mp4, 90, &layers);
        let (r, mut det) = (Reporter::silent(), Painted::default());
        let bad = check_video_frame_ranges(&mp4, &[(0, 10), (30, 45), (70, 90)], &mut det, &r).unwrap();
        assert_eq!(bad, [35, 37, 38, 44].into_iter().chain(80..90).collect::<Vec<u64>>());
        assert_eq!(det.0, 45, "要查的 45 帧每帧转过来看一遍");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mask_keeps_brief_turned_faces_and_leaves_flukes_unmasked() {
        let dir = std::env::temp_dir().join(format!("yx-vision-turned-mask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mp4");
        let (face, dim, fluke, weak) = ([20, 20, 28, 28], [8, 44, 16, 52], [44, 44, 52, 52], [44, 8, 52, 16]);
        painted_clip(&src, 60, &[("eq(N,5)+eq(N,7)+eq(N,59)", face, [255, 0, 0]), ("eq(N,12)", dim, [130, 0, 0]), ("eq(N,22)", fluke, [0, 0, 255]), ("between(N,30,50)", weak, [0, 0, 130])]);
        let (ff, r) = (facts(&src).unwrap(), Reporter::silent());
        let run = |skip: usize| {
            mask_checked(&src, 0, None, &MaskSpec { faces: true, picks: vec![] }, Some(&mut Painted::default()), &mut |plan, sink| {
                for (k, fr) in Frames::video(&src, 0, None, &ff, plan.w, plan.h, "rgba")?.enumerate() {
                    let mut px = fr?;
                    for g in plan.regions[k].iter().filter(|_| k != skip) {
                        let (x0, y0) = ((g.x.max(0.0) * 64.0) as usize, (g.y.max(0.0) * 64.0) as usize);
                        let (x1, y1) = ((((g.x + g.w) * 64.0) as usize).min(64), (((g.y + g.h) * 64.0) as usize).min(64));
                        for y in y0..y1 {
                            for x in x0..x1 {
                                px[(y * 64 + x) * 4..][..3].fill(128);
                            }
                        }
                    }
                    sink(&px, plan.w, plan.h)?;
                }
                Ok(())
            }, &r)
            .unwrap()
        };
        let (plan, rep) = run(usize::MAX);
        assert!(rep.ok && rep.rounds == 1, "衣服下摆露着不拦：{rep:?}");
        let center = |q: [u32; 4]| ((q[1] + q[3]) / 2 * 64 + (q[0] + q[2]) / 2) as usize;
        for (k, regions) in plan.regions.iter().enumerate() {
            let m = mask_frame(64, 64, regions);
            assert!(m[center(fluke)] == 0 && m[center(weak)] == 0, "第 {k} 帧衣服下摆被打了码");
            for (q, at) in [(face, vec![5, 7, 59]), (dim, vec![12])] {
                if at.contains(&k) {
                    assert!(m[center(q)] > 0 && plan.found[k].iter().any(|b| b.conf >= SURE), "第 {k} 帧的真脸要挡上");
                }
            }
        }
        for k in [5, 7, 12, 59] {
            let (_, rep) = run(k);
            assert!(!rep.ok && rep.bad == vec![k] && rep.rounds == 4, "只露一帧的真脸漏画了一定点名：{rep:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn small_faces_keep_the_close_look_on() {
        struct OnlyClose(f64, Vec<bool>);
        impl FaceDetector for OnlyClose {
            fn detect(&mut self, _: &[u8], _: usize, _: usize, close: bool) -> Result<Vec<FaceBox>> {
                self.1.push(close);
                Ok(if close { vec![FaceBox { x: 0.4, y: 0.4, w: self.0, h: self.0, conf: 0.9 }] } else { vec![] })
            }
        }
        let dir = std::env::temp_dir().join(format!("yx-vision-small-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mp4 = dir.join("still.mp4");
        let tools = crate::ffmpeg::tools().unwrap();
        let st = std::process::Command::new(&tools.ffmpeg)
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=640x360:r=30", "-frames:v", "12", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&mp4)
            .status()
            .unwrap();
        assert!(st.success());
        let r = Reporter::silent();
        let mut small = OnlyClose(12.0 / 640.0, vec![]);
        assert!(!small.zooms());
        assert_eq!(check_video_frame_ranges(&mp4, &[(0, 12)], &mut small, &r).unwrap(), (0..12).collect::<Vec<u64>>(), "小脸每帧都要认出来");
        let mut big = OnlyClose(0.3, vec![]);
        assert_eq!(check_video_frame_ranges(&mp4, &[(0, 12)], &mut big, &r).unwrap(), vec![0, 3, 6, 9]);

        struct Zoomed(bool, usize);
        impl FaceDetector for Zoomed {
            fn detect(&mut self, _: &[u8], w: usize, _: usize, _: bool) -> Result<Vec<FaceBox>> {
                let zoomed = w != 640;
                self.1 += usize::from(zoomed);
                Ok(if zoomed == self.0 { vec![FaceBox { x: 0.45, y: 0.45, w: 0.05, h: 0.05, conf: 0.9 }] } else { vec![] })
            }
            fn zooms(&self) -> bool {
                true
            }
        }
        let mut tiny = Zoomed(true, 0);
        assert_eq!(check_video_frame_ranges(&mp4, &[(0, 12)], &mut tiny, &r).unwrap(), (0..12).collect::<Vec<u64>>(), "很小的脸每帧都要认出来");
        assert_eq!(tiny.1, 12 * 4, "每帧四块都放大看了");
        let mut plain = Zoomed(false, 0);
        check_video_frame_ranges(&mp4, &[(0, 12)], &mut plain, &r).unwrap();
        assert_eq!(plain.1, 4, "远看认得出的脸不用每帧放大");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn weak_match_does_not_end_zoom_tracking() {
        struct Weak;
        impl FaceDetector for Weak {
            fn detect(&mut self, _: &[u8], w: usize, _: usize, _: bool) -> Result<Vec<FaceBox>> {
                if w != 100 {
                    return Ok(vec![FaceBox { x: 0.5, y: 0.5, w: 0.1, h: 0.1, conf: 0.95 }]);
                }
                Ok([(0.3, 0.3), (0.3, 0.7), (0.7, 0.3), (0.7, 0.7)].into_iter()
                    .map(|(x, y)| FaceBox { x, y, w: 0.06, h: 0.06, conf: 0.4 }).collect())
            }
            fn zooms(&self) -> bool {
                true
            }
        }
        let mut looker = Looker::new(100, 100, SURE);
        let image = vec![0; 100 * 100 * 3];
        for _ in 0..3 {
            assert!(looker.see(&image, Some(&mut Weak)).unwrap().iter().any(|b| b.conf >= SURE));
        }
    }

    #[test]
    fn localized_motion_triggers_a_close_look_without_changing_cut_detection() {
        struct OnlyClose(Vec<bool>);
        impl FaceDetector for OnlyClose {
            fn detect(&mut self, bgr: &[u8], w: usize, _: usize, close: bool) -> Result<Vec<FaceBox>> {
                self.0.push(close);
                Ok(if close && bgr[(40 * w + 160) * 3].abs_diff(bgr[0]) > 20 {
                    vec![rect([160, 40, 165, 45], 0.8)]
                } else {
                    Vec::new()
                })
            }
        }
        let plain = canvas(&[]);
        let flash = canvas(&[([115, 110, 99], [160, 40, 165, 45])]);
        for at in [1, 2] {
            let mut looker = Looker::new(320, 180, SURE);
            let mut det = OnlyClose(vec![]);
            for i in 0..3 {
                let frame = if i == at { &flash } else { &plain };
                assert_eq!(looker.see(frame, Some(&mut det)).unwrap().len(), usize::from(i == at));
            }
            assert!(looker.diff.iter().all(|&v| v * 255.0 < 1.0));
        }
        for level in [90u8, 255] {
            let mut looker = Looker::new(320, 180, SURE);
            let mut det = OnlyClose(vec![]);
            for k in 0..9 {
                let frame: Vec<u8> = (0..plain.len()).map(|i| if level == 255 { 255 } else { level + ((i + k) % 5) as u8 }).collect();
                assert!(looker.see(&frame, Some(&mut det)).unwrap().is_empty());
            }
            assert_eq!(det.0, [true, false, false].repeat(3));
        }
    }

    #[test]
    fn preview_covers_every_zoom_only_candidate_or_keeps_all_pixels_for_refusal() {
        struct Zoom {
            hits: Vec<FaceBox>,
            tile: usize,
            near: usize,
            signal: usize,
        }
        impl FaceDetector for Zoom {
            fn zooms(&self) -> bool { true }
            fn detect(&mut self, _: &[u8], w: usize, _: usize, _: bool) -> Result<Vec<FaceBox>> {
                if w == 384 {
                    self.tile += 1;
                    if self.tile % 4 == 1 {
                        return Ok(self.hits.clone());
                    }
                }
                if w == AGAIN {
                    self.near += 1;
                    if self.signal == 5 { return fail("复查失败"); }
                }
                Ok(if (w == 320 && self.signal == 1) || (w == AGAIN && self.signal == 3 && self.near == 2) { vec![b(0.2)] } else { vec![] })
            }
            fn detect_turned(&mut self, _: &[u8], w: usize, _: usize) -> Result<Vec<FaceBox>> {
                Ok(if (w == 320 && self.signal == 2) || (w == AGAIN && self.signal == 4) { vec![FaceBox { conf: 0.51, ..b(0.3) }] } else { vec![] })
            }
        }
        let spot = |x: f64| FaceBox { x: x / 192.0, y: 48.0 / 108.0, w: 6.0 / 192.0, h: 8.0 / 108.0, conf: 0.71 };
        let test = |hits: Vec<FaceBox>, signal: usize| {
            let mut det = Zoom { hits, signal, tile: 0, near: 0 };
            let mut pixels = [99, 97, 98, 255].repeat(320 * 180);
            if signal == 6 { pixels[(51 * 320 + 43) * 4] = 200; }
            let original = pixels.clone();
            let faces = tiny_look(&mut det, &to_look(&pixels, 320, 180, 320, 180), 320, 180).unwrap();
            let covered = cover_preview_doubts(&mut pixels, 320, 180, &faces, &mut det);
            assert_eq!(covered.is_err(), signal == 5);
            if !covered.unwrap_or(false) {
                assert_eq!(pixels, original);
                return false;
            }
            assert_eq!(det.near, faces.len() * 2);
            for f in faces {
                for y in 48..56 {
                    for x in (f.x * 320.0).round() as usize..(f.x * 320.0).round() as usize + 6 {
                        assert_eq!(&pixels[(y * 320 + x) * 4..][..4], [43, 47, 54, 255]);
                    }
                }
            }
            assert_eq!(&pixels[..4], &original[..4]);
            true
        };
        let hit = spot(40.0);
        assert!(test(vec![hit, spot(47.0), spot(54.0)], 0));
        assert!(test(vec![hit; 8], 0));
        assert!(test([20.0, 50.0, 80.0, 110.0].map(spot).to_vec(), 0));
        assert!(!test(vec![hit; 9], 0));
        assert!(!test([20.0, 50.0, 80.0, 110.0, 140.0].map(spot).to_vec(), 0));
        assert!(!test((0..6).map(|n| spot(40.0 + n as f64 * 10.0)).collect(), 0));
        for signal in 1..=6 {
            assert!(!test(vec![hit], signal));
        }
        for refused in [spot(0.0), FaceBox { conf: 0.8, ..hit }, FaceBox { w: 17.0 / 192.0, ..hit }, FaceBox { h: 4.0 / 108.0, ..hit }] {
            assert!(!test(vec![hit, refused], 0));
        }
    }

    #[test]
    fn isolated_zoom_needs_two_clear_negative_views_to_reject_a_flat_patch() {
        struct Spot {
            first: Option<FaceBox>,
            confirmation: Option<bool>,
            views: usize,
            broken: bool,
        }
        impl Spot {
            fn local(&self, turned: bool) -> Result<Vec<FaceBox>> {
                if self.broken {
                    return fail("局部复查失败");
                }
                let same = self.views == 2 && self.confirmation == Some(turned);
                Ok(vec![FaceBox { x: if same { 0.375 } else { 0.02 }, y: 0.34375, w: 0.25, h: 0.3125, conf: if same { 0.51 } else { 0.95 } }])
            }
        }
        impl FaceDetector for Spot {
            fn detect(&mut self, _: &[u8], w: usize, _: usize, _: bool) -> Result<Vec<FaceBox>> {
                match w {
                    384 => Ok(self.first.take().into_iter().collect()),
                    AGAIN => self.local(false),
                    _ => Ok(vec![]),
                }
            }
            fn detect_turned(&mut self, _: &[u8], w: usize, _: usize) -> Result<Vec<FaceBox>> {
                if w != AGAIN {
                    return Ok(vec![]);
                }
                self.views += 1;
                self.local(true)
            }
            fn zooms(&self) -> bool {
                true
            }
        }
        let b = FaceBox { x: 88.0 / 192.0, y: 62.0 / 108.0, w: 16.0 / 192.0, h: 20.0 / 108.0, conf: 0.65 };
        let run = |candidate, confirmation, image: &[u8], broken| {
            let mut det = Spot { first: Some(candidate), confirmation, views: 0, broken };
            let mut looker = Looker::new(320, 180, SURE);
            let found = looker.see(image, Some(&mut det))?;
            assert!(looker.tiny > 0);
            Ok::<_, Error>((found.iter().any(|f| f.conf >= SURE), det.views))
        };
        let flat = canvas(&[]);
        assert_eq!(run(b, None, &flat, false).unwrap(), (false, 2));
        for turned in [false, true] {
            assert_eq!(run(b, Some(turned), &flat, false).unwrap(), (true, 2));
        }
        assert!(run(b, None, &flat, true).is_err());
        let textured = canvas(&[([35, 50, 80], [95, 69, 97, 75])]);
        assert_eq!(run(b, None, &textured, false).unwrap(), (true, 0));
        for candidate in [FaceBox { conf: 0.91, ..b }, FaceBox { x: 0.0, ..b }, FaceBox { w: 6.0 / 192.0, ..b }] {
            assert_eq!(run(candidate, None, &flat, false).unwrap(), (true, 0));
        }
    }

    #[test]
    fn check_video_frames_exact_bounds_short_read_and_cancel() {
        struct RedDet;
        impl FaceDetector for RedDet {
            fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _close: bool) -> Result<Vec<FaceBox>> {
                let off = (h / 2 * w + w / 2) * 3;
                if bgr[off + 2] > 180 && bgr[off + 1] < 80 && bgr[off] < 80 {
                    Ok(vec![FaceBox { x: 0.2, y: 0.2, w: 0.5, h: 0.5, conf: 0.95 }])
                } else {
                    Ok(vec![])
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("yx-vision-chk-frames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mp4 = dir.join("sample.mp4");
        let tools = crate::ffmpeg::tools().unwrap();
        let st = std::process::Command::new(&tools.ffmpeg)
            .args([
                "-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i",
                "color=c=gray:s=64x64:r=30000/1001,geq=r='if(between(N,5,14),128,255)':g='if(between(N,5,14),128,0)':b='if(between(N,5,14),128,0)'",
                "-frames:v", "20", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
            ])
            .arg(&mp4)
            .status()
            .unwrap();
        assert!(st.success());
        let r = Reporter::silent();
        assert!(check_video_frames(&mp4, 5, 10, &mut RedDet, &r).unwrap().is_empty());
        assert_eq!(check_video_frames(&mp4, 5, 11, &mut RedDet, &r).unwrap(), vec![10]);
        let short_err = check_video_frames(&mp4, 15, 10, &mut RedDet, &r).unwrap_err();
        assert!(short_err.message.contains("帧数不足"), "{}", short_err.message);
        let cancelled = Reporter::silent();
        cancelled.cancel();
        let cancel_err = check_video_frames(&mp4, 5, 10, &mut RedDet, &cancelled).unwrap_err();
        assert_eq!(cancel_err.code, crate::ErrorCode::Cancelled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_video_frame_ranges_merges_skips_gaps_handles_many_spans_and_cancels() {
        assert_eq!(merge_frame_ranges(&[(50, 70), (10, 40), (30, 50), (10, 10)]), vec![(10, 70)]);
        assert_eq!(bounded_decode_spans(&[(0, 2), (5, 7), (100, 102), (105, 107)], 2), vec![(0, 7), (100, 107)]);

        struct CountingRed {
            calls: usize,
            close: Vec<bool>,
            turned: Vec<usize>,
            cancel_at: Option<(usize, Reporter)>,
        }
        impl FaceDetector for CountingRed {
            fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> Result<Vec<FaceBox>> {
                self.calls += 1;
                self.close.push(close);
                if let Some((n, ref r)) = self.cancel_at {
                    if self.calls >= n {
                        r.cancel();
                    }
                }
                let off = (h / 2 * w + w / 2) * 3;
                if bgr[off + 2] > 180 && bgr[off + 1] < 80 && bgr[off] < 80 {
                    Ok(vec![FaceBox { x: 0.2, y: 0.2, w: 0.5, h: 0.5, conf: 0.95 }])
                } else {
                    Ok(vec![])
                }
            }
            fn detect_turned(&mut self, _bgr: &[u8], _w: usize, _h: usize) -> Result<Vec<FaceBox>> {
                self.turned.push(self.calls - 1);
                Ok(vec![])
            }
        }

        let dir = std::env::temp_dir().join(format!("yx-vision-chk-ranges-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mp4 = dir.join("many.mp4");
        let tools = crate::ffmpeg::tools().unwrap();
        let st = std::process::Command::new(&tools.ffmpeg)
            .args([
                "-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i",
                "color=c=gray:s=64x64:r=30/1,geq=r='if(eq(mod(N,2),1)+eq(N,2)+eq(N,78),255,128)':g='if(eq(mod(N,2),1)+eq(N,2)+eq(N,78),0,128)':b='if(eq(mod(N,2),1)+eq(N,2)+eq(N,78),0,128)'",
                "-frames:v", "80", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
            ])
            .arg(&mp4)
            .status()
            .unwrap();
        assert!(st.success());

        let mut ranges: Vec<(u64, u64)> = (0..40).map(|i| (i * 2, i * 2 + 1)).collect();
        ranges.push((0, 1));
        let mut det = CountingRed { calls: 0, close: vec![], turned: vec![], cancel_at: None };
        let r = Reporter::silent();
        let leaks = check_video_frame_ranges(&mp4, &ranges, &mut det, &r).unwrap();
        assert_eq!(leaks, vec![2, 78]);
        assert_eq!(det.calls, 40);
        assert!(det.close.iter().all(|&c| c), "跨空档每段首帧都必须重置 Looker (close=true)");
        assert_eq!(det.turned, (0..40).collect::<Vec<_>>(), "送检的每帧各转过来看一遍，空档不看");

        let mut det_short = CountingRed { calls: 0, close: vec![], turned: vec![], cancel_at: None };
        let serr = check_video_frame_ranges(&mp4, &[(0, 4), (78, 84)], &mut det_short, &r).unwrap_err();
        assert!(serr.message.contains("帧数不足"), "{}", serr.message);

        let rc = Reporter::silent();
        let mut det_c = CountingRed { calls: 0, close: vec![], turned: vec![], cancel_at: Some((3, rc.clone())) };
        let cerr = check_video_frame_ranges(&mp4, &ranges, &mut det_c, &rc).unwrap_err();
        assert_eq!(cerr.code, crate::ErrorCode::Cancelled);
        assert!(det_c.calls <= 4, "取消后应立即停止，实际检测了 {} 帧", det_c.calls);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod props_vision {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn range(&mut self, lo: i64, hi: i64) -> i64 {
            lo + (self.next() % ((hi - lo + 1) as u64)) as i64
        }
        fn chance(&mut self, percent: u64) -> bool {
            self.next() % 100 < percent
        }
    }

    fn frames_of(ranges: &[(u64, u64)]) -> Vec<u64> {
        let mut v: Vec<u64> = ranges.iter().flat_map(|&(lo, hi)| lo..hi).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    #[test]
    fn merge_frame_ranges_keeps_exactly_the_same_frames_sorted_disjoint_and_not_touching() {
        for seed in 1..=6000u64 {
            let mut r = Rng::new(seed);
            let n = r.range(0, 12) as usize;
            let input: Vec<(u64, u64)> = (0..n)
                .map(|_| {
                    let (a, b) = (r.range(0, 60) as u64, r.range(0, 60) as u64);
                    if r.chance(20) { (a.max(b), a.min(b)) } else { (a.min(b), a.max(b)) }
                })
                .collect();
            let m = merge_frame_ranges(&input);
            assert_eq!(frames_of(&m), frames_of(&input), "seed {seed}: 合并后帧集合变了 in={input:?} out={m:?}");
            assert!(m.iter().all(|&(lo, hi)| lo < hi), "seed {seed}: 有空区间 {m:?}");
            assert!(m.windows(2).all(|p| p[0].1 < p[1].0), "seed {seed}: 没排好或相邻的没并 {m:?}");
            assert_eq!(merge_frame_ranges(&m), m, "seed {seed}: 再并一次结果变了");
            let mut rev = input.clone();
            rev.reverse();
            assert_eq!(merge_frame_ranges(&rev), m, "seed {seed}: 输入顺序不同结果不同");
        }
        let big = [(u64::MAX - 5, u64::MAX), (u64::MAX - 9, u64::MAX - 5), (0, 1)];
        assert_eq!(merge_frame_ranges(&big), vec![(0, 1), (u64::MAX - 9, u64::MAX)]);
        assert!(merge_frame_ranges(&[(3, 3), (9, 2)]).is_empty());
    }

    #[test]
    fn bounded_decode_spans_cover_every_target_frame_within_the_limit_and_skip_the_biggest_gaps() {
        for seed in 1..=6000u64 {
            let mut r = Rng::new(seed);
            let n = r.range(0, 20) as usize;
            let mut at = r.range(0, 5) as u64;
            let merged: Vec<(u64, u64)> = (0..n)
                .map(|_| {
                    let lo = at + r.range(1, 40) as u64;
                    let hi = lo + r.range(1, 10) as u64;
                    at = hi;
                    (lo, hi)
                })
                .collect();
            let max = r.range(0, 8) as usize;
            let out = bounded_decode_spans(&merged, max);
            let ctx = format!("seed {seed}: max={max} in={merged:?} out={out:?}");
            if max == 0 || merged.len() <= max {
                assert_eq!(out, merged, "{ctx}");
                continue;
            }
            assert!(out.len() <= max && !out.is_empty(), "{ctx}: 超过上限");
            assert!(out.windows(2).all(|p| p[0].1 < p[1].0), "{ctx}: 没排好或重叠");
            for &(lo, hi) in &merged {
                assert!(out.iter().any(|&(a, b)| a <= lo && hi <= b), "{ctx}: 目标区间 ({lo},{hi}) 没被盖住");
            }
            for &(a, b) in &out {
                assert!(merged.iter().any(|m| m.0 == a) && merged.iter().any(|m| m.1 == b), "{ctx}: 超区间的头尾不是目标区间的头尾");
            }
            let mut gaps: Vec<u64> = merged.windows(2).map(|p| p[1].0 - p[0].1).collect();
            gaps.sort_unstable_by(|a, b| b.cmp(a));
            let skipped: u64 = gaps.iter().take(max - 1).sum();
            let total = merged.last().unwrap().1 - merged[0].0;
            let decoded: u64 = out.iter().map(|&(a, b)| b - a).sum();
            assert_eq!(decoded, total - skipped, "{ctx}: 解码的帧数不是最少（该跳过最大的 {} 个空档）", max - 1);
        }
    }

    #[test]
    fn dots_always_returns_a_64_by_36_thumbnail_and_flat_images_stay_flat() {
        for seed in 1..=800u64 {
            let mut r = Rng::new(seed);
            let (w, h) = (r.range(1, 150) as usize, r.range(1, 90) as usize);
            let img: Vec<u8> = (0..w * h * 3).map(|_| r.range(0, 255) as u8).collect();
            let d = dots(&img, w, h);
            assert_eq!(d.len(), 64 * 36 * 3, "seed {seed}: {w}x{h} 长度不对");
            let (lo, hi) = (*img.iter().min().unwrap(), *img.iter().max().unwrap());
            assert!(d.iter().all(|&v| v >= lo && v <= hi), "seed {seed}: 平均值跑出了原图范围 {w}x{h}");
            let v = r.range(0, 255) as u8;
            assert!(dots(&vec![v; w * h * 3], w, h).iter().all(|&x| x == v), "seed {seed}: 纯色图变了色 {w}x{h}");
        }
    }

    fn blob_frames(r: &mut Rng, thumbs: &mut Thumbs, total: usize, cuts: &[usize], size: (usize, usize), v: (i64, i64)) -> Vec<(usize, i64, i64, usize, usize)> {
        let (w, h) = (thumbs.w, thumbs.h);
        let mut shot_start = 0;
        let mut tex: Vec<u8> = vec![];
        let mut base = (0i64, 0i64);
        let mut truth = vec![];
        for k in 0..total {
            if k == 0 || cuts.contains(&k) {
                shot_start = k;
                tex = (0..size.0 * size.1).map(|_| r.range(20, 235) as u8).collect();
                base = (r.range(21, w as i64 - size.0 as i64 - 21), r.range(21, h as i64 - size.1 as i64 - 21));
            }
            let (x, y) = (base.0 + v.0 * (k - shot_start) as i64, base.1 + v.1 * (k - shot_start) as i64);
            let bg = if shot_start % 2 == 0 { 60u8 } else { 150u8 };
            let mut bgr = vec![bg; w * h * 3];
            let inside = x >= 0 && y >= 0 && x as usize + size.0 <= w && y as usize + size.1 <= h;
            if inside {
                for j in 0..size.1 {
                    for i in 0..size.0 {
                        bgr[((y as usize + j) * w + x as usize + i) * 3..][..3].fill(tex[j * size.0 + i]);
                    }
                }
            }
            thumbs.push_bgr(&bgr, w, h).unwrap();
            truth.push((k, x, y, size.0, size.1));
        }
        truth
    }

    #[test]
    fn a_hand_drawn_box_is_followed_inside_its_shot_only_and_always_covers_the_pick() {
        let (w, h) = (80usize, 60usize);
        let mut followed = 0;
        for seed in 1..=120u64 {
            let mut r = Rng::new(seed);
            let (early, count) = (r.range(0, 3) as usize, r.range(8, 20) as usize);
            let total = early + count;
            let mut cuts: Vec<usize> = (0..r.range(0, 2)).map(|_| r.range(early as i64 + 1, total as i64 - 2) as usize).collect();
            cuts.sort_unstable();
            cuts.dedup();
            let size = (r.range(10, 18) as usize, r.range(10, 18) as usize);
            let v = (r.range(-1, 1), r.range(-1, 1));
            let mut thumbs = Thumbs::new(w, h).unwrap();
            let truth = blob_frames(&mut r, &mut thumbs, total, &cuts, size, v);
            let at = r.range(early as i64, total as i64 - 1) as usize;
            let fps = 30.0;
            let (_, tx, ty, tw, th) = truth[at];
            let pick = Pick { at: (at as f64 / fps * 1e6).round() as Us, x: tx as f64 / w as f64, y: ty as f64 / h as f64, w: tw as f64 / w as f64, h: th as f64 / h as f64 };
            let (regions, rep) = follow_pick(&mut thumbs, &pick, 0, fps, early, count, &cuts).unwrap();
            let ctx = format!("seed {seed}: early={early} count={count} cuts={cuts:?} at={at} v={v:?}");
            assert_eq!(regions.len(), count, "{ctx}: 帧数不对");
            assert!(regions.iter().all(|l| l.len() <= 1), "{ctx}: 一帧不止一块");
            let a = cuts.iter().copied().filter(|&c| c <= at).fold(early, usize::max);
            let z = cuts.iter().copied().filter(|&c| c > at).fold(total, usize::min);
            for (k, list) in regions.iter().enumerate() {
                let t = k + early;
                if t < a.saturating_sub(2) || t >= z + 2 {
                    assert!(list.is_empty(), "{ctx}: 第 {k} 帧在别的镜头里，不该有遮挡");
                }
                if t < a || t >= z {
                    assert!(list.is_empty(), "{ctx}: 第 {k} 帧（素材第 {t} 帧）不在框所在的镜头 [{a},{z}) 里，却有遮挡");
                    continue;
                }
                let (_, x, y, bw, bh) = truth[t];
                let region = list.first().copied().unwrap_or_else(|| panic!("{ctx}: 第 {k} 帧在镜头里却没遮挡"));
                let (rx0, ry0, rx1, ry1) = (region.x * w as f64, region.y * h as f64, (region.x + region.w) * w as f64, (region.y + region.h) * h as f64);
                assert!(rx0 <= x as f64 + 1.0 && ry0 <= y as f64 + 1.0 && rx1 >= (x as usize + bw) as f64 - 1.0 && ry1 >= (y as usize + bh) as f64 - 1.0, "{ctx}: 第 {k} 帧遮挡 ({rx0:.1},{ry0:.1},{rx1:.1},{ry1:.1}) 没盖住框的真实位置 ({x},{y},{bw},{bh})");
                assert!(!region.oval, "{ctx}: 手动框应是方块");
                followed += 1;
            }
            assert_eq!(rep.at, pick.at);
            assert_eq!(rep.lost, None, "{ctx}: 跟得很准却报跟丢了");
            let (from, to) = (rep.from.expect("从哪帧起挡住"), rep.to.expect("到哪帧"));
            assert!(from <= at - early && at - early <= to, "{ctx}: 报告的 [{from},{to}] 不含框那一帧 {}", at - early);
            assert_eq!((from + early, to + early + 1), (a, z), "{ctx}: 报告的头尾应是这个镜头的头尾");
        }
        assert!(followed > 800, "有效帧太少 {followed}");
    }
}
