
use super::points::Marked;
use super::yunet::ort_env;
use crate::{Ctx, Result, fail};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use std::path::Path;
use std::sync::Mutex;
use yunxin_core::faces::MESH;

const SIDE: usize = 256;
const PRESENT: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roi {
    pub cx: f64,
    pub cy: f64,
    pub size: f64,
    pub angle: f64,
}

impl Roi {
    fn to_image(self, u: f64, v: f64) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        let (x, y) = ((u - 0.5) * self.size, (v - 0.5) * self.size);
        [c * x - s * y + self.cx, s * x + c * y + self.cy]
    }

    pub fn of_landmarks(p: &[[f64; 2]]) -> Roi {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for q in p {
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let (a, b) = (p[33], p[263]);
        Roi { cx: (lo[0] + hi[0]) / 2.0, cy: (lo[1] + hi[1]) / 2.0, size: (hi[0] - lo[0]).max(hi[1] - lo[1]) * 1.5, angle: (b[1] - a[1]).atan2(b[0] - a[0]) }
    }

    pub fn of_marked(m: &Marked, w: usize, h: usize) -> Roi {
        let (w, h) = (w as f64, h as f64);
        let (l, r) = (m.p[0], m.p[1]);
        Roi { cx: (m.b.x + m.b.w / 2.0) * w, cy: (m.b.y + m.b.h / 2.0) * h, size: (m.b.w * w).max(m.b.h * h) * 1.5, angle: ((r[1] - l[1]) * h).atan2((r[0] - l[0]) * w) }
    }
}

fn crop(bgr: &[u8], w: usize, h: usize, roi: &Roi) -> Vec<f32> {
    let mut out = vec![0f32; SIDE * SIDE * 3];
    let (s, c) = roi.angle.sin_cos();
    let px = |x: isize, y: isize, ch: usize| bgr[(y.clamp(0, h as isize - 1) as usize * w + x.clamp(0, w as isize - 1) as usize) * 3 + ch] as f32;
    for v in 0..SIDE {
        let y = ((v as f64 + 0.5) / SIDE as f64 - 0.5) * roi.size;
        for u in 0..SIDE {
            let x = ((u as f64 + 0.5) / SIDE as f64 - 0.5) * roi.size;
            let (sx, sy) = (c * x - s * y + roi.cx - 0.5, s * x + c * y + roi.cy - 0.5);
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = ((sx - x0) as f32, (sy - y0) as f32);
            let (x0, y0) = (x0 as isize, y0 as isize);
            let o = (v * SIDE + u) * 3;
            for k in 0..3 {
                let ch = 2 - k;
                let top = px(x0, y0, ch) * (1.0 - fx) + px(x0 + 1, y0, ch) * fx;
                let bot = px(x0, y0 + 1, ch) * (1.0 - fx) + px(x0 + 1, y0 + 1, ch) * fx;
                out[o + k] = (top * (1.0 - fy) + bot * fy) / 255.0;
            }
        }
    }
    out
}

pub struct FaceMesh {
    session: Mutex<Session>,
}

impl FaceMesh {
    pub fn new(model: &Path, dylib: &Path) -> Result<FaceMesh> {
        let env = ort_env(dylib)?;
        let s = Session::builder(&env)
            .ctx("人脸关键点模型加载不了")?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .ctx("人脸关键点模型加载不了")?
            .with_intra_threads(4)
            .ctx("人脸关键点模型加载不了")?
            .commit_from_file(model)
            .ctx(&format!("人脸关键点模型加载不了（{}）", model.display()))?;
        Ok(FaceMesh { session: Mutex::new(s) })
    }

    pub fn run(&self, bgr: &[u8], w: usize, h: usize, roi: &Roi) -> Result<(Vec<[f64; 2]>, f32)> {
        if bgr.len() != w * h * 3 || roi.size < 4.0 {
            return fail("画面大小不对");
        }
        let input = Tensor::from_array(([1usize, SIDE, SIDE, 3], crop(bgr, w, h, roi))).ctx("人脸关键点模型出错")?;
        let mut sess = self.session.lock().unwrap();
        let out = sess.run(ort::inputs!["input_12" => input]).ctx("人脸关键点模型出错")?;
        let get = |n: &str| out.get(n).map(|v| v.try_extract_tensor::<f32>().map(|(_, d)| d.to_vec()).ctx("人脸关键点模型出错"));
        let (Some(lm), Some(flag)) = (get("Identity"), get("Identity_1")) else { return fail("人脸关键点模型不对：缺输出") };
        let (lm, flag) = (lm?, flag?);
        if lm.len() != 478 * 3 || flag.is_empty() {
            return fail("人脸关键点模型不对：输出大小不对");
        }
        let pts = lm.chunks_exact(3).map(|p| roi.to_image(p[0] as f64 / SIDE as f64, p[1] as f64 / SIDE as f64)).collect();
        Ok((pts, 1.0 / (1.0 + (-flag[0]).exp())))
    }

    pub fn landmarks(&self, bgr: &[u8], w: usize, h: usize, m: &Marked) -> Result<Option<Vec<[f64; 2]>>> {
        let (first, ok) = self.run(bgr, w, h, &Roi::of_marked(m, w, h))?;
        if ok < PRESENT {
            return Ok(None);
        }
        let (pts, ok) = self.run(bgr, w, h, &Roi::of_landmarks(&first))?;
        Ok((ok >= PRESENT).then_some(pts))
    }
}

pub trait MeshDetector {
    fn mesh(&mut self, bgr: &[u8], w: usize, h: usize, face: &Marked) -> Result<Option<Vec<[f64; 2]>>>;
}

impl MeshDetector for FaceMesh {
    fn mesh(&mut self, bgr: &[u8], w: usize, h: usize, face: &Marked) -> Result<Option<Vec<[f64; 2]>>> {
        Ok(self.landmarks(bgr, w, h, face)?.map(|p| MESH.iter().map(|&i| [p[i as usize][0] / w as f64, p[i as usize][1] / h as f64]).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::FaceBox;

    #[test]
    fn roi_round_trip_and_crop_is_upright() {
        let r = Roi { cx: 100.0, cy: 80.0, size: 64.0, angle: 30f64.to_radians() };
        assert_eq!(r.to_image(0.5, 0.5), [100.0, 80.0]);
        let e = r.to_image(1.0, 0.5);
        assert!((e[0] - (100.0 + 32.0 * 30f64.to_radians().cos())).abs() < 1e-9 && (e[1] - (80.0 + 16.0)).abs() < 1e-9);
        let mut p = vec![[50.0, 50.0]; 478];
        p[0] = [10.0, 20.0];
        p[1] = [90.0, 60.0];
        p[33] = [30.0, 40.0];
        p[263] = [70.0, 40.0];
        let r = Roi::of_landmarks(&p);
        assert_eq!((r.cx, r.cy, r.size, r.angle), (50.0, 40.0, 120.0, 0.0));
        let (w, h) = (40usize, 40usize);
        let bgr: Vec<u8> = (0..w * h).flat_map(|i| if i % w >= 20 { [255u8; 3] } else { [0u8; 3] }).collect();
        let m = Marked { b: FaceBox { x: 0.25, y: 0.25, w: 0.5, h: 0.5, conf: 1.0 }, p: [[0.4, 0.5], [0.6, 0.5], [0.5, 0.55], [0.45, 0.6], [0.55, 0.6]], mesh: None };
        let roi = Roi::of_marked(&m, w, h);
        assert_eq!((roi.cx, roi.cy, roi.size, roi.angle), (20.0, 20.0, 30.0, 0.0));
        let c = crop(&bgr, w, h, &roi);
        assert!(c[(128 * SIDE + 10) * 3] < 0.01 && c[(128 * SIDE + 245) * 3] > 0.99);
        let c = crop(&bgr, w, h, &Roi { angle: std::f64::consts::PI, ..roi });
        assert!(c[(128 * SIDE + 10) * 3] > 0.99 && c[(128 * SIDE + 245) * 3] < 0.01);
    }
}
