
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
