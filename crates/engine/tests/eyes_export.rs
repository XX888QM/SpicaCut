#[path = "common/models.rs"]
mod test_models;
mod common;

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::{Clip, Id, Op, Reporter, Source, Speed, TrackKind};
use yunxin_engine::{Config, Session};
use yunxin_vision::face::{FaceBox, FaceDetector, Pick};

#[path = "common/talk_cache.rs"]
mod talk_cache;

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-engine2-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

use common::sample;

fn skipped(why: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "跳过：{why}");
}

fn make(out: &Path, vf: &str, secs: u32, fps: u32) {
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size=320x240:rate={fps}:duration={secs}"), "-f", "lavfi", "-i", &format!("sine=frequency=440:duration={secs}")])
        .args(["-vf", vf, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "20", "-c:a", "aac", "-shortest"])
        .arg(out)
        .status()
        .unwrap()
        .success();
    assert!(ok, "造测试视频失败");
}

fn with_video(name: &str, vf: &str, secs: u32, fps: u32) -> (Session, PathBuf, Id) {
    let dir = fresh(name);
    let mut s = Session::create(&dir, name, Config { speech_dir: None, ..Config::from_env() }).unwrap();
    let f = dir.join("assets/test.mp4");
    make(&f, vf, secs, fps);
    s.place_videos(&["assets/test.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    (s, dir, id)
}

struct Fake {
    calls: usize,
    real: usize,
    leak: bool,
}
impl FaceDetector for Fake {
    fn detect(&mut self, _: &[u8], _: usize, _: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        self.calls += 1;
        let face = FaceBox { x: 0.4, y: 0.3, w: 0.2, h: 0.3, conf: 0.95 };
        Ok(if self.calls <= self.real || self.leak { vec![face] } else { vec![] })
    }
}

#[test]
fn 打码_复查过才算打好_露脸就点名() {
    let (mut s, dir, id) = with_video("mask", "null", 1, 10);
    let r = Reporter::silent();
    let got = s.mask_faces_with(&[], &mut Fake { calls: 0, real: 10, leak: false }, &r).unwrap();
    assert_eq!(got.data["ok"], true, "{}", got.text());
    assert!(got.lines[0].starts_with("打好了"));
    let c = s.project().tracks[0].clips[0].clone();
    let m = c.face_mask.as_ref().unwrap();
    assert!(m.ok && m.frames.len() == 10 && m.frames.iter().all(|f| !f.is_empty()) && m.cell > 0.0);
    let l = yunxin_core::layers_at(s.project(), 500_000);
    assert!(!l[0].mosaic.is_empty(), "导出、预览拿得到这一帧的打码");
    assert!(s.export(&Default::default(), &r).unwrap_err().message.contains("人脸模型"));
    let ok = s.export_with(&Default::default(), Some(&mut Fake { calls: 0, real: 0, leak: false }), &r).unwrap();
    assert!(ok.text().contains("逐帧复查过"), "{}", ok.text());
    let e = s.export_with(&Default::default(), Some(&mut Fake { calls: 0, real: 0, leak: true }), &r).unwrap_err();
    assert!(e.message.starts_with("✗") && e.message.contains("第 0 帧"), "{}", e.message);

    let part = yunxin_engine::ExportSpec { range: Some((300_000, 800_000)), out: Some(dir.join("一段.mp4")), ..Default::default() };
    let ok = s.export_with(&part, Some(&mut Fake { calls: 0, real: 0, leak: false }), &r).unwrap();
    assert_eq!(ok.data["frames"], 15, "{}", ok.text());
    assert!(ok.text().contains("这一段"), "{}", ok.text());
    let part = yunxin_engine::ExportSpec { out: Some(dir.join("一段复查.mp4")), ..part };
    let e = s.export_with(&part, Some(&mut Fake { calls: 0, real: 0, leak: true }), &r).unwrap_err();
    assert!(e.message.contains("第 0 帧（片子 0.30s"), "{}", e.message);
    let got = s.mask_with(std::slice::from_ref(&id), Some(Pick { at: 200_000, x: 0.05, y: 0.05, w: 0.2, h: 0.1 }), Some(&mut Fake { calls: 0, real: 10, leak: false }), &r).unwrap();
    assert_eq!(got.data["checked"], true, "{}", got.text());
    let m = s.project().tracks[0].clips[0].face_mask.clone().unwrap();
    assert!(m.faces && m.picks.len() == 1 && m.frames[0].len() >= 2, "{m:?}");
    s.mask_faces_with(&[], &mut Fake { calls: 0, real: 10, leak: false }, &r).unwrap();
    assert_eq!(s.project().tracks[0].clips[0].face_mask.as_ref().unwrap().picks.len(), 1);

    let got = s.mask_faces_with(std::slice::from_ref(&id), &mut Fake { calls: 0, real: 10, leak: true }, &r).unwrap();
    assert_eq!(got.data["ok"], false);
    assert!(got.lines[0].starts_with("✗"), "{}", got.text());
    assert!(got.lines[0].contains(id.as_str()) && got.lines[0].contains("第 0、1、2"), "{}", got.text());
    assert_eq!(got.data["leaks"][0]["frames"].as_array().unwrap().len(), 10);
    assert!(!s.project().tracks[0].clips[0].face_mask.as_ref().unwrap().ok);
    s.apply(&[Op::SetTrack { track: s.project().tracks[0].id.clone(), path: "/locked".into(), value: true.into() }], "锁").unwrap();
    let got = s.mask_faces_with(&[], &mut Fake { calls: 0, real: 10, leak: false }, &r).unwrap();
    assert_eq!(got.data["ok"], false);
    assert!(got.lines[0].contains("锁着"));
    s.apply(&[Op::SetTrack { track: s.project().tracks[0].id.clone(), path: "/locked".into(), value: false.into() }], "解锁").unwrap();
    s.run("yunxin.pic-mask", &json!({ "kind": "off" }), &r).unwrap();
    assert!(s.project().tracks[0].clips[0].face_mask.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 防抖和补帧() {
    let shake = "loop=loop=-1:size=1,setpts=N/30/TB,crop=280:200:x='20+7*sin(n*1.9)+4*sin(n*3.7)':y='20+5*cos(n*2.3)'";
    let (mut s, dir, id) = with_video("steady", shake, 2, 30);
    let r = Reporter::silent();
    let got = s.run("yunxin.motion-edit", &json!({ "clip": id.0, "steady": "normal" }), &r).unwrap();
    let st = s.project().tracks[0].clips[0].steady.clone().unwrap();
    assert!(st.fix.len() >= 55 && st.zoom > 1.0, "{} {:?}", got.text(), st.zoom);
    s.run("yunxin.motion-edit", &json!({ "clip": id.0, "steady": "off" }), &r).unwrap();
    assert!(s.project().tracks[0].clips[0].steady.is_none());

    assert!(s.run("yunxin.motion-edit", &json!({ "clip": id.0, "smooth": "blend" }), &r).unwrap_err().message.contains("1 倍以下"));
    s.apply(&[Op::SetSpeed { clip: id.clone(), speed: Speed::Constant(0.5), ripple: true }], "慢放").unwrap();
    let was = s.project().tracks[0].clips[0].len();
    let got = s.run("yunxin.motion-edit", &json!({ "clip": id.0, "smooth": "blend" }), &r).unwrap();
    let c = &s.project().tracks[0].clips[0];
    let Source::Video { path, .. } = &c.source else { panic!() };
    assert!(path.starts_with("assets/云鑫/补帧-") && s.abs(path).exists(), "{}", got.text());
    assert_eq!(c.len(), was, "片段长度不变");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 人声分离_字幕还按原声认() {
    let config = Config::from_env();
    let file = sample();
    if config.speech_dir.is_none() || config.separation_dir.is_none() {
        skipped("没有语音识别或人声分离模型（人声分离_字幕还按原声认）");
        return;
    }
    let dir = fresh("separate");
    let mut s = Session::create(&dir, "分离", config).unwrap();
    let rels = s.import(&[file], false).unwrap();
    s.place_videos(&rels).unwrap();
    let key = yunxin_media::file_key(&s.abs(&rels[0])).unwrap();
    let cache = dir.join(".yunxin/talk").join(key);
    talk_cache::seed(&cache);
    let r = Reporter::silent();
    s.captions(None).unwrap();
    let text = |s: &Session| s.project().tracks.iter().filter(|t| t.kind == TrackKind::Caption).flat_map(|t| &t.clips).map(|c| match &c.source { Source::Cue(q) => q.text.clone(), _ => String::new() }).collect::<String>();
    let before = text(&s);
    let video = s.project().tracks.iter().find(|t| t.main).unwrap().clips[0].id.clone();
    s.run("yunxin.voice", &json!({ "clips": [video.0], "mode": "vocals" }), &r).unwrap();
    let p = s.project();
    let v = yunxin_core::query::find_clip(p, &video).unwrap().1;
    assert_eq!(v.audio.volume, 0.0, "原声静音了");
    let a: &Clip = p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).find(|c| c.link == v.link && v.link.is_some()).expect("拆出来的人声跟视频编组");
    assert!(a.source.path().unwrap().ends_with("vocals.wav"));
    assert_eq!(s.read_talk(Some(a.id.as_str())).unwrap().data["src"], rels[0]);
    s.captions(None).unwrap();
    assert_eq!(text(&s), before);
    std::fs::remove_dir_all(&dir).unwrap();
}


fn shots_dir() -> PathBuf {
    let dir = std::env::var_os("SHOTS").map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("yx-eyes-shots-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn 真人脸_打码导出_成片里认不出脸() {
    let mut config = Config::from_env();
    let model = config.face_model.take().filter(|p| p.exists()).unwrap_or_else(test_models::face);
    let file = sample();
    if !model.exists() || config.speech_dir.is_none() {
        skipped("没有人脸模型或 ONNX Runtime（真人脸_打码导出_成片里认不出脸）");
        return;
    }
    config.face_model = Some(model);
    let dir = fresh("realface");
    let mut s = Session::create(&dir, "真人脸", config).unwrap();
    let rels = s.import(&[file], false).unwrap();
    s.place_videos(&rels).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    s.apply(&[Op::Trim { clip: id.clone(), edge: yunxin_core::Edge::End, to: 8_000_000, ripple: false }], "裁").unwrap();
    let r = Reporter::silent();
    let t = std::time::Instant::now();
    let got = s.mask_faces(&[], &r).unwrap();
    eprintln!("打码 {:.1} 秒：{}", t.elapsed().as_secs_f64(), got.text());
    assert_eq!(got.data["ok"], true, "{}", got.text());
    let m = s.project().tracks[0].clips[0].face_mask.clone().unwrap();
    assert!(m.frames.iter().filter(|f| !f.is_empty()).count() * 10 >= m.frames.len() * 9, "九成以上的帧都有遮挡");
    let out = dir.join("成片.mp4");
    let t = std::time::Instant::now();
    let ex = s.export(&yunxin_engine::ExportSpec { out: Some(out.clone()), ..Default::default() }, &r).unwrap();
    eprintln!("导出加复查 {:.1} 秒：{}", t.elapsed().as_secs_f64(), ex.text());
    assert!(ex.text().contains("逐帧复查过"));
    let shots = shots_dir();
    for (i, at) in [0.5, 4.0, 7.5].iter().enumerate() {
        let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", &at.to_string(), "-i"]).arg(&out).args(["-frames:v", "1", "-vf", "scale=540:-2"]).arg(shots.join(format!("打码-{}.png", i + 1))).status().unwrap().success();
        assert!(ok);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 防抖导出_四边不黑() {
    let dir = fresh("steady-export");
    let mut s = Session::create(&dir, "防抖", Config { speech_dir: None, ..Config::from_env() }).unwrap();
    let f = dir.join("assets/shake.mp4");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0xC89A60:size=384x216:rate=30:duration=3", "-f", "lavfi", "-i", "sine=frequency=330:duration=3"])
        .args(["-vf", "drawgrid=w=24:h=24:t=3:c=white,drawbox=x=150:y=80:w=60:h=40:c=0x3050A0:t=fill,crop=320:180:x='32+12*sin(n*1.9)+6*sin(n*3.7)':y='18+8*cos(n*2.3)'"])
        .args(["-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "18", "-c:a", "aac", "-shortest"])
        .arg(&f)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    s.place_videos(&["assets/shake.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    let r = Reporter::silent();
    s.stabilise(&id, Some(yunxin_vision::steady::Level::Most), &r).unwrap();
    let out = dir.join("稳.mp4");
    s.export(&yunxin_engine::ExportSpec { out: Some(out.clone()), loudness: None, ..Default::default() }, &r).unwrap();
    let raw = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&out).args(["-vf", "scale=320:180,format=gray", "-f", "rawvideo", "-"]).output().unwrap().stdout;
    let (w, h) = (320usize, 180usize);
    let mut worst = 0.0f64;
    for (k, fr) in raw.chunks_exact(w * h).enumerate() {
        let edge: Vec<u8> = (0..h).flat_map(|y| (0..w).filter(move |&x| x < 4 || x >= w - 4 || y < 4 || y >= h - 4).map(move |x| (x, y))).map(|(x, y)| fr[y * w + x]).collect();
        let dark = edge.iter().filter(|&&v| v < 40).count() as f64 / edge.len() as f64;
        assert!(dark < 0.01, "第 {k} 帧四边有 {:.1}% 是黑的", dark * 100.0);
        worst = worst.max(dark);
    }
    eprintln!("最黑的一帧四边暗点 {:.2}%", worst * 100.0);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn plate(out: &Path, gone: bool) {
    let show = if gone { ":enable='lt(n,30)'" } else { "" };
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:size=480x320:rate=30:duration=3", "-f", "lavfi", "-i", "testsrc=size=60x30:rate=30:duration=3", "-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
        .args(["-filter_complex", &format!("[1:v]loop=loop=-1:size=1[p];[0:v][p]overlay=x='40+n*3':y=150:shortest=1{show},drawbox=c=red:t=fill:enable='gte(n,60)'[v]"), "-map", "[v]", "-map", "2:a", "-frames:v", "90"])
        .args(["-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "18", "-c:a", "aac", "-shortest"])
        .arg(out)
        .status()
        .unwrap()
        .success();
    assert!(ok, "造车牌视频失败");
}

#[test]
fn 框选打码_跟到换镜头_点名跟丢() {
    let dir = fresh("box");
    let mut s = Session::create(&dir, "框", Config { speech_dir: None, face_model: None, ..Config::from_env() }).unwrap();
    plate(&dir.join("assets/plate.mp4"), false);
    s.place_videos(&["assets/plate.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    let r = Reporter::silent();
    let bx = |at: f64| json!({ "x": (40.0 + 3.0 * at * 30.0) / 480.0, "y": 150.0 / 320.0, "w": 60.0 / 480.0, "h": 30.0 / 320.0 });
    assert!(s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": [id.0] }), &r).unwrap_err().message.contains("拖一个框"));
    assert!(s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": [id.0], "box": bx(0.5), "at": 9.0 }), &r).unwrap_err().message.contains("不在这个片段里"));
    let got = s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": [id.0], "box": bx(0.5), "at": 0.5 }), &r).unwrap();
    let text = got.text();
    assert_eq!(got.data["ok"], true, "{text}");
    assert_eq!(got.data["checked"], false, "只有手动框：没查脸");
    assert!(text.contains("没有逐帧查脸") && text.contains("框的地方：挡了") && text.contains("0.00s–1.97s"), "{text}");
    let m = s.project().tracks[0].clips[0].face_mask.clone().unwrap();
    assert!(!m.faces && m.picks.len() == 1);
    assert!(m.frames[..60].iter().all(|f| !f.is_empty()) && m.frames[62..].iter().all(|f| f.is_empty()), "跟到换镜头为止");
    assert!(!yunxin_core::layers_at(s.project(), 1_000_000)[0].mosaic.is_empty());
    let out = dir.join("框.mp4");
    let ex = s.export(&yunxin_engine::ExportSpec { out: Some(out.clone()), loudness: None, ..Default::default() }, &r).unwrap();
    assert!(!ex.text().contains('✗'), "{}", ex.text());
    assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", "1.0", "-i"]).arg(&out).args(["-frames:v", "1", "-vf", "scale=640:-2"]).arg(shots_dir().join("框选打码.png")).status().unwrap().success());

    s.apply(&[Op::Trim { clip: id.clone(), edge: yunxin_core::Edge::Start, to: 2_100_000, ripple: false }], "裁").unwrap();
    let got = s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": [id.0], "box": { "x": 0.4, "y": 0.4, "w": 0.1, "h": 0.1 }, "at": 2.5 }), &r).unwrap();
    assert_eq!(got.data["ok"], false);
    assert!(got.lines[0].starts_with('✗') && got.lines[0].contains("没跟到"), "{}", got.text());

    let dir2 = fresh("box-lost");
    let mut s2 = Session::create(&dir2, "丢", Config { speech_dir: None, face_model: None, ..Config::from_env() }).unwrap();
    plate(&dir2.join("assets/plate.mp4"), true);
    s2.place_videos(&["assets/plate.mp4".into()]).unwrap();
    let id2 = s2.project().tracks[0].clips[0].id.clone();
    let got = s2.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": [id2.0], "box": bx(0.3), "at": 0.3 }), &r).unwrap();
    assert_eq!(got.data["ok"], false, "{}", got.text());
    assert!(got.lines[0].starts_with('✗') && got.lines[0].contains("起框跟丢了"), "{}", got.text());
    assert!(got.data["picks"][0]["lost"].as_i64().is_some_and(|t| (1_000_000..2_000_000).contains(&t)), "{}", got.data);
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&dir2).unwrap();
}
