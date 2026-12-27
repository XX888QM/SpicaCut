
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use yunxin_preview::*;

fn footprint_mb() -> f64 {
    let out = Command::new("footprint").arg(std::process::id().to_string()).output().expect("footprint");
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().find(|l| l.contains("Footprint:")).expect("footprint 输出");
    let v: Vec<&str> = line.split("Footprint:").nth(1).unwrap().split_whitespace().collect();
    let n: f64 = v[0].parse().unwrap();
    n * match v[1] {
        "KB" => 1.0 / 1024.0,
        "MB" => 1.0,
        "GB" => 1024.0,
        _ => 1.0 / 1048576.0,
    }
}

#[test]
#[ignore]
fn five_minutes_memory_stays_flat() {
    let secs: u64 = std::env::var("YX_SOAK_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    let (Ok(tools), Ok(ctx)) = (yunxin_media::Tools::locate(None), GpuContext::new()) else {
        eprintln!("没有 ffmpeg 或显卡，跳过");
        return;
    };
    let dir = std::env::temp_dir().join(format!("yx-preview-soak-{secs}"));
    std::fs::create_dir_all(&dir).unwrap();
    let clip = dir.join("long.mp4");
    if !clip.exists() {
        let ok = Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size=360x640:rate=30:duration={secs}"), "-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-pix_fmt", "yuv420p"])
            .arg(&clip)
            .status()
            .unwrap()
            .success();
        assert!(ok, "生成测试素材失败");
    }
    let us = secs as i64 * SECOND;
    let mut ed = yunxin_core::Editor::new(yunxin_core::Project::new(360, 640, Fps::new(30, 1)));
    let op: yunxin_core::Op = serde_json::from_value(serde_json::json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": us,
        "source": {"type": "video", "path": "long.mp4", "duration": us}}}))
    .unwrap();
    ed.apply(&[op], "放视频").unwrap();
    let source = Arc::new(ProjectSource::new(&ctx, tools, yunxin_render_text::FontLib::new));
    source.set_project(ed.project.clone(), Some(&dir));
    let cfg = PlayerConfig {
        fps: Fps::new(30, 1),
        full_size: (360, 640),
        preview_size: (360, 640),
        duration: us,
        workers: 1,
        audio_device: false,
        ..Default::default()
    };
    let player = Player::new(cfg, source.clone(), silence(), Arc::new(NoSink));
    player.play();
    let t0 = Instant::now();
    let mut samples = Vec::new();
    while player.status().playing || t0.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_secs(10).min(Duration::from_secs(secs / 6).max(Duration::from_secs(1))));
        let st = player.status();
        let mb = footprint_mb();
        eprintln!(
            "{:>4.0}s 播放头 {:>6.1}s 内存 {mb:>7.1} MB 缓存 {:>3} 帧 {:>5.1} MB 纹理新建 {} 空闲 {} 丢帧 {}",
            t0.elapsed().as_secs_f64(),
            st.pos as f64 / 1e6,
            st.cached_frames,
            st.cache_mb,
            source.pool().created(),
            source.pool().idle(),
            st.dropped
        );
        samples.push((t0.elapsed().as_secs_f64(), mb));
        assert!(t0.elapsed().as_secs() < secs + 60, "放不完");
    }
    let st = player.status();
    assert_eq!(st.pos, us, "放到了结尾");
    let warm = secs as f64 * 0.3;
    let tail = secs as f64 * 0.6;
    let base = samples.iter().filter(|s| s.0 >= warm && s.0 < tail).map(|s| s.1).fold(0.0, f64::max);
    let late = samples.iter().filter(|s| s.0 >= tail).map(|s| s.1).fold(0.0, f64::max);
    eprintln!("热身后峰值 {base:.1} MB，后段峰值 {late:.1} MB，丢帧 {}", st.dropped);
    assert!(late <= base + 64.0, "内存在涨：{base:.1} → {late:.1} MB");
    assert!(st.dropped < secs, "丢帧太多：{}", st.dropped);
}
