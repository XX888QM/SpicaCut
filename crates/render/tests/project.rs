
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

pub fn fonts() -> FontLib {
    test_fonts::fonts()
}

pub fn project_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("yunxin-render-project");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png"), dir.join("pattern.png")).unwrap();
    let video = dir.join("clip.mp4");
    if !video.exists() {
        let ok = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x568:rate=30", "-t", "2"])
            .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-qp", "10", "-g", "1"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"])
            .arg(&video)
            .status()
            .expect("要装 ffmpeg");
        assert!(ok.success());
    }
    dir
}

pub const PROJECT: &str = r##"{"version":1,"stage":{"width":540,"height":960,"background":{"type":"blur","amount":0.6}},"tracks":[
 {"id":"t1","kind":"video","main":true,"clips":[
  {"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{"type":"image","path":"pattern.png"},
   "visual":{"filter":{"name":"cream","intensity":1},"anim":{"in":{"name":"in-blur","duration":700000}}}},
  {"id":"c2","start":2000000,"src_in":0,"src_out":2000000,"source":{"type":"video","path":"clip.mp4"},
   "visual":{"filter":{"name":"look-cinema","intensity":1}},"transition":{"kind":"circle","duration":600000}}]},
 {"id":"t2","kind":"effect","clips":[{"id":"c3","start":0,"src_in":0,"src_out":4000000,"source":{"type":"effect","name":"snow"}}]},
 {"id":"t3","kind":"text","clips":[{"id":"c4","start":0,"src_in":0,"src_out":4000000,
   "source":{"type":"text","text":"开业大吉","style":{"size":96}},
   "visual":{"transform":{"y":-300},"anim":{"in":{"name":"rise:char","duration":1000000},"loop":{"name":"loop-float","duration":3000000}}}}]},
 {"id":"t4","kind":"caption","clips":[{"id":"c5","start":0,"src_in":0,"src_out":4000000,
   "source":{"type":"cue","text":"欢迎光临星河租车","words":[{"text":"欢迎","start":0,"end":1000000},{"text":"光临","start":1000000,"end":2000000},{"text":"星河租车","start":2000000,"end":4000000}]}}],
   "caption_style":{"highlight":"#ffd400"}}
]}"##;

pub const TIMES: [i64; 4] = [350_000, 1_850_000, 2_050_000, 3_000_000];

fn render_strip(r: &mut ProjectRenderer, p: &core::Project, src: &mut FileSources, out: (u32, u32)) -> Vec<Vec<u8>> {
    TIMES
        .iter()
        .map(|&t| {
            r.render_at(p, t, out, src).unwrap();
            r.compositor().read_rgba().unwrap()
        })
        .collect()
}

fn hstack(frames: &[Vec<u8>], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(frames.len() * (w * h * 4) as usize);
    for y in 0..h as usize {
        for f in frames {
            out.extend_from_slice(&f[y * w as usize * 4..(y + 1) * w as usize * 4]);
        }
    }
    out
}

#[test]
fn renders_a_whole_project() {
    let p = core::Project::from_json(PROJECT).unwrap_or_else(|e| panic!("{e}"));
    let dir = project_dir();
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, fonts());
    let mut src = FileSources::new(&dir);
    let (w, h) = (540, 960);
    let frames = render_strip(&mut r, &p, &mut src, (w, h));
    let strip = hstack(&frames, w, h);
    let tmp = std::env::temp_dir().join("yunxin-render-test");
    std::fs::create_dir_all(&tmp).unwrap();
    harness::write_png(&tmp.join("project.png"), w * 4, h, &strip).unwrap();

    for f in &frames {
        assert!(f.chunks_exact(4).any(|p| p[0] > 200 && p[1] > 200 && p[2] > 200), "没有白色（雪/字）");
    }
    let mut r2 = ProjectRenderer::new(&gpu, fonts());
    let again = render_strip(&mut r2, &p, &mut src, (w, h));
    assert!(again == frames, "同一时刻画两遍不一样");

    let sharpness = |f: &[u8]| -> f64 {
        let mut s = 0u64;
        for y in (300..440).chain(540..650) {
            for x in 0..539usize {
                let i = (y * 540 + x) * 4;
                s += (0..3).map(|c| f[i + c].abs_diff(f[i + 4 + c]) as u64).sum::<u64>();
            }
        }
        s as f64
    };
    r.render_at(&p, 50_000, (w, h), &mut src).unwrap();
    let early = r.compositor().read_rgba().unwrap();
    harness::write_png(&tmp.join("early.png"), w, h, &early).unwrap();
    r.render_at(&p, 1_000_000, (w, h), &mut src).unwrap();
    let settled = r.compositor().read_rgba().unwrap();
    println!("由虚变实：开头清晰度 {:.0}，播完 {:.0}", sharpness(&early), sharpness(&settled));
    assert!(sharpness(&early) < sharpness(&settled) * 0.6, "开头应该是糊的");

    r.render_at(&p, TIMES[3], (1080, 1920), &mut src).unwrap();
    let big = r.compositor().read_rgba().unwrap();
    let mut small = vec![0u8; (w * h * 4) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            for c in 0..4 {
                let s: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|(dx, dy)| big[((2 * y + dy) * 1080 + 2 * x + dx) * 4 + c] as u32).sum();
                small[(y * w as usize + x) * 4 + c] = ((s + 2) / 4) as u8;
            }
        }
    }
    let (avg, _, _) = harness::diff_smoothed(&small, &frames[3], w, h, 16);
    println!("2 倍输出缩回来对 1 倍：平均差 {avg:.2}");
    assert!(avg < 4.0, "2 倍输出跟 1 倍对不上：{avg}");

    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/project.png");
    if test_fonts::reference() && (std::env::var_os("YUNXIN_UPDATE_GOLDEN").is_some() || !golden.exists()) {
        harness::write_png(&golden, w * 4, h, &strip).unwrap();
        println!("金图已写：{}", golden.display());
        return;
    }
    let (_, _, want) = harness::read_png(&golden).unwrap();
    if !test_fonts::reference() {
        let mut no_text = p.clone();
        no_text.tracks.retain(|t| !matches!(t.kind, core::TrackKind::Text | core::TrackKind::Caption));
        let background = hstack(&render_strip(&mut r, &no_text, &mut src, (w, h)), w, h);
        test_fonts::assert_text_coverage("project", w * 4, &background, &want, &strip);
        return;
    }
    let (avg, max, bad) = harness::diff(&strip, &want, 2);
    println!("对金图：平均差 {avg:.3}，最大 {max}，差 >2 级 {:.3}%", bad * 100.0);
    assert!(avg < 0.05 && bad < 0.001, "画面跟金图不一样了：平均 {avg} 最大 {max} 超差 {bad}");
}

#[test]
fn push_transition_moves_both_clips() {
    let json = r##"{"version":1,"stage":{"width":200,"height":100},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[
      {"id":"a","start":0,"src_in":0,"src_out":2000000,"source":{"type":"solid","color":"#ff0000"}},
      {"id":"b","start":2000000,"src_in":0,"src_out":2000000,"source":{"type":"solid","color":"#0000ff"},"transition":{"kind":"push-left","duration":600000}}]}]}"##;
    let p = core::Project::from_json(json).unwrap_or_else(|e| panic!("{e}"));
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    r.render_at(&p, 2_000_000, (200, 100), &mut src).unwrap();
    let f = r.compositor().read_rgba().unwrap();
    let at = |x: usize| [f[(50 * 200 + x) * 4], f[(50 * 200 + x) * 4 + 2]];
    assert_eq!(at(2), [255, 0], "左边还是前一段");
    assert_eq!(at(197), [0, 255], "右边已经是后一段");
    r.render_at(&p, 2_400_000, (200, 100), &mut src).unwrap();
    let f = r.compositor().read_rgba().unwrap();
    assert_eq!([f[(50 * 200 + 2) * 4], f[(50 * 200 + 2) * 4 + 2]], [0, 255], "转场过了只剩后一段");
}

#[test]
fn source_drawn_anims_are_not_applied_twice() {
    use std::sync::Arc;
    struct Sticker(Arc<Image>, bool);
    impl Sources for Sticker {
        fn frame(&mut self, _: &Gpu, _: &core::Layer) -> Option<Arc<Image>> {
            Some(self.0.clone())
        }
        fn image(&mut self, _: &Gpu, _: &str) -> Option<Arc<Image>> {
            None
        }
        fn text_file(&mut self, _: &str) -> Option<String> {
            None
        }
        fn handles_anim(&self, l: &core::Layer, anim: &str) -> bool {
            self.1 && matches!(l.source, core::Source::Sticker { .. }) && anim == "sticker-draw"
        }
    }
    let json = r##"{"version":1,"stage":{"width":200,"height":200},"tracks":[{"id":"t1","kind":"sticker","clips":[
      {"id":"s","start":0,"src_in":0,"src_out":2000000,"source":{"type":"sticker","name":"heart"},
       "visual":{"anim":{"in":{"name":"sticker-draw","duration":1000000}}}}]}]}"##;
    let p = core::Project::from_json(json).unwrap_or_else(|e| panic!("{e}"));
    let gpu = Gpu::new().unwrap();
    let img = Arc::new(Image::from_rgba8(&gpu, 100, 100, &[255; 100 * 100 * 4], true));
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let right_edge = |r: &mut ProjectRenderer| {
        let f = r.compositor().read_rgba().unwrap();
        f[(100 * 200 + 190) * 4]
    };
    r.render_at(&p, 300_000, (200, 200), &mut Sticker(img.clone(), false)).unwrap();
    assert_eq!(right_edge(&mut r), 0, "没套上替代的擦除");
    r.render_at(&p, 300_000, (200, 200), &mut Sticker(img.clone(), true)).unwrap();
    assert_eq!(right_edge(&mut r), 255, "素材自己画了笔画，合成器又擦了一遍");
}
