#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use yunxin_core as core;
use yunxin_render::*;

struct Mem {
    pattern: Arc<Image>,
    video: Arc<Image>,
    nv: Vec<u8>,
}
impl Sources for Mem {
    fn frame(&mut self, gpu: &Gpu, l: &core::Layer) -> Option<Arc<Image>> {
        match &l.source {
            core::Source::Video { .. } => {
                self.video.write_nv12(gpu, &self.nv).ok()?;
                Some(self.video.clone())
            }
            _ => Some(self.pattern.clone()),
        }
    }
    fn image(&mut self, _: &Gpu, _: &str) -> Option<Arc<Image>> {
        Some(self.pattern.clone())
    }
    fn text_file(&mut self, _: &str) -> Option<String> {
        None
    }
}

const PROJECT: &str = r##"{"version":1,"stage":{"width":1080,"height":1920,"background":{"type":"blur","amount":0.6}},"tracks":[
 {"id":"t1","kind":"video","main":true,"clips":[
  {"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{"type":"image","path":"pattern.png"},
   "visual":{"filter":{"name":"cream","intensity":1},"anim":{"in":{"name":"in-blur","duration":700000}}}},
  {"id":"c2","start":2000000,"src_in":0,"src_out":2000000,"source":{"type":"video","path":"clip.mp4"},
   "visual":{"filter":{"name":"look-cinema","intensity":1}},"transition":{"kind":"circle","duration":600000}}]},
 {"id":"t2","kind":"effect","clips":[{"id":"c3","start":0,"src_in":0,"src_out":4000000,"source":{"type":"effect","name":"snow"}}]},
 {"id":"t3","kind":"text","clips":[{"id":"c4","start":0,"src_in":0,"src_out":4000000,
   "source":{"type":"text","text":"开业大吉","style":{"size":192}},
   "visual":{"transform":{"y":-600},"anim":{"in":{"name":"rise:char","duration":1000000},"loop":{"name":"loop-float","duration":3000000}}}}]},
 {"id":"t4","kind":"caption","clips":[{"id":"c5","start":0,"src_in":0,"src_out":4000000,
   "source":{"type":"cue","text":"欢迎光临星河租车","words":[{"text":"欢迎","start":0,"end":1000000},{"text":"光临","start":1000000,"end":2000000},{"text":"星河租车","start":2000000,"end":4000000}]}}],
   "caption_style":{"highlight":"#ffd400"}}
]}"##;

fn main() {
    let gpu = Gpu::new().unwrap();
    let fonts = test_fonts::fonts();
    let mut r = ProjectRenderer::new(&gpu, fonts);
    let (pw, ph, pd) = harness::read_png(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png")).unwrap();
    let (w, h) = (1080u32, 1920u32);
    let nv: Vec<u8> = (0..w * h * 3 / 2).map(|i| if i < w * h { (16 + (i % w) * 219 / w) as u8 } else { 128 }).collect();
    let mut src = Mem {
        pattern: Arc::new(Image::from_rgba8(&gpu, pw, ph, &pd, false)),
        video: Arc::new(Image::from_nv12(&gpu, w, h, &nv, YuvMatrix::Bt709, false).unwrap()),
        nv,
    };
    let p = core::Project::from_json(PROJECT).unwrap_or_else(|e| panic!("{e}"));
    let fps = 30i64;
    let frames: Vec<i64> = (0..4 * fps).map(|i| i * 1_000_000 / fps).collect();
    for &t in frames.iter().take(10) {
        r.render_at(&p, t, (w, h), &mut src).unwrap();
    }
    let _ = r.compositor().read_nv12().unwrap();
    let t0 = Instant::now();
    for &t in &frames {
        r.render_at(&p, t, (w, h), &mut src).unwrap();
        let _ = r.compositor().read_nv12().unwrap();
    }
    let full = frames.len() as f64 / t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    for &t in &frames {
        r.render_at(&p, t, (w, h), &mut src).unwrap();
    }
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let only = frames.len() as f64 / t0.elapsed().as_secs_f64();
    println!("整草稿 1080×1920（转场、特效轨、滤镜+风格上层、片段动画、动画标题、字幕），4 秒 {} 帧：", frames.len());
    println!("  画 + 读回 NV12：{full:.0} 帧/秒");
    println!("  只画（留在 GPU）：{only:.0} 帧/秒");
}
