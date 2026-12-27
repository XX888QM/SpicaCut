
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use std::path::Path;
use std::time::Instant;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 320;
const H: u32 = 180;

fn fonts() -> FontLib {
    test_fonts::fonts()
}

fn square(x0: f64, x1: f64, blur: Option<(u32, f64)>) -> core::Project {
    let mb = blur.map_or(String::new(), |(n, s)| format!(r#","motion_blur":{{"samples":{n},"shutter":{s}}}"#));
    core::Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H},"fps":{{"num":30,"den":1}}{mb}}},"tracks":[
        {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"#ffffff"}},
          "visual":{{"transform":{{"scale_x":0.125,"scale_y":0.2222222}}}},
          "keyframes":{{"x":[{{"at":0,"value":{x0}}},{{"at":2000000,"value":{x1}}}]}}}}]}}]}}"##
    ))
    .unwrap_or_else(|e| panic!("{e}"))
}

struct R {
    r: ProjectRenderer,
    src: FileSources,
}
impl R {
    fn new(gpu: &Gpu) -> R {
        R { r: ProjectRenderer::new(gpu, fonts()), src: FileSources::new(std::env::temp_dir()) }
    }
    fn at(&mut self, p: &core::Project, t: i64, size: (u32, u32)) -> Vec<u8> {
        self.r.render_at(p, t, size, &mut self.src).unwrap();
        self.r.compositor().read_rgba().unwrap()
    }
}

fn row(px: &[u8], y: u32) -> Vec<u8> {
    (0..W).map(|x| px[((y * W + x) * 4) as usize]).collect()
}
fn col(px: &[u8], x: u32) -> Vec<u8> {
    (0..H).map(|y| px[((y * W + x) * 4) as usize]).collect()
}
fn partial(v: &[u8]) -> usize {
    v.iter().filter(|&&c| (13..=242).contains(&c)).count()
}

#[test]
fn fast_layers_smear_along_motion_and_scale_with_speed_and_shutter() {
    let gpu = Gpu::new().unwrap();
    let mut r = R::new(&gpu);
    let t = 1_000_000;
    let smear = |r: &mut R, v: f64, shutter: Option<f64>| {
        let p = square(-30.0 * v, 30.0 * v, shutter.map(|s| (32, s)));
        let px = r.at(&p, t, (W, H));
        (partial(&row(&px, H / 2)), partial(&col(&px, W / 2)), px)
    };
    let (sharp_row, sharp_col, sharp) = smear(&mut r, 10.0, None);
    assert!(sharp_row <= 4 && sharp_col <= 4, "关着：边是利的（{sharp_row}、{sharp_col}）");
    let (r10, c10, blurred) = smear(&mut r, 10.0, Some(0.5));
    let (r20, ..) = smear(&mut r, 20.0, Some(0.5));
    let (r10_full, ..) = smear(&mut r, 10.0, Some(1.0));
    println!("影子（两条边上半亮的点）：每帧 10 像素快门 0.5 → {r10}，20 像素 → {r20}，10 像素快门 1 → {r10_full}；上下边 {c10}");
    assert!((8..=12).contains(&r10), "{r10}");
    assert!((18..=22).contains(&r20), "快一倍影子长一倍：{r20}");
    assert!((18..=22).contains(&r10_full), "快门大一倍影子长一倍：{r10_full}");
    assert!(c10 <= sharp_col, "竖着不糊：{c10}（关着 {sharp_col}）");
    r.r.set_frame_rate(Some(core::Fps::new(60, 1)));
    let (r20_at60, ..) = smear(&mut r, 20.0, Some(0.5));
    r.r.set_frame_rate(None);
    assert!((8..=12).contains(&r20_at60), "60 帧导：{r20_at60}");
    let sum = |px: &[u8]| row(px, H / 2).iter().map(|&c| c as u64).sum::<u64>();
    let (a, b) = (sum(&sharp), sum(&blurred));
    assert!(a.abs_diff(b) * 100 < a * 2, "亮度变了：{a} → {b}");
    assert!(row(&blurred, H / 2)[(W / 2) as usize] >= 250);
}

#[test]
fn still_layers_do_not_change_by_a_single_bit() {
    let gpu = Gpu::new().unwrap();
    let mut r = R::new(&gpu);
    r.src = FileSources::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden"));
    let make = |blur: bool| {
        let mb = if blur { r#","motion_blur":{"samples":16,"shutter":1}"# } else { "" };
        core::Project::from_json(&format!(
            r##"{{"version":1,"stage":{{"width":{W},"height":{H},"fps":{{"num":30,"den":1}}{mb}}},"tracks":[
            {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"image","path":"pattern.png"}},
              "visual":{{"corner_radius":0.1,"adjust":{{"contrast":0.3}},"transform":{{"y":30,"scale_x":0.6,"scale_y":0.6}}}}}}]}},
            {{"id":"t2","kind":"text","clips":[{{"id":"c2","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"text","text":"不动","style":{{"size":30}}}},"visual":{{"transform":{{"x":100,"y":50}}}}}}]}},
            {{"id":"t3","kind":"video","clips":[{{"id":"c3","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"#ff0000"}},
              "visual":{{"transform":{{"y":-80,"scale_x":0.05,"scale_y":0.05}}}},"keyframes":{{"x":[{{"at":0,"value":-150}},{{"at":2000000,"value":150}}]}}}}]}}]}}"##
        ))
        .unwrap()
    };
    let (off, on) = (make(false), make(true));
    for t in [100_000, 1_000_000, 1_900_000] {
        let (a, b) = (r.at(&off, t, (W, H)), r.at(&on, t, (W, H)));
        let below = (20 * W * 4) as usize;
        assert_eq!(a[below..], b[below..], "{t}：不动的层变了");
        assert_ne!(a[..below], b[..below], "{t}：动的方块没糊");
    }
    let still = |blur: bool| {
        let mut p = make(blur);
        p.tracks.truncate(2);
        p
    };
    assert_eq!(r.at(&still(false), 1_000_000, (W, H)), r.at(&still(true), 1_000_000, (W, H)));
}

#[test]
fn rotation_and_clip_animations_blur_too() {
    let gpu = Gpu::new().unwrap();
    let mut r = R::new(&gpu);
    let with = |blur: bool, extra: &str| {
        let mb = if blur { r#","motion_blur":{"samples":16,"shutter":0.5}"# } else { "" };
        core::Project::from_json(&format!(
            r##"{{"version":1,"stage":{{"width":{W},"height":{H},"fps":{{"num":30,"den":1}}{mb}}},"tracks":[
            {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"#ffffff"}},
              "visual":{{"transform":{{"scale_x":0.3,"scale_y":0.1}}{extra}}}]}}]}}"##
        ))
        .unwrap()
    };
    let spin = r#"},"keyframes":{"rotation":[{"at":0,"value":0},{"at":2000000,"value":7200}]}"#;
    let (a, b) = (r.at(&with(false, spin), 1_000_000, (W, H)), r.at(&with(true, spin), 1_000_000, (W, H)));
    let soft = |px: &[u8]| px.chunks(4).filter(|p| (13..=242).contains(&p[0])).count();
    assert!(soft(&b) > soft(&a) * 4, "转起来糊了：{} → {}", soft(&a), soft(&b));
    let slide = r#","anim":{"in":{"name":"in-left","duration":500000}}}"#;
    let (a, b) = (r.at(&with(false, slide), 150_000, (W, H)), r.at(&with(true, slide), 150_000, (W, H)));
    assert!(soft(&b) > soft(&a) + 20, "入场动画糊了：{} → {}", soft(&a), soft(&b));
    assert_eq!(r.at(&with(false, slide), 1_500_000, (W, H)), r.at(&with(true, slide), 1_500_000, (W, H)), "动画完了不动，不变");
}

#[test]
fn sheet_and_speed() {
    let gpu = Gpu::new().unwrap();
    let mut r = R::new(&gpu);
    r.src = FileSources::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden"));
    let (w, h) = (540, 960);
    let (off, on) = (r.at(&title_and_picture(w, h, None), 1_000_000, (w, h)), r.at(&title_and_picture(w, h, Some(16)), 1_000_000, (w, h)));
    if let Some(shots) = std::env::var_os("YUNXIN_SHOTS") {
        let mut sheet = Vec::new();
        for y in 0..h as usize {
            sheet.extend_from_slice(&off[y * w as usize * 4..(y + 1) * w as usize * 4]);
            sheet.extend(std::iter::repeat_n(255u8, 8 * 4));
            sheet.extend_from_slice(&on[y * w as usize * 4..(y + 1) * w as usize * 4]);
        }
        std::fs::create_dir_all(&shots).unwrap();
        harness::write_png(&Path::new(&shots).join("motion-blur-sheet.png"), w * 2 + 8, h, &sheet).unwrap();
    }
    let (w, h) = (1080, 1920);
    let mut speed = |blur: Option<u32>, cap: Option<u32>| {
        let p = title_and_picture(w, h, blur);
        r.r.set_motion_cap(cap);
        r.at(&p, 0, (w, h));
        let n = 30;
        let t0 = Instant::now();
        for i in 0..n {
            r.at(&p, 33_333 * i, (w, h));
        }
        n as f64 / t0.elapsed().as_secs_f64()
    };
    let (a, b, c) = (speed(None, None), speed(Some(8), None), speed(Some(8), Some(motion_blur::PREVIEW_SAMPLES)));
    println!("1080×1920 两层在动（含读回）：关 {a:.0} 帧/秒，开 8 个时刻 {b:.0} 帧/秒，预览 4 个时刻 {c:.0} 帧/秒");
}

fn title_and_picture(w: u32, h: u32, blur: Option<u32>) -> core::Project {
    let mb = blur.map_or(String::new(), |n| format!(r#","motion_blur":{{"samples":{n},"shutter":0.5}}"#));
    let k = w as f64 / 540.0;
    core::Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":{w},"height":{h},"fps":{{"num":30,"den":1}},"background":{{"type":"color","color":"#203040"}}{mb}}},"tracks":[
        {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"image","path":"pattern.png"}},
          "visual":{{"transform":{{"y":{py},"scale_x":0.45,"scale_y":0.45}}}},"keyframes":{{"x":[{{"at":0,"value":{a}}},{{"at":2000000,"value":{b}}}]}}}}]}},
        {{"id":"t2","kind":"text","clips":[{{"id":"c2","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"text","text":"开业大吉","style":{{"size":{size}}}}},
          "visual":{{"transform":{{"y":{ty}}}}},"keyframes":{{"x":[{{"at":0,"value":{b}}},{{"at":2000000,"value":{a}}}]}}}}]}}]}}"##,
        py = 120.0 * k,
        ty = -220.0 * k,
        size = 90.0 * k,
        a = -1500.0 * k,
        b = 1500.0 * k,
    ))
    .unwrap()
}
