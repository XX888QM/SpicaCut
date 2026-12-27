
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use std::path::PathBuf;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 480;
const H: u32 = 640;
const SKIN: [f32; 3] = [0.92, 0.72, 0.62];
const HAIR: [f32; 3] = [0.12, 0.09, 0.08];
const WHITE: [f32; 3] = [0.92, 0.92, 0.90];
const YELLOW: [f32; 3] = [0.95, 0.85, 0.15];

fn dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join("yunxin-render-picture");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png"), d.join("pattern.png")).unwrap();
        d
    })
    .clone()
}

fn noise(x: u32, y: u32, k: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ k.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 32767.5 - 1.0
}

fn to8(c: [f32; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn green_screen() -> (Vec<u8>, Vec<u8>) {
    let subject = |x: f32, y: f32| -> Option<[f32; 3]> {
        let e = |cx: f32, cy: f32, rx: f32, ry: f32| ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0;
        if e(300.0, 450.0, 25.0, 25.0) {
            Some(YELLOW)
        } else if (130.0..350.0).contains(&x) && y >= 330.0 {
            Some(WHITE)
        } else if e(240.0, 200.0, 70.0, 90.0) {
            Some(SKIN)
        } else if e(240.0, 175.0, 82.0, 80.0) && y < 175.0 {
            Some(HAIR)
        } else {
            None
        }
    };
    let n = (W * H) as usize;
    let (mut cov, mut col) = (vec![0f32; n], vec![[0f32; 3]; n]);
    for y in 0..H {
        for x in 0..W {
            let bg = [0.18 + 0.04 * noise(x, y, 1), 0.76 - 0.14 * y as f32 / H as f32 + 0.02 * noise(x, y, 2), 0.22 + 0.04 * noise(x, y, 3)];
            let (mut c, mut k) = ([0f32; 3], 0.0);
            for s in 0..16 {
                let p = subject(x as f32 + (s % 4) as f32 / 4.0 + 0.125, y as f32 + (s / 4) as f32 / 4.0 + 0.125);
                k += p.is_some() as u32 as f32 / 16.0;
                let v = p.unwrap_or(bg);
                (0..3).for_each(|i| c[i] += v[i] / 16.0);
            }
            cov[(y * W + x) as usize] = k;
            col[(y * W + x) as usize] = c;
        }
    }
    let (mut rgba, mut class) = (Vec::with_capacity(n * 4), vec![0u8; n]);
    for y in 0..H as i32 {
        for x in 0..W as i32 {
            let i = (y * W as i32 + x) as usize;
            let (mut bgn, mut subj) = (0.0, 0.0);
            for dy in -4..=4 {
                for dx in -4..=4 {
                    let (xx, yy) = ((x + dx).clamp(0, W as i32 - 1), (y + dy).clamp(0, H as i32 - 1));
                    let k = cov[(yy * W as i32 + xx) as usize];
                    bgn += (1.0 - k) / 81.0;
                    subj += k / 81.0;
                }
            }
            let t = (2.0 * bgn).min(1.0) * cov[i];
            let c = col[i];
            rgba.extend(to8([c[0] - 0.04 * t, c[1] + 0.12 * t, c[2] - 0.04 * t]));
            class[i] = if subj == 0.0 { 0 } else if bgn == 0.0 { 1 } else { 2 };
        }
    }
    (rgba, class)
}

fn draw(path: &str, stage_bg: &str, clip: &str) -> Vec<u8> {
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H},"background":{stage_bg}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"c","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"image","path":"{path}"}}{clip}}}]}}]}}"##
    );
    let p = core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"));
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    r.render_at(&p, 1000, (W, H), &mut FileSources::new(dir())).unwrap();
    r.compositor().read_rgba().unwrap()
}

fn render(path: &str, stage_bg: &str, effect: &str) -> Vec<u8> {
    draw(path, stage_bg, &format!(r#","visual":{{"effects":[{effect}]}}"#))
}

fn shot(name: &str, panels: &[&[u8]]) {
    let Some(d) = std::env::var_os("YUNXIN_SHOTS") else { return };
    let n = panels.len() as u32;
    let mut out = Vec::with_capacity((W * n * H * 4) as usize);
    for y in 0..H as usize {
        for p in panels {
            out.extend_from_slice(&p[y * W as usize * 4..(y + 1) * W as usize * 4]);
        }
    }
    std::fs::create_dir_all(&d).unwrap();
    harness::write_png(&PathBuf::from(d).join(name), W * n, H, &out).unwrap();
}

fn on_checker(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4)
        .enumerate()
        .flat_map(|(i, p)| {
            let (x, y) = (i as u32 % W, i as u32 / W);
            let bg = if ((x / 16) + (y / 16)) % 2 == 0 { 200.0 } else { 120.0 };
            let a = p[3] as f32 / 255.0;
            [0, 1, 2].map(|k| (p[k] as f32 + bg * (1.0 - a)).round() as u8).into_iter().chain([255])
        })
        .collect()
}

fn green_excess(p: &[u8]) -> i32 {
    p[1] as i32 - p[0].max(p[2]) as i32
}

#[test]
fn chroma_key_removes_green_keeps_subject_no_fringe() {
    let (src, class) = green_screen();
    harness::write_png(&dir().join("green.png"), W, H, &src).unwrap();
    let fx = r#"{"name":"chroma_key","params":{"color_rgb":65280,"tolerance":0.5,"softness":0.3,"spill":0.8}}"#;
    let clear = render("green.png", r##"{"type":"color","color":"#00000000"}"##, fx);
    let (mut bg, mut core_px) = (0, 0);
    for (i, c) in class.iter().enumerate() {
        let (p, s) = (&clear[i * 4..i * 4 + 4], &src[i * 4..i * 4 + 4]);
        match c {
            0 => {
                assert!(p[3] <= 2, "背景 ({}, {}) 没抠干净：alpha {}", i as u32 % W, i as u32 / W, p[3]);
                bg += 1;
            }
            1 => {
                assert_eq!(p[3], 255, "主体 ({}, {}) 被抠透了", i as u32 % W, i as u32 / W);
                assert!((0..3).all(|k| (p[k] as i32 - s[k] as i32).abs() <= 2), "主体 ({}, {}) 颜色变了：{p:?} 原来 {s:?}", i as u32 % W, i as u32 / W);
                core_px += 1;
            }
            _ => {}
        }
    }
    assert!(bg > 50_000 && core_px > 50_000, "测试图不对：背景 {bg}、主体 {core_px}");

    let grey = r##"{"type":"color","color":"#808080"}"##;
    let on_grey = render("green.png", grey, fx);
    assert_eq!(render("green.png", grey, r#"{"name":"chroma_key"}"#), on_grey, "默认值跟 界面参数.md 不一致");
    let worst = on_grey.chunks_exact(4).map(green_excess).max().unwrap();
    assert!(worst <= 10, "叠到灰底上还有绿边：G 多出 {worst}/255");
    let no_spill = render("green.png", grey, &fx.replace("\"spill\":0.8", "\"spill\":0"));
    let worst0 = no_spill.chunks_exact(4).map(green_excess).max().unwrap();
    assert!(worst0 > 25, "不去溢色时绿边应该很明显，现在只有 {worst0}/255（测试图的溢色没起作用？）");

    let plain = render("green.png", grey, r#"{"name":"cutout","params":{"edge":0.2}}"#);
    assert_eq!(plain.chunks_exact(4).map(|p| &p[..3]).collect::<Vec<_>>(), src.chunks_exact(4).map(|p| &p[..3]).collect::<Vec<_>>());
    shot("抠图-原图_抠后叠棋盘格_叠灰底_不去溢色叠灰底.png", &[&src, &on_checker(&clear), &on_grey, &no_spill]);
}

fn skin_card() -> Vec<u8> {
    (0..W * H)
        .flat_map(|i| {
            let (x, y) = (i % W, i / W);
            let n = 0.06 * noise(x, y, 7) + if noise(x / 6, y / 6, 9) > 0.85 { -0.08 } else { 0.0 };
            let c = if y < 160 {
                HAIR
            } else if x < W / 2 {
                [0.88 + n, 0.68 + n, 0.58 + n]
            } else {
                [0.45 + n, 0.5 + n, 0.6 + n]
            };
            to8(c)
        })
        .collect()
}

fn luma_stats(img: &[u8], x0: u32, x1: u32, y0: u32, y1: u32) -> (f64, f64) {
    let v: Vec<f64> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y, x))).map(|(y, x)| {
        let p = &img[((y * W + x) * 4) as usize..];
        0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64
    }).collect();
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    (mean, (v.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt())
}

#[test]
fn beauty_smooths_and_brightens_skin_only_keeps_edges() {
    let src = skin_card();
    harness::write_png(&dir().join("skin.png"), W, H, &src).unwrap();
    let black = r##"{"type":"color","color":"#000000"}"##;
    let smooth = render("skin.png", black, r#"{"name":"beauty","params":{"smooth":1,"whiten":0,"sharpen":0}}"#);
    let skin = (20, W / 2 - 20, 200, H - 20);
    let other = (W / 2 + 20, W - 20, 200, H - 20);
    let (_, sd0) = luma_stats(&src, skin.0, skin.1, skin.2, skin.3);
    let (_, sd1) = luma_stats(&smooth, skin.0, skin.1, skin.2, skin.3);
    assert!(sd1 < sd0 * 0.6, "磨皮拉满没磨掉四成斑点：标准差 {sd0:.1} → {sd1:.1}");
    for y in other.2..other.3 {
        for x in other.0..other.1 {
            let i = ((y * W + x) * 4) as usize;
            assert_eq!(&smooth[i..i + 3], &src[i..i + 3], "蓝灰处 ({x},{y}) 被磨了");
        }
    }
    let (skin_mean, _) = luma_stats(&smooth, skin.0, skin.1, skin.2, skin.3);
    for x in 20..W / 2 - 20 {
        let hair = &smooth[((158 * W + x) * 4) as usize..];
        assert!(hair[0].max(hair[1]).max(hair[2]) <= 40, "发际线上面 ({x},158) 被皮肤染亮了：{:?}", &hair[..3]);
    }
    let (edge_mean, _) = luma_stats(&smooth, 20, W / 2 - 20, 161, 163);
    assert!((edge_mean - skin_mean).abs() < 12.0, "发际线下面被头发拉暗：{edge_mean:.0} 对 {skin_mean:.0}");

    let white = render("skin.png", black, r#"{"name":"beauty","params":{"smooth":0,"whiten":1,"sharpen":0}}"#);
    let (m0, _) = luma_stats(&src, skin.0, skin.1, skin.2, skin.3);
    let (m1, _) = luma_stats(&white, skin.0, skin.1, skin.2, skin.3);
    assert!(m1 > m0 + 10.0, "美白没变亮：{m0:.0} → {m1:.0}");
    let (o0, _) = luma_stats(&src, other.0, other.1, other.2, other.3);
    let (o1, _) = luma_stats(&white, other.0, other.1, other.2, other.3);
    assert_eq!(o0, o1, "美白把蓝灰也提亮了");
    shot("美颜-原图_磨皮拉满_美白拉满.png", &[&src, &smooth, &white]);
}

fn rows(img: &[u8], a: u32, b: u32) -> Vec<u8> {
    img[(a * W * 4) as usize..(b * W * 4) as usize].to_vec()
}

fn rough(img: &[u8], (x0, x1, y0, y1): (u32, u32, u32, u32)) -> u8 {
    let at = |x: u32, y: u32, c: usize| img[((y * W + x) * 4) as usize + c];
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).flat_map(|(x, y)| (0..3).map(move |c| at(x, y, c).abs_diff(at(x + 1, y, c)).max(at(x, y, c).abs_diff(at(x, y + 1, c))))).max().unwrap()
}

fn mean_diff(a: &[u8], b: &[u8], (x0, x1, y0, y1): (u32, u32, u32, u32)) -> f64 {
    let n = ((x1 - x0) * (y1 - y0) * 3) as f64;
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| ((y * W + x) * 4) as usize)).map(|i| (0..3).map(|c| a[i + c].abs_diff(b[i + c]) as f64).sum::<f64>()).sum::<f64>() / n
}

const BLACK: &str = r##"{"type":"color","color":"#000000"}"##;

#[test]
fn blur_fill_behind_landscape_clip() {
    let blur = r#"{"type":"blur","amount":1}"#;
    let (y0, y1) = (140u32, 500u32);
    let bands = |img: &[u8]| [rows(img, 0, y0 - 5), rows(img, y1 + 5, H)].concat();
    let plain = draw("pattern.png", BLACK, "");
    let fill = draw("pattern.png", blur, "");
    assert!(bands(&plain).chunks_exact(4).all(|p| p[..3] == [0, 0, 0]), "黑底时上下应该是黑的");
    let fb = bands(&fill);
    let mean = fb.chunks_exact(4).map(|p| p[0] as f64 + p[1] as f64 + p[2] as f64).sum::<f64>() / (fb.len() / 4) as f64 / 3.0;
    assert!(mean > 60.0, "模糊铺底没铺上：上下平均亮度 {mean:.0}");
    let (rf, rc) = (rough(&fill, (0, W - 1, 0, y0 - 6)).max(rough(&fill, (0, W - 1, y1 + 5, H - 1))), rough(&plain, (0, W - 1, y0 + 5, y1 - 5)));
    assert!(rc > 150 && rf < 20, "铺底不够糊：相邻像素最大差 {rf}，片段本身 {rc}");
    let col = |x: u32| (0..y0 - 5).map(|y| fill[((y * W + x) * 4) as usize] as f64).sum::<f64>() / (y0 - 5) as f64;
    assert!((col(40) - col(440)).abs() > 40.0, "铺底左右一样，不像是画面放大模糊的：R {:.0} / {:.0}", col(40), col(440));
    assert_eq!(rows(&fill, y0 + 1, y1 - 1), rows(&plain, y0 + 1, y1 - 1), "片段本身应该原样盖在铺底上");

    let mosaic = draw("pattern.png", blur, r#","face_mask":{"from":0,"fps":30,"cell":0.05,"frames":[[{"x":0.3,"y":0.3,"w":0.4,"h":0.4,"oval":false}]],"ok":true}"#);
    let (mx0, mx1, my0, my1) = (W as f64 * 0.3, W as f64 * 0.7, y0 as f64 + 360.0 * 0.3, y0 as f64 + 360.0 * 0.7);
    let mut changed = 0;
    for y in y0 + 1..y1 - 1 {
        for x in 0..W {
            let i = ((y * W + x) * 4) as usize;
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            if px < mx0 - 1.0 || px > mx1 + 1.0 || py < my0 - 1.0 || py > my1 + 1.0 {
                assert_eq!(&mosaic[i..i + 4], &fill[i..i + 4], "打码区外 ({x},{y}) 被改了");
            } else {
                changed += (mosaic[i..i + 3] != fill[i..i + 3]) as u32;
            }
        }
    }
    assert!(changed > 5000, "片段上没打上码：只变了 {changed} 个像素");

    let steady = draw("pattern.png", blur, r#","steady":{"level":"normal","from":0,"fps":30,"zoom":1.12,"fix":[[0.05,0.02,0.01]]}"#);
    assert_eq!(bands(&steady), bands(&fill), "防抖把铺底也挪了");
    assert_ne!(rows(&steady, y0 + 5, y1 - 5), rows(&fill, y0 + 5, y1 - 5), "防抖没作用在片段上");
    shot("模糊铺底-黑底_模糊铺底_加打码_加防抖.png", &[&plain, &fill, &mosaic, &steady]);
}

#[test]
fn masked_box_never_shows_in_blur_fill() {
    let fill0 = r#"{"type":"blur","amount":0}"#;
    let pick = r#","face_mask":{"from":0,"fps":30,"cell":0.05,"faces":false,"picks":[{"at":0,"x":0,"y":0,"w":0.47,"h":0.17}],"frames":[[{"x":0,"y":0,"w":0.47,"h":0.17,"oval":false}]],"ok":true}"#;
    let open = draw("pattern.png", fill0, "");
    let masked = draw("pattern.png", fill0, pick);
    assert_eq!(open, draw("pattern.png", &format!(r#"{{"type":"blur","amount":{}}}"#, core_adapter::MIN_FILL_BLUR), ""), "铺底模糊没有下限");
    let spot = (10, 200, 10, 95);
    let d = mean_diff(&masked, &open, spot);
    assert!(d > 3.0, "打了码的框在铺底里跟没打码一样（平均差 {d:.1}），码没打到铺底上");
    let r = rough(&masked, spot);
    assert!(r <= 12, "铺底里打码那块还有细节：相邻像素最大差 {r}");
    let sharp = rough(&draw("pattern.png", r#"{"type":"image","path":"pattern.png"}"#, ""), spot);
    assert!(sharp > 40, "测试图不对：不糊的铺底里时间码也没细节（{sharp}）");
    shot("模糊铺底最小档-没打码_手动框打码.png", &[&open, &masked]);
}

#[test]
fn blur_fill_with_real_video_and_face_mask() {
    let sample = std::env::var_os("YX_E2E_SAMPLE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures/验收口播.mp4"));
    if !sample.exists() {
        eprintln!("跳过：没有 e2e 样片 {}", sample.display());
        return;
    }
    let clip = dir().join("real.mp4");
    let ok = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-ss", "1", "-t", "0.5", "-i"])
        .arg(&sample)
        .args(["-an", "-vf", "crop=1080:608:0:250,scale=540:304", "-c:v", "libx264", "-qp", "10", "-pix_fmt", "yuv420p"])
        .arg(&clip)
        .status()
        .expect("要装 ffmpeg");
    assert!(ok.success());
    let video = |extra: &str| format!(r#""path":"real.mp4"}}{extra}"#);
    let draw_video = |bg: &str, extra: &str| {
        let json = format!(
            r##"{{"version":1,"stage":{{"width":{W},"height":{H},"background":{bg}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
              {{"id":"c","start":0,"src_in":0,"src_out":400000,"source":{{"type":"video",{}}}]}}]}}"##,
            video(extra)
        );
        let p = core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"));
        let gpu = Gpu::new().unwrap();
        let mut r = ProjectRenderer::new(&gpu, FontLib::new());
        r.render_at(&p, 10_000, (W, H), &mut FileSources::new(dir())).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let fill0 = r#"{"type":"blur","amount":0}"#;
    let face = r#","face_mask":{"from":0,"fps":30,"cell":0.05,"frames":[[{"x":0.34,"y":0,"w":0.32,"h":0.5,"oval":false}]],"ok":true}"#;
    let plain = draw_video(BLACK, "");
    let open = draw_video(fill0, "");
    let masked = draw_video(fill0, face);
    let (y0, y1) = (185u32, 455u32);
    assert!(rows(&plain, 0, y0 - 5).chunks_exact(4).all(|p| p[..3] == [0, 0, 0]));
    let mean = rows(&open, 0, y0 - 5).chunks_exact(4).map(|p| p[0] as f64 + p[1] as f64 + p[2] as f64).sum::<f64>() / ((y0 - 5) * W * 3) as f64;
    assert!(mean > 40.0, "真视频的模糊铺底没铺上：平均亮度 {mean:.0}");
    let r = rough(&open, (0, W - 1, 0, y0 - 6)).max(rough(&open, (0, W - 1, y1 + 5, H - 1)));
    assert!(r < 20, "真视频的铺底不够糊：相邻像素最大差 {r}");
    assert_eq!(rows(&open, y0 + 1, y1 - 1), rows(&plain, y0 + 1, y1 - 1), "片段本身应该原样盖在铺底上");
    let spot = (130, 290, 15, 170);
    let d = mean_diff(&masked, &open, spot);
    assert!(d > 3.0, "铺底里的脸没打上码（跟没打码的平均差 {d:.1}）");
    let r = rough(&masked, spot);
    assert!(r <= 12, "铺底里打了码的脸还有细节：相邻像素最大差 {r}");
    shot("模糊铺底真视频-黑底_铺底最小档_脸打码.png", &[&plain, &open, &masked]);
}

const TEXT_SLACK: [f32; 4] = [3.0, 0.15 * 64.0, 3.0, 3.0];

#[test]
fn quads_hug_drawn_pixels() {
    let fonts = test_fonts::fonts();
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, fonts);
    let video = dir().join("bars.mp4");
    if !video.exists() {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-t", "0.5", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .expect("要装 ffmpeg");
        assert!(ok.success());
    }
    let cases = [
        ("video", r#"{"type":"video","path":"bars.mp4"}"#, r#"{"transform":{"x":20,"y":-60,"scale_x":0.6,"scale_y":0.6,"rotation":30},"crop":{"left":0.1}}"#, [2.0; 4]),
        ("text", r#"{"type":"text","text":"第一行文字\n第二行","style":{"size":64}}"#, r#"{"transform":{"y":180,"rotation":-12}}"#, TEXT_SLACK),
    ];
    for (kind, source, visual, slack) in cases {
        let main = kind == "video";
        let json = format!(
            r##"{{"version":1,"stage":{{"width":{W},"height":{H},"background":{{"type":"color","color":"#00000000"}}}},"tracks":[{{"id":"t1","kind":"{kind}","main":{main},"clips":[
              {{"id":"c","start":0,"src_in":0,"src_out":400000,"source":{source},"visual":{visual}}}]}}]}}"##
        );
        let p = core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"));
        let mut src = FileSources::new(dir());
        let quads = r.quads_at(&p, 10_000, &mut src);
        assert_eq!(quads.len(), 1, "{kind}：应该正好一个框");
        let (id, q) = &quads[0];
        assert_eq!(id.0, "c");
        r.render_at(&p, 10_000, (W, H), &mut src).unwrap();
        let px = r.compositor().read_rgba().unwrap();
        let ink: Vec<(f32, f32)> = (0..W * H).filter(|i| px[*i as usize * 4 + 3] > 8).map(|i| ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5)).collect();
        let (o, u, v) = (q[0], [q[1][0] - q[0][0], q[1][1] - q[0][1]], [q[3][0] - q[0][0], q[3][1] - q[0][1]]);
        let (lu, lv) = ((u[0] * u[0] + u[1] * u[1]).sqrt(), (v[0] * v[0] + v[1] * v[1]).sqrt());
        let along = |(x, y): (f32, f32)| (((x - o[0]) * u[0] + (y - o[1]) * u[1]) / lu, ((x - o[0]) * v[0] + (y - o[1]) * v[1]) / lv);
        let ib = ink.iter().map(|p| along(*p)).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, (a, c)| [b[0].min(a), b[1].min(c), b[2].max(a), b[3].max(c)]);
        let gaps = [ib[0] - 0.5, ib[1] - 0.5, lu - ib[2] - 0.5, lv - ib[3] - 0.5];
        println!("{kind}：框 {lu:.1}×{lv:.1}，左上右下空隙 {gaps:.1?}");
        assert!(gaps.iter().zip(slack).all(|(g, s)| g.abs() <= s), "{kind}：框跟画出来的像素对不上（左上右下空隙 {gaps:?}，允许 {slack:?}）");
        let area: f32 = (0..4).map(|i| q[i][0] * q[(i + 1) % 4][1] - q[(i + 1) % 4][0] * q[i][1]).sum();
        for &(x, y) in &ink {
            for i in 0..4 {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                let d = (ex * (y - a[1]) - ey * (x - a[0])) / (ex * ex + ey * ey).sqrt() * area.signum();
                assert!(d >= -1.5, "{kind}：({x},{y}) 画在框外 {:.1} 像素", -d);
            }
        }
    }
}

#[test]
fn blur_fill_follows_clip_grade() {
    let blur = r#"{"type":"blur","amount":1}"#;
    let raw = draw("pattern.png", blur, "");
    let ink = draw("pattern.png", blur, r#","visual":{"filter":{"name":"ink","intensity":1}}"#);
    let dark = draw("pattern.png", blur, r#","visual":{"adjust":{"exposure":-0.5}}"#);
    let (fill, clip) = ((0, 135), (145, 495));
    let stat = |img: &[u8], (a, b): (u32, u32)| {
        let px = &img[(a * W * 4) as usize..(b * W * 4) as usize];
        let n = (px.len() / 4) as f64;
        let sat = px.chunks_exact(4).map(|p| (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as f64).sum::<f64>() / n;
        let luma = px.chunks_exact(4).map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64).sum::<f64>() / n;
        (sat, luma)
    };
    let ((fs0, fl0), (cs0, cl0)) = (stat(&raw, fill), stat(&raw, clip));
    let ((fs1, _), (cs1, _)) = (stat(&ink, fill), stat(&ink, clip));
    let ((_, fl2), (_, cl2)) = (stat(&dark, fill), stat(&dark, clip));
    println!("黑白：片段饱和 {cs0:.0}→{cs1:.0}，铺底 {fs0:.0}→{fs1:.0}；曝光 -0.5：片段亮度 ×{:.2}，铺底 ×{:.2}", cl2 / cl0, fl2 / fl0);
    assert!(cs1 < cs0 * 0.1, "测试的滤镜不够狠：片段饱和 {cs0:.0}→{cs1:.0}");
    assert!(fs1 < fs0 * 0.1, "铺底没跟着片段变黑白：饱和 {fs0:.0}→{fs1:.0}");
    assert!(cl2 / cl0 < 0.8 && (fl2 / fl0 - cl2 / cl0).abs() < 0.1, "铺底没跟着片段变暗：片段 ×{:.2}，铺底 ×{:.2}", cl2 / cl0, fl2 / fl0);
    shot("模糊铺底跟着调色-原样_黑白滤镜_曝光减半档.png", &[&raw, &ink, &dark]);
}
