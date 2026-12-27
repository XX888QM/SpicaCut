
use super::mesh::MeshDetector;
use super::track::{face_tracks, iou, shots};
use super::yunet::YuNet;
use super::{FaceBox, Looker, SURE, each, look_size};
use crate::ffmpeg::{cuts_in, facts};
use crate::{Reporter, Result, Us, fail, sec};
use std::path::Path;
use std::sync::Arc;
use yunxin_core::faces::{FaceRun, FaceSpan, MESH};

#[derive(Debug, Clone, PartialEq)]
pub struct Marked {
    pub b: FaceBox,
    pub p: [[f64; 2]; 5],
    pub mesh: Option<Arc<Vec<[f64; 2]>>>,
}

pub trait PointDetector {
    fn marks(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<Marked>>;
}

impl PointDetector for YuNet {
    fn marks(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<Marked>> {
        YuNet::marks(self, bgr, w, h)
    }
}

pub(crate) fn dedup(mut l: Vec<Marked>) -> Vec<Marked> {
    l.sort_by(|a, b| b.b.conf.total_cmp(&a.b.conf));
    let mut out: Vec<Marked> = vec![];
    for m in l {
        let same = |o: &Marked| {
            let (a, b) = (&o.b, &m.b);
            let (w, h) = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y));
            iou(a, b) > 0.35 || (w > 0.0 && h > 0.0 && w * h / (a.w * a.h).min(b.w * b.h) > 0.7)
        };
        if m.b.conf > 0.0 && !out.iter().any(same) {
            out.push(m);
        }
    }
    out
}

pub fn track_points(file: &Path, from: Us, length: Us, det: &mut dyn PointDetector, mut mesh: Option<&mut dyn MeshDetector>, r: &Reporter) -> Result<FaceSpan> {
    let f = facts(file)?;
    let (w, h) = look_size(f.w, f.h);
    let first = (sec(from) * f.fps).round();
    let from = (first / f.fps * 1e6).round() as Us;
    let total = (sec(length) * f.fps).round().max(1.0) as u64;
    let length = (total as f64 / f.fps * 1e6).round() as Us;
    let mut looker = Looker::new(w, h, SURE);
    let mut seen: Vec<Vec<Marked>> = Vec::with_capacity(total as usize);
    each(file, from, Some(length), &f, "找脸上的点", total, r, &mut |bgr| {
        looker.see(bgr, None)?;
        let mut found = dedup(det.marks(bgr, w, h)?);
        if let Some(m) = mesh.as_deref_mut() {
            for f in &mut found {
                f.mesh = m.mesh(bgr, w, h, f)?.filter(|v| v.len() == MESH.len()).map(Arc::new);
            }
        }
        seen.push(found);
        Ok(())
    })?;
    if seen.is_empty() {
        return fail("这一段读不出画面");
    }
    let cuts = cuts_in(&looker.diff, 0.09);
    let faces = runs_of(&seen, f.fps, &cuts, (f.w as f64, f.h as f64));
    Ok(FaceSpan { from, fps: f.fps, count: seen.len(), faces, mesh: mesh.is_some() })
}

#[derive(Clone, Copy, Default)]
struct Pose {
    e: [f64; 2],
    ld: f64,
    th: f64,
    shape: [f64; 10],
    conf: f64,
}
const N: usize = 15;
impl Pose {
    fn of(m: &Marked, (w, h): (f64, f64)) -> Pose {
        let px = |q: [f64; 2]| [q[0] * w, q[1] * h];
        let (l, r) = (px(m.p[0]), px(m.p[1]));
        let e = [(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0];
        let v = [r[0] - l[0], r[1] - l[1]];
        let d = v[0].hypot(v[1]).max(1e-6);
        let (ex, ey) = ([v[0] / d, v[1] / d], [-v[1] / d, v[0] / d]);
        let mut shape = [0.0; 10];
        for j in 0..3 {
            let q = px(m.p[2 + j]);
            let o = [q[0] - e[0], q[1] - e[1]];
            shape[2 * j] = (o[0] * ex[0] + o[1] * ex[1]) / d;
            shape[2 * j + 1] = (o[0] * ey[0] + o[1] * ey[1]) / d;
        }
        let b = m.b;
        shape[6..].copy_from_slice(&[((b.x + b.w / 2.0) * w - e[0]) / d, ((b.y + b.h / 2.0) * h - e[1]) / d, b.w * w / d, b.h * h / d]);
        Pose { e, ld: d.ln(), th: v[1].atan2(v[0]), shape, conf: m.b.conf }
    }
    fn to_vec(self) -> [f64; N] {
        std::array::from_fn(|i| match i {
            0 | 1 => self.e[i],
            2 => self.ld,
            3 => self.th,
            14 => self.conf,
            _ => self.shape[i - 4],
        })
    }
    fn from_vec(v: &[f64; N]) -> Pose {
        Pose { e: [v[0], v[1]], ld: v[2], th: v[3], shape: std::array::from_fn(|i| v[4 + i]), conf: v[14] }
    }
    fn bbox(&self, (w, h): (f64, f64)) -> [f64; 4] {
        let d = self.ld.exp();
        let s = &self.shape[6..];
        let (bw, bh) = (s[2] * d, s[3] * d);
        [(self.e[0] + s[0] * d - bw / 2.0) / w, (self.e[1] + s[1] * d - bh / 2.0) / h, bw / w, bh / h]
    }
    fn points(&self, (w, h): (f64, f64)) -> [[f64; 2]; 5] {
        let d = self.ld.exp();
        let (c, s) = (self.th.cos(), self.th.sin());
        let at = |x: f64, y: f64| [(self.e[0] + (c * x - s * y) * d) / w, (self.e[1] + (s * x + c * y) * d) / h];
        let sh = self.shape;
        [at(-0.5, 0.0), at(0.5, 0.0), at(sh[0], sh[1]), at(sh[2], sh[3]), at(sh[4], sh[5])]
    }
}

fn gauss(x: &[f64], sigma: f64) -> Vec<f64> {
    if sigma < 0.3 {
        return x.to_vec();
    }
    let r = (3.0 * sigma).ceil() as isize;
    let k: Vec<f64> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp()).collect();
    (0..x.len() as isize)
        .map(|i| {
            let (mut s, mut n) = (0.0, 0.0);
            for j in -r..=r {
                if let Some(v) = x.get((i + j) as usize).filter(|_| i + j >= 0) {
                    s += v * k[(j + r) as usize];
                    n += k[(j + r) as usize];
                }
            }
            s / n
        })
        .collect()
}

fn quad(x: &[f64], sigma: f64) -> Vec<f64> {
    let r = (3.0 * sigma).ceil() as isize;
    let n = x.len() as isize;
    (0..n)
        .map(|i| {
            let mut m = [0.0f64; 8];
            for j in (i - r).max(0)..(i + r + 1).min(n) {
                let u = (j - i) as f64;
                let w = (-u * u / (2.0 * sigma * sigma)).exp();
                let y = x[j as usize];
                for (k, v) in [w, w * u, w * u * u, w * u * u * u, w * u * u * u * u, w * y, w * u * y, w * u * u * y].into_iter().enumerate() {
                    m[k] += v;
                }
            }
            let det3 = |a: [f64; 9]| a[0] * (a[4] * a[8] - a[5] * a[7]) - a[1] * (a[3] * a[8] - a[5] * a[6]) + a[2] * (a[3] * a[7] - a[4] * a[6]);
            let d = det3([m[0], m[1], m[2], m[1], m[2], m[3], m[2], m[3], m[4]]);
            if d.abs() < 1e-9 * m[0].powi(3).max(1e-12) {
                return m[5] / m[0];
            }
            det3([m[5], m[1], m[2], m[6], m[2], m[3], m[7], m[3], m[4]]) / d
        })
        .collect()
}

fn median5(x: &[f64]) -> Vec<f64> {
    (0..x.len())
        .map(|i| {
            let half = 2.min(i).min(x.len() - 1 - i);
            let mut w: Vec<f64> = x[i - half..=i + half].to_vec();
            w.sort_by(f64::total_cmp);
            w[w.len() / 2]
        })
        .collect()
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub const YAW_FADE: (f64, f64) = (0.16, 0.30);
const GAP: f64 = 0.5;
const RAMP: f64 = 0.3;

pub fn runs_of(seen: &[Vec<Marked>], fps: f64, cuts: &[usize], size: (f64, f64)) -> Vec<FaceRun> {
    let boxes: Vec<Vec<FaceBox>> = seen.iter().map(|l| l.iter().map(|m| m.b).collect()).collect();
    let shot = shots(seen.len(), cuts);
    let mut out = vec![];
    for t in face_tracks(&boxes, fps, cuts, SURE) {
        let obs: Vec<(usize, Marked)> = t.points.iter().filter_map(|(k, b)| seen[*k].iter().find(|m| m.b == *b).map(|m| (*k, m.clone()))).collect();
        let mut pieces: Vec<Vec<(usize, Marked)>> = vec![];
        for o in obs {
            match pieces.last_mut() {
                Some(p) if (o.0 - p.last().unwrap().0) as f64 <= fps * GAP => p.push(o),
                _ => pieces.push(vec![o]),
            }
        }
        for p in pieces {
            out.push(run_of(&p, fps, size, |k| k == 0 || shot[k] != shot[k - 1], |k| k + 1 == seen.len() || shot[k + 1] != shot[k]));
        }
    }
    out
}

fn run_of(p: &[(usize, Marked)], fps: f64, size: (f64, f64), starts_shot: impl Fn(usize) -> bool, ends_shot: impl Fn(usize) -> bool) -> FaceRun {
    let (k0, k1) = (p[0].0, p.last().unwrap().0);
    let n = k1 - k0 + 1;
    let mut rows: Vec<[f64; N]> = vec![[0.0; N]; n];
    let mut last: Option<(usize, [f64; N])> = None;
    for (k, m) in p {
        let mut v = Pose::of(m, size).to_vec();
        if let Some((lk, lv)) = last {
            let turns = ((lv[3] - v[3]) / std::f64::consts::TAU).round();
            v[3] += turns * std::f64::consts::TAU;
            for g in lk + 1..*k {
                let u = (g - lk) as f64 / (k - lk) as f64;
                rows[g - k0] = std::array::from_fn(|i| lv[i] + (v[i] - lv[i]) * u);
            }
        }
        rows[k - k0] = v;
        last = Some((*k, v));
    }
    let col = |i: usize| -> Vec<f64> { rows.iter().map(|r| r[i]).collect() };
    let sigma = |i: usize| fps * if i < 2 { 0.17 } else if i < 4 { 0.3 } else { 0.4 };
    let mut cols: Vec<Vec<f64>> = (0..N).map(|i| if i < 14 { quad(&median5(&col(i)), sigma(i).max(2.0)) } else { col(i) }).collect();
    let ramp = (RAMP * fps).round().max(1.0);
    let (head, tail) = (!starts_shot(k0), !ends_shot(k1));
    let w: Vec<f64> = (0..n)
        .map(|i| {
            let pose = Pose::from_vec(&std::array::from_fn(|j| cols[j][i]));
            let d = pose.ld.exp();
            let edge = pose.e[0].min(size.0 - pose.e[0]).min(pose.e[1]).min(size.1 - pose.e[1]) / d;
            let mut w = smoothstep(0.45, 0.7, pose.conf) * (1.0 - smoothstep(YAW_FADE.0, YAW_FADE.1, pose.shape[0].abs())) * smoothstep(10.0, 20.0, d) * smoothstep(0.2, 0.9, edge);
            if head {
                w *= smoothstep(0.0, 1.0, i as f64 / ramp);
            }
            if tail {
                w *= smoothstep(0.0, 1.0, (n - 1 - i) as f64 / ramp);
            }
            w
        })
        .collect();
    cols[14] = gauss(&w, (0.1 * fps).max(1.0));
    if head {
        cols[14][0] = 0.0;
    }
    if tail {
        cols[14][n - 1] = 0.0;
    }
    let q = |v: f64, s: f64| ((v * s).round() / s) as f32;
    let mesh = mesh_of(p, fps, size, &cols);
    let frames = (0..n)
        .map(|i| {
            let pose = Pose::from_vec(&std::array::from_fn(|j| cols[j][i]));
            let pts = pose.points(size);
            let mut row = [0f32; 15];
            for (j, pt) in pts.iter().enumerate() {
                row[2 * j] = q(pt[0], 1e4);
                row[2 * j + 1] = q(pt[1], 1e4);
            }
            for (j, v) in pose.bbox(size).iter().enumerate() {
                row[10 + j] = q(*v, 1e4);
            }
            row[14] = q(pose.conf.clamp(0.0, 1.0), 1e3);
            row
        })
        .collect();
    FaceRun { start: k0, frames, mesh: mesh.into_iter().map(|f| f.into_iter().map(|v| q(v, 1e4)).collect()).collect() }
}

fn mesh_of(p: &[(usize, Marked)], fps: f64, size: (f64, f64), cols: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let (k0, k1) = (p[0].0, p.last().unwrap().0);
    let n = k1 - k0 + 1;
    let k = MESH.len() * 2;
    let rel = |m: &Marked, mesh: &[[f64; 2]]| -> Vec<f64> {
        let pose = Pose::of(m, size);
        let d = pose.ld.exp();
        let (c, s) = (pose.th.cos(), pose.th.sin());
        mesh.iter()
            .flat_map(|q| {
                let o = [q[0] * size.0 - pose.e[0], q[1] * size.1 - pose.e[1]];
                [(c * o[0] + s * o[1]) / d, (-s * o[0] + c * o[1]) / d]
            })
            .collect()
    };
    let known: Vec<(usize, Vec<f64>)> = p.iter().filter_map(|(f, m)| m.mesh.as_ref().map(|v| (f - k0, rel(m, v)))).collect();
    if known.is_empty() {
        return vec![];
    }
    let mut rows: Vec<Vec<f64>> = vec![vec![]; n];
    for (i, row) in rows.iter_mut().enumerate() {
        let after = known.partition_point(|(f, _)| *f < i);
        *row = match (known.get(after.wrapping_sub(1)).filter(|_| after > 0), known.get(after)) {
            (_, Some((f, v))) if *f == i => v.clone(),
            (Some((a, va)), Some((b, vb))) => va.iter().zip(vb).map(|(x, y)| x + (y - x) * (i - a) as f64 / (b - a) as f64).collect(),
            (Some((_, v)), None) | (None, Some((_, v))) => v.clone(),
            (None, None) => unreachable!(),
        };
    }
    let sm: Vec<Vec<f64>> = (0..k).map(|j| quad(&median5(&rows.iter().map(|r| r[j]).collect::<Vec<_>>()), (0.06 * fps).max(1.5))).collect();
    (0..n)
        .map(|i| {
            let (e, d, th) = ([cols[0][i], cols[1][i]], cols[2][i].exp(), cols[3][i]);
            let (c, s) = (th.cos(), th.sin());
            (0..MESH.len()).flat_map(|j| {
                let (x, y) = (sm[2 * j][i], sm[2 * j + 1][i]);
                [(e[0] + (c * x - s * y) * d) / size.0, (e[1] + (s * x + c * y) * d) / size.1]
            }).collect()
        })
        .collect()
}
