use std::time::Instant;
use yunxin_media::*;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let tools = Tools::locate(None)?;
    let src = Source::open(&tools, args[1].as_ref())?;
    let v = src.info().video.clone().expect("video");
    let (w, h) = match (args.get(2), args.get(3)) {
        (Some(w), Some(h)) => (w.parse().unwrap(), h.parse().unwrap()),
        _ => v.display_size(),
    };
    println!("{} {}x{} {} {:.2}fps {:.1}s -> {w}x{h}", v.codec, v.width, v.height, v.pix_fmt, v.fps, src.info().duration);
    for (hw, fmt) in [(false, PixFmt::Rgba), (true, PixFmt::Rgba), (false, PixFmt::Nv12), (true, PixFmt::Nv12)] {
        let opts = FrameOpts { hw, format: fmt, ..FrameOpts::rgba(w, h) };
        let t0 = Instant::now();
        let mut it = src.frames(0.0, src.info().duration, &opts)?;
        let mut f = Frame { t: 0.0, width: 0, height: 0, format: fmt, data: vec![] };
        let mut n = 0;
        while it.read_into(&mut f)? {
            n += 1;
        }
        let s = t0.elapsed().as_secs_f64();
        println!("  顺序 hw={hw} {fmt:?}: {n} 帧 {s:.2}s = {:.0} fps (实际硬解={})", n as f64 / s, it.is_hw());
    }
    for hw in [false, true] {
        let t0 = Instant::now();
        let k = 10;
        for i in 0..k {
            src.frame_at(src.info().duration * (i as f64 + 0.37) / k as f64, &FrameOpts { hw, ..FrameOpts::rgba(w, h) })?;
        }
        println!("  随机取帧 frame_at hw={hw}: 平均 {:.0} ms/帧", t0.elapsed().as_secs_f64() * 1000.0 / k as f64);
    }
    let cache = std::env::temp_dir().join(format!("yx-bench-{}", std::process::id()));
    let path: &std::path::Path = args[1].as_ref();
    let t0 = Instant::now();
    filmstrip(&tools, path, 20, 160, 160, &cache)?;
    println!("  缩略图条 20 张: {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);
    if src.info().audio.is_some() {
        let t0 = Instant::now();
        waveform(&tools, path, &cache)?;
        println!("  波形: {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);
    }
    let t0 = Instant::now();
    make_proxy(&tools, path, &cache.join("proxy.mp4"), &ProxyOpts::default(), &Default::default(), |_| {})?;
    println!("  540p 代理: {:.2} s", t0.elapsed().as_secs_f64());
    std::fs::remove_dir_all(&cache)?;
    Ok(())
}
