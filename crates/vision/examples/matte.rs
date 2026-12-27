
use std::path::Path;
use std::time::Instant;
use yunxin_core::secs;
use yunxin_vision::ffmpeg::facts;
use yunxin_vision::matte::{Modnet, matte_video, work_size};
use yunxin_vision::{Error, Reporter, Result};

fn env(k: &str) -> Result<String> {
    std::env::var(k).map_err(|_| Error::invalid(format!("要设环境变量 {k}")))
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (model, ort) = (env("YUNXIN_MODNET")?, env("YUNXIN_ORT")?);
    let file = Path::new(a.get(1).ok_or_else(|| Error::invalid("要给视频"))?);
    let f = facts(file)?;
    let size = work_size(f.w, f.h);
    match a.first().map(String::as_str) {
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
