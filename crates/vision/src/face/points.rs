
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

#[cfg(test)]
mod tests {
    use super::*;

    fn face(cx: f64, cy: f64, d: f64, yaw: f64, jitter: [f64; 2], conf: f64) -> Marked {
        let s = 1000.0;
        let p = |x: f64, y: f64| [(cx + x * d + jitter[0]) / s, (cy + y * d + jitter[1]) / s];
        Marked { b: FaceBox { x: (cx - d) / s, y: (cy - 0.6 * d) / s, w: 2.0 * d / s, h: 2.2 * d / s, conf }, p: [p(-0.5, 0.0), p(0.5, 0.0), p(yaw, 0.6), p(-0.4, 1.05), p(0.4, 1.05)], mesh: None }
    }
    fn rnd(seed: &mut u64) -> f64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
    }
    const SIZE: (f64, f64) = (1000.0, 1000.0);

    #[test]
    fn jitter_is_smoothed_without_lag() {
        let mut seed = 7;
        let truth = |k: usize| 300.0 + k as f64 * 2.0;
        let seen: Vec<Vec<Marked>> = (0..90).map(|k| vec![face(truth(k), 400.0, 120.0, 0.0, [rnd(&mut seed) * 6.0, rnd(&mut seed) * 6.0], 0.9)]).collect();
        let runs = runs_of(&seen, 30.0, &[], SIZE);
        assert_eq!(runs.len(), 1);
        let (mut raw, mut got) = (0.0, 0.0);
        for (k, (r, s)) in runs[0].frames.iter().zip(&seen).enumerate().take(80).skip(10) {
            let ex = (r[0] + r[2]) as f64 / 2.0 * 1000.0;
            got += (ex - truth(k)).abs();
            raw += ((s[0].p[0][0] + s[0].p[1][0]) / 2.0 * 1000.0 - truth(k)).abs();
        }
        assert!(got < raw * 0.5, "抹平后平均差 {:.2}，原来 {:.2}", got / 70.0, raw / 70.0);
        assert!(got / 70.0 < 0.8, "跟不上：平均差 {:.2} 像素", got / 70.0);
        assert!(runs[0].frames[45][14] > 0.95, "正脸可信度满");
    }

    #[test]
    fn profile_fades_out_smoothly_and_back() {
        let yaw = |k: usize| 0.4 * (std::f64::consts::PI * k as f64 / 120.0).sin();
        let seen: Vec<Vec<Marked>> = (0..120).map(|k| vec![face(500.0, 400.0, 120.0, yaw(k), [0.0; 2], 0.9)]).collect();
        let w: Vec<f32> = runs_of(&seen, 30.0, &[], SIZE)[0].frames.iter().map(|r| r[14]).collect();
        assert!(w[0] > 0.95 && w[119] > 0.9, "正着的时候满");
        assert!(w[60] < 0.01, "侧着的时候不变形：{}", w[60]);
        assert!(w.windows(2).all(|p| (p[1] - p[0]).abs() < 0.15), "不能一下跳");
    }

    #[test]
    fn leaving_frame_ramps_but_cut_snaps_and_two_faces() {
        let seen: Vec<Vec<Marked>> = (0..100)
            .map(|k| {
                let mut v = vec![face(700.0, 400.0, 100.0, 0.0, [0.0; 2], 0.9)];
                if k < 50 {
                    v.push(face(250.0, 400.0, 100.0, 0.0, [0.0; 2], 0.9));
                }
                v
            })
            .collect();
        let runs = runs_of(&seen, 30.0, &[60], SIZE);
        let gone = runs.iter().find(|r| r.frames[0][0] < 0.4).unwrap();
        assert_eq!((gone.start, gone.frames.len()), (0, 50));
        assert!(gone.frames[0][14] > 0.95, "从这一段开头就在：不渐入");
        assert!(gone.frames[49][14] == 0.0 && gone.frames[44][14] > 0.05 && gone.frames[44][14] < 0.9, "跟丢前渐出");
        let stay: Vec<&FaceRun> = runs.iter().filter(|r| r.frames[0][0] > 0.6).collect();
        assert_eq!(stay.len(), 2, "镜头切换处分成两串");
        let a = stay.iter().find(|r| r.start == 0).unwrap();
        assert!(a.frames[59][14] > 0.95, "镜头切换前不渐出");
        assert!(stay.iter().find(|r| r.start == 60).unwrap().frames[0][14] > 0.95, "新镜头不渐入");
    }

    #[test]
    fn mesh_follows_head_and_mouth_smooths_jitter_and_fills_gaps() {
        let mut seed = 11;
        let truth = |k: usize, j: usize| -> [f64; 2] {
            let (cx, cy) = (300.0 + k as f64 * 2.0, 400.0);
            let open = if j == 0 { 10.0 * (std::f64::consts::TAU * 3.0 * k as f64 / 30.0).sin() } else { 0.0 };
            [cx + (j % 10) as f64 * 12.0 - 54.0, cy + (j / 10) as f64 * 12.0 - 40.0 + open]
        };
        let seen: Vec<Vec<Marked>> = (0..90)
            .map(|k| {
                let mut m = face(300.0 + k as f64 * 2.0, 400.0, 120.0, 0.0, [0.0; 2], 0.9);
                if !(30..34).contains(&k) {
                    m.mesh = Some(Arc::new((0..MESH.len()).map(|j| { let t = truth(k, j); [(t[0] + rnd(&mut seed) * 4.0) / 1000.0, (t[1] + rnd(&mut seed) * 4.0) / 1000.0] }).collect()));
                }
                vec![m]
            })
            .collect();
        let runs = runs_of(&seen, 30.0, &[], SIZE);
        let m = &runs[0].mesh;
        assert_eq!((m.len(), m[0].len()), (90, MESH.len() * 2));
        let (mut raw, mut got) = (0.0, 0.0);
        for k in 10..80 {
            for j in 1..MESH.len() {
                let t = truth(k, j);
                got += (m[k][2 * j] as f64 * 1000.0 - t[0]).hypot(m[k][2 * j + 1] as f64 * 1000.0 - t[1]);
                if let Some(r) = &seen[k][0].mesh {
                    raw += (r[j][0] * 1000.0 - t[0]).hypot(r[j][1] * 1000.0 - t[1]);
                }
            }
        }
        assert!(got < raw * 0.75, "抖没抹掉：{got:.0} vs {raw:.0}");
        let lip: Vec<f64> = (0..90).map(|k| m[k][1] as f64 * 1000.0 - 400.0 + 40.0).collect();
        let amp = lip[20..70].iter().cloned().fold(f64::MIN, f64::max) - lip[20..70].iter().cloned().fold(f64::MAX, f64::min);
        assert!(amp > 14.0, "嘴的张合抹没了：幅度 {amp:.1}（原来 20）");
        assert!(m[31].iter().all(|v| v.is_finite() && *v > 0.0), "没认出的帧要补上");
        let none: Vec<Vec<Marked>> = (0..10).map(|_| vec![face(500.0, 400.0, 120.0, 0.0, [0.0; 2], 0.9)]).collect();
        assert!(runs_of(&none, 30.0, &[], SIZE)[0].mesh.is_empty());
    }

    #[test]
    fn short_gap_bridged_long_gap_split_and_rolled_points_kept() {
        let m = face(500.0, 500.0, 100.0, 0.05, [0.0; 2], 0.9);
        let (c, s) = (20f64.to_radians().cos(), 20f64.to_radians().sin());
        let rot = |q: [f64; 2]| [0.5 + c * (q[0] - 0.5) - s * (q[1] - 0.5), 0.5 + s * (q[0] - 0.5) + c * (q[1] - 0.5)];
        let tilted = Marked { p: m.p.map(rot), ..m.clone() };
        let back = Pose::of(&tilted, SIZE).points(SIZE);
        for (a, b) in back.iter().zip(tilted.p) {
            assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
        }
        let seen: Vec<Vec<Marked>> = (0..120).map(|k| if (40..45).contains(&k) || (70..100).contains(&k) { vec![] } else { vec![m.clone()] }).collect();
        let runs = runs_of(&seen, 30.0, &[], SIZE);
        assert_eq!(runs.iter().map(|r| (r.start, r.frames.len())).collect::<Vec<_>>(), vec![(0, 70), (100, 20)]);
        assert!(runs[0].frames[42][14] > 0.9, "短的断口照样变形");
    }
}
