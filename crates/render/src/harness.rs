
use std::path::Path;
use std::process::{Command, Stdio};

use crate::{err, Result};

pub fn read_png(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path).or_else(|e| err(format!("打不开 {}：{e}", path.display())))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = dec.read_info().or_else(|e| err(format!("{} 不是 PNG：{e}", path.display())))?;
    let mut buf = vec![0; r.output_buffer_size().unwrap_or(0)];
    let info = r.next_frame(&mut buf).or_else(|e| err(format!("读 {} 失败：{e}", path.display())))?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let px = (w * h) as usize;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return err(format!("{} 的颜色类型不认识", path.display())),
    };
    if rgba.len() != px * 4 {
        return err(format!("{} 的数据长度不对", path.display()));
    }
    Ok((w, h, rgba))
}

pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let file = std::fs::File::create(path).or_else(|e| err(format!("写不了 {}：{e}", path.display())))?;
    encode_png(std::io::BufWriter::new(file), w, h, rgba, false)
}

pub fn encode_png(writer: impl std::io::Write, w: u32, h: u32, rgba: &[u8], preview_mask: bool) -> Result<()> {
    let mut enc = png::Encoder::new(writer, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    if preview_mask {
        enc.add_text_chunk("YunxinPreviewMask".into(), "extra".into()).or_else(|e| err(format!("写 PNG 失败：{e}")))?;
    }
    let mut wr = enc.write_header().or_else(|e| err(format!("写 PNG 失败：{e}")))?;
    wr.write_image_data(rgba).and_then(|()| wr.finish()).or_else(|e| err(format!("写 PNG 失败：{e}")))
}

fn ffmpeg(args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .or_else(|e| err(format!("调用 ffmpeg 失败（装了吗？）：{e}")))?;
    if !out.status.success() {
        return err(format!("ffmpeg 出错：{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out.stdout)
}

pub fn video_frame_nv12(path: &Path, index: u32, w: u32, h: u32) -> Result<Vec<u8>> {
    let p = path.to_string_lossy();
    let sel = format!("select=eq(n\\,{index})");
    let data = ffmpeg(&["-i", &p, "-vf", &sel, "-frames:v", "1", "-pix_fmt", "nv12", "-f", "rawvideo", "pipe:1"])?;
    if data.len() != (w * h * 3 / 2) as usize {
        return err(format!("{p} 第 {index} 帧不是 {w}×{h} 的 NV12"));
    }
    Ok(data)
}

pub fn video_frame_rgb_reference(path: &Path, index: u32) -> Result<Vec<u8>> {
    let p = path.to_string_lossy();
    let vf = format!(
        "select=eq(n\\,{index}),scale=flags=bilinear+accurate_rnd+full_chroma_int:in_color_matrix=bt709:in_range=tv:out_range=pc,format=rgb24"
    );
    ffmpeg(&["-i", &p, "-vf", &vf, "-frames:v", "1", "-f", "rawvideo", "pipe:1"])
}

pub fn read_image_any(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let p = path.to_string_lossy();
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", &p])
        .output()
        .or_else(|e| err(format!("调用 ffprobe 失败：{e}")))?;
    let s = String::from_utf8_lossy(&probe.stdout);
    let mut it = s.trim().split(',').map(|x| x.parse::<u32>());
    let (Some(Ok(w)), Some(Ok(h))) = (it.next(), it.next()) else { return err(format!("读不出 {p} 的大小")) };
    let data = ffmpeg(&["-i", &p, "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])?;
    if data.len() != (w * h * 4) as usize {
        return err(format!("{p} 解出来的大小不对"));
    }
    Ok((w, h, data))
}

pub fn diff(a: &[u8], b: &[u8], tol: u8) -> (f64, u8, f64) {
    assert_eq!(a.len(), b.len(), "两张图大小不同");
    let (mut sum, mut max, mut bad, mut n) = (0u64, 0u8, 0u64, 0u64);
    for (p, q) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let mut worst = 0u8;
        for c in 0..3 {
            let d = p[c].abs_diff(q[c]);
            sum += d as u64;
            worst = worst.max(d);
        }
        max = max.max(worst);
        bad += (worst > tol) as u64;
        n += 1;
    }
    (sum as f64 / (n * 3) as f64, max, bad as f64 / n as f64)
}

pub fn diff_smoothed(a: &[u8], b: &[u8], w: u32, h: u32, tol: u8) -> (f64, u8, f64) {
    let smooth = |src: &[u8]| {
        let (w, h) = (w as i64, h as i64);
        let mut out = src.to_vec();
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let (mut s, mut n) = (0u32, 0u32);
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (xx, yy) = (x + dx, y + dy);
                            if xx >= 0 && yy >= 0 && xx < w && yy < h {
                                s += src[((yy * w + xx) * 4 + c) as usize] as u32;
                                n += 1;
                            }
                        }
                    }
                    out[((y * w + x) * 4 + c) as usize] = ((s + n / 2) / n) as u8;
                }
            }
        }
        out
    };
    diff(&smooth(a), &smooth(b), tol)
}

pub fn video_size(path: &Path) -> Result<(u32, u32)> {
    let p = path.to_string_lossy();
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", &p])
        .output()
        .or_else(|e| err(format!("调用 ffprobe 失败：{e}")))?;
    let s = String::from_utf8_lossy(&probe.stdout);
    let mut it = s.trim().split(',').map(|x| x.parse::<u32>());
    match (it.next(), it.next()) {
        (Some(Ok(w)), Some(Ok(h))) => Ok((w, h)),
        _ => err(format!("读不出 {p} 的大小")),
    }
}

pub fn video_frame_nv12_at(path: &Path, secs: f64, w: u32, h: u32) -> Result<Vec<u8>> {
    let p = path.to_string_lossy();
    let at = format!("{:.6}", secs.max(0.0));
    let data = ffmpeg(&["-ss", &at, "-i", &p, "-frames:v", "1", "-pix_fmt", "nv12", "-f", "rawvideo", "pipe:1"])?;
    if data.len() != (w * h * 3 / 2) as usize {
        return err(format!("{p} 第 {at} 秒取不到 {w}×{h} 的帧"));
    }
    Ok(data)
}
