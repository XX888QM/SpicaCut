
mod common;

use base64::Engine as _;
use serde_json::json;
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, FaceMask, Id, Op, Reporter, Source};
use yunxin_engine::{Config, Session};

fn model() -> Option<PathBuf> {
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx");
    std::env::var_os("YUNXIN_FACE_MODEL").map(PathBuf::from).or(Some(dev)).filter(|p| p.is_file())
}

fn fresh(tag: &str) -> Option<(Session, PathBuf, Config)> {
    let Some(model) = model() else {
        eprintln!("没装人脸模型，跳过");
        return None;
    };
    let cfg = Config { face_model: Some(model), ..Config::from_env() };
    if let Err(e) = cfg.yunet() {
        eprintln!("人脸模型用不了（{}），跳过", e.message);
        return None;
    }
    let dir = std::env::temp_dir().join(format!("yx-mosaic-real-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::create(&dir, "真脸出图", cfg.clone()).unwrap();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let fixture = common::sample();
    if std::fs::hard_link(&fixture, dir.join("assets/face.mp4")).is_err() {
        std::fs::copy(&fixture, dir.join("assets/face.mp4")).unwrap();
    }
    let track = s.project().tracks[0].id.clone();
    let v = Clip::new(Id::from("v"), Source::Video { path: "assets/face.mp4".into(), duration: Some(41_000_000) }, 0, 0, 2_000_000);
    s.apply(&[Op::AddClip { track, clip: v }], "放").unwrap();
    Some((s, dir, cfg))
}

fn bare(n: usize) -> serde_json::Value {
    serde_json::to_value(FaceMask { from: 0, fps: 30.0, cell: 0.05, frames: vec![vec![]; n], ok: true, leaks: vec![], faces: true, picks: vec![] }).unwrap()
}

fn faces_in_jpeg(cfg: &Config, data_url: &str, dir: &Path) -> usize {
    let raw = base64::engine::general_purpose::STANDARD.decode(data_url.strip_prefix("data:image/jpeg;base64,").unwrap()).unwrap();
    let f = dir.join("shot.jpg");
    std::fs::write(&f, raw).unwrap();
    let (w, h, rgba) = yunxin_render::harness::read_image_any(&f).unwrap();
    yunxin_vision::face::faces_in(&rgba, w as usize, h as usize, &mut cfg.yunet().unwrap()).unwrap().len()
}

#[test]
fn masked_clips_only_leave_masked() {
    let Some((mut s, dir, cfg)) = fresh("all") else { return };
    let r = Reporter::silent();
    let set = |s: &mut Session, v: serde_json::Value| s.apply(&[Op::Set { clip: "v".into(), path: "/face_mask".into(), value: v }], "打码").unwrap();
    let cover = |s: &Session, name: &str| {
        let out = dir.join(name);
        (yunxin_engine::cover::export(s.project(), &s.dir, 500_000, &yunxin_engine::cover::CoverText::of(s.project()), &out, &[], None), out)
    };
    let cfg2 = cfg.clone();
    yunxin_engine::out::use_face_config(std::sync::Arc::new(move || cfg2.clone()));

    let shot = s.run("yunxin.pic-frame", &json!({ "at": 0.5 }), &r).unwrap();
    assert!(faces_in_jpeg(&cfg, shot.data["image"].as_str().unwrap(), &dir) > 0, "原图里应该认得出脸");
    yunxin_engine::glue::frames(&s, &[0.5]).unwrap();

    set(&mut s, bare(60));
    let e = s.run("yunxin.pic-frame", &json!({ "at": 0.5 }), &r).unwrap_err();
    assert!(e.message.contains("还能认出脸"), "{}", e.message);
    let e = yunxin_engine::glue::frames(&s, &[0.5]).unwrap_err();
    assert!(e.0.contains("还能认出脸"), "{}", e.0);
    let e = s.run("yunxin.export-slides", &json!({ "format": "jpg", "at": [0.5] }), &r).unwrap_err();
    assert!(e.message.contains("还能认出脸"), "{}", e.message);
    let (got, out) = cover(&s, "leak.jpg");
    assert!(got.unwrap_err().message.contains("还能认出脸"));
    assert!(!out.exists(), "过不了关的封面不能留着");
    let design = json!({ "cover": { "designs": [{ "width": 1080, "height": 1920, "background": { "type": "frame", "at": 500_000 }, "layers": [] }] } });
    let e = s.run("yunxin.cover-save", &design, &r).unwrap_err();
    assert!(e.message.contains("还能认出脸"), "封面设计台的底图也要过关：{}", e.message);

    set(&mut s, bare(10));
    let e = s.run("yunxin.pic-frame", &json!({ "at": 0.5 }), &r).unwrap_err();
    assert!(e.message.contains("没扫过脸"), "{}", e.message);
    let e = yunxin_engine::glue::frames(&s, &[0.5]).unwrap_err();
    assert!(e.0.contains("没盖住"), "{}", e.0);

    s.apply(&[Op::Set { clip: "v".into(), path: "/face_mask".into(), value: serde_json::Value::Null }], "去掉").unwrap();
    let rep = s.mask_faces(&["v".into()], &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    let shot = s.run("yunxin.pic-frame", &json!({ "at": 0.5 }), &r).unwrap();
    assert_eq!(faces_in_jpeg(&cfg, shot.data["image"].as_str().unwrap(), &dir), 0, "截给外部 AI 的必须是打好码的");
    yunxin_engine::glue::frames(&s, &[0.5]).unwrap();
    s.run("yunxin.export-slides", &json!({ "format": "jpg", "at": [0.5] }), &r).unwrap();
    let (got, out) = cover(&s, "ok.jpg");
    got.unwrap();
    assert!(out.exists());
    s.run("yunxin.cover-save", &design, &r).unwrap();

    let track = s.project().tracks[0].id.clone();
    let twin = Clip::new(Id::from("twin"), Source::Video { path: "assets/face.mp4".into(), duration: Some(41_000_000) }, 3_000_000, 0, 1_000_000);
    s.apply(&[Op::AddClip { track, clip: twin }], "又放一段").unwrap();
    let start = yunxin_core::query::find_clip(s.project(), &"twin".into()).unwrap().1.start;
    let shot = s.run("yunxin.pic-frame", &json!({ "at": yunxin_core::to_secs(start) + 0.5, "clips": ["twin"] }), &r).unwrap();
    assert_eq!(shot.data["clip"], "twin");
    assert_eq!(faces_in_jpeg(&cfg, shot.data["image"].as_str().unwrap(), &dir), 0, "同一素材打过码，另一段也不给原图");
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn real_faces_only_the_timeline_reveals_are_blocked() {
    let Some((mut s, dir, _cfg)) = fresh("reveal") else { return };
    let r = Reporter::silent();
    let src = dir.join("assets/face.mp4");
    let make = |name: &str, vf: &str| {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-ss", "1", "-t", "1", "-i"])
            .arg(&src)
            .args(["-an", "-vf", vf, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "16"])
            .arg(dir.join(format!("assets/{name}.mp4")))
            .status()
            .unwrap()
            .success();
        assert!(ok);
    };
    make("side", "transpose=1");
    make("dark", "eq=brightness=-0.38:contrast=0.35");
    for (name, tweak) in [("side", (|c: &mut Clip| c.visual.transform.rotation = -90.0) as fn(&mut Clip)), ("dark", |c: &mut Clip| c.visual.adjust.exposure = 3.0)] {
        let mut c = Clip::new(Id::from("v"), Source::Video { path: format!("assets/{name}.mp4"), duration: Some(1_000_000) }, 0, 0, 1_000_000);
        c.face_mask = Some(FaceMask { from: 0, fps: 30.0, cell: 0.05, frames: vec![vec![]; 30], ok: true, leaks: vec![], faces: true, picks: vec![] });
        tweak(&mut c);
        s.apply(&[Op::Delete { clips: vec!["v".into()], ripple: false }], "删").unwrap();
        let track = s.project().tracks[0].id.clone();
        s.apply(&[Op::AddClip { track, clip: c }], "放").unwrap();
        let out = dir.join(format!("{name}-out.mp4"));
        let e = s.export(&yunxin_engine::ExportSpec { out: Some(out.clone()), loudness: None, ..Default::default() }, &r).err().unwrap_or_else(|| panic!("{name}：成片里认得出脸，必须拦"));
        assert!(e.message.contains("还能认出脸"), "{name}：{}", e.message);
        assert!(!out.exists());
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn graded_split_screen_and_dissolve_pass_when_masked_and_block_single_frame_leak() {
    let Some((mut s, dir, cfg)) = fresh("graded-split") else { return };
    let r = Reporter::silent();
    let src = dir.join("assets/face.mp4");
    let make_clip = |name: &str, ss: &str, vf: &str| {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-ss", ss, "-t", "1", "-i"])
            .arg(&src)
            .args(["-an", "-r", "10", "-vf", vf, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "16", "-g", "1"])
            .arg(dir.join(format!("assets/{name}.mp4")))
            .status()
            .unwrap()
            .success();
        assert!(ok);
    };
    make_clip("me_clip", "1", "scale=360:640:force_original_aspect_ratio=increase,crop=360:640");
    make_clip("street_clip", "3", "scale=360:640:force_original_aspect_ratio=increase,crop=360:640");
    make_clip("street_split", "3", "scale=360:640:force_original_aspect_ratio=increase,crop=360:640,pad=720:640:360:0:color=0xeeeeee");

    let mut street = Clip::new(Id::from("street"), Source::Video { path: "assets/street_split.mp4".into(), duration: Some(1_000_000) }, 0, 0, 1_000_000);
    street.visual.adjust.highlights = -0.35;
    street.visual.adjust.saturation = 0.35;
    street.visual.adjust.sharpen = 0.6;
    let mut me = Clip::new(Id::from("me"), Source::Video { path: "assets/me_clip.mp4".into(), duration: Some(1_000_000) }, 0, 0, 1_000_000);
    me.visual.transform.x = -180.0;
    me.visual.opacity = 0.9;

    s.apply(&[
        Op::SetProject { path: "/stage/width".into(), value: json!(720) },
        Op::SetProject { path: "/stage/height".into(), value: json!(640) },
        Op::SetProject { path: "/stage/fps".into(), value: json!({"num": 10, "den": 1}) },
        Op::Delete { clips: vec!["v".into()], ripple: false },
        Op::AddTrack { kind: yunxin_core::TrackKind::Video, at: None, name: "top".into(), id: Some(Id::from("top")) },
        Op::AddClip { track: s.project().tracks[0].id.clone(), clip: street },
        Op::AddClip { track: Id::from("top"), clip: me },
    ], "分屏").unwrap();
    let rep = s.mask_faces(&["street".into()], &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());

    let ok_split = dir.join("split-graded-ok.mp4");
    let mut o = yunxin_export::ExportOptions::new(&ok_split);
    o.audio = None;
    yunxin_engine::out::export_project_checked(s.project(), &s.dir, &o, yunxin_engine::out::FaceCheck::Auto(&cfg), &r)
        .unwrap_or_else(|e| panic!("调色分屏已打码不应误拦：{}", e.message));
    assert!(ok_split.exists());

    let mut leak_proj = s.project().clone();
    let fm = leak_proj.tracks[0].clips[0].face_mask.as_mut().unwrap();
    assert!(fm.frames.len() >= 10 && !fm.frames[5].is_empty());
    fm.frames[5].clear();
    let leak_split = dir.join("split-graded-leak.mp4");
    let mut o_leak = yunxin_export::ExportOptions::new(&leak_split);
    o_leak.audio = None;
    let err = yunxin_engine::out::export_project_checked(&leak_proj, &s.dir, &o_leak, yunxin_engine::out::FaceCheck::Auto(&cfg), &r)
        .err()
        .expect("调色分屏删掉单帧打码框必须拦截");
    assert!(err.message.contains("还能认出脸") && err.message.contains("street"), "{}", err.message);
    assert!(!leak_split.exists());

    let mut d_me = Clip::new(Id::from("me"), Source::Video { path: "assets/me_clip.mp4".into(), duration: Some(1_000_000) }, 0, 0, 1_000_000);
    d_me.visual = Default::default();
    let mut d_street = Clip::new(Id::from("street"), Source::Video { path: "assets/street_clip.mp4".into(), duration: Some(1_000_000) }, 1_000_000, 0, 1_000_000);
    d_street.transition = Some(yunxin_core::Transition { kind: "dissolve".into(), duration: 600_000 });
    d_street.visual.adjust.highlights = -0.35;
    d_street.visual.adjust.saturation = 0.35;
    d_street.visual.adjust.sharpen = 0.6;
    let mut ds = Session::create(&dir.join("dissolve"), "叠化", cfg.clone()).unwrap();
    std::fs::create_dir_all(ds.dir.join("assets")).unwrap();
    std::fs::copy(dir.join("assets/me_clip.mp4"), ds.dir.join("assets/me_clip.mp4")).unwrap();
    std::fs::copy(dir.join("assets/street_clip.mp4"), ds.dir.join("assets/street_clip.mp4")).unwrap();
    ds.apply(&[
        Op::SetProject { path: "/stage/width".into(), value: json!(360) },
        Op::SetProject { path: "/stage/height".into(), value: json!(640) },
        Op::SetProject { path: "/stage/fps".into(), value: json!({"num": 10, "den": 1}) },
        Op::AddClip { track: ds.project().tracks[0].id.clone(), clip: d_me },
        Op::AddClip { track: ds.project().tracks[0].id.clone(), clip: d_street },
    ], "叠化").unwrap();
    let rep_d = ds.mask_faces(&["street".into()], &r).unwrap();
    assert_eq!(rep_d.data["ok"], true, "{}", rep_d.text());

    let ok_dissolve = dir.join("dissolve-graded-ok.mp4");
    let mut od = yunxin_export::ExportOptions::new(&ok_dissolve);
    od.audio = None;
    yunxin_engine::out::export_project_checked(ds.project(), &ds.dir, &od, yunxin_engine::out::FaceCheck::Auto(&cfg), &r)
        .unwrap_or_else(|e| panic!("调色叠化转场已打码不应误拦：{}", e.message));
    assert!(ok_dissolve.exists());

    let mut leak_d = ds.project().clone();
    let fm_d = leak_d.tracks[0].clips[1].face_mask.as_mut().unwrap();
    assert!(fm_d.frames.len() >= 10 && !fm_d.frames[2].is_empty());
    fm_d.frames[2].clear();
    let leak_dissolve = dir.join("dissolve-graded-leak.mp4");
    let mut od_leak = yunxin_export::ExportOptions::new(&leak_dissolve);
    od_leak.audio = None;
    let err = yunxin_engine::out::export_project_checked(&leak_d, &ds.dir, &od_leak, yunxin_engine::out::FaceCheck::Auto(&cfg), &r)
        .err()
        .expect("调色叠化转场删掉单帧打码框必须拦截");
    assert!(err.message.contains("还能认出脸") && err.message.contains("street"), "{}", err.message);
    assert!(!leak_dissolve.exists());

    drop(ds);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
