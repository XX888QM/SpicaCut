use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

struct Mem {
    video: Arc<Image>,
    nv: Vec<u8>,
}
impl Sources for Mem {
    fn frame(&mut self, gpu: &Gpu, _: &core::Layer) -> Option<Arc<Image>> {
        self.video.write_nv12(gpu, &self.nv).ok()?;
        Some(self.video.clone())
    }
    fn image(&mut self, _: &Gpu, _: &str) -> Option<Arc<Image>> {
        None
    }
    fn text_file(&mut self, _: &str) -> Option<String> {
        None
    }
}

pub const LOOKS: [(&str, &str); 5] = [
    ("原样", "{}"),
    ("HSL", r#"{"hsl":{"red":{"hue":0.5,"saturation":0.4},"orange":{"saturation":-0.5,"lightness":0.3},"blue":{"hue":-0.6,"saturation":0.6}}}"#),
    ("曲线", r#"{"curves":{"master":[[0,0],[0.25,0.18],[0.5,0.5],[0.75,0.82],[1,1]],"blue":[[0.5,0.55]]}}"#),
    ("色轮", r#"{"wheels":{"shadows":{"r":-0.2,"g":-0.05,"b":0.3},"highlights":{"r":0.15,"g":0.05,"b":-0.15,"level":0.1}}}"#),
    (
        "三样",
        r#"{"hsl":{"orange":{"saturation":-0.3},"blue":{"saturation":0.5}},"curves":{"master":[[0.25,0.2],[0.75,0.8]]},"wheels":{"shadows":{"b":0.2},"highlights":{"r":0.1}}}"#,
    ),
];

fn project(visual: &str, w: u32, h: u32) -> core::Project {
    let j = format!(
        r#"{{"version":1,"stage":{{"width":{w},"height":{h}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
        {{"id":"c","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"video","path":"v.mp4"}},"visual":{visual}}}]}}]}}"#
    );
    core::Project::from_json(&j).unwrap_or_else(|e| panic!("{e}"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let video = PathBuf::from(args.get(1).expect("要给视频路径"));
    let out = PathBuf::from(args.get(2).expect("要给出图文件夹"));
    let at: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3.0);
    std::fs::create_dir_all(&out).unwrap();
    let gpu = Gpu::new().unwrap();
    let (w, h) = harness::video_size(&video).unwrap();
    let nv = harness::video_frame_nv12_at(&video, at, w, h).unwrap();
    let mut src = Mem { video: Arc::new(Image::from_nv12(&gpu, w, h, &nv, YuvMatrix::Bt709, false).unwrap()), nv };
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    for (name, visual) in LOOKS {
        r.render_at(&project(visual, w, h), 0, (w, h), &mut src).unwrap();
        let rgba = r.compositor().read_rgba().unwrap();
        harness::write_png(&out.join(format!("{name}.png")), w, h, &rgba).unwrap();
        if name == "原样" {
            let rgb: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            std::fs::write(out.join("原样.rgb"), rgb).unwrap();
        }
    }
    let fps = |r: &mut ProjectRenderer, src: &mut Mem, p: &core::Project, read: bool| {
        for _ in 0..10 {
            r.render_at(p, 0, (w, h), src).unwrap();
        }
        let _ = r.compositor().read_rgba().unwrap();
        let n = 300;
        let t = Instant::now();
        for _ in 0..n {
            r.render_at(p, 0, (w, h), src).unwrap();
            if read {
                let _ = r.compositor().read_nv12().unwrap();
            }
        }
        let _ = r.compositor().read_rgba().unwrap();
        n as f64 / t.elapsed().as_secs_f64()
    };
    let (plain, all) = (project(LOOKS[0].1, w, h), project(LOOKS[4].1, w, h));
    println!("{w}×{h} 一层视频（每帧重新上传）：");
    for (label, read) in [("只画（给预览）", false), ("画 + 读回 NV12（给编码器）", true)] {
        let a = fps(&mut r, &mut src, &plain, read);
        let b = fps(&mut r, &mut src, &all, read);
        println!("  {label}：都不开 {a:.0} 帧/秒，HSL + 曲线 + 色轮全开 {b:.0} 帧/秒");
    }
    let t = Instant::now();
    for i in 0..10 {
        let v = format!(r#"{{"hsl":{{"orange":{{"saturation":{}}}}},"curves":{{"master":[[0.5,0.55]]}},"wheels":{{"shadows":{{"b":0.2}}}}}}"#, -0.3 + i as f64 * 0.01);
        r.render_at(&project(&v, w, h), 0, (w, h), &mut src).unwrap();
    }
    let _ = r.compositor().read_rgba().unwrap();
    println!("  拖滑块（每帧一个新值，要重烤 33³ 的表）：{:.1} 毫秒/帧", t.elapsed().as_secs_f64() * 100.0);
}
