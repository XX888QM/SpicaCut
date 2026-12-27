#[path = "common/models.rs"]
mod test_models;
mod common;

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::{Edge, Op, Reporter};
use yunxin_engine::{Config, Session};
use yunxin_vision::face::mesh::MeshDetector;
use yunxin_vision::face::points::{Marked, PointDetector};
use yunxin_vision::face::FaceBox;

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-reshape-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

struct Fake(usize);
impl PointDetector for Fake {
    fn marks(&mut self, _: &[u8], _: usize, _: usize) -> yunxin_core::Result<Vec<Marked>> {
        self.0 += 1;
        let p = |x: f64, y: f64| [x, y];
        Ok(vec![Marked { b: FaceBox { x: 0.3, y: 0.25, w: 0.4, h: 0.45, conf: 0.9 }, p: [p(0.42, 0.4), p(0.58, 0.4), p(0.5, 0.48), p(0.44, 0.56), p(0.56, 0.56)], mesh: None }])
    }
}

struct FakeMesh(usize);
impl MeshDetector for FakeMesh {
    fn mesh(&mut self, _: &[u8], _: usize, _: usize, f: &Marked) -> yunxin_core::Result<Option<Vec<[f64; 2]>>> {
        self.0 += 1;
        Ok(Some((0..95).map(|i| [f.b.x + f.b.w * (0.1 + 0.08 * (i % 10) as f64), f.b.y + f.b.h * (0.1 + 0.08 * (i / 10) as f64)]).collect()))
    }
}

fn with_video(name: &str, secs: u32) -> (Session, PathBuf, yunxin_core::Id) {
    let dir = fresh(name);
    let mut s = Session::create(&dir, name, Config { speech_dir: None, ..Config::from_env() }).unwrap();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size=320x240:rate=30:duration={secs}"), "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "20"])
        .arg(dir.join("assets/test.mp4"))
        .status()
        .unwrap()
        .success();
    assert!(ok);
    s.place_videos(&["assets/test.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    (s, dir, id)
}

#[test]
fn 只算没算过的_关掉不丢_一步撤销() {
    let (mut s, dir, id) = with_video("reuse", 4);
    let r = Reporter::silent();
    s.apply(&[Op::Trim { clip: id.clone(), edge: Edge::End, to: 2_000_000, ripple: false }], "裁").unwrap();
    let clip = |s: &Session| yunxin_core::query::find_clip(s.project(), &id).unwrap().1.clone();
    let mut det = Fake(0);
    let got = s.reshape_with(&[clip(&s)], &mut det, None, true, &r).unwrap();
    assert!(got.data["noFace"].as_array().unwrap().is_empty(), "{}", got.lines.join("\n"));
    let c = clip(&s);
    let file = c.face_points.clone().expect("片段记下关键点文件");
    assert!(file.starts_with(".yunxin/faces/") && dir.join(&file).is_file());
    let fx = c.visual.effects.iter().find(|e| e.name == "reshape").expect("开上美型");
    assert_eq!((fx.params["slim"], fx.params["eyes"]), (0.4, 0.3), "默认强度照 fields.json");
    let first = det.0;
    assert!((60..=63).contains(&first), "2 秒多一帧，找了 {first} 帧");
    s.undo().unwrap();
    assert!(clip(&s).face_points.is_none() && clip(&s).visual.effects.is_empty());
    s.redo().unwrap();
    s.apply(&[Op::Trim { clip: id.clone(), edge: Edge::End, to: 1_000_000, ripple: false }], "裁").unwrap();
    let again = s.reshape_with(&[clip(&s)], &mut det, None, true, &r).unwrap();
    assert_eq!((det.0, again.data["computed"].as_f64()), (first, Some(0.0)), "{}", again.lines.join("\n"));
    s.apply(&[Op::Trim { clip: id.clone(), edge: Edge::End, to: 3_000_000, ripple: false }], "拉长").unwrap();
    let more = s.reshape_with(&[clip(&s)], &mut det, None, true, &r).unwrap();
    let added = det.0 - first;
    assert!((28..=34).contains(&added), "只补 1 秒左右，补了 {added} 帧：{}", more.lines.join("\n"));
    let c = clip(&s);
    assert_ne!(c.face_points.as_deref(), Some(file.as_str()), "补出来的是新文件");
    assert!(dir.join(&file).is_file(), "旧文件留着（撤销回去还画得出来）");
    let pts = yunxin_core::faces::FacePoints::parse(&std::fs::read_to_string(dir.join(c.face_points.as_ref().unwrap())).unwrap()).unwrap();
    assert!(pts.missing(0, 3_000_000, 34_000).is_empty());
    assert_eq!(pts.at(2_500_000).len(), 1);
    s.apply(&[Op::Set { clip: id.clone(), path: "/visual/effects/0/params/slim".into(), value: json!(1.0) }], "瘦脸").unwrap();
    assert_eq!(clip(&s).face_points, c.face_points);
    s.run("yunxin.pic-reshape", &json!({ "clips": [id.0], "off": true }), &r).unwrap();
    assert!(clip(&s).visual.effects.is_empty() && clip(&s).face_points.is_some());
    let back = s.reshape_with(&[clip(&s)], &mut det, None, true, &r).unwrap();
    assert_eq!(back.data["computed"].as_f64(), Some(0.0));
    let src = clip(&s).source.clone();
    s.apply(&[Op::ReplaceSource { clip: id.clone(), source: src }], "换").unwrap();
    assert!(clip(&s).face_points.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 没装人脸模型_标准说法() {
    let (mut s, dir, id) = with_video("nomodel", 1);
    s.config.face_model = Some(dir.join("没有这个.onnx"));
    s.config.face_mesh_model = None;
    let e = s.run("yunxin.pic-reshape", &json!({}), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("还没装人脸检测模型") && e.message.contains("下载"), "{}", e.message);
    let listed = yunxin_engine::tools::actions();
    assert!(listed.as_array().unwrap().iter().any(|a| a["id"] == "yunxin.pic-reshape"));
    assert!(listed.as_array().unwrap().iter().any(|a| a["id"] == "yunxin.pic-face"));
    let e = s.run("yunxin.pic-face", &json!({}), &Reporter::silent()).unwrap_err();
    assert_eq!(e.message, yunxin_engine::reshape::NO_MESH);
    s.apply(&[Op::Set { clip: id.clone(), path: "/visual/effects".into(), value: json!([{ "name": "beauty", "params": { "lip": 0.5 } }]) }], "唇色").unwrap();
    let e = s.run("yunxin.pic-reshape", &json!({}), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("478 点") && e.message.contains("先到模型管理里下载"), "{}", e.message);
    s.apply(&[Op::Set { clip: id.clone(), path: "/visual/effects".into(), value: json!([{ "name": "beauty", "params": { "smooth": 0.5 } }]) }], "只磨皮").unwrap();
    let e = s.run("yunxin.pic-reshape", &json!({}), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("还没装人脸检测模型"), "只开了磨皮：不要 478 点，照旧要 YuNet：{}", e.message);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 有478点模型_五点的那几截重算_识别人脸不动效果() {
    let (mut s, dir, id) = with_video("mesh", 2);
    let r = Reporter::silent();
    let clip = |s: &Session| yunxin_core::query::find_clip(s.project(), &id).unwrap().1.clone();
    let mut det = Fake(0);
    let five = s.reshape_with(&[clip(&s)], &mut det, None, true, &r).unwrap();
    assert_eq!(five.data["mesh"], json!(false));
    let old = clip(&s).face_points.unwrap();
    s.apply(&[Op::Set { clip: id.clone(), path: "/visual/effects".into(), value: json!([{ "name": "beauty", "params": { "lip": 0.5 } }, { "name": "reshape", "params": { "slim": 0.2, "eyes": 0.1 } }]) }], "调").unwrap();
    let before = clip(&s).visual.effects;
    let (frames_before, mut mesh) = (det.0, FakeMesh(0));
    let got = s.reshape_with(&[clip(&s)], &mut det, Some(&mut mesh), false, &r).unwrap();
    assert_eq!(got.data["mesh"], json!(true));
    assert!(det.0 - frames_before >= 60 && mesh.0 >= 60, "5 个点的那几截要重算：找了 {} 帧、478 点 {} 次", det.0 - frames_before, mesh.0);
    let c = clip(&s);
    assert_eq!(c.visual.effects, before, "识别人脸不动效果");
    let file = c.face_points.clone().unwrap();
    assert_ne!(file, old);
    assert!(dir.join(&old).is_file(), "旧文件留着");
    let pts = yunxin_core::faces::FacePoints::parse(&std::fs::read_to_string(dir.join(&file)).unwrap()).unwrap();
    assert!(pts.meshed(1_000_000) && pts.at(1_000_000)[0].mesh.len() == 95);
    let again = s.reshape_with(&[clip(&s)], &mut det, Some(&mut mesh), false, &r).unwrap();
    assert_eq!(again.data["computed"].as_f64(), Some(0.0));
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(clip(&s).face_points.as_deref(), Some(old.as_str()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 美型默认强度跟_render_画的一样() {
    let d = yunxin_render::reshape::Reshape::default();
    let find = |k: &str| yunxin_core::fields::EFFECTS.iter().find(|e| e.0 == "reshape").and_then(|e| e.2.iter().find(|p| p.0 == k)).map(|p| p.4 as f32).unwrap();
    assert_eq!([find("slim"), find("eyes")], [d.slim, d.eyes]);
}

const MESH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../vision/tools/tflite2onnx/face_mesh_478.onnx");

fn frame(file: &Path, t: f64) -> Vec<u8> {
    Command::new("ffmpeg").args(["-v", "error", "-ss", &t.to_string(), "-i"]).arg(file).args(["-frames:v", "1", "-vf", "scale=540:960", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout
}

#[test]
fn 真人脸_美型导出_脸变了远处没变() {
    let config = Config { face_model: Some(test_models::face()), face_mesh_model: Some(std::env::var_os("YUNXIN_FACE_MESH_MODEL").or_else(|| std::env::var_os("YX_MESH_MODEL")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(MESH))), ..Config::from_env() };
    let file = common::sample();
    if !config.face_model.as_ref().is_some_and(|p| p.is_file()) || !config.face_mesh_model.as_ref().is_some_and(|p| p.is_file()) || config.speech_dir.is_none() {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "跳过：没有人脸模型、478 点模型或 ONNX Runtime");
        return;
    }
    let dir = fresh("real");
    let mut s = Session::create(&dir, "美型", config).unwrap();
    let rels = s.import(&[file], false).unwrap();
    s.place_videos(&rels).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    s.apply(&[Op::Trim { clip: id.clone(), edge: Edge::End, to: 3_000_000, ripple: false }], "裁").unwrap();
    let r = Reporter::silent();
    let got = s.run("yunxin.pic-reshape", &json!({ "clips": [id.0] }), &r).unwrap();
    eprintln!("{}", got.lines.join("\n"));
    assert!(got.data["noFace"].as_array().unwrap().is_empty());
    let c = yunxin_core::query::find_clip(s.project(), &id).unwrap().1.clone();
    let pts = yunxin_core::faces::FacePoints::parse(&std::fs::read_to_string(dir.join(c.face_points.unwrap())).unwrap()).unwrap();
    let f = pts.at(1_000_000);
    assert_eq!(f.len(), 1, "样片里一张脸");
    assert!(f[0].weight > 0.9 && (0.3..0.65).contains(&f[0].eyes[0][0]) && f[0].eyes[0][1] < 0.3, "{:?}", f[0]);
    assert_eq!((got.data["mesh"].clone(), f[0].mesh.len()), (json!(true), 95));
    let center = |r: std::ops::Range<usize>| { let n = r.len() as f32; let q = &f[0].mesh[r]; [q.iter().map(|p| p[0]).sum::<f32>() / n, q.iter().map(|p| p[1]).sum::<f32>() / n] };
    let d = (f[0].eyes[1][0] - f[0].eyes[0][0]).hypot(f[0].eyes[1][1] - f[0].eyes[0][1]);
    for (k, r) in [yunxin_core::faces::mesh::LEFT_EYE, yunxin_core::faces::mesh::RIGHT_EYE].into_iter().enumerate() {
        let c = center(r);
        assert!((c[0] - f[0].eyes[k][0]).hypot(c[1] - f[0].eyes[k][1]) < 0.15 * d, "第 {k} 只眼对不上：{c:?} vs {:?}", f[0].eyes[k]);
    }
    assert!(f[0].mesh[yunxin_core::faces::mesh::NOSE_TIP][1] > f[0].eyes[0][1]);
    let export = |s: &mut Session, name: &str| {
        let out = dir.join(name);
        s.export(&yunxin_engine::ExportSpec { out: Some(out.clone()), loudness: None, ..Default::default() }, &r).unwrap();
        frame(&out, 1.0)
    };
    s.apply(&[Op::Set { clip: id.clone(), path: "/visual/effects/0/params".into(), value: json!({ "slim": 1.0, "eyes": 1.0 }) }], "拉满").unwrap();
    let on = export(&mut s, "开.mp4");
    s.run("yunxin.pic-reshape", &json!({ "clips": [id.0], "off": true }), &r).unwrap();
    let off = export(&mut s, "关.mp4");
    let diff = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let mut s = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * 540 + x) * 3;
                s += (0..3).map(|k| (on[i + k] as f64 - off[i + k] as f64).abs()).sum::<f64>();
            }
        }
        s / ((x1 - x0) * (y1 - y0) * 3) as f64
    };
    let (face, far, corner) = (diff(200, 150, 300, 200), diff(0, 800, 540, 960), diff(420, 0, 540, 80));
    eprintln!("平均差：眼睛那块 {face:.2}，底下 {far:.2}，右上角 {corner:.2}");
    assert!(face > 2.0, "眼睛那块要变");
    assert!(far < 0.6 && corner < 0.6, "远处不该变");
    std::fs::remove_dir_all(&dir).unwrap();
}
