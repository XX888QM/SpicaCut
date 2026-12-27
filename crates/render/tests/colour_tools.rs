
use serde_json::{json, Value};
use std::path::PathBuf;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const B: u32 = 8;

fn patches() -> Vec<[u8; 3]> {
    let mut p: Vec<[u8; 3]> = (0..=10).map(|i| [(i * 255 / 10) as u8; 3]).collect();
    p.extend([[220, 40, 40], [230, 120, 30], [225, 210, 40], [50, 180, 60], [40, 190, 200], [40, 70, 220], [130, 60, 200], [210, 50, 170]]);
    p.extend([[200, 120, 120], [200, 160, 110], [200, 195, 120], [120, 170, 120], [120, 180, 185], [120, 135, 200], [160, 130, 190], [195, 125, 170]]);
    p.extend([[216, 160, 124], [92, 140, 217], [77, 128, 51], [152, 152, 152]]);
    let refs: Value = serde_json::from_str(include_str!("golden/grade_refs.json")).unwrap();
    p.extend(refs["colors"].as_array().unwrap().iter().map(|c| [0, 1, 2].map(|i| (c[i].as_f64().unwrap() * 255.0).round() as u8)));
    p
}

struct Bench {
    dir: PathBuf,
    cols: u32,
    rows: u32,
    gpu: Gpu,
}

impl Bench {
    fn new() -> Bench {
        let p = patches();
        let cols = 12u32;
        let rows = (p.len() as u32).div_ceil(cols);
        let (w, h) = (cols * B, rows * B);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for (i, c) in p.iter().enumerate() {
            let (cx, cy) = (i as u32 % cols, i as u32 / cols);
            for y in cy * B..(cy + 1) * B {
                for x in cx * B..(cx + 1) * B {
                    let k = ((y * w + x) * 4) as usize;
                    px[k..k + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
        let dir = std::env::temp_dir().join("yunxin-render-colour-tools");
        std::fs::create_dir_all(&dir).unwrap();
        harness::write_png(&dir.join("patches.png"), w, h, &px).unwrap();
        Bench { dir, cols, rows, gpu: Gpu::new().unwrap() }
    }

    fn size(&self) -> (u32, u32) {
        (self.cols * B, self.rows * B)
    }

    fn project(&self, visual: Value) -> core::Project {
        let (w, h) = self.size();
        let j = json!({ "version": 1, "stage": { "width": w, "height": h }, "tracks": [{ "id": "t1", "kind": "video", "main": true, "clips": [
            { "id": "c", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "patches.png" }, "visual": visual } ] }] });
        core::Project::from_json(&j.to_string()).unwrap_or_else(|e| panic!("{e}"))
    }

    fn frame(&self, visual: Value, compare: bool) -> Vec<u8> {
        let mut r = ProjectRenderer::new(&self.gpu, FontLib::new());
        if compare {
            r.set_compare(Some(Compare::All));
        }
        let mut src = FileSources::new(&self.dir);
        r.render_at(&self.project(visual), 0, self.size(), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    }

    fn colors(&self, visual: Value) -> Vec<[i32; 3]> {
        let img = self.frame(visual, false);
        let w = self.cols * B;
        (0..patches().len() as u32)
            .map(|i| {
                let (x, y) = ((i % self.cols) * B + B / 2, (i / self.cols) * B + B / 2);
                let k = ((y * w + x) * 4) as usize;
                [img[k] as i32, img[k + 1] as i32, img[k + 2] as i32]
            })
            .collect()
    }
}

fn moved(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).max().unwrap()
}

const GREYS: std::ops::Range<usize> = 0..11;
const RED: usize = 11;
const BLUE: usize = 16;
const PALE_BLUE: usize = 24;
const SKY: usize = 28;

#[test]
fn identity_settings_draw_nothing() {
    let t = Bench::new();
    let none = t.frame(json!({}), false);
    let plain = json!({
        "hsl": { "red": { "hue": 0, "saturation": 0, "lightness": 0 }, "blue": {} },
        "curves": { "master": [[0, 0], [0.5, 0.5], [1, 1]], "red": [], "green": [[0, 0], [1, 1]] },
        "wheels": { "shadows": { "r": 0, "g": 0, "b": 0, "level": 0 } }
    });
    assert_eq!(t.frame(plain, false), none, "不改画面的设置画出来不一样");
    let graded = json!({ "hsl": { "red": { "hue": 1 } }, "curves": { "master": [[0.5, 0.7]] }, "wheels": { "shadows": { "b": 0.3 } } });
    assert_ne!(t.frame(graded.clone(), false), none);
    assert_eq!(t.frame(graded, true), none, "对比开关没绕开 HSL、曲线、色轮");
}

#[test]
fn hsl_red_moves_reds_only() {
    let t = Bench::new();
    let base = t.colors(json!({}));
    let red = t.colors(json!({ "hsl": { "red": { "hue": 1, "saturation": 0.5 } } }));
    assert!(moved(base[RED], red[RED]) > 20, "红没动：{:?} → {:?}", base[RED], red[RED]);
    assert!(red[RED][1] > base[RED][1] + 10, "红没往橙转：{:?} → {:?}", base[RED], red[RED]);
    for i in GREYS.chain([BLUE, PALE_BLUE, SKY]) {
        assert!(moved(base[i], red[i]) <= 1, "第 {i} 块（{:?}）不该动：→ {:?}", base[i], red[i]);
    }
}

#[test]
fn curves_contrast_and_channels() {
    let t = Bench::new();
    let base = t.colors(json!({}));
    let s = t.colors(json!({ "curves": { "master": [[0, 0], [0.25, 0.18], [0.5, 0.5], [0.75, 0.82], [1, 1]] } }));
    assert!(moved(base[30], s[30]) <= 1, "中点动了：{:?} → {:?}", base[30], s[30]);
    assert!(s[3][0] < base[3][0] - 8 && s[8][0] > base[8][0] + 8, "对比没加：{:?}→{:?}，{:?}→{:?}", base[3], s[3], base[8], s[8]);
    assert!(s[0] == base[0] && moved(s[10], base[10]) <= 1, "纯黑纯白该不动");
    let r = t.colors(json!({ "curves": { "red": [[0, 0], [0.5, 0.55], [1, 1]] } }));
    for i in 3..9 {
        let d = [0, 1, 2].map(|c| r[i][c] - base[i][c]);
        assert!(d[0] > 10 && d[1].abs() * 4 < d[0] && d[2].abs() * 4 < d[0], "灰 {:?} → {:?}", base[i], r[i]);
    }
}

#[test]
fn wheel_shadows_to_blue_tints_darks_only() {
    let t = Bench::new();
    let base = t.colors(json!({}));
    let w = t.colors(json!({ "wheels": { "shadows": { "r": -0.2, "g": -0.1, "b": 0.3 } } }));
    for i in 1..3 {
        assert!(w[i][2] > w[i][0] + 3 && w[i][2] > base[i][2], "暗灰 {:?} → {:?} 没偏蓝", base[i], w[i]);
    }
    for i in 8..11 {
        assert!(moved(base[i], w[i]) <= 1, "亮灰 {:?} → {:?} 不该动", base[i], w[i]);
    }
}

#[test]
fn pixels_match_the_reference() {
    let t = Bench::new();
    let refs: Value = serde_json::from_str(include_str!("golden/grade_refs.json")).unwrap();
    let start = patches().len() - refs["colors"].as_array().unwrap().len();
    let px = |v: &Value| -> Vec<[i32; 3]> { v.as_array().unwrap().iter().map(|v| [0, 1, 2].map(|i| (v[i].as_f64().unwrap().clamp(0.0, 1.0) * 255.0).round() as i32)).collect() };
    let mut sheet: Vec<Row> = Vec::new();
    for c in refs["cases"].as_array().unwrap() {
        let got = t.colors(c["visual"].clone());
        let (preview, exact) = (px(&c["preview"]), px(&c["out"]));
        let d: Vec<i32> = preview.iter().enumerate().map(|(i, w)| moved(got[start + i], *w)).collect();
        let e: Vec<i32> = exact.iter().enumerate().map(|(i, w)| moved(got[start + i], *w)).collect();
        let worst = e.iter().enumerate().max_by_key(|x| x.1).unwrap().0;
        println!(
            "{}：跟现版预览最多差 {}/255；跟精确值最多 {}/255（{:?} 我们 {:?} 精确 {:?}），平均 {:.2}",
            c["name"],
            d.iter().max().unwrap(),
            e[worst],
            patches()[start + worst],
            got[start + worst],
            exact[worst],
            e.iter().sum::<i32>() as f64 / e.len() as f64
        );
        assert!(*d.iter().max().unwrap() <= 2, "{} 跟现版预览差太多：{d:?}", c["name"]);
        sheet.push((got[start..].to_vec(), preview));
    }
    if let Some(dir) = std::env::var_os("YUNXIN_SHOTS") {
        contact_sheet(&PathBuf::from(dir), &sheet);
    }
}

type Row = (Vec<[i32; 3]>, Vec<[i32; 3]>);

fn contact_sheet(dir: &std::path::Path, rows: &[Row]) {
    let refs: Value = serde_json::from_str(include_str!("golden/grade_refs.json")).unwrap();
    let orig: Vec<[i32; 3]> = refs["colors"].as_array().unwrap().iter().map(|v| [0, 1, 2].map(|i| (v[i].as_f64().unwrap() * 255.0).round() as i32)).collect();
    let n = orig.len() as u32;
    let s = 10u32;
    let (w, h) = (n * s * 2 + s, (rows.len() as u32 + 1) * s * 2);
    let mut px = vec![40u8; (w * h * 4) as usize];
    let mut put = |row: u32, col0: u32, cs: &[[i32; 3]]| {
        for (i, c) in cs.iter().enumerate() {
            for y in row * s * 2..row * s * 2 + s * 2 - 2 {
                for x in col0 + i as u32 * s..col0 + (i as u32 + 1) * s {
                    let k = ((y * w + x) * 4) as usize;
                    px[k..k + 4].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, 255]);
                }
            }
        }
    };
    put(0, 0, &orig);
    put(0, n * s + s, &orig);
    for (r, (got, want)) in rows.iter().enumerate() {
        put(r as u32 + 1, 0, got);
        put(r as u32 + 1, n * s + s, want);
    }
    std::fs::create_dir_all(dir).unwrap();
    harness::write_png(&dir.join("色块_我们左_现版右.png"), w, h, &px).unwrap();
}

#[test]
fn blur_fill_carries_the_grade() {
    let t = Bench::new();
    let (w, h) = t.size();
    let draw = |visual: Value| {
        let mut p = t.project(visual);
        p.stage.background = core::Background::Blur { amount: 1.0 };
        let mut r = ProjectRenderer::new(&t.gpu, FontLib::new());
        r.render_at(&p, 0, (w, h), &mut FileSources::new(&t.dir)).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let small = json!({ "transform": { "scale_x": 0.3, "scale_y": 0.3 } });
    let graded = json!({ "transform": { "scale_x": 0.3, "scale_y": 0.3 }, "wheels": { "shadows": { "b": 0.5 } }, "curves": { "master": [[0.5, 0.7]] } });
    let (a, b) = (draw(small), draw(graded));
    let k = ((2 * w + 2) * 4) as usize;
    assert!(moved([a[k] as i32, a[k + 1] as i32, a[k + 2] as i32], [b[k] as i32, b[k + 1] as i32, b[k + 2] as i32]) > 5, "铺底没跟着调色：{:?} → {:?}", &a[k..k + 3], &b[k..k + 3]);
}
