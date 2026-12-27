
use super::FaceBox;
use crate::{Ctx, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

pub struct Thumbs {
    file: File,
    path: PathBuf,
    pub w: usize,
    pub h: usize,
    pub n: usize,
}

impl Thumbs {
    pub fn new(w: usize, h: usize) -> Result<Thumbs> {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("yx-thumbs-{}-{}.gray", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let file = File::options().read(true).write(true).create(true).truncate(true).open(&path).ctx("临时文件建不了")?;
        Ok(Thumbs { file, path, w, h, n: 0 })
    }
    pub fn push_bgr(&mut self, bgr: &[u8], bw: usize, bh: usize) -> Result<()> {
        let (sx, sy) = (bw / self.w, bh / self.h);
        let mut g = vec![0u8; self.w * self.h];
        for y in 0..self.h {
            for x in 0..self.w {
                let mut s = 0u32;
                for j in 0..sy {
                    let row = (y * sy + j) * bw;
                    for i in 0..sx {
                        let p = (row + x * sx + i) * 3;
                        s += (bgr[p] as u32 * 29 + bgr[p + 1] as u32 * 150 + bgr[p + 2] as u32 * 77) >> 8;
                    }
                }
                g[y * self.w + x] = (s / (sx * sy) as u32) as u8;
            }
        }
        self.file.seek(SeekFrom::Start((self.n * self.w * self.h) as u64)).ctx("临时文件写不进")?;
        self.file.write_all(&g).ctx("临时文件写不进（硬盘满了？）")?;
        self.n += 1;
        Ok(())
    }
    pub fn get(&mut self, k: usize) -> Result<Vec<u8>> {
        let mut g = vec![0u8; self.w * self.h];
        self.file.seek(SeekFrom::Start((k * self.w * self.h) as u64)).ctx("临时文件读不出")?;
        self.file.read_exact(&mut g).ctx("临时文件读不出")?;
        Ok(g)
    }
}
impl Drop for Thumbs {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn patch(g: &[u8], w: usize, x: usize, y: usize, pw: usize, ph: usize, step: usize) -> (Vec<f32>, f32) {
    let mut v = Vec::with_capacity((pw / step + 1) * (ph / step + 1));
    for j in (0..ph).step_by(step) {
        for i in (0..pw).step_by(step) {
            v.push(g[(y + j) * w + x + i] as f32);
        }
    }
    let m = v.iter().sum::<f32>() / v.len() as f32;
    v.iter_mut().for_each(|p| *p -= m);
    let e = v.iter().map(|p| p * p).sum::<f32>();
    (v, e)
}

#[allow(clippy::too_many_arguments)]
pub fn follow(th: &mut Thumbs, k0: usize, b: FaceBox, way: i64, max_n: usize, lo: usize, hi: usize, quit: f64, least: usize) -> Result<Vec<Option<FaceBox>>> {
    let mut out = vec![Some(b)];
    let (w, h) = (th.w, th.h);
    let pw = ((b.w * w as f64).round() as usize).min(w);
    let ph = ((b.h * h as f64).round() as usize).min(h);
    if pw < 6 || ph < 6 || k0 >= th.n {
        return Ok(out);
    }
    let clampx = |x: f64| (x.round().max(0.0) as usize).min(w - pw);
    let clampy = |y: f64| (y.round().max(0.0) as usize).min(h - ph);
    let (mut px, mut py) = (clampx(b.x * w as f64), clampy(b.y * h as f64));
    let step = (pw.max(ph) / 20).max(1);
    let (mut tpl, mut te) = patch(&th.get(k0)?, w, px, py, pw, ph, step);
    if te < 1.0 {
        return Ok(out);
    }
    let r = 3.max((pw.max(ph) as f64 * 0.5) as i64);
    for n in 1..=max_n {
        let k = k0 as i64 + way * n as i64;
        if k < lo as i64 || k >= hi as i64 || k as usize >= th.n {
            break;
        }
        let g = th.get(k as usize)?;
        let (mut best, mut bx, mut by) = (-1f32, px, py);
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (px as i64 + dx, py as i64 + dy);
                if x < 0 || y < 0 || x as usize + pw > w || y as usize + ph > h {
                    continue;
                }
                let (v, e) = patch(&g, w, x as usize, y as usize, pw, ph, step);
                if e < 1.0 {
                    continue;
                }
                let c = tpl.iter().zip(&v).map(|(a, b)| a * b).sum::<f32>() / (te * e).sqrt();
                if c > best {
                    best = c;
                    bx = x as usize;
                    by = y as usize;
                }
            }
        }
        let conf = best.max(0.0) as f64;
        if conf < quit && n > least {
            break;
        }
        px = bx;
        py = by;
        out.push(Some(FaceBox { x: px as f64 / w as f64, y: py as f64 / h as f64, w: b.w, h: b.h, conf }));
        if conf > 0.8 {
            let (v, _) = patch(&g, w, px, py, pw, ph, step);
            tpl.iter_mut().zip(&v).for_each(|(t, n)| *t = *t * 0.8 + n * 0.2);
            te = tpl.iter().map(|p| p * p).sum();
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_moving_blob_and_stops_when_gone() {
        let (w, h) = (120usize, 80usize);
        let mut th = Thumbs::new(w, h).unwrap();
        for k in 0..25usize {
            let mut bgr = vec![60u8; w * h * 3];
            if k < 15 {
                for y in 30..50 {
                    for x in 0..20 {
                        let v = (128.0 + 100.0 * ((x as f64 * 0.7).sin() * (y as f64 * 0.5).cos())) as u8;
                        let p = (y * w + 10 + 2 * k + x) * 3;
                        bgr[p..p + 3].fill(v);
                    }
                }
            }
            th.push_bgr(&bgr, w, h).unwrap();
        }
        let b = FaceBox { x: 10.0 / w as f64, y: 30.0 / h as f64, w: 20.0 / w as f64, h: 20.0 / h as f64, conf: 0.9 };
        let got = follow(&mut th, 0, b, 1, 24, 0, 25, 0.5, 2).unwrap();
        let at10 = got[10].unwrap();
        assert!(((at10.x * w as f64) - 30.0).abs() <= 1.0, "{at10:?}");
        assert!(got.len() <= 16, "人不见了还在跟：{}", got.len());
    }
}
