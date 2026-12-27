use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use yunxin_core as core;
use yunxin_core::faces::FacePoints;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const ITEMS: [(&str, &str, &str, f64, f64); 19] = [
    ("beauty", "smooth", "磨皮", 0.4, 1.0),
    ("beauty", "blemish", "淡化瑕疵", 0.15, 1.0),
    ("beauty", "even", "匀肤", 0.2, 1.0),
    ("beauty", "highlights", "压低面部高光", 0.15, 1.0),
    ("beauty", "whiten", "提亮", 0.2, 1.0),
    ("beauty", "warm", "肤色冷暖", 0.1, 1.0),
    ("beauty", "rosy", "红润", 0.1, 1.0),
    ("beauty", "detail", "肤质细节", 0.12, 1.0),
    ("beauty", "dark_circles", "淡化黑眼圈", 0.25, 1.0),
    ("beauty", "eye_bright", "亮眼", 0.15, 1.0),
    ("beauty", "teeth", "美白牙齿", 0.2, 1.0),
    ("reshape", "slim", "瘦脸", 0.4, 1.0),
    ("reshape", "jaw", "下颌收窄", 0.3, 1.0),
    ("reshape", "chin", "下巴长度", 0.3, 1.0),
    ("reshape", "eyes", "大眼", 0.3, 1.0),
    ("reshape", "nose", "瘦鼻", 0.3, 1.0),
    ("beauty", "lip", "唇色", 0.45, 1.0),
    ("beauty", "blush", "腮红", 0.3, 1.0),
    ("beauty", "shadow", "眼影", 0.25, 1.0),
];

fn effects(set: &[(&str, f64)]) -> serde_json::Value {
    let mut out = Vec::new();
    for name in ["beauty", "reshape"] {
        let spec = yunxin_core::fields::EFFECTS.iter().find(|e| e.0 == name).unwrap().2;
        let mut p: serde_json::Map<String, serde_json::Value> = spec.iter().map(|x| (x.0.to_string(), (if x.0.ends_with("_rgb") || x.0 == "texture" { x.4 } else { 0.0 }).into())).collect();
        for (k, v) in set {
            if p.contains_key(*k) {
                p.insert(k.to_string(), (*v).into());
            }
        }
        out.push(serde_json::json!({ "name": name, "params": p }));
    }
    serde_json::Value::Array(out)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (video, faces, out, from) = (PathBuf::from(&a[0]).canonicalize().unwrap(), PathBuf::from(&a[1]), PathBuf::from(&a[2]), (a[3].parse::<f64>().unwrap() * 1e6) as i64);
    let draft = out.join("草稿");
    std::fs::create_dir_all(draft.join(".yunxin/faces")).unwrap();
    std::fs::copy(&faces, draft.join(".yunxin/faces/f.json")).unwrap();
    let (w, h) = harness::video_size(&video).unwrap();
    let pts = FacePoints::parse(&std::fs::read_to_string(&faces).unwrap()).unwrap();
    let span = pts.spans.iter().find(|s| from >= s.from && from < s.end()).expect("这一刻没算过人脸");
    let fps = span.fps;
    let m = &pts.at(from)[0].mesh;
    let (x0, x1) = (m.iter().map(|p| p[0]).fold(1.0, f32::min) * w as f32, m.iter().map(|p| p[0]).fold(0.0, f32::max) * w as f32);
    let (y0, y1) = (m.iter().map(|p| p[1]).fold(1.0, f32::min) * h as f32, m.iter().map(|p| p[1]).fold(0.0, f32::max) * h as f32);
    let side = ((x1 - x0).max(y1 - y0) * 1.7).round() as u32;
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (left, top) = ((cx - side as f32 / 2.0).max(0.0) as u32, (cy - side as f32 / 2.0).max(0.0) as u32);
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(&draft);
    let mut shot = |fx: serde_json::Value, t: i64, name: &str| {
        let json = serde_json::json!({ "version": 1, "stage": { "width": w, "height": h }, "tracks": [{ "id": "t1", "kind": "video", "main": true, "clips": [{
            "id": "c", "start": 0, "src_in": from, "src_out": from + 2_000_000, "source": { "type": "video", "path": video.to_string_lossy() }, "face_points": ".yunxin/faces/f.json", "visual": { "effects": fx } }] }] });
        let p = core::Project::from_json(&json.to_string()).unwrap();
        r.render_at(&p, t, (w, h), &mut src).unwrap();
        let px = r.compositor().read_rgba().unwrap();
        let s2 = side * 2;
        let mut crop = vec![0u8; (s2 * s2 * 4) as usize];
        for y in 0..s2 {
            for x in 0..s2 {
                let (sx, sy) = ((left + x / 2).min(w - 1), (top + y / 2).min(h - 1));
                let (i, o) = (((sy * w + sx) * 4) as usize, ((y * s2 + x) * 4) as usize);
                crop[o..o + 4].copy_from_slice(&px[i..i + 4]);
            }
        }
        harness::write_png(&out.join(format!("{name}.png")), s2, s2, &crop).unwrap();
        assert!(r.warnings().is_empty(), "{:?}", r.warnings());
    };
    let mut cells = Vec::new();
    for (_, key, label, def, max) in ITEMS {
        for (state, v) in [("不开", 0.0), ("默认", def), ("拉满", max)] {
            shot(effects(&[(key, v)]), 0, &format!("{key}-{state}"));
        }
        cells.push(serde_json::json!({ "key": key, "label": label, "default": def, "max": max }));
    }
    let all: Vec<(&str, f64)> = ITEMS.iter().map(|x| (x.1, x.4)).collect();
    let frame = (1e6 / fps).round() as i64;
    for k in 0..10 {
        shot(effects(&all), k * frame, &format!("连续-{k}"));
    }
    std::fs::write(out.join("cells.json"), serde_json::json!({ "items": cells, "crop": [left, top, side], "fps": fps }).to_string()).unwrap();
    struct Mem {
        video: Arc<Image>,
        nv: Vec<u8>,
        faces: String,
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
            Some(self.faces.clone())
        }
    }
    let nv = harness::video_frame_nv12_at(&video, from as f64 / 1e6, w, h).unwrap();
    let mut mem = Mem { video: Arc::new(Image::from_nv12(&gpu, w, h, &nv, YuvMatrix::Bt709, false).unwrap()), nv, faces: std::fs::read_to_string(&faces).unwrap() };
    for (name, fx) in [("19 项全开", effects(&all)), ("都不开", serde_json::json!([]))] {
        let json = serde_json::json!({ "version": 1, "stage": { "width": w, "height": h }, "tracks": [{ "id": "t1", "kind": "video", "main": true, "clips": [{
            "id": "c", "start": 0, "src_in": from, "src_out": from + 2_000_000, "source": { "type": "video", "path": "v.mp4" }, "face_points": "f.json", "visual": { "effects": fx } }] }] });
        let p = core::Project::from_json(&json.to_string()).unwrap();
        let mut r = ProjectRenderer::new(&gpu, FontLib::new());
        r.render_at(&p, 0, (w, h), &mut mem).unwrap();
        r.compositor().read_rgba().unwrap();
        let t = Instant::now();
        for k in 0..60 {
            r.render_at(&p, k * frame % 1_000_000, (w, h), &mut mem).unwrap();
            r.compositor().read_rgba().unwrap();
        }
        println!("{name}：{w}×{h} 每秒 {:.0} 帧（含读回）", 60.0 / t.elapsed().as_secs_f64());
    }
    let _ = std::fs::remove_dir_all(&draft);
    println!("{}", Path::new(&out).display());
}
