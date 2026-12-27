
use crate::{Ctx, Status};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct CueTime {
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug)]
pub struct Expect {
    pub duration: f64,
    pub size: (u32, u32),
    pub cues: Vec<CueTime>,
}

fn tool(name: &str) -> PathBuf {
    for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let p = Path::new(d).join(name);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(name)
}

fn json(cmd: &mut Command) -> Result<serde_json::Value, String> {
    let out = cmd.output().map_err(|e| format!("跑不起来：{e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

pub fn probe(file: &Path) -> Result<serde_json::Value, String> {
    json(Command::new(tool("ffprobe")).args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(file))
}

pub fn num(v: &serde_json::Value) -> Option<f64> {
    v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_f64())
}

pub fn check_basic(file: &Path, ex: &Expect) -> Result<String, String> {
    let j = probe(file)?;
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let find = |kind: &str| streams.iter().find(|s| s["codec_type"] == kind).cloned();
    let v = find("video").ok_or("成片里没有画面")?;
    let a = find("audio").ok_or("成片里没有声音")?;
    let dur = num(&j["format"]["duration"]).ok_or("读不到总长")?;
    if (dur - ex.duration).abs() > 0.15 {
        return Err(format!("总长 {dur:.2} 秒，应该是 {:.2} 秒（差了 {:.2} 秒）", ex.duration, dur - ex.duration));
    }
    let (w, h) = (v["width"].as_u64().unwrap_or(0) as u32, v["height"].as_u64().unwrap_or(0) as u32);
    if (w, h) != ex.size {
        return Err(format!("画面 {w}x{h}，应该是 {}x{}", ex.size.0, ex.size.1));
    }
    let (vd, ad) = (num(&v["duration"]).unwrap_or(dur), num(&a["duration"]).unwrap_or(dur));
    let (vs, as_) = (num(&v["start_time"]).unwrap_or(0.0), num(&a["start_time"]).unwrap_or(0.0));
    if (vd - ad).abs() > 0.1 {
        return Err(format!("音画不齐：画面 {vd:.2} 秒、声音 {ad:.2} 秒"));
    }
    if (vs - as_).abs() > 0.05 {
        return Err(format!("音画起点差 {:.3} 秒（画面 {vs:.3}、声音 {as_:.3}）", (vs - as_).abs()));
    }
    Ok(format!("总长 {dur:.2}s（要求 {:.2}s），{w}x{h}，画面 {vd:.2}s / 声音 {ad:.2}s，起点差 {:.3}s", ex.duration, (vs - as_).abs()))
}

pub fn black_segments(file: &Path, min_len: f64) -> Result<Vec<(f64, f64)>, String> {
    let out = Command::new(tool("ffmpeg"))
        .args(["-hide_banner", "-nostdin", "-loglevel", "info", "-xerror", "-abort_on", "empty_output", "-err_detect", "explode", "-i"])
        .arg(file)
        .args(["-vf", &format!("blackdetect=d={min_len}:pix_th=0.10:pic_th=0.98"), "-an", "-f", "null", "-"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("黑帧检测解码失败（{}）", out.status));
    }
    let text = String::from_utf8_lossy(&out.stderr);
    let mut segs = Vec::new();
    for l in text.lines().filter(|l| l.contains("black_start:")) {
        let g = |k: &str| l.split(k).nth(1).and_then(|r| r.split_whitespace().next()).and_then(|x| x.parse::<f64>().ok());
        let s = g("black_start:").ok_or("黑帧检测缺少起点")?;
        let e = g("black_end:").ok_or("黑帧检测缺少终点")?;
        segs.push((s, e));
    }
    Ok(segs)
}

pub fn grab_png(file: &Path, t: f64, out: &Path) -> Result<(), String> {
    let st = Command::new(tool("ffmpeg"))
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-ss", &format!("{t:.3}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1"])
        .arg(out)
        .status()
        .map_err(|e| e.to_string())?;
    st.success().then_some(()).ok_or_else(|| format!("在 {t:.2} 秒抓不到帧"))
}

fn white_in_band(file: &Path, t: f64) -> Result<usize, String> {
    let out = Command::new(tool("ffmpeg"))
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "crop=iw:ih*0.3:0:ih*0.6,format=gray", "-f", "rawvideo", "-"])
        .output()
        .map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        return Err(format!("在 {t:.2} 秒抓不到帧"));
    }
    Ok(out.stdout.iter().filter(|&&b| b > 235).count())
}

pub fn check_captions(file: &Path, ex: &Expect, grabs: &Path) -> Result<String, String> {
    if ex.cues.is_empty() {
        return Err("期望里没有字幕".into());
    }
    let _ = std::fs::create_dir_all(grabs);
    let mut quiet = Vec::new();
    let mut t = 0.3;
    while t < ex.duration - 0.3 && quiet.len() < 4 {
        if ex.cues.iter().all(|c| t < c.start - 0.2 || t > c.end + 0.2) {
            quiet.push(t);
            t += ex.duration / 5.0;
        } else {
            t += 0.5;
        }
    }
    if quiet.is_empty() {
        return Err("找不到没有字幕的时刻做对照（字幕盖满了全片）".into());
    }
    let base: Vec<usize> = quiet.iter().map(|t| white_in_band(file, *t)).collect::<Result<_, _>>()?;
    let base_max = *base.iter().max().unwrap_or(&0);
    let mut notes = Vec::new();
    for (i, c) in ex.cues.iter().enumerate() {
        let mid = (c.start + c.end) / 2.0;
        let n = white_in_band(file, mid)?;
        let _ = grab_png(file, mid, &grabs.join(format!("cue{}_{mid:.1}s.png", i + 1)));
        if n < base_max * 3 / 2 + 300 {
            return Err(format!("第 {} 条字幕（{:.1}–{:.1}s）在 {mid:.1}s 看不到：字幕条里白色像素 {n}，没字幕时最多 {base_max}", i + 1, c.start, c.end));
        }
        notes.push(n.to_string());
    }
    for (i, t) in quiet.iter().enumerate() {
        let _ = grab_png(file, *t, &grabs.join(format!("quiet{}_{t:.1}s.png", i + 1)));
    }
    Ok(format!("{} 条字幕都看得见（字幕条白像素 {}，无字幕对照最多 {base_max}）", ex.cues.len(), notes.join("/")))
}

pub fn check_black(file: &Path) -> Result<String, String> {
    let segs = black_segments(file, 0.2)?;
    if let Some((s, e)) = segs.first() {
        return Err(format!("有黑帧：{s:.2}–{e:.2} 秒（共 {} 段）", segs.len()));
    }
    Ok("没有超过 0.2 秒的黑画面".into())
}

pub fn check_all(file: &Path, ex: &Expect, work: &Path) -> Status {
    let mut notes = Vec::new();
    for r in [check_basic(file, ex), check_captions(file, ex, &work.join("grabs")), check_black(file)] {
        match r {
            Ok(m) => notes.push(m),
            Err(e) => return Status::Fail(e),
        }
    }
    Status::Pass(notes.join("；"))
}


fn make(work: &Path, name: &str, video: &str, secs: f64) -> Result<PathBuf, String> {
    let out = work.join(name);
    let st = Command::new(tool("ffmpeg"))
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", video, "-f", "lavfi", "-i", &format!("sine=frequency=440:duration={secs}"), "-t", &secs.to_string(), "-pix_fmt", "yuv420p", "-shortest"])
        .arg(&out)
        .status()
        .map_err(|e| e.to_string())?;
    st.success().then_some(out).ok_or_else(|| "造测试视频失败（ffmpeg 不行？）".into())
}

fn good_expect() -> Expect {
    Expect { duration: 4.0, size: (1080, 1920), cues: vec![CueTime { start: 1.0, end: 2.0 }] }
}

#[test]
fn black_detection_checks_after_six_seconds_and_rejects_decode_errors() {
    let work = std::env::temp_dir().join(format!("yunxin-black-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let video = "color=white:s=96x64:d=8:r=10,drawbox=w=iw:h=ih:color=black:t=fill:enable='eq(n,3)+between(n,62,65)'";
    let file = make(&work, "middle.mp4", video, 8.0).unwrap();
    let segments = black_segments(&file, 0.2);
    let checked = check_black(&file);
    std::fs::write(&file, b"invalid").unwrap();
    let broken = check_black(&file);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(work).unwrap();
    assert_eq!(segments.unwrap(), [(6.2, 6.6)]);
    assert!(checked.unwrap_err().contains("6.20–6.60"));
    assert!(broken.is_err());
}

fn selftest_good(ctx: &mut Ctx) -> Status {
    let v = "testsrc2=s=1080x1920:d=4:r=30,drawbox=x=100:y=1500:w=880:h=120:color=white:t=fill:enable='between(t,1,2)'";
    let f = match make(&ctx.work, "selftest-good.mp4", v, 4.0) {
        Ok(f) => f,
        Err(e) => return Status::Fail(e),
    };
    check_all(&f, &good_expect(), &ctx.work.join("selftest"))
}

fn selftest_bad(ctx: &mut Ctx) -> Status {
    let f = match make(&ctx.work, "selftest-bad.mp4", "color=c=black:s=1080x1920:d=4:r=30", 4.0) {
        Ok(f) => f,
        Err(e) => return Status::Fail(e),
    };
    let ex = good_expect();
    let mut caught = Vec::new();
    if check_captions(&f, &ex, &ctx.work.join("selftest")).is_err() {
        caught.push("看不见字幕");
    }
    match black_segments(&f, 0.2) {
        Ok(segs) if !segs.is_empty() => caught.push("黑帧"),
        Ok(_) => {}
        Err(e) => return Status::Fail(e),
    }
    let short = Expect { duration: 9.0, ..ex };
    if check_basic(&f, &short).is_err() {
        caught.push("时长不对");
    }
    if caught.len() == 3 {
        Status::Pass(format!("坏视频的问题全抓到了：{}", caught.join("、")))
    } else {
        Status::Fail(format!("坏视频只抓到 {}，校验器有漏", caught.join("、")))
    }
}

pub const SELFTEST: [crate::Step; 2] = [("好视频应该全过", selftest_good), ("坏视频应该被抓出来", selftest_bad)];


pub fn gray(file: &Path, t: f64, w: usize, h: usize) -> Result<Vec<u8>, String> {
    let out = Command::new(tool("ffmpeg"))
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}:flags=area,format=gray"), "-f", "rawvideo", "-"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() || out.stdout.len() != w * h {
        return Err(format!("在 {t:.2} 秒抓不到帧"));
    }
    Ok(out.stdout)
}

pub fn mean_std(g: &[u8]) -> (f64, f64) {
    let n = g.len().max(1) as f64;
    let m = g.iter().map(|&b| f64::from(b)).sum::<f64>() / n;
    let v = g.iter().map(|&b| (f64::from(b) - m).powi(2)).sum::<f64>() / n;
    (m, v.sqrt())
}

pub fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (f64::from(*x) - f64::from(*y)).abs()).sum::<f64>() / (a.len().max(1) as f64 * 255.0)
}

const GRID: (usize, usize) = (48, 80);
type WindowLayout = ([f64; 2], [[f64; 4]; 3]);

pub fn check_window(file: &Path, layout: serde_json::Value, movie: &Path, at: f64) -> Result<String, String> {
    let info = probe(file)?;
    let stream = &info["streams"][0];
    if stream["codec_name"] != "png" {
        return Err("窗口整图不是 PNG".into());
    }
    let w = stream["width"].as_u64().ok_or("缺少截图宽度")? as usize;
    let h = stream["height"].as_u64().ok_or("缺少截图高度")? as usize;
    let out = Command::new(tool("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-xerror", "-err_detect", "crccheck+explode", "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-pix_fmt", "ya8", "-f", "rawvideo", "-"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("PNG 解码失败：{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let layout = serde_json::from_value(layout).map_err(|e| format!("窗口布局无效：{e}"))?;
    let reference = gray(movie, at, GRID.0, GRID.1)?;
    let diff = window_diff(&out.stdout, (w, h), layout, &reference)?;
    Ok(format!("{w}×{h}，播放栏和时间线可见，{at} 秒预览与成片平均差 {:.2}%", diff * 100.0))
}

fn window_diff(ya: &[u8], (w, h): (usize, usize), ([vw, vh], rects): WindowLayout, reference: &[u8]) -> Result<f64, String> {
    let (gw, gh) = GRID;
    if w == 0 || h == 0 || w.checked_mul(h).and_then(|n| n.checked_mul(2)) != Some(ya.len()) || reference.len() != gw * gh {
        return Err("窗口或成片帧数据不完整".into());
    }
    let scale = w as f64 / vw;
    let top = h as f64 - vh * scale;
    if vw <= 0.0 || vh <= 0.0 || !(-1.0..=64.0 * scale).contains(&top) {
        return Err("截图尺寸与窗口不一致".into());
    }
    let mut frame = Vec::with_capacity(gw * gh);
    for (i, [left, upper, right, lower]) in rects.into_iter().enumerate() {
        let name = ["预览", "播放栏", "时间线"][i];
        let (x0, x1) = ((left * scale).round() as usize, (right * scale).round() as usize);
        let (y0, y1) = ((upper * scale + top).round() as usize, (lower * scale + top).round() as usize);
        if left < 0.0 || upper < 0.0 || right > vw || lower > vh || x1 > w || y1 > h || x0 >= x1 || y0 >= y1 {
            return Err(format!("{name}区域无效或超出窗口"));
        }
        let (rw, rh) = (x1 - x0, y1 - y0);
        let mut pixels = Vec::with_capacity(rw * rh);
        let mut transparent = 0;
        for y in y0..y1 {
            for p in ya[2 * (y * w + x0)..2 * (y * w + x1)].chunks_exact(2) {
                transparent += usize::from(p[1] < 245);
                pixels.push(p[0]);
            }
        }
        if transparent > pixels.len() / 20 || mean_std(&pixels).1 < 5.0 {
            return Err(format!("{name}区域透明、黑屏或空白"));
        }
        if i != 0 {
            continue;
        }
        if rw < gw || rh < gh {
            return Err("预览区域太小".into());
        }
        for y in 0..gh {
            let rows = y * rh / gh..(y + 1) * rh / gh;
            for x in 0..gw {
                let cols = x * rw / gw..(x + 1) * rw / gw;
                let sum: usize = rows.clone().flat_map(|r| &pixels[r * rw + cols.start..r * rw + cols.end]).map(|&b| b as usize).sum();
                frame.push((sum / (rows.len() * cols.len())) as u8);
            }
        }
    }
    let diff = mean_diff(&frame, reference);
    let inverted: Vec<_> = reference.chunks_exact(gw).rev().flatten().copied().collect();
    let reverse = mean_diff(&frame, &inverted);
    let worst = cells(&frame, reference, gw, gh, 16).into_iter().map(|c| c.2).fold(0.0, f64::max);
    if diff > 0.075 || worst > 0.18 || diff > reverse + 0.02 {
        return Err(format!("预览与成片不符合，平均差 {diff:.3}、最大分区差 {worst:.3}、倒置差 {reverse:.3}"));
    }
    Ok(diff)
}

#[test]
fn window_pixels_require_video_and_both_controls_at_their_reported_positions() {
    let layout = ([128.0, 128.0], [[40.0, 8.0, 88.0, 88.0], [24.0, 92.0, 104.0, 100.0], [4.0, 104.0, 32.0, 120.0]]);
    let (gw, gh) = GRID;
    let reference: Vec<u8> = (0..gw * gh).map(|i| (35 + 120 * ((i % gw / 8 + i / gw / 12) % 2) + i / gw) as u8).collect();
    for (scale, title) in [(1, 0), (2, 48)] {
        let (w, h) = (128 * scale, 128 * scale + title);
        let render = |video: &[u8], alpha: u8, bar: bool, timeline: bool| {
            let mut ya = vec![0; w * h * 2];
            for (i, p) in ya.chunks_exact_mut(2).enumerate() {
                let (x, y) = (i % w / scale, (i / w).saturating_sub(title) / scale);
                let ui = (bar && (92..100).contains(&y)) || (timeline && (104..120).contains(&y));
                if (40..88).contains(&x) && (8..88).contains(&y) {
                    p.copy_from_slice(&[video[(y - 8) * gw + x - 40], alpha]);
                } else {
                    p.copy_from_slice(&[if ui && x % 7 == 0 { 180 } else { 32 }, 255]);
                }
            }
            ya
        };
        let check = |ya: &[u8]| window_diff(ya, (w, h), layout, &reference);
        let valid = render(&reference, 255, true, true);
        assert_eq!(check(&valid), Ok(0.0));
        assert!(check(&valid[1..]).is_err());
        let mut clipped = layout;
        clipped.1[0][2] = 129.0;
        assert!(window_diff(&valid, (w, h), clipped, &reference).is_err());
        assert!(check(&render(&reference, 0, true, true)).is_err());
        assert!(check(&render(&reference, 255, false, true)).is_err());
        assert!(check(&render(&reference, 255, true, false)).is_err());
        assert!(check(&render(&vec![0; reference.len()], 255, true, true)).is_err());
        let video = |v: &[u8]| render(v, 255, true, true);
        let mut edited = reference.clone();
        edited[60 * gw + 12..60 * gw + 34].fill(255);
        assert!(check(&video(&edited)).is_ok());
        edited.rotate_left(8 * gw);
        assert!(check(&video(&edited)).is_err());
        let mut missing = reference.clone();
        for row in missing.chunks_exact_mut(gw).take(16) {
            row[..16].fill(0);
        }
        assert!(mean_diff(&missing, &reference) < 0.075);
        assert!(check(&video(&missing)).is_err());
        let symmetric: Vec<_> = (0..gw * gh).map(|i| 80 + (i % gw) as u8).collect();
        assert_eq!(window_diff(&video(&symmetric), (w, h), layout, &symmetric), Ok(0.0));
        let subtle: Vec<_> = (0..gw * gh).map(|i| if i < gw * gh / 2 { 105 } else { 120 }).collect();
        let upside_down: Vec<_> = subtle.iter().copied().rev().collect();
        assert!(window_diff(&video(&upside_down), (w, h), layout, &subtle).is_err());
    }
}

pub type Cell = (usize, usize, f64, f64, f64);

pub fn cells(a: &[u8], b: &[u8], w: usize, h: usize, cell: usize) -> Vec<Cell> {
    let flat = |g: &[u8], x0: usize, y0: usize| {
        let (mut same, mut n) = (0.0_f64, 0.0_f64);
        for y in y0..(y0 + cell).min(h) {
            for x in x0..(x0 + cell).min(w - 1) {
                n += 1.0;
                if (i32::from(g[y * w + x]) - i32::from(g[y * w + x + 1])).abs() <= 2 {
                    same += 1.0;
                }
            }
        }
        same / n.max(1.0)
    };
    let mut out = Vec::new();
    for cy in 0..h / cell {
        for cx in 0..w / cell {
            let (x0, y0) = (cx * cell, cy * cell);
            let mut d = 0.0;
            for y in y0..y0 + cell {
                for x in x0..x0 + cell {
                    d += (f64::from(a[y * w + x]) - f64::from(b[y * w + x])).abs();
                }
            }
            out.push((cx, cy, d / (cell * cell) as f64 / 255.0, flat(a, x0, y0), flat(b, x0, y0)));
        }
    }
    out
}

pub fn mean_volume(file: &Path, from: f64, len: f64) -> Option<f64> {
    let out = Command::new(tool("ffmpeg"))
        .args(["-hide_banner", "-nostdin", "-loglevel", "info", "-ss", &from.to_string(), "-t", &len.to_string(), "-i"])
        .arg(file)
        .args(["-vn", "-af", "volumedetect", "-f", "null", "-"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    text.lines().find_map(|l| l.split("mean_volume:").nth(1)).and_then(|r| r.trim().trim_end_matches("dB").trim().parse().ok())
}

pub fn check_media(file: &Path, secs: f64, size: (u32, u32), audio: bool) -> Result<String, String> {
    let j = probe(file)?;
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let v = streams.iter().find(|s| s["codec_type"] == "video").ok_or("成片里没有画面")?;
    let dur = num(&j["format"]["duration"]).ok_or("读不到总长")?;
    if (dur - secs).abs() > 0.25 {
        return Err(format!("总长 {dur:.2} 秒，应该是 {secs:.2} 秒"));
    }
    let (w, h) = (v["width"].as_u64().unwrap_or(0) as u32, v["height"].as_u64().unwrap_or(0) as u32);
    if (w, h) != size {
        return Err(format!("画面 {w}x{h}，应该是 {}x{}", size.0, size.1));
    }
    if audio && !streams.iter().any(|s| s["codec_type"] == "audio") {
        return Err("成片里没有声音".into());
    }
    Ok(format!("{dur:.2}s {w}x{h}"))
}

pub fn band_volume(file: &Path, from: f64, len: f64) -> Option<f64> {
    let out = Command::new(tool("ffmpeg"))
        .args(["-hide_banner", "-nostdin", "-loglevel", "info", "-ss", &from.to_string(), "-t", &len.to_string(), "-i"])
        .arg(file)
        .args(["-vn", "-af", "highpass=f=300,lowpass=f=3400,volumedetect", "-f", "null", "-"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    text.lines().find_map(|l| l.split("mean_volume:").nth(1)).and_then(|r| r.trim().trim_end_matches("dB").trim().parse().ok())
}
