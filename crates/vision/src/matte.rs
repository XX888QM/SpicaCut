
use crate::ffmpeg::{Facts, Frames, ffmpeg_bin};
use crate::face::yunet::ort_env;
use crate::{Ctx, Error, ErrorCode, Reporter, Result, Us, fail};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn work_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let s = (512.0 / w.min(h)).min(1024.0 / w.max(h));
    let r32 = |x: f64| (((x * s) / 32.0).round() as u32 * 32).max(32);
    (r32(w), r32(h))
}

#[derive(Clone, Copy)]
pub enum MatteModel<'a> {
    Portrait(&'a Path),
    Subject(&'a [u8]),
    Refined(&'a Path, &'a [u8]),
}

pub struct Modnet {
    session: Session,
    subject: bool,
    refine: Option<Session>,
    w: usize,
    h: usize,
    input: Vec<f32>,
}

impl Modnet {
    pub fn new(model: &Path, dylib: &Path, size: (u32, u32), gpu: bool) -> Result<Modnet> {
        Self::with_model(MatteModel::Portrait(model), dylib, size, gpu)
    }

    pub fn with_model(model: MatteModel<'_>, dylib: &Path, size: (u32, u32), gpu: bool) -> Result<Modnet> {
        let env = ort_env(dylib)?;
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut b = Session::builder(&env).ctx("人像抠图模型加载不了")?;
        if gpu && cfg!(target_os = "macos") {
            let ep = ort::ep::CoreML::default().with_compute_units(ort::ep::coreml::ComputeUnits::CPUAndGPU).with_model_format(ort::ep::coreml::ModelFormat::MLProgram).build();
            b = b.with_execution_providers([ep]).ctx("人像抠图模型加载不了")?;
        }
        let mut b = b.with_optimization_level(GraphOptimizationLevel::Level3).ctx("人像抠图模型加载不了")?;
        for (name, v) in [("batch_size", 1), ("height", h), ("width", w)] {
            b = b.with_dimension_override(name, v as i64).ctx("人像抠图模型加载不了")?;
        }
        let session = match model {
            MatteModel::Subject(bytes) => b.commit_from_memory(bytes).ctx("精细主体模型加载不了")?,
            MatteModel::Portrait(path) | MatteModel::Refined(path, _) => b.commit_from_file(path).ctx("人像抠图模型加载不了")?,
        };
        let refine = match model {
            MatteModel::Refined(_, bytes) => Some(Session::builder(&env).ctx("边缘精修模型加载不了")?.commit_from_memory(bytes).ctx("边缘精修模型加载不了")?),
            _ => None,
        };
        Ok(Modnet { session, subject: matches!(model, MatteModel::Subject(_)), refine, w, h, input: vec![0.0; 3 * w * h] })
    }

    pub fn alpha(&mut self, rgb: &[u8]) -> Result<Vec<u8>> {
        let n = self.w * self.h;
        if rgb.len() != n * 3 {
            return fail(format!("画面大小不对：要 {}×{}", self.w, self.h));
        }
        for (i, p) in rgb.chunks_exact(3).enumerate() {
            for (c, v) in p.iter().enumerate() {
                self.input[c * n + i] = if self.subject {
                    (*v as f32 / 255. - [0.485, 0.456, 0.406][c]) / [0.229, 0.224, 0.225][c]
                } else {
                    *v as f32 / 127.5 - 1.0
                };
            }
        }
        let tensor = ort::value::TensorRef::from_array_view(([1usize, 3, self.h, self.w], self.input.as_slice())).ctx("抠图模型输入出错")?;
        let out = self.session.run(ort::inputs![tensor]).ctx("人像抠图模型出错")?;
        let (_, v) = out[out.len() - 1].try_extract_tensor::<f32>().ctx("人像抠图模型出错")?;
        if v.len() != n {
            return fail(format!("人像抠图模型输出 {} 个点，要 {n} 个", v.len()));
        }
        let mut a: Vec<u8> = v.iter().map(|&x| {
            let alpha = if self.subject { 1. / (1. + (-x).exp()) } else { x };
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
        }).collect();
        if let Some(net) = &mut self.refine {
            let radius = ((self.w.max(self.h) + 32) / 64).max(4);
            let tri = trimap(&a, self.w, self.h, radius);
            let mut input = self.input.clone();
            input.extend(tri.iter().map(|&v| v as f32 / 255.));
            let tensor = Tensor::from_array(([1usize, 4, self.h, self.w], input)).ctx("边缘精修输入出错")?;
            let out = net.run(ort::inputs![tensor]).ctx("边缘精修出错")?;
            let (_, v) = out[0].try_extract_tensor::<f32>().ctx("边缘精修输出出错")?;
            if v.len() != n {
                return fail(format!("边缘精修输出 {} 个点，要 {n} 个", v.len()));
            }
            for (i, px) in a.iter_mut().enumerate() {
                *px = if tri[i] == 128 { (v[i].clamp(0., 1.) * 255.).round() as u8 } else { tri[i] };
            }
        }
        Ok(a)
    }
}

fn trimap(alpha: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    let stride = w + 1;
    let mut sum = vec![0u32; stride * (h + 1)];
    for y in 0..h {
        let mut row = 0;
        for x in 0..w {
            row += match alpha[y * w + x] { 0..=10 => 0, 245..=255 => 2, _ => 1 };
            sum[(y + 1) * stride + x + 1] = sum[y * stride + x + 1] + row;
        }
    }
    let mut tri = vec![128; w * h];
    for y in 0..h {
        let (top, bottom) = (y.saturating_sub(radius), (y + radius + 1).min(h));
        for x in 0..w {
            let (left, right) = (x.saturating_sub(radius), (x + radius + 1).min(w));
            let total = sum[bottom * stride + right] + sum[top * stride + left] - sum[bottom * stride + left] - sum[top * stride + right];
            if total == 0 {
                tri[y * w + x] = 0;
            } else if total as usize == 2 * (bottom - top) * (right - left) {
                tri[y * w + x] = 255;
            }
        }
    }
    tri
}

const NEAR: i16 = 40;

pub fn steady3(prev: &[u8], cur: &[u8], next: &[u8]) -> Vec<u8> {
    prev.iter()
        .zip(cur)
        .zip(next)
        .map(|((&a, &b), &c)| {
            let (a, b, c) = (a as i16, b as i16, c as i16);
            if (a - b).abs() <= NEAR && (c - b).abs() <= NEAR {
                ((a + 2 * b + c + 2) / 4) as u8
            } else {
                a.max(b).min(a.min(b).max(c)) as u8
            }
        })
        .collect()
}

pub fn matte_video(net: &mut Modnet, file: &Path, f: &Facts, (from, to): (Us, Us), out: &Path, r: &Reporter, tick: &mut dyn FnMut(usize)) -> Result<usize> {
    let (w, h) = (net.w as u32, net.h as u32);
    let part = out.with_extension("part.mp4");
    let mut enc = Command::new(ffmpeg_bin())
        .args(["-v", "error", "-nostdin", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{w}x{h}"), "-framerate", &f.rate, "-i", "-"])
        .args(["-vf", "scale=in_range=pc:out_range=tv,format=yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-crf", "12", "-g", "15"])
        .args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-movflags", "+faststart", "-f", "mp4"])
        .arg(&part)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ctx("ffmpeg 跑不起来")?;
    let mut stdin = enc.stdin.take().expect("stdin");
    let res = (|| -> Result<usize> {
        let mut window: Vec<Vec<u8>> = Vec::with_capacity(3);
        let mut n = 0usize;
        let mut put = |frame: Vec<u8>| -> Result<()> {
            stdin.write_all(&frame).map_err(|e| Error::new(ErrorCode::Io, format!("遮罩视频写不进去：{e}")))?;
            n += 1;
            Ok(())
        };
        for (k, frame) in Frames::video(file, from, Some(to - from), f, w, h, "rgb24")?.enumerate() {
            r.check()?;
            let a = net.alpha(&frame?)?;
            window.push(a);
            if window.len() == 2 && k == 1 {
                put(steady3(&window[0], &window[0], &window[1]))?;
            } else if window.len() == 3 {
                put(steady3(&window[0], &window[1], &window[2]))?;
                window.remove(0);
            }
            tick(k + 1);
        }
        match window.len() {
            0 => return fail("这一段读不出画面"),
            1 => put(window[0].clone())?,
            _ => put(steady3(&window[0], &window[1], &window[1]))?,
        }
        Ok(n)
    })();
    drop(stdin);
    let out_err = enc.stderr.take().map(|mut e| {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut e, &mut s);
        s
    });
    let status = enc.wait().ctx("ffmpeg 没跑完");
    let n = match (res, status) {
        (Ok(n), Ok(s)) if s.success() => n,
        (Err(e), _) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        _ => {
            let _ = std::fs::remove_file(&part);
            return fail(format!("遮罩视频没编成：{}", out_err.unwrap_or_default().trim().lines().last().unwrap_or("")));
        }
    };
    std::fs::rename(&part, out).ctx("遮罩视频存不下")?;
    Ok(n)
}

pub fn matte_still(net: &mut Modnet, file: &Path, out: &Path) -> Result<()> {
    let (w, h) = (net.w, net.h);
    let rgb = Command::new(ffmpeg_bin()).args(["-v", "error", "-nostdin", "-i"]).arg(file).args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().ctx("ffmpeg 跑不起来")?;
    if rgb.stdout.len() != w * h * 3 {
        return fail(format!("图片读不出来：{}", String::from_utf8_lossy(&rgb.stderr).trim().lines().last().unwrap_or("")));
    }
    let a = net.alpha(&rgb.stdout)?;
    let part = out.with_extension("part.png");
    let mut enc = Command::new(ffmpeg_bin())
        .args(["-v", "error", "-nostdin", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", "-f", "image2", "-c:v", "png"])
        .arg(&part)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ctx("ffmpeg 跑不起来")?;
    let wrote = enc.stdin.take().expect("stdin").write_all(&a);
    let ok = enc.wait().ctx("ffmpeg 没跑完")?.success();
    if wrote.is_err() || !ok {
        let _ = std::fs::remove_file(&part);
        return fail("遮罩图没存成");
    }
    std::fs::rename(&part, out).ctx("遮罩图存不下")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refine_only_uncertain_edges() {
        assert_eq!(trimap(&[0, 0, 0, 10, 245, 255, 255, 255], 8, 1, 1), [0, 0, 0, 128, 128, 255, 255, 255]);
        assert_eq!(trimap(&[0, 0, 0, 127, 0, 0], 2, 3, 1), [128; 6]);
    }

    #[test]
    fn work_size_like_current_version() {
        assert_eq!(work_size(1080, 1920), (512, 896));
        assert_eq!(work_size(1920, 1080), (896, 512));
        assert_eq!(work_size(3840, 2160), (896, 512));
        assert_eq!(work_size(100, 100), (512, 512));
    }

    #[test]
    fn flicker_goes_still_edges_stay() {
        assert_eq!(steady3(&[200], &[20], &[200]), vec![200]);
        assert_eq!(steady3(&[100], &[120], &[100]), vec![110]);
        assert_eq!(steady3(&[0], &[128], &[255]), vec![128]);
        assert_eq!(steady3(&[255], &[0], &[0]), vec![0]);
    }
}
