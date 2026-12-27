
use std::path::PathBuf;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 480;
const H: u32 = 640;
const PATCHES: [[u8; 3]; 6] = [[204, 102, 77], [77, 153, 204], [230, 200, 60], [120, 200, 110], [180, 90, 200], [128, 128, 128]];

fn dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join("yunxin-render-adjustfx");
        std::fs::create_dir_all(&d).unwrap();
        let card: Vec<u8> = (0..W * H).flat_map(|i| PATCHES[((i % W) * 6 / W) as usize].into_iter().chain([255])).collect();
        harness::write_png(&d.join("card.png"), W, H, &card).unwrap();
        let checker: Vec<u8> = (0..W * H).flat_map(|i| if ((i % W) / 8 + (i / W) / 8).is_multiple_of(2) { [230, 230, 230, 255] } else { [30, 30, 30, 255] }).collect();
        harness::write_png(&d.join("checker.png"), W, H, &checker).unwrap();
        let glow: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let (x, y) = (i % W, i / W);
                let v = if (120..160).contains(&x) && (200..240).contains(&y) { 255 } else if (320..360).contains(&x) && (200..240).contains(&y) { 115 } else { 38 };
                [v, v, v, 255]
            })
            .collect();
        harness::write_png(&d.join("glow.png"), W, H, &glow).unwrap();
        d
    })
    .clone()
}

fn draw(path: &str, clip: &str, t: i64) -> Vec<u8> {
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"c","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"image","path":"{path}"}}{clip}}}]}}]}}"##
    );
    let p = core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"));
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    r.render_at(&p, t, (W, H), &mut FileSources::new(dir())).unwrap();
    r.compositor().read_rgba().unwrap()
}

fn adjust(a: &str) -> String {
    format!(r#","visual":{{"adjust":{{{a}}}}}"#)
}

fn shot(name: &str, panels: &[&[u8]]) {
    let Some(d) = std::env::var_os("YUNXIN_SHOTS") else { return };
    let mut out = Vec::new();
    for y in 0..H as usize {
        for p in panels {
            out.extend_from_slice(&p[y * W as usize * 4..(y + 1) * W as usize * 4]);
        }
    }
    harness::write_png(&PathBuf::from(d).join(name), W * panels.len() as u32, H, &out).unwrap();
}

fn patch(img: &[u8], k: u32) -> [u8; 3] {
    let i = (((H / 2) * W + (2 * k + 1) * W / 12) * 4) as usize;
    [img[i], img[i + 1], img[i + 2]]
}

fn hue_of(c: [u8; 3]) -> f64 {
    let [r, g, b] = c.map(|v| v as f64);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let h = if max == r { (g - b) / (max - min) } else if max == g { 2.0 + (b - r) / (max - min) } else { 4.0 + (r - g) / (max - min) };
    (h * 60.0).rem_euclid(360.0)
}

#[test]
fn hue_rotates_by_the_angle() {
    let src = draw("card.png", "", 0);
    let out = draw("card.png", &adjust(r#""hue":90"#), 0);
    let (s, c) = 90f64.to_radians().sin_cos();
    for k in 0..5 {
        let p = PATCHES[k as usize].map(|v| v as f64 / 255.0);
        let m = [
            [0.213 + 0.787 * c - 0.213 * s, 0.715 - 0.715 * c - 0.715 * s, 0.072 - 0.072 * c + 0.928 * s],
            [0.213 - 0.213 * c + 0.143 * s, 0.715 + 0.285 * c + 0.140 * s, 0.072 - 0.072 * c - 0.283 * s],
            [0.213 - 0.213 * c - 0.787 * s, 0.715 - 0.715 * c + 0.715 * s, 0.072 + 0.928 * c + 0.072 * s],
        ];
        let want = m.map(|row| ((row[0] * p[0] + row[1] * p[1] + row[2] * p[2]).clamp(0.0, 1.0) * 255.0).round());
        let got = patch(&out, k);
        assert!((0..3).all(|i| (got[i] as f64 - want[i]).abs() <= 2.0), "第 {k} 块：{got:?}，CSS 矩阵算出来 {want:?}");
        let turn = (hue_of(got) - hue_of(patch(&src, k))).rem_euclid(360.0);
        assert!((turn - 90.0).abs() < 15.0, "第 {k} 块色相只转了 {turn:.0}°");
    }
    assert_eq!(patch(&out, 5), patch(&src, 5), "灰色转色相应该不变");
    shot("调节五项-色卡原样_色相90_黑白1_反相1.png", &[&src, &out, &draw("card.png", &adjust(r#""grayscale":1"#), 0), &draw("card.png", &adjust(r#""invert":1"#), 0)]);
}

#[test]
fn grayscale_and_invert_at_full() {
    let src = draw("card.png", "", 0);
    let gray = draw("card.png", &adjust(r#""grayscale":1"#), 0);
    assert!(gray.chunks_exact(4).all(|p| p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1), "黑白 1 时 R、G、B 应该一样");
    let inv = draw("card.png", &adjust(r#""invert":1"#), 0);
    assert!(inv.chunks_exact(4).zip(src.chunks_exact(4)).all(|(a, b)| (0..3).all(|i| a[i].abs_diff(255 - b[i]) <= 1)), "反相 1 应该是 255 − 原值");
    let half = draw("card.png", &adjust(r#""grayscale":0.5"#), 0);
    let (p, g, h) = (patch(&src, 0), patch(&gray, 0), patch(&half, 0));
    assert!((0..3).all(|i| (h[i] as f64 - (p[i] as f64 + g[i] as f64) / 2.0).abs() <= 1.5), "黑白 0.5 不在中间：{h:?}");
}

fn energy(img: &[u8], x0: u32, x1: u32, y0: u32, y1: u32) -> f64 {
    let at = |x: u32, y: u32| img[((y * W + x) * 4) as usize] as f64;
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| (at(x + 1, y) - at(x, y)).powi(2) + (at(x, y + 1) - at(x, y)).powi(2)).sum()
}

#[test]
fn blur_is_a_real_gaussian_with_clamped_edges() {
    let src = draw("checker.png", "", 0);
    let out = draw("checker.png", &adjust(r#""blur":8"#), 0);
    let (e0, e1) = (energy(&src, 20, W - 21, 20, H - 21), energy(&out, 20, W - 21, 20, H - 21));
    assert!(e1 < e0 * 0.01, "模糊 8 像素后高频能量只降到 {:.3}", e1 / e0);
    let border: Vec<f64> = (0..W).flat_map(|x| [0, H - 1].map(|y| out[((y * W + x) * 4) as usize] as f64)).chain((0..H).flat_map(|y| [0, W - 1].map(|x| out[((y * W + x) * 4) as usize] as f64))).collect();
    let mean = border.iter().sum::<f64>() / border.len() as f64;
    assert!((mean - 130.0).abs() < 8.0, "模糊后四边被压暗了：平均 {mean:.0}");
    let keyed = draw("checker.png", r#","keyframes":{"blur":[{"at":0,"value":0},{"at":1000000,"value":16}]}"#, 500_000);
    assert_eq!(keyed, draw("checker.png", &adjust(r#""blur":8"#), 500_000), "关键帧模糊跟直接写的不一样");
    let anim = r#""anim":{"in":{"name":"in-blur","duration":1000000}}"#;
    let t = 850_000;
    let e = |clip: &str| energy(&draw("checker.png", clip, t), 20, W - 21, 20, H - 21);
    let (eb, ea, ej) = (e(&format!(r#","visual":{{"adjust":{{"blur":3}},{anim}}}"#)), e(&format!(r#","visual":{{{anim}}}"#)), e(&adjust(r#""blur":3"#)));
    println!("动画 + 调节 {eb:.0}，只有动画 {ea:.0}，只有调节 {ej:.0}，原图 {e0:.0}");
    assert!(eb < ea * 0.9 && eb < ej * 0.9, "动画和调节的模糊没有都算上");
    shot("调节五项-棋盘格原样_模糊8.png", &[&src, &out]);
}

fn luma(img: &[u8], x: u32, y: u32) -> f64 {
    let i = ((y * W + x) * 4) as usize;
    0.2126 * img[i] as f64 + 0.7152 * img[i + 1] as f64 + 0.0722 * img[i + 2] as f64
}

#[test]
fn glow_lifts_only_around_highlights() {
    let src = draw("glow.png", "", 0);
    let out = draw("glow.png", &adjust(r#""glow":20"#), 0);
    let ring: Vec<(u32, u32)> = (165..185).map(|x| (x, 220)).chain((175..195).map(|y| (140, y))).collect();
    let lift = ring.iter().map(|&(x, y)| luma(&out, x, y) - luma(&src, x, y)).fold(f64::MAX, f64::min);
    assert!(lift > 10.0, "白块旁边没亮起来：最少只亮了 {lift:.1}");
    for (x, y) in [(365, 220), (375, 220), (340, 250), (440, 500), (40, 600), (240, 40)] {
        assert!((luma(&out, x, y) - luma(&src, x, y)).abs() <= 1.0, "({x},{y}) 不该亮：{:.0} → {:.0}", luma(&src, x, y), luma(&out, x, y));
    }
    shot("调节五项-发光-原样_发光20.png", &[&src, &out]);
}
