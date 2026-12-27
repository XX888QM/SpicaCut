// Copyright (c) 2020 Shiqi Yu, YuNet (OpenCV Zoo), MIT

use super::points::Marked;
use super::{FaceBox, FaceDetector};
use crate::{Ctx, Result, fail};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

static ENV: Mutex<Option<ort::environment::Environment>> = Mutex::new(None);

fn bundled_ort(exe: &Path) -> Option<PathBuf> {
    let contents = exe.parent().filter(|d| d.file_name() == Some("MacOS".as_ref()))?.parent()?;
    let app = contents.parent().filter(|a| contents.file_name() == Some("Contents".as_ref()) && a.extension() == Some("app".as_ref()))?;
    Some(app.join("Contents/Frameworks/libonnxruntime.dylib")).filter(|p| p.is_file())
}

pub fn ort_env(dylib: &Path) -> Result<ort::environment::Environment> {
    let mut env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = env.as_ref() {
        return Ok(e.clone());
    }
    let own = if cfg!(target_os = "macos") { std::env::current_exe().and_then(|p| p.canonicalize()).ok().and_then(|p| bundled_ort(&p)) } else { None };
    let dylib = own.as_deref().unwrap_or(dylib);
    let built = ort::init_from(dylib)
        .map_err(|e| format!("ONNX Runtime 加载不了（{}）：{e}", dylib.display()))
        .and_then(|b| b.with_name("yunxin-vision").build().map_err(|e| e.to_string()));
    match built {
        Ok(e) => Ok(env.insert(e).clone()),
        Err(m) => fail(m),
    }
}

pub struct YuNet {
    sessions: Vec<Mutex<Session>>,
    iw: usize,
    ih: usize,
    pub min_score: f32,
}

#[derive(Debug, Clone, Copy)]
struct Tile {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

fn grid(w: usize, h: usize, side: usize, overlap: usize) -> Vec<Tile> {
    let axis = |len: usize| -> Vec<(usize, usize)> {
        if len <= side {
            return vec![(0, len)];
        }
        let n = (len - overlap).div_ceil(side - overlap);
        (0..n).map(|i| ((len - side) * i / (n - 1), side)).collect()
    };
    let (xs, ys) = (axis(w), axis(h));
    ys.iter().flat_map(|&(y, th)| xs.iter().map(move |&(x, tw)| Tile { x, y, w: tw, h: th })).collect()
}

fn mean_luma(bgr: &[u8]) -> f64 {
    let n = bgr.len() / 3;
    let step = (n / 20000).max(1);
    let (mut s, mut c) = (0f64, 0f64);
    for i in (0..n).step_by(step) {
        let p = &bgr[i * 3..i * 3 + 3];
        s += 0.114 * p[0] as f64 + 0.587 * p[1] as f64 + 0.299 * p[2] as f64;
        c += 1.0;
    }
    s / c.max(1.0)
}

fn brighten_lut(mean: f64) -> Option<[u8; 256]> {
    if mean >= 80.0 {
        return None;
    }
    let g = ((110.0f64 / 255.0).ln() / (mean.max(2.0) / 255.0).ln()).clamp(0.3, 1.0);
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = (255.0 * (i as f64 / 255.0).powf(g)).round() as u8;
    }
    Some(lut)
}
fn brightened(bgr: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    match brighten_lut(mean_luma(bgr)) {
        Some(l) => bgr.iter().map(|v| l[*v as usize]).collect::<Vec<u8>>().into(),
        None => bgr.into(),
    }
}

fn fill(input: &mut [f32], bgr: &[u8], w: usize, t: &Tile, iw: usize, ih: usize) -> f64 {
    let s = (iw as f64 / t.w as f64).min(ih as f64 / t.h as f64);
    let (rw, rh) = (((t.w as f64 * s) as usize).min(iw), ((t.h as f64 * s) as usize).min(ih));
    let plane = iw * ih;
    let xs: Vec<(usize, usize, f32)> = (0..rw)
        .map(|xx| {
            let sx = ((xx as f64 + 0.5) / s - 0.5).clamp(0.0, (t.w - 1) as f64);
            let x0 = sx as usize;
            ((t.x + x0) * 3, (t.x + (x0 + 1).min(t.w - 1)) * 3, (sx - x0 as f64) as f32)
        })
        .collect();
    for yy in 0..rh {
        let sy = ((yy as f64 + 0.5) / s - 0.5).clamp(0.0, (t.h - 1) as f64);
        let y0 = sy as usize;
        let fy = (sy - y0 as f64) as f32;
        let (r0, r1) = (&bgr[(t.y + y0) * w * 3..], &bgr[(t.y + (y0 + 1).min(t.h - 1)) * w * 3..]);
        for (xx, &(a, b, fx)) in xs.iter().enumerate() {
            for c in 0..3 {
                let top = r0[a + c] as f32 * (1.0 - fx) + r0[b + c] as f32 * fx;
                let bot = r1[a + c] as f32 * (1.0 - fx) + r1[b + c] as f32 * fx;
                input[c * plane + yy * iw + xx] = top * (1.0 - fy) + bot * fy;
            }
        }
    }
    s
}

#[allow(clippy::too_many_arguments)]
fn run_tile(session: &mut Session, bgr: &[u8], w: usize, h: usize, t: &Tile, iw: usize, ih: usize, min_score: f32) -> Result<Vec<FaceBox>> {
    Ok(nms(run_tile_marks(session, bgr, w, h, t, iw, ih, min_score)?.into_iter().map(|m| m.b).collect(), 0.3))
}

#[allow(clippy::too_many_arguments)]
fn run_tile_marks(session: &mut Session, bgr: &[u8], w: usize, h: usize, t: &Tile, iw: usize, ih: usize, min_score: f32) -> Result<Vec<Marked>> {
    let mut input = vec![0f32; 3 * iw * ih];
    let s = fill(&mut input, bgr, w, t, iw, ih);
    let tensor = Tensor::from_array(([1usize, 3, ih, iw], input)).ctx("人脸模型出错")?;
    let outputs = session.run(ort::inputs!["input" => tensor]).ctx("人脸模型出错")?;
    let mut found = vec![];
    for stride in [8usize, 16, 32] {
        let get = |n: &str| outputs.get(format!("{n}_{stride}").as_str()).map(|v| v.try_extract_tensor::<f32>().map(|(_, d)| d.to_vec()).ctx("人脸模型出错"));
        let (Some(cls), Some(obj), Some(bbox)) = (get("cls"), get("obj"), get("bbox")) else { return fail("人脸模型不对：缺 cls/obj/bbox 输出") };
        let (cls, obj, bbox) = (cls?, obj?, bbox?);
        let kps = get("kps").transpose()?;
        let cols = iw / stride;
        for (i, (c, o)) in cls.iter().zip(&obj).enumerate() {
            let score = (c.clamp(0.0, 1.0) * o.clamp(0.0, 1.0)).sqrt();
            if score < min_score {
                continue;
            }
            let (r, col) = ((i / cols) as f32, (i % cols) as f32);
            let st = stride as f32;
            let (cx, cy) = ((col + bbox[i * 4]) * st, (r + bbox[i * 4 + 1]) * st);
            let (bw, bh) = (bbox[i * 4 + 2].exp() * st, bbox[i * 4 + 3].exp() * st);
            let (x, y) = ((cx - bw / 2.0) as f64 / s, (cy - bh / 2.0) as f64 / s);
            let b = FaceBox { x: (t.x as f64 + x) / w as f64, y: (t.y as f64 + y) / h as f64, w: bw as f64 / s / w as f64, h: bh as f64 / s / h as f64, conf: score as f64 };
            let mut p = [[0.0; 2]; 5];
            if let Some(k) = &kps {
                for (j, q) in p.iter_mut().enumerate() {
                    let (px, py) = ((col + k[i * 10 + 2 * j]) * st, (r + k[i * 10 + 2 * j + 1]) * st);
                    *q = [(t.x as f64 + px as f64 / s) / w as f64, (t.y as f64 + py as f64 / s) / h as f64];
                }
            }
            found.push(Marked { b, p, mesh: None });
        }
    }
    Ok(found)
}

fn nms(mut l: Vec<FaceBox>, limit: f64) -> Vec<FaceBox> {
    l.sort_by(|a, b| b.conf.total_cmp(&a.conf));
    let mut out: Vec<FaceBox> = vec![];
    for b in l {
        if out.iter().all(|o| super::track::iou(o, &b) <= limit) {
            out.push(b);
        }
    }
    out
}

fn rotate90(bgr: &[u8], w: usize, h: usize, cw: bool) -> Vec<u8> {
    let mut out = vec![0u8; bgr.len()];
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = if cw { (h - 1 - y, x) } else { (y, w - 1 - x) };
            let (s, d) = ((y * w + x) * 3, (ny * h + nx) * 3);
            out[d..d + 3].copy_from_slice(&bgr[s..s + 3]);
        }
    }
    out
}
fn unrotate(b: &FaceBox, cw: bool) -> FaceBox {
    if cw {
        FaceBox { x: b.y, y: 1.0 - b.x - b.w, w: b.h, h: b.w, conf: b.conf }
    } else {
        FaceBox { x: 1.0 - b.y - b.h, y: b.x, w: b.h, h: b.w, conf: b.conf }
    }
}

impl YuNet {
    pub fn new(model: &Path, dylib: &Path) -> Result<YuNet> {
        YuNet::with_sessions(model, dylib, 8, 1, cfg!(target_os = "macos"))
    }

    pub fn with_sessions(model: &Path, dylib: &Path, n: usize, threads: usize, gpu: bool) -> Result<YuNet> {
        let env = ort_env(dylib)?;
        let mut sessions = vec![];
        for _ in 0..n.max(1) {
            let mut b = Session::builder(&env).ctx("人脸模型加载不了")?;
            if gpu && cfg!(target_os = "macos") {
                let ep = ort::ep::CoreML::default().with_compute_units(ort::ep::coreml::ComputeUnits::CPUAndGPU).with_model_format(ort::ep::coreml::ModelFormat::MLProgram).build();
                b = b.with_execution_providers([ep]).ctx("人脸模型加载不了")?;
            }
            let s = b
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .ctx("人脸模型加载不了")?
                .with_intra_threads(threads.max(1))
                .ctx("人脸模型加载不了")?
                .commit_from_file(model)
                .ctx(&format!("人脸模型加载不了（{}）", model.display()))?;
            sessions.push(Mutex::new(s));
        }
        let dims: Vec<i64> = sessions[0].lock().unwrap().inputs().first().and_then(|i| i.dtype().tensor_shape().map(|s| s.to_vec())).unwrap_or_default();
        let (ih, iw) = match dims.as_slice() {
            [_, _, h, w] if *h > 0 && *w > 0 => (*h as usize, *w as usize),
            _ => (640, 640),
        };
        Ok(YuNet { sessions, iw, ih, min_score: 0.5 })
    }

    pub fn input_size(&self) -> (usize, usize, Vec<i64>) {
        let dims = self.sessions[0].lock().unwrap().inputs().first().and_then(|i| i.dtype().tensor_shape().map(|s| s.to_vec())).unwrap_or_default();
        (self.iw, self.ih, dims)
    }

    fn run_all(&self, all: &[(&[u8], usize, usize, Tile)]) -> Result<Vec<Vec<FaceBox>>> {
        let next = AtomicUsize::new(0);
        let out = Mutex::new(Ok(vec![vec![]; all.len()]));
        let (iw, ih, min) = (self.iw, self.ih, self.min_score);
        std::thread::scope(|sc| {
            for sess in self.sessions.iter().take(all.len()) {
                let (next, out) = (&next, &out);
                sc.spawn(move || {
                    let mut sess = sess.lock().unwrap();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(bgr, w, h, t)) = all.get(i) else { break };
                        let got = run_tile(&mut sess, bgr, w, h, &t, iw, ih, min);
                        let mut o = out.lock().unwrap();
                        match (got, &mut *o) {
                            (Ok(b), Ok(list)) => list[i] = b,
                            (Err(e), Ok(_)) => *o = Err(e),
                            _ => {}
                        }
                    }
                });
            }
        });
        out.into_inner().unwrap()
    }

    fn plan(w: usize, h: usize, close: bool) -> Vec<Tile> {
        let long = w.max(h) as f64;
        let mut all = vec![Tile { x: 0, y: 0, w, h }];
        for factor in [0.675, 0.3375].into_iter().take(if close { 2 } else { 1 }) {
            let side = ((long * factor) as usize).max(1);
            all.extend(grid(w, h, side, 64.min(side / 2)));
        }
        all
    }
}

impl YuNet {
    fn run_marks(&self, bgr: &[u8], w: usize, h: usize, all: &[Tile]) -> Result<Vec<Vec<Marked>>> {
        let next = AtomicUsize::new(0);
        let out: Mutex<Result<Vec<Vec<Marked>>>> = Mutex::new(Ok(vec![vec![]; all.len()]));
        let (iw, ih, min) = (self.iw, self.ih, self.min_score);
        std::thread::scope(|sc| {
            for sess in self.sessions.iter().take(all.len()) {
                let (next, out) = (&next, &out);
                sc.spawn(move || {
                    let mut sess = sess.lock().unwrap();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(t) = all.get(i) else { break };
                        let got = run_tile_marks(&mut sess, bgr, w, h, t, iw, ih, min);
                        let mut o = out.lock().unwrap();
                        match (got, &mut *o) {
                            (Ok(m), Ok(list)) => list[i] = m,
                            (Err(e), Ok(_)) => *o = Err(e),
                            _ => {}
                        }
                    }
                });
            }
        });
        out.into_inner().unwrap()
    }

    pub fn marks(&self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<Marked>> {
        if bgr.len() != w * h * 3 {
            return fail("画面大小不对");
        }
        let img = brightened(bgr);
        let found = super::points::dedup(self.run_marks(&img, w, h, &[Tile { x: 0, y: 0, w, h }])?.remove(0));
        let tiles: Vec<Tile> = found
            .iter()
            .map(|m| {
                let side = ((m.b.w * w as f64).max(m.b.h * h as f64) * 2.4).clamp(96.0, w.min(h) as f64) as usize;
                let at = |c: f64, len: usize| ((c - side as f64 / 2.0).round().max(0.0) as usize).min(len - side);
                Tile { x: at((m.b.x + m.b.w / 2.0) * w as f64, w), y: at((m.b.y + m.b.h / 2.0) * h as f64, h), w: side, h: side }
            })
            .collect();
        let close = self.run_marks(&img, w, h, &tiles)?;
        Ok(found
            .into_iter()
            .zip(close)
            .map(|(m, near)| near.into_iter().map(|n| (super::track::iou(&n.b, &m.b), n)).filter(|(o, _)| *o > 0.4).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(m, |(_, n)| n))
            .collect())
    }
}

impl FaceDetector for YuNet {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> Result<Vec<FaceBox>> {
        if bgr.len() != w * h * 3 {
            return fail("画面大小不对");
        }
        let img = brightened(bgr);
        let all: Vec<_> = YuNet::plan(w, h, close).into_iter().map(|t| (&img[..], w, h, t)).collect();
        Ok(self.run_all(&all)?.concat())
    }
    fn detect_turned(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<FaceBox>> {
        if bgr.len() != w * h * 3 {
            return fail("画面大小不对");
        }
        let img = brightened(bgr);
        let (cw, ccw) = (rotate90(&img, w, h, true), rotate90(&img, w, h, false));
        let tiles = YuNet::plan(h, w, false);
        let all: Vec<_> = [&cw, &ccw].into_iter().flat_map(|r| tiles.iter().map(move |&t| (&r[..], h, w, t))).collect();
        let (got, n) = (self.run_all(&all)?, tiles.len());
        Ok(got.iter().enumerate().flat_map(|(i, l)| l.iter().map(move |b| unrotate(b, i < n))).collect())
    }
    fn sure(&self) -> f64 {
        super::SURE
    }
    fn zooms(&self) -> bool {
        true
    }
}
