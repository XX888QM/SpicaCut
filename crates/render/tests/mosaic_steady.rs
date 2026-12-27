
use std::path::Path;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 320;
const H: u32 = 240;

fn dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join("yunxin-render-mosaic");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png"), d.join("pattern.png")).unwrap();
    let grad: Vec<u8> = (0..W * H).flat_map(|i| [(40 + (i % W) * 215 / (W - 1)) as u8, (40 + (i / W) * 215 / (H - 1)) as u8, 160, 255]).collect();
    harness::write_png(&d.join("grad.png"), W, H, &grad).unwrap();
    d
}

fn project(path: &str, extra: &str) -> core::Project {
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"c","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"image","path":"{path}"}}{extra}}}]}}]}}"##
    );
    core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"))
}

fn frame(r: &mut ProjectRenderer, p: &core::Project, t: i64, src: &mut FileSources) -> Vec<u8> {
    r.render_at(p, t, (W, H), src).unwrap();
    r.compositor().read_rgba().unwrap()
}

#[test]
fn face_mosaic_on_every_planned_frame_only_there() {
    let rects: Vec<[f64; 4]> = (0..6).map(|k| [0.1 + 0.05 * k as f64, 0.3, 0.3, 0.4]).collect();
    let frames: Vec<String> = rects.iter().map(|r| format!(r#"[{{"x":{},"y":{},"w":{},"h":{},"oval":false}}]"#, r[0], r[1], r[2], r[3])).collect();
    let extra = format!(r#","face_mask":{{"from":0,"fps":30,"cell":0.05,"frames":[{}],"ok":true}}"#, frames.join(","));
    let masked = project("grad.png", &extra);
    let plain = project("grad.png", "");
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(dir());
    let reference = frame(&mut r, &plain, 0, &mut src);
    let cell = 0.05 * W as f64;
    for (k, rc) in rects.iter().enumerate() {
        let t = k as i64 * 1_000_000 / 30 + 1000;
        let got = frame(&mut r, &masked, t, &mut src);
        let (x0, y0, x1, y1) = (rc[0] * W as f64, rc[1] * H as f64, (rc[0] + rc[2]) * W as f64, (rc[1] + rc[3]) * H as f64);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let mut cells: std::collections::HashMap<(i64, i64), [u8; 4]> = Default::default();
        let mut changed = 0;
        for y in 0..H {
            for x in 0..W {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let i = ((y * W + x) * 4) as usize;
                let p = [got[i], got[i + 1], got[i + 2], got[i + 3]];
                let inside = px > x0 + 1.0 && px < x1 - 1.0 && py > y0 + 1.0 && py < y1 - 1.0;
                let outside = px < x0 - 1.0 || px > x1 + 1.0 || py < y0 - 1.0 || py > y1 + 1.0;
                if outside {
                    assert_eq!(&got[i..i + 4], &reference[i..i + 4], "第 {k} 帧打码区外 ({x},{y}) 被改了");
                } else if inside {
                    let key = (((px - cx) / cell).floor() as i64, ((py - cy) / cell).floor() as i64);
                    let first = *cells.entry(key).or_insert(p);
                    assert_eq!(p, first, "第 {k} 帧 ({x},{y}) 所在的格子不是一种颜色（没打上马赛克）");
                    changed += (got[i..i + 4] != reference[i..i + 4]) as u32;
                }
            }
        }
        assert!(changed > 500, "第 {k} 帧打码区几乎没变：{changed}");
    }
    assert_eq!(frame(&mut r, &masked, 400_000, &mut src), reference);
}

#[test]
fn stabilised_clip_has_no_black_edges() {
    let zoom = 1.12;
    let edge = 0.5 - 0.5 / zoom;
    let fix = [[edge, 0.0, 0.0], [-edge, 0.0, 0.0], [0.0, edge, 0.0], [0.0, -edge, 0.0], [0.02, -0.01, 0.015], [0.05, 0.0, 0.0]];
    let fixes: Vec<String> = fix.iter().map(|f| format!("[{},{},{}]", f[0], f[1], f[2])).collect();
    let extra = format!(r#","steady":{{"level":"normal","from":0,"fps":30,"zoom":{zoom},"fix":[{}]}}"#, fixes.join(","));
    let p = project("grad.png", &extra);
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(dir());
    for (k, f) in fix.iter().enumerate() {
        let got = frame(&mut r, &p, k as i64 * 1_000_000 / 30 + 1000, &mut src);
        let dark = got.chunks_exact(4).filter(|p| p[0].max(p[1]).max(p[2]) < 30).count();
        assert_eq!(dark, 0, "第 {k} 帧露黑边：{dark} 个像素");
        if k == 5 {
            let i = (((H / 2) * W + W / 2) * 4) as usize;
            let want = 40.0 + (W as f64 / 2.0 + f[0] * W as f64) * 215.0 / (W - 1) as f64;
            assert!((got[i] as f64 - want).abs() <= 2.5, "防抖方向不对：中心 R={}，应为 {want:.0}", got[i]);
        }
    }
}
