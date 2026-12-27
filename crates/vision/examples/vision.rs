
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use yunxin_core::secs;
use yunxin_vision::face::track::mask_frame;
use yunxin_vision::face::{FacePlan, MaskSpec, Pick, Region, mask, mask_faces, plan_faces, yunet::YuNet};
use yunxin_vision::ffmpeg::{Frames, cut_input, facts};
use yunxin_vision::{Error, Reporter, Result, Us, interp, separate, steady};

fn oops(m: impl std::fmt::Display) -> Error {
    Error::invalid(m.to_string())
}

fn yunet() -> Result<YuNet> {
    let env = |k: &str| std::env::var(k).map_err(|_| oops(format!("要设环境变量 {k}")));
    YuNet::new(Path::new(&env("YUNXIN_YUNET")?), Path::new(&env("YUNXIN_ORT")?))
}

fn paint(file: &Path, from: Us, length: Option<Us>, plan: &FacePlan, out: &Path) -> Result<PathBuf> {
    let k = (640.0 / plan.w.max(plan.h) as f64).min(1.0);
    let (mw, mh) = ((plan.w as f64 * k).round() as usize, (plan.h as f64 * k).round() as usize);
    let (w, h) = (plan.w - plan.w % 2, plan.h - plan.h % 2);
    let cell = plan.cell.max(2);
    let graph = format!(
        "[0:v]fps=fps={r}:start_time=0,crop={w}:{h}:0:0,split[a][b];[b]scale={sw}:{sh}:flags=area,scale={w}:{h}:flags=neighbor[m];[1:v]scale={w}:{h}:flags=bilinear,format=gray[g];[m][g]alphamerge[o];[a][o]overlay=format=yuv420,format=yuv420p[v]",
        r = plan.rate,
        sw = (w / cell).max(2),
        sh = (h / cell).max(2)
    );
    let mut args = vec!["-v".to_string(), "error".into(), "-y".into()];
    args.extend(cut_input(file, from, length));
    args.extend(["-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{mw}x{mh}"), "-r", &plan.rate, "-i", "pipe:0", "-filter_complex", &graph, "-map", "[v]", "-c:v", "libx264", "-preset", "fast", "-crf", "16", "-f", "mp4"].map(String::from));
    args.push(out.to_string_lossy().into_owned());
    let mut child = Command::new("ffmpeg").args(&args).stdin(Stdio::piped()).spawn().map_err(oops)?;
    let mut sin = child.stdin.take().unwrap();
    let broken: Option<(usize, usize)> = std::env::var("YX_BREAK").ok().and_then(|s| s.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
    for (k, r) in plan.regions.iter().enumerate() {
        let skip = broken.is_some_and(|(a, b)| (a..b).contains(&k));
        sin.write_all(&mask_frame(mw, mh, if skip { &[] } else { r })).map_err(oops)?;
    }
    drop(sin);
    if !child.wait().map_err(oops)?.success() {
        return Err(oops("参考画法没画成"));
    }
    Ok(out.to_path_buf())
}

fn cpu_mosaic(rgba: &mut [u8], w: usize, h: usize, regions: &[Region], cell: usize) {
    let cell = cell.max(2);
    for r in regions {
        let (x0, y0) = (((r.x * w as f64).floor().max(0.0)) as usize, ((r.y * h as f64).floor().max(0.0)) as usize);
        let (x1, y1) = ((((r.x + r.w) * w as f64).ceil() as usize).min(w), (((r.y + r.h) * h as f64).ceil() as usize).min(h));
        for y in y0..y1 {
            for x in x0..x1 {
                if r.oval {
                    let (u, v) = (((x as f64 + 0.5) / w as f64 - r.x - r.w / 2.0) / (r.w / 2.0), ((y as f64 + 0.5) / h as f64 - r.y - r.h / 2.0) / (r.h / 2.0));
                    if u * u + v * v > 1.0 {
                        continue;
                    }
                }
                let (cx, cy) = (((x / cell) * cell + cell / 2).min(w - 1), ((y / cell) * cell + cell / 2).min(h - 1));
                let s = (cy * w + cx) * 4;
                let px: [u8; 4] = rgba[s..s + 4].try_into().unwrap();
                rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&px);
            }
        }
    }
}

fn jitter(file: &Path) -> Result<(f64, f64)> {
    let f = facts(file)?;
    let (moves, w, _) = steady::measure(file, 0, None, &f, &Reporter::silent())?;
    let r = (f.fps / 2.0).round() as usize;
    let dx: Vec<f64> = moves.iter().map(|m| m.dx).collect();
    let dy: Vec<f64> = moves.iter().map(|m| m.dy).collect();
    let j = |d: &[f64]| {
        let n = d.len();
        (1..n).map(|k| { let s = &d[k.saturating_sub(r).max(1)..(k + r + 1).min(n)]; (d[k] - s.iter().sum::<f64>() / s.len() as f64).abs() }).sum::<f64>() / (n - 1) as f64 * 1080.0 / w as f64
    };
    Ok((j(&dx), j(&dy)))
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let num = |i: usize| a.get(i).and_then(|s| s.parse::<f64>().ok());
    let us = |i: usize| num(i).map(secs);
    let no = Reporter::silent();
    let t0 = std::time::Instant::now();
    match a.first().map(String::as_str) {
        Some("faces") => {
            let plan = plan_faces(Path::new(&a[1]), us(2).unwrap_or(0), us(3), &mut yunet()?, &no)?;
            for (k, f) in plan.found.iter().enumerate() {
                println!("{}", serde_json::json!({"k": k, "found": f, "regions": plan.regions[k]}));
            }
            eprintln!("{} 帧，用时 {:.1} 秒", plan.count, t0.elapsed().as_secs_f64());
        }
        Some("mask") => {
            let (file, out) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
            let (from, len) = (us(3).unwrap_or(0), us(4));
            let say = Reporter::new(|p| if !p.message.is_empty() { eprintln!("{}", p.message) });
            let r = mask_faces(&file, from, len, &mut yunet()?, &mut |p| paint(&file, from, len, p, &out), &say)?;
            match r {
                None => println!("没有脸"),
                Some((plan, rep)) => println!("{}\n格子 {} 像素，用时 {:.1} 秒", serde_json::to_string(&rep).unwrap(), plan.cell, t0.elapsed().as_secs_f64()),
            }
        }
        Some("live") => {
            let file = PathBuf::from(&a[1]);
            let (from, len) = (us(2).unwrap_or(0), us(3));
            let f = facts(&file)?;
            let broken: Option<(usize, usize)> = std::env::var("YX_BREAK").ok().and_then(|s| s.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
            let mut det = yunet()?;
            let mut marks = vec![];
            let r = mask(&file, from, len, &MaskSpec { faces: true, picks: vec![] }, Some(&mut det), &mut |plan, sink| {
                marks.push(t0.elapsed().as_secs_f64());
                for (k, frame) in Frames::video(&file, from, len, &f, plan.w, plan.h, "rgba")?.enumerate() {
                    let mut px = frame?;
                    if !broken.is_some_and(|(a, b)| (a..b).contains(&k)) {
                        cpu_mosaic(&mut px, plan.w as usize, plan.h as usize, &plan.regions[k.min(plan.count - 1)], plan.cell as usize);
                    }
                    sink(&px, plan.w, plan.h)?;
                }
                Ok(())
            }, &no)?;
            let all = t0.elapsed().as_secs_f64();
            match r {
                None => println!("没有脸"),
                Some((plan, rep)) => println!("{}\n{} 帧（{:.1} 秒的片子），格子 {}；找脸出计划 {:.1} 秒，画 + 复查 {:.1} 秒（{} 遍），一共 {:.1} 秒", serde_json::to_string(&rep).unwrap(), plan.count, plan.count as f64 / plan.fps, plan.cell, marks[0], all - marks[0], rep.rounds, all),
            }
        }
        Some("box") => {
            let (file, out) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
            let pick = Pick { at: us(3).unwrap(), x: num(4).unwrap(), y: num(5).unwrap(), w: num(6).unwrap(), h: num(7).unwrap() };
            let (from, len) = (us(8).unwrap_or(0), us(9));
            let r = mask(&file, from, len, &MaskSpec { faces: false, picks: vec![pick] }, None, &mut |_, _| Ok(()), &no)?;
            let Some((plan, rep)) = r else { return Err(oops("没有要挡的")) };
            paint(&file, from, len, &plan, &out)?;
            println!("{}\n格子 {}，用时 {:.1} 秒", serde_json::to_string(&rep).unwrap(), plan.cell, t0.elapsed().as_secs_f64());
        }
        Some("bench") => {
            use yunxin_vision::face::FaceDetector;
            let file = PathBuf::from(&a[1]);
            let f = facts(&file)?;
            let (w, h) = yunxin_vision::face::look_size(f.w, f.h);
            let frames: Vec<Vec<u8>> = Frames::video(&file, 0, Some(1_000_000), &f, w as u32, h as u32, "bgr24")?.collect::<Result<_>>()?;
            let t = std::time::Instant::now();
            let _: Vec<Vec<u8>> = Frames::video(&file, 0, Some(1_000_000), &f, w as u32, h as u32, "bgr24")?.collect::<Result<_>>()?;
            println!("解码 {} 帧 {:.1} 毫秒/帧", frames.len(), t.elapsed().as_secs_f64() * 1e3 / frames.len() as f64);
            let env = |k: &str| std::env::var(k).unwrap();
            let sizes: Vec<(usize, usize)> = std::env::var("YX_SESS").ok().map(|s| s.split(',').filter_map(|p| p.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).collect()).unwrap_or(vec![(1, 1), (8, 1)]);
            let gpu = std::env::var("YX_CPU").is_err();
            for (n, th) in sizes {
                let t = std::time::Instant::now();
                let mut d = YuNet::with_sessions(Path::new(&env("YUNXIN_YUNET")), Path::new(&env("YUNXIN_ORT")), n, th, gpu)?;
                println!("{} 加载 {:.2} 秒", if gpu { "显卡" } else { "CPU" }, t.elapsed().as_secs_f64());
                println!("输入 {:?}", d.input_size());
                let mut ms = vec![];
                for mode in 0..3 {
                    let t = std::time::Instant::now();
                    for fr in &frames[..10] {
                        if mode == 2 { d.detect_turned(fr, w, h)?; } else { d.detect(fr, w, h, mode == 1)?; }
                    }
                    ms.push(t.elapsed().as_secs_f64() * 1e3 / 10.0);
                }
                println!("{n} 个会话 × {th} 线程：普通 {:.1}，凑近 {:.1}，转过来 {:.1} 毫秒/帧", ms[0], ms[1], ms[2]);
            }
        }
        Some("jitter") => {
            let (x, y) = jitter(Path::new(&a[1]))?;
            println!("横向抖动 {x:.2}，竖向 {y:.2}（1080 宽的像素/帧）");
        }
        Some("steady") => {
            let level = match a[2].as_str() { "least" => steady::Level::Least, "most" => steady::Level::Most, _ => steady::Level::Normal };
            let file = Path::new(&a[1]);
            let path = steady::analyze(file, 0, None, level, &no)?;
            let f = facts(file)?;
            let (w, h) = (f.w - f.w % 2, f.h - f.h % 2);
            let fl = format!("fps=fps={}:start_time=0,crop={w}:{h}:0:0,{}", f.rate, steady::steady_filter(&path, w, h));
            let script = std::env::temp_dir().join("yx-steady-filter.txt");
            std::fs::write(&script, format!("[0:v]{fl},format=yuv420p[v]")).map_err(oops)?;
            let st = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(file).arg("-/filter_complex").arg(&script).args(["-map", "[v]", "-c:v", "libx264", "-crf", "18", "-preset", "fast"]).arg(&a[3]).status().map_err(oops)?;
            if !st.success() {
                return Err(oops("防抖画面没出来"));
            }
            let (bx, by) = jitter(file)?;
            let (ax, ay) = jitter(Path::new(&a[3]))?;
            println!("放大 {:.3} 倍；横向抖动 {bx:.2} → {ax:.2}，竖向 {by:.2} → {ay:.2}；用时 {:.1} 秒", path.zoom, t0.elapsed().as_secs_f64());
        }
        Some("split") => {
            let s = separate::Separator::new(Path::new(&a[3]), Path::new(&a[4]))?;
            let (v, r) = s.split(Path::new(&a[1]), 0, Path::new(&a[2]), 4, &no)?;
            println!("{} {}，用时 {:.1} 秒", v.display(), r.display(), t0.elapsed().as_secs_f64());
        }
        Some("interp") => {
            let mode = if a[5] == "flow" { interp::Smooth::Flow } else { interp::Smooth::Blend };
            let last = std::sync::atomic::AtomicI64::new(-1);
            let say = Reporter::new(move |p| { let n = (p.fraction() * 10.0) as i64; if last.swap(n, std::sync::atomic::Ordering::Relaxed) != n { eprint!("{}% ", n * 10); } });
            interp::interpolate(Path::new(&a[1]), us(2).unwrap(), us(3).unwrap(), num(4).unwrap(), mode, Path::new(&a[6]), &interp::default_codec(), &say)?;
            println!("\n用时 {:.1} 秒", t0.elapsed().as_secs_f64());
        }
        _ => eprintln!("用法见文件头"),
    }
    Ok(())
}
