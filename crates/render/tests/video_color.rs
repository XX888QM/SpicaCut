
use std::path::PathBuf;
use std::process::Command;
use yunxin_render::*;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join("yunxin-render-test");
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

#[test]
fn nv12_matches_ffmpeg_bt709() {
    let (w, h) = (320u32, 240u32);
    let path = scratch("bt709.mp4");
    let ok = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size={w}x{h}:rate=10"), "-frames:v", "3"])
        .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-qp", "10"])
        .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"])
        .arg(&path)
        .status()
        .expect("要装 ffmpeg");
    assert!(ok.success());
    let nv12 = harness::video_frame_nv12(&path, 1, w, h).unwrap();
    let reference = harness::video_frame_rgb_reference(&path, 1).unwrap();
    let reference: Vec<u8> = reference.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();

    let gpu = Gpu::new().unwrap();
    let img = Image::from_nv12(&gpu, w, h, &nv12, YuvMatrix::Bt709, false).unwrap();
    let mut c = Compositor::new(&gpu);
    c.render(&Frame::new(w, h).with(Layer::new(Source::Image(&img), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]))).unwrap();
    let got = c.read_rgba().unwrap();
    let (avg, max, bad) = harness::diff(&got, &reference, 3);
    println!("NV12→RGB 对 ffmpeg：平均差 {avg:.3}，最大 {max}，差 >3 的像素 {:.3}%", bad * 100.0);
    assert!(avg < 0.8 && bad < 0.02, "平均 {avg} 最大 {max} 超差 {bad}");

    for (g, r) in got.chunks_exact(4).zip(reference.chunks_exact(4)) {
        if r[..3] == [0, 0, 0] || r[..3] == [255, 255, 255] {
            assert!((0..3).all(|i| g[i].abs_diff(r[i]) <= 2), "纯黑/纯白不准：{g:?} vs {r:?}");
        }
    }
}
