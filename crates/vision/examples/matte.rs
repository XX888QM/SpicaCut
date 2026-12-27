
use std::path::Path;
use std::time::Instant;
use yunxin_core::secs;
use yunxin_vision::ffmpeg::{Frames, facts};
use yunxin_vision::matte::{Modnet, matte_video, steady3, work_size};
use yunxin_vision::{Error, Reporter, Result};

fn env(k: &str) -> Result<String> {
    std::env::var(k).map_err(|_| Error::invalid(format!("要设环境变量 {k}")))
}

fn flicker(frames: &[Vec<u8>]) -> f64 {
    let (mut s, mut n) = (0f64, 0f64);
    for w in frames.windows(2) {
        for (a, b) in w[0].iter().zip(&w[1]) {
            if (20..=235).contains(a) || (20..=235).contains(b) {
                s += a.abs_diff(*b) as f64;
                n += 1.0;
            }
        }
    }
    s / n.max(1.0)
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (model, ort) = (env("YUNXIN_MODNET")?, env("YUNXIN_ORT")?);
    let file = Path::new(a.get(1).ok_or_else(|| Error::invalid("要给视频"))?);
    let f = facts(file)?;
    let size = work_size(f.w, f.h);
    match a.first().map(String::as_str) {
        Some("speed") => {
            let n: usize = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(90);
            let gpu = a.get(3).map(String::as_str) != Some("cpu");
            let t0 = Instant::now();
            let mut net = Modnet::new(Path::new(&model), Path::new(&ort), size, gpu)?;
            println!("{}×{}，加载 {:.0} 毫秒（{}）", size.0, size.1, t0.elapsed().as_secs_f64() * 1e3, if gpu { "CoreML" } else { "CPU" });
            let frames: Vec<Vec<u8>> = Frames::video(file, 0, Some(secs(n as f64 / f.fps)), &f, size.0, size.1, "rgb24")?.take(n).collect::<Result<_>>()?;
            let _ = net.alpha(&frames[0])?;
            let t = Instant::now();
            let raw: Vec<Vec<u8>> = frames.iter().map(|x| net.alpha(x)).collect::<Result<_>>()?;
            let ms = t.elapsed().as_secs_f64() * 1e3 / frames.len() as f64;
            let mut smooth = vec![steady3(&raw[0], &raw[0], &raw[1])];
            smooth.extend(raw.windows(3).map(|w| steady3(&w[0], &w[1], &w[2])));
            let fg = raw.iter().map(|x| x.iter().filter(|v| **v > 127).count() as f64 / x.len() as f64).sum::<f64>() / raw.len() as f64;
            println!("模型每帧 {ms:.1} 毫秒（{:.0} 帧/秒）；人占画面 {:.0}%；边上闪动：去闪前 {:.2}，去闪后 {:.2}", 1e3 / ms, fg * 100.0, flicker(&raw), flicker(&smooth));
        }
        Some("cmp") => {
            let frames: Vec<Vec<u8>> = Frames::video(file, secs(5.0), Some(secs(1.0)), &f, size.0, size.1, "rgb24")?.take(5).collect::<Result<_>>()?;
            let mut g = Modnet::new(Path::new(&model), Path::new(&ort), size, true)?;
            let mut c = Modnet::new(Path::new(&model), Path::new(&ort), size, false)?;
            for x in &frames {
                let (a, b) = (g.alpha(x)?, c.alpha(x)?);
                let d = a.iter().zip(&b).map(|(p, q)| p.abs_diff(*q) as f64).sum::<f64>() / a.len() as f64;
                let big = a.iter().zip(&b).filter(|(p, q)| p.abs_diff(**q) > 32).count();
                println!("平均差 {d:.2}/255，差超过 32 的点 {big} 个（共 {}）", a.len());
            }
        }
        Some("video") => {
            let out = Path::new(a.get(2).ok_or_else(|| Error::invalid("要给输出"))?);
            let from = secs(a.get(3).and_then(|x| x.parse().ok()).unwrap_or(0.0));
            let len = a.get(4).and_then(|x| x.parse::<f64>().ok()).map(secs).unwrap_or(secs(10.0));
            let mut net = Modnet::new(Path::new(&model), Path::new(&ort), size, true)?;
            let t = Instant::now();
            let n = matte_video(&mut net, file, &f, (from, from + len), out, &Reporter::silent(), &mut |_| {})?;
            let s = t.elapsed().as_secs_f64();
            println!("{n} 帧 {s:.1} 秒：{:.0} 帧/秒，素材 {:.0} 帧/秒，快 {:.1} 倍于实时", n as f64 / s, f.fps, n as f64 / s / f.fps);
        }
        _ => println!("用法见文件头"),
    }
    Ok(())
}
