
use std::path::{Path, PathBuf};
use yunxin_core as core;
use yunxin_core::faces::{mesh, MESH};
use yunxin_render::*;
use yunxin_render_text::FontLib;

fn video_file() -> PathBuf {
    std::env::var_os("YX_E2E_SAMPLE").map(PathBuf::from).unwrap_or_else(|| here().join("../engine/tests/fixtures/验收口播.mp4"))
}
const CROP: [f32; 4] = [300.0, 180.0, 480.0, 600.0];
const W: u32 = 480;
const H: u32 = 600;
const TEETH: [u8; 3] = [226, 214, 168];
const SPILL: f32 = 0.6;
const SPOTS: [[f32; 2]; 8] = [[38.0, 30.0], [52.0, 44.0], [30.0, 58.0], [60.0, 70.0], [44.0, 16.0], [66.0, 26.0], [24.0, 40.0], [72.0, 50.0]];

struct Face {
    row: Vec<f32>,
    pts: Vec<[f32; 2]>,
}

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn face() -> Face {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(here().join("tests/fixtures/口播脸.json")).unwrap()).unwrap();
    let f = |x: &serde_json::Value| x.as_f64().unwrap() as f32;
    let px = |x: f32, y: f32| [x * 1080.0 - CROP[0], y * 1920.0 - CROP[1]];
    let m: Vec<f32> = v["mesh"].as_array().unwrap().iter().map(f).collect();
    let mut pts: Vec<[f32; 2]> = m.chunks(2).map(|c| px(c[0], c[1])).collect();
    for (id, dy) in [(81u16, -7.0), (13, -7.0), (311, -7.0), (402, 7.0), (14, 7.0), (178, 7.0)] {
        pts[mesh::slot(id).unwrap()][1] += dy;
    }
    let r: Vec<f32> = v["row"].as_array().unwrap().iter().map(f).collect();
    let mut row = r.clone();
    for i in 0..5 {
        let q = px(r[2 * i], r[2 * i + 1]);
        row[2 * i] = q[0] / W as f32;
        row[2 * i + 1] = q[1] / H as f32;
    }
    let q = px(r[10], r[11]);
    row[10..14].copy_from_slice(&[q[0] / W as f32, q[1] / H as f32, r[12] * 1080.0 / W as f32, r[13] * 1920.0 / H as f32]);
    Face { row, pts }
}

fn inside(p: [f32; 2], poly: &[[f32; 2]]) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}
fn dist(p: [f32; 2], poly: &[[f32; 2]]) -> f32 {
    let mut d = f32::MAX;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let t = (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-9)).clamp(0.0, 1.0);
        d = d.min((p[0] - a[0] - t * e[0]).hypot(p[1] - a[1] - t * e[1]));
    }
    d
}
fn deep(p: [f32; 2], poly: &[[f32; 2]], m: f32) -> bool {
    inside(p, poly) && dist(p, poly) >= m
}

fn setup(dir: &Path, f: &Face, with_mesh: bool) {
    std::fs::create_dir_all(dir.join("media")).unwrap();
    std::fs::create_dir_all(dir.join(".yunxin/faces")).unwrap();
    let png = dir.join("media/face.png");
    if !png.is_file() {
        let raw = dir.join("media/raw.png");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-ss", "3", "-i"])
            .arg(video_file())
            .args(["-frames:v", "1", "-vf", &format!("crop={}:{}:{}:{}", CROP[2], CROP[3], CROP[0], CROP[1])])
            .arg(&raw)
            .status()
            .unwrap();
        assert!(ok.success(), "ffmpeg 切不出画面");
        let (w, h, mut px) = harness::read_png(&raw).unwrap();
        let inner: Vec<[f32; 2]> = f.pts[mesh::INNER_LIPS].to_vec();
        let spots = spots(f);
        for y in 0..h {
            for x in 0..w {
                let q = [x as f32 + 0.5, y as f32 + 0.5];
                let i = ((y * w + x) * 4) as usize;
                if inside(q, &inner) {
                    px[i..i + 3].copy_from_slice(&TEETH);
                }
                if spots.iter().any(|s| (q[0] - s[0]).hypot(q[1] - s[1]) < 1.6) {
                    for c in &mut px[i..i + 3] {
                        *c = c.saturating_sub(22);
                    }
                }
            }
        }
        harness::write_png(&png, w, h, &px).unwrap();
    }
    let norm: Vec<f32> = f.pts.iter().flat_map(|p| [p[0] / W as f32, p[1] / H as f32]).collect();
    let run = if with_mesh { serde_json::json!({ "start": 0, "frames": vec![f.row.clone(); 10], "mesh": vec![norm; 10] }) } else { serde_json::json!({ "start": 0, "frames": vec![f.row.clone(); 10] }) };
    let file = serde_json::json!({ "spans": [{ "from": 0, "fps": 1.0, "count": 10, "faces": [run], "mesh": with_mesh }] });
    std::fs::write(dir.join(".yunxin/faces/f.json"), file.to_string()).unwrap();
}

fn spots(f: &Face) -> Vec<[f32; 2]> {
    let c = f.pts[mesh::slot(234).unwrap()];
    SPOTS.iter().map(|d| [c[0] + d[0], c[1] + d[1]]).collect()
}

fn project(effects: &serde_json::Value) -> core::Project {
    let json = serde_json::json!({ "version": 1, "stage": { "width": W, "height": H, "background": { "type": "color", "color": "#808080" } }, "tracks": [{ "id": "t1", "kind": "video", "main": true, "clips": [{
        "id": "c", "start": 0, "src_in": 0, "src_out": 3_000_000, "source": { "type": "image", "path": "media/face.png" }, "face_points": ".yunxin/faces/f.json", "visual": { "effects": effects } }] }] });
    core::Project::from_json(&json.to_string()).unwrap_or_else(|e| panic!("{e}"))
}

fn fx(set: &[(&str, f64)]) -> serde_json::Value {
    let mut b = serde_json::Map::new();
    let mut r = serde_json::Map::new();
    for (name, _, spec) in yunxin_core::fields::EFFECTS.iter().filter(|e| e.0 == "beauty" || e.0 == "reshape") {
        for p in spec.iter() {
            let v = if p.0.ends_with("_rgb") || p.0 == "texture" { p.4 } else { 0.0 };
            if *name == "beauty" { b.insert(p.0.into(), v.into()) } else { r.insert(p.0.into(), v.into()) };
        }
    }
    for (k, v) in set {
        if r.contains_key(*k) { r.insert(k.to_string(), (*v).into()) } else { b.insert(k.to_string(), (*v).into()) };
    }
    serde_json::json!([{ "name": "beauty", "params": b }, { "name": "reshape", "params": r }])
}

struct Painter {
    r: ProjectRenderer,
    src: FileSources,
}
impl Painter {
    fn new(gpu: &Gpu, dir: &Path) -> Painter {
        Painter { r: ProjectRenderer::new(gpu, FontLib::new()), src: FileSources::new(dir) }
    }
    fn draw(&mut self, set: &[(&str, f64)]) -> Vec<u8> {
        self.r.render_at(&project(&fx(set)), 0, (W, H), &mut self.src).unwrap();
        self.r.compositor().read_rgba().unwrap()
    }
}

fn px(img: &[u8], x: u32, y: u32) -> [f32; 3] {
    let i = ((y * W + x) * 4) as usize;
    [img[i] as f32, img[i + 1] as f32, img[i + 2] as f32]
}
fn lum(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
fn mean(img: &[u8], keep: &dyn Fn([f32; 2]) -> bool, f: &dyn Fn([f32; 3]) -> f32) -> f32 {
    let (mut s, mut n) = (0.0, 0.0);
    for y in 0..H {
        for x in 0..W {
            if keep([x as f32 + 0.5, y as f32 + 0.5]) {
                s += f(px(img, x, y));
                n += 1.0;
            }
        }
    }
    assert!(n > 20.0, "这块地方太小（{n} 个像素）");
    s / n
}
fn grain(img: &[u8], keep: &dyn Fn([f32; 2]) -> bool) -> f32 {
    let (mut s, mut n) = (0.0, 0.0);
    for y in 1..H - 1 {
        for x in 1..W - 1 {
            if keep([x as f32 + 0.5, y as f32 + 0.5]) {
                let c = lum(px(img, x, y));
                let around = (lum(px(img, x - 1, y)) + lum(px(img, x + 1, y)) + lum(px(img, x, y - 1)) + lum(px(img, x, y + 1))) / 4.0;
                s += (c - around).abs();
                n += 1.0;
            }
        }
    }
    s / n
}
fn outside_diff(a: &[u8], b: &[u8], keep: &dyn Fn([f32; 2]) -> bool) -> u8 {
    let mut worst = 0;
    for y in 0..H {
        for x in 0..W {
            if !keep([x as f32 + 0.5, y as f32 + 0.5]) {
                let i = ((y * W + x) * 4) as usize;
                worst = worst.max((0..3).map(|c| a[i + c].abs_diff(b[i + c])).max().unwrap());
            }
        }
    }
    worst
}
fn moved(before: &[u8], after: &[u8], at: [f32; 2]) -> [i32; 2] {
    let (cx, cy) = (at[0] as i32, at[1] as i32);
    let mut best = (f32::MAX, [0, 0]);
    for dy in -8..=8 {
        for dx in -8..=8 {
            let mut s = 0.0;
            for y in -10..=10 {
                for x in -10..=10 {
                    let a = lum(px(before, (cx + x) as u32, (cy + y) as u32));
                    let b = lum(px(after, (cx + x + dx) as u32, (cy + y + dy) as u32));
                    s += (a - b) * (a - b);
                }
            }
            if s < best.0 {
                best = (s, [dx, dy]);
            }
        }
    }
    best.1
}

#[test]
fn 美颜十九项_该变的地方按方向变_脸外不动() {
    let f = face();
    let dir_tmp = tempfile::tempdir().unwrap();
    let dir = dir_tmp.path().to_path_buf();
    setup(&dir, &f, true);
    let gpu = Gpu::new().unwrap();
    let mut p = Painter::new(&gpu, &dir);
    let base = p.draw(&[]);
    assert!(p.r.warnings().is_empty(), "{:?}", p.r.warnings());

    let poly = |r: std::ops::Range<usize>| f.pts[r].to_vec();
    let (oval, eye_l, eye_r, lips, inner) = (poly(mesh::OVAL), poly(mesh::LEFT_EYE), poly(mesh::RIGHT_EYE), poly(mesh::LIPS), poly(mesh::INNER_LIPS));
    let (brow_l, brow_r) = (poly(mesh::LEFT_BROW), poly(mesh::RIGHT_BROW));
    let skin = |q: [f32; 2]| deep(q, &oval, 6.0) && [&eye_l, &eye_r, &lips, &brow_l, &brow_r].iter().all(|x| dist(q, x) > 6.0 && !inside(q, x));
    let lip_only = |q: [f32; 2]| deep(q, &lips, 1.5) && !inside(q, &inner) && dist(q, &inner) > 1.5;
    let mouth = |q: [f32; 2]| deep(q, &inner, 1.5);
    let eyes = |q: [f32; 2]| deep(q, &eye_l, 1.0) || deep(q, &eye_r, 1.0);
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for q in &f.pts {
        lo = [lo[0].min(q[0]), lo[1].min(q[1])];
        hi = [hi[0].max(q[0]), hi[1].max(q[1])];
    }
    let near = |m: f32| move |q: [f32; 2]| q[0] > lo[0] - m && q[0] < hi[0] + m && q[1] > lo[1] - m && q[1] < hi[1] + m;
    let at = |id: u16| f.pts[mesh::slot(id).unwrap()];
    let fw = (at(454)[0] - at(234)[0]).abs();
    let fh = (at(152)[1] - at(10)[1]).abs();
    let edge = 0.04 * fw + 3.0;
    let eye_c = |e: &[[f32; 2]]| [e.iter().map(|q| q[0]).sum::<f32>() / 6.0, e.iter().map(|q| q[1]).sum::<f32>() / 6.0];
    let under_in = |q: [f32; 2], k: f32| {
        [&eye_l, &eye_r].iter().any(|e| {
            let (c, rx) = (eye_c(e), (e[0][0] - e[3][0]).abs() * 0.58);
            let (ry, cy) = (rx * 0.23 * H as f32 / W as f32, c[1] + rx * 0.4 * H as f32 / W as f32);
            ((q[0] - c[0]) / rx).powi(2) + ((q[1] - cy) / ry).powi(2) < k
        })
    };
    let under = |q: [f32; 2]| under_in(q, 0.5);
    let cheek_in = |q: [f32; 2], k: f32| {
        [mesh::LEFT_CHEEK, mesh::RIGHT_CHEEK].into_iter().any(|r| {
            let c = eye_c(&[f.pts[r.start], f.pts[r.start + 1], f.pts[r.start + 2], f.pts[r.start], f.pts[r.start + 1], f.pts[r.start + 2]]);
            ((q[0] - c[0]) / (fw * 0.14)).powi(2) + ((q[1] - c[1]) / (fw * 0.065 * H as f32 / W as f32)).powi(2) < k
        })
    };
    let cheek = |q: [f32; 2]| cheek_in(q, 0.5);
    let spot_c = spots(&f);
    let spot = |q: [f32; 2]| spot_c.iter().any(|s| (q[0] - s[0]).hypot(q[1] - s[1]) < 1.2);
    for s in &spot_c {
        assert!(skin(*s), "斑点要点在皮肤上：{s:?}");
    }
    let lid = |q: [f32; 2]| {
        let s = |e: std::ops::Range<usize>, b: std::ops::Range<usize>| -> Vec<[f32; 2]> { f.pts[e.start..e.start + 4].iter().chain(f.pts[b.start..b.start + 5].iter().rev()).copied().collect() };
        (deep(q, &s(mesh::LEFT_EYE, mesh::LEFT_BROW), 2.0) || deep(q, &s(mesh::RIGHT_EYE, mesh::RIGHT_BROW), 2.0)) && !eyes(q) && dist(q, &eye_l) > 3.0 && dist(q, &eye_r) > 3.0
    };

    fn rb(c: [f32; 3]) -> f32 {
        c[0] - c[2]
    }
    fn br(c: [f32; 3]) -> f32 {
        c[2] - c[0]
    }
    fn rg(c: [f32; 3]) -> f32 {
        c[0] - c[1]
    }
    fn flat(c: [f32; 3]) -> f32 {
        c[0].min(c[1]).min(c[2]) - c[0].max(c[1]).max(c[2])
    }
    fn not_yellow(c: [f32; 3]) -> f32 {
        c[2] - (c[0] + c[1]) / 2.0
    }
    fn dark(c: [f32; 3]) -> f32 {
        -lum(c)
    }
    let rest = |q: [f32; 2]| skin(q) && !under_in(q, 3.0) && !cheek_in(q, 3.0) && !lid(q) && spot_c.iter().all(|s| (q[0] - s[0]).hypot(q[1] - s[1]) > 10.0);
    type Part<'a> = (&'a str, &'a dyn Fn([f32; 2]) -> bool);
    let parts: [Part; 7] = [("眼睛", &eyes), ("嘴里", &mouth), ("嘴唇", &lip_only), ("眼皮", &lid), ("眼下", &under), ("脸颊", &cheek), ("别处皮肤", &rest)];
    const SKIN: &[&str] = &["眼皮", "眼下", "脸颊", "别处皮肤"];
    let allowed = |name: &str| -> &[&str] {
        match name.split('（').next().unwrap_or(name).split(' ').next().unwrap_or(name) {
            "黑眼圈" => &["眼下"],
            "亮眼" => &["眼睛"],
            "白牙" => &["嘴里"],
            "唇色" | "唇妆颜色" => &["嘴唇"],
            "腮红" | "腮红颜色" => &["脸颊"],
            "眼影" | "眼影颜色" => &["眼皮"],
            _ => SKIN,
        }
    };
    let spill = |a: &[u8], b: &[u8], name: &str| -> Vec<String> {
        parts
            .iter()
            .filter(|(part, _)| !allowed(name).contains(part))
            .filter_map(|(part, region)| {
                let (mut s, mut n) = (0.0f32, 0.0f32);
                for y in 0..H {
                    for x in 0..W {
                        if region([x as f32 + 0.5, y as f32 + 0.5]) {
                            let (ca, cb) = (px(a, x, y), px(b, x, y));
                            s += (0..3).map(|c| (ca[c] - cb[c]).abs()).fold(0.0, f32::max);
                            n += 1.0;
                        }
                    }
                }
                let d = s / n.max(1.0);
                (d > SPILL).then(|| format!("{part} 平均变了 {d:.2} 级"))
            })
            .collect()
    };
    let mut report = Vec::new();
    type Metric<'a> = (&'a str, Vec<(&'a str, f64)>, Vec<(&'a str, f64)>, &'a dyn Fn([f32; 2]) -> bool, fn([f32; 3]) -> f32, f32);
    let blue = 0x2050ff as f64;
    let colour: Vec<Metric> = vec![
        ("提亮", vec![("whiten", 1.0)], vec![], &skin, lum, 4.0),
        ("淡化瑕疵（斑变浅）", vec![("blemish", 1.0)], vec![], &spot, lum, 2.0),
        ("匀肤（色度变小）", vec![("even", 1.0)], vec![], &skin, flat, 1.0),
        ("冷暖 +1（更暖）", vec![("warm", 1.0)], vec![], &skin, rb, 8.0),
        ("冷暖 -1（更冷）", vec![("warm", -1.0)], vec![], &skin, br, 8.0),
        ("红润", vec![("rosy", 1.0)], vec![], &skin, rg, 4.0),
        ("黑眼圈（眼下变亮）", vec![("dark_circles", 1.0)], vec![], &under, lum, 1.0),
        ("亮眼", vec![("eye_bright", 1.0)], vec![], &eyes, lum, 0.5),
        ("白牙（更亮）", vec![("teeth", 1.0)], vec![], &mouth, lum, 4.0),
        ("白牙（不黄）", vec![("teeth", 1.0)], vec![], &mouth, not_yellow, 4.0),
        ("唇色", vec![("lip", 1.0), ("lip_rgb", blue)], vec![("lip_rgb", blue)], &lip_only, br, 10.0),
        ("唇妆颜色", vec![("lip", 1.0), ("lip_rgb", blue)], vec![("lip", 1.0)], &lip_only, br, 10.0),
        ("腮红", vec![("blush", 1.0)], vec![], &cheek, rg, 1.0),
        ("腮红颜色", vec![("blush", 1.0), ("blush_rgb", blue)], vec![("blush", 1.0)], &cheek, br, 1.0),
        ("眼影（眼皮变暗）", vec![("shadow", 1.0)], vec![], &lid, dark, 2.0),
        ("眼影颜色", vec![("shadow", 1.0), ("shadow_rgb", blue)], vec![("shadow", 1.0)], &lid, br, 1.0),
    ];
    for (name, on, off, region, metric, least) in &colour {
        let (a, b) = (if off.is_empty() { base.clone() } else { p.draw(off) }, p.draw(on));
        let d = mean(&b, *region, metric) - mean(&a, *region, metric);
        report.push(format!("{name}：{d:+.2}"));
        assert!(d >= *least, "{name}：该变的那块只变了 {d:.2}（至少 {least}）");
        let o = outside_diff(&a, &b, &near(edge));
        assert!(o <= 2, "{name}：脸外面有像素变了 {o} 级");
        let bled = spill(&a, &b, name);
        assert!(bled.is_empty(), "{name}：漫到了脸上别处：{}", bled.join("、"));
    }
    let smooth0 = p.draw(&[("smooth", 1.0), ("texture", 0.0)]);
    let smooth1 = p.draw(&[("smooth", 1.0), ("texture", 1.0)]);
    let (g0, gs, gt) = (grain(&base, &skin), grain(&smooth0, &skin), grain(&smooth1, &skin));
    report.push(format!("磨皮：皮肤细节 {g0:.2} → {gs:.2}，保留纹理拉满 {gt:.2}"));
    assert!(gs < g0 * 0.8, "磨皮：皮肤细节 {g0:.2} → {gs:.2}，没磨掉多少");
    assert!(gt > gs * 1.05, "保留纹理：{gs:.2} → {gt:.2}");
    assert!(outside_diff(&base, &smooth0, &near(edge)) <= 2 && outside_diff(&smooth0, &smooth1, &near(edge)) <= 2, "磨皮动到了脸外面");
    for (name, img) in [("磨皮", &smooth0), ("保留纹理", &smooth1)] {
        let bled = spill(&base, img, name);
        assert!(bled.is_empty(), "{name}：漫到了脸上别处：{}", bled.join("、"));
    }
    let detail = p.draw(&[("detail", 1.0)]);
    let gd = grain(&detail, &skin);
    report.push(format!("肤质细节：{g0:.2} → {gd:.2}"));
    let bled = spill(&base, &detail, "肤质细节");
    assert!(bled.is_empty(), "肤质细节：漫到了脸上别处：{}", bled.join("、"));
    assert!(gd > g0 * 1.1, "肤质细节：{g0:.2} → {gd:.2}");
    let high = p.draw(&[("highlights", 1.0)]);
    let bright = |q: [f32; 2]| skin(q) && lum(px(&base, q[0] as u32, q[1] as u32)) > 200.0;
    let dh = mean(&high, &bright, &lum) - mean(&base, &bright, &lum);
    report.push(format!("压高光：最亮的皮肤 {dh:+.2}"));
    assert!(dh < -2.0, "压高光：最亮的皮肤只变了 {dh:.2}");
    assert!(outside_diff(&base, &high, &near(edge)) <= 2);
    let bled = spill(&base, &high, "压高光");
    assert!(bled.is_empty(), "压高光：漫到了脸上别处：{}", bled.join("、"));

    let far = near(0.5 * fw.max(fh));
    let cheek_l = at(132);
    let jaw_l = at(172);
    type Shape<'a> = (&'a str, Vec<(&'a str, f64)>, [f32; 2], &'a dyn Fn([i32; 2]) -> bool);
    let shape: Vec<Shape> = vec![
        ("瘦脸（左脸颊往里）", vec![("slim", 1.0)], [cheek_l[0], cheek_l[1]], &|d| d[0] > 0),
        ("下颌（左下颌往里）", vec![("jaw", 1.0)], [jaw_l[0] + 4.0, jaw_l[1]], &|d| d[0] > 0),
        ("下巴 +1（往下长）", vec![("chin", 1.0)], at(152), &|d| d[1] > 0),
        ("下巴 -1（往上缩）", vec![("chin", -1.0)], at(152), &|d| d[1] < 0),
        ("大眼（左外眼角往外）", vec![("eyes", 1.0)], at(33), &|d| d[0] < 0),
        ("瘦鼻（左鼻翼往里）", vec![("nose", 1.0)], [at(1)[0] - 0.09 * fw, at(1)[1] - 4.0], &|d| d[0] > 0),
    ];
    for (name, on, spot, ok) in &shape {
        let b = p.draw(on);
        let d = moved(&base, &b, *spot);
        report.push(format!("{name}：挪了 {d:?}"));
        assert!(ok(d), "{name}：那一块挪成了 {d:?}");
        let o = outside_diff(&base, &b, &far);
        assert!(o <= 2, "{name}：远处有像素变了 {o} 级");
    }
    println!("{}", report.join("\n"));
}

#[test]
fn 大眼放大了_亮眼的范围跟着变大() {
    let f = face();
    let dir_tmp = tempfile::tempdir().unwrap();
    let dir = dir_tmp.path().to_path_buf();
    setup(&dir, &f, true);
    let gpu = Gpu::new().unwrap();
    let mut p = Painter::new(&gpu, &dir);
    let eye = f.pts[mesh::LEFT_EYE].to_vec();
    let (x0, x1) = (eye.iter().map(|q| q[0]).fold(f32::MAX, f32::min), eye.iter().map(|q| q[0]).fold(f32::MIN, f32::max));
    let cy = eye.iter().map(|q| q[1]).sum::<f32>() / 6.0;
    let span = |a: &[u8], b: &[u8]| -> f32 {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for y in (cy - 12.0) as u32..(cy + 12.0) as u32 {
            for x in (x0 - 25.0) as u32..(x1 + 25.0) as u32 {
                let i = ((y * W + x) * 4) as usize;
                if (0..3).any(|c| a[i + c].abs_diff(b[i + c]) > 2) {
                    lo = lo.min(x as f32);
                    hi = hi.max(x as f32 + 1.0);
                }
            }
        }
        hi - lo
    };
    let plain = span(&p.draw(&[]), &p.draw(&[("eye_bright", 1.0)]));
    let big = span(&p.draw(&[("eyes", 1.0)]), &p.draw(&[("eyes", 1.0), ("eye_bright", 1.0)]));
    println!("亮眼改到的宽：原来 {plain:.0} 像素，大眼拉满后 {big:.0} 像素（眼睛 {:.0}）", x1 - x0);
    assert!(plain > 0.0 && plain <= (x1 - x0) + 4.0, "亮眼跑出了眼睛：{plain}");
    assert!(big > plain * 1.08, "大眼放大了眼睛，亮眼的范围没跟着变大：{plain} → {big}");
}

#[test]
fn 对比开关不画美颜_旧的五点文件照老样子() {
    let f = face();
    let gpu = Gpu::new().unwrap();
    let dir_tmp = tempfile::tempdir().unwrap();
    let dir = dir_tmp.path().to_path_buf();
    setup(&dir, &f, true);
    let mut p = Painter::new(&gpu, &dir);
    let plain = p.draw(&[]);
    let colour = [("smooth", 1.0), ("lip", 1.0), ("rosy", 1.0), ("eye_bright", 1.0)];
    assert!(p.draw(&colour) != plain, "美颜没画");
    p.r.set_compare(Some(Compare::All));
    assert!(p.draw(&colour) == plain, "对比时还画了美颜");
    assert!(p.draw(&[("slim", 1.0)]) != plain, "对比只关美颜，美型照常（跟原来的约定一样）");
    p.r.set_compare(None);

    let old_tmp = tempfile::tempdir().unwrap();
    let old = old_tmp.path().to_path_buf();
    setup(&old, &f, false);
    let mut q = Painter::new(&gpu, &old);
    let plain = q.draw(&[]);
    assert!(q.draw(&[("lip", 1.0), ("rosy", 1.0), ("jaw", 1.0), ("teeth", 1.0)]) == plain, "旧文件画出了 478 点才有的");
    assert!(q.draw(&[("slim", 1.0)]) != plain, "旧文件的瘦脸不画了");
    assert!(q.draw(&[("smooth", 1.0)]) != plain, "旧文件的磨皮不画了");
    assert!(q.r.warnings().is_empty());
}

#[test]
fn 视频帧也一样() {
    let f = face();
    let dir_tmp = tempfile::tempdir().unwrap();
    let dir = dir_tmp.path().to_path_buf();
    std::fs::create_dir_all(dir.join(".yunxin/faces")).unwrap();
    let full: Vec<f32> = f.pts.iter().flat_map(|q| [(q[0] + CROP[0]) / 1080.0, (q[1] + CROP[1]) / 1920.0]).collect();
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(here().join("tests/fixtures/口播脸.json")).unwrap()).unwrap();
    let file = serde_json::json!({ "spans": [{ "from": 0, "fps": 1.0, "count": 10, "mesh": true, "faces": [{ "start": 0, "frames": vec![v["row"].clone(); 10], "mesh": vec![full; 10] }] }] });
    std::fs::write(dir.join(".yunxin/faces/f.json"), file.to_string()).unwrap();
    let video = video_file().canonicalize().unwrap();
    let pj = |effects: serde_json::Value| {
        let json = serde_json::json!({ "version": 1, "stage": { "width": 1080, "height": 1920 }, "tracks": [{ "id": "t1", "kind": "video", "main": true, "clips": [{
            "id": "c", "start": 0, "src_in": 3_000_000, "src_out": 4_000_000, "source": { "type": "video", "path": video.to_string_lossy() }, "face_points": ".yunxin/faces/f.json", "visual": { "effects": effects } }] }] });
        core::Project::from_json(&json.to_string()).unwrap()
    };
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(&dir);
    let mut draw = |e: serde_json::Value| {
        r.render_at(&pj(e), 0, (1080, 1920), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let a = draw(fx(&[]));
    let b = draw(fx(&[("lip", 1.0), ("lip_rgb", 0x2050ff as f64)]));
    let lips: Vec<[f32; 2]> = f.pts[mesh::LIPS].iter().map(|q| [q[0] + CROP[0], q[1] + CROP[1]]).collect();
    let (mut d, mut n, mut worst) = (0.0, 0.0, 0u8);
    for y in 0..1920u32 {
        for x in 0..1080u32 {
            let i = ((y * 1080 + x) * 4) as usize;
            let q = [x as f32 + 0.5, y as f32 + 0.5];
            if deep(q, &lips, 1.0) {
                d += (b[i + 2] as f32 - b[i] as f32) - (a[i + 2] as f32 - a[i] as f32);
                n += 1.0;
            } else if !(q[0] > 380.0 && q[0] < 700.0 && q[1] > 250.0 && q[1] < 600.0) {
                worst = worst.max((0..3).map(|c| a[i + c].abs_diff(b[i + c])).max().unwrap());
            }
        }
    }
    assert!(n > 20.0 && d / n > 10.0, "视频帧上嘴唇没变蓝：{}", d / n.max(1.0));
    assert!(worst <= 2, "视频帧上脸外面变了 {worst} 级");
    assert_eq!(MESH.len(), 95);
}

#[test]
fn 旧草稿_五点瘦脸大眼_跟改之前一模一样() {
    let f = face();
    let dir_tmp = tempfile::tempdir().unwrap();
    let dir = dir_tmp.path().to_path_buf();
    setup(&dir, &f, false);
    let gpu = Gpu::new().unwrap();
    let effects = serde_json::json!([{ "name": "beauty", "params": {} }, { "name": "reshape", "params": {} }]);
    let p = project(&effects);
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(&dir);
    r.render_at(&p, 0, (W, H), &mut src).unwrap();
    let now = r.compositor().read_rgba().unwrap();
    assert!(r.warnings().is_empty());
    let l = &core::layers_at(&p, 0)[0];
    let (w, h, px) = harness::read_png(&dir.join("media/face.png")).unwrap();
    let img = Image::from_rgba8(&gpu, w, h, &px, false);
    let pts = yunxin_core::faces::FacePoints::parse(&std::fs::read_to_string(dir.join(".yunxin/faces/f.json")).unwrap()).unwrap();
    let ws = reshape::warps(&pts.at(l.source_time), [w as f32, h as f32], reshape::Reshape::of(&l.visual.effects).unwrap());
    assert_eq!(ws.len(), 4, "两只眼、两边脸颊");
    let warped = reshape::Reshaper::new(&gpu).warp(&gpu, "c", &img, &ws);
    let mut c = Compositor::new(&gpu);
    let mut frame = Frame::new(W, H).with(core_adapter::layer(l, Source::Image(&warped), [W as f32, H as f32], None));
    frame.background = Background::Color([0.5, 0.5, 0.5, 1.0]);
    c.render(&frame).unwrap();
    let before = c.read_rgba().unwrap();
    let worst = now.iter().zip(&before).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert_eq!(worst, 0, "旧草稿画得跟以前不一样了（差 {worst} 级）");
    assert!(now != p_plain(&gpu, &dir), "瘦脸、大眼、磨皮真画了");
}

fn p_plain(gpu: &Gpu, dir: &Path) -> Vec<u8> {
    let mut r = ProjectRenderer::new(gpu, FontLib::new());
    r.render_at(&project(&serde_json::json!([])), 0, (W, H), &mut FileSources::new(dir)).unwrap();
    r.compositor().read_rgba().unwrap()
}
