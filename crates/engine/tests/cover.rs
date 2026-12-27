#[path = "common/models.rs"]
mod test_models;
mod common;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::{Clip, CueContent, Id, Op, Reporter, Source, TrackKind};
use yunxin_engine::{cover, Config, Session};

fn fresh(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-cover-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d, name, Config { speech_dir: None, library_dir: None, face_model: None, ..Config::from_env() }).unwrap();
    (s, d)
}

fn ff(out: &Path, input: &str, vf: Option<&str>) {
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", input]);
    if let Some(vf) = vf {
        c.args(["-vf", vf]);
    }
    if out.extension().is_some_and(|e| e == "mp4") {
        c.args(["-t", "3", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"]);
    } else {
        c.args(["-frames:v", "1"]);
    }
    assert!(c.arg(out).status().unwrap().success(), "ffmpeg 造不出 {}", out.display());
}

fn place(s: &mut Session, files: &[(&str, &str, Option<&str>)]) -> Vec<Id> {
    let mut rels = Vec::new();
    for (name, input, vf) in files {
        let f = s.dir.join("assets").join(name);
        ff(&f, input, *vf);
        rels.push(format!("assets/{name}"));
    }
    s.place_videos(&rels).unwrap();
    let main = yunxin_core::main_index(s.project()).unwrap();
    s.project().tracks[main].clips.iter().map(|c| c.id.clone()).collect()
}

fn still(s: &mut Session, rel: &str, secs: i64) {
    let main = yunxin_core::main_index(s.project()).unwrap();
    let (tid, at) = (s.project().tracks[main].id.clone(), s.project().tracks[main].clips.iter().map(|c| c.end()).max().unwrap_or(0));
    let src = s.source_of(rel).unwrap();
    s.apply(&[Op::AddClip { track: tid, clip: Clip::new(Id::default(), src, at, 0, secs * 1_000_000) }], "放图").unwrap();
}

fn captions(s: &mut Session, lines: &[&str]) {
    let tid = Id::from("字幕");
    let mut ops = vec![Op::AddTrack { kind: TrackKind::Caption, at: None, name: String::new(), id: Some(tid.clone()) }];
    for (i, t) in lines.iter().enumerate() {
        let src = Source::Cue(CueContent { text: t.to_string(), ..Default::default() });
        ops.push(Op::AddClip { track: tid.clone(), clip: Clip::new(Id::default(), src, i as i64 * 1_000_000, 0, 1_000_000) });
    }
    s.apply(&ops, "字幕").unwrap();
}

const SHARP: &str = "testsrc2=size=360x640:rate=30";
const BLURRED: (&str, Option<&str>) = ("testsrc2=size=360x640:rate=30", Some("gblur=sigma=8"));

#[test]
fn 挑帧_清楚的赢_躲开转场_一样的只留一张() {
    let (mut s, d) = fresh("pick");
    let ids = place(&mut s, &[("糊.mp4", BLURRED.0, BLURRED.1), ("清楚.mp4", SHARP, None)]);
    ff(&s.dir.join("assets/图.png"), "smptehdbars=size=360x640", None);
    still(&mut s, "assets/图.png", 2);
    still(&mut s, "assets/图.png", 2);
    let img = s.project().tracks[yunxin_core::main_index(s.project()).unwrap()].clips[2].clone();
    let all = s.cover_frames(100, &Reporter::silent()).unwrap();
    let sharp_clip = s.project().tracks[yunxin_core::main_index(s.project()).unwrap()].clips[1].clone();
    let best = &all[0];
    assert!(best.at >= sharp_clip.start && best.at < sharp_clip.end(), "最好的一帧要在清楚那段里：{all:?}");
    assert!(best.face.is_none(), "没装人脸模型不看脸");
    let blurred_clip = s.project().tracks[yunxin_core::main_index(s.project()).unwrap()].clips[0].clone();
    let blurred: Vec<_> = all.iter().filter(|c| c.at < blurred_clip.end()).collect();
    assert!(!blurred.is_empty() && blurred.iter().all(|c| c.sharp < 0.2 && c.score < best.score - 0.3), "糊的那段分要低得多：{all:?}");
    let images = all.iter().filter(|c| c.at >= img.start).count();
    assert_eq!(images, 1, "同一张图放两次只留一张：{all:?}");

    s.apply(&[Op::AddTransition { clip: ids[1].clone(), kind: "dissolve".into(), duration: 2_000_000 }], "转场").unwrap();
    let after = s.cover_frames(100, &Reporter::silent()).unwrap();
    assert!(!after.is_empty());
    for c in &after {
        assert!(!(2_000_000..4_000_000).contains(&c.at), "第 {} 微秒在转场里：{after:?}", c.at);
    }
    let _ = std::fs::remove_dir_all(d);
}


#[test]
fn 有人脸模型_看得出哪帧有脸() {
    let config = Config { face_model: Some(test_models::face()), library_dir: None, ..Config::from_env() };
    if !config.face_model.as_ref().is_some_and(|p| p.is_file()) || config.speech_dir.is_none() {
        eprintln!("跳过：没有人脸模型或 ONNX Runtime");
        return;
    }
    let d = std::env::temp_dir().join(format!("yx-cover-face-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut s = Session::create(&d, "脸", config).unwrap();
    let talk = common::sample();
    let rel = s.import(&[talk], false).unwrap();
    s.place_videos(&rel).unwrap();
    ff(&s.dir.join("assets/彩条.png"), "smptehdbars=size=1080x1920", None);
    still(&mut s, "assets/彩条.png", 2);
    let all = s.cover_frames(100, &Reporter::silent()).unwrap();
    let talk_end = s.project().tracks[yunxin_core::main_index(s.project()).unwrap()].clips[0].end();
    let (faces, bars): (Vec<_>, Vec<_>) = all.iter().partition(|c| c.at < talk_end);
    assert!(!faces.is_empty() && faces.iter().all(|c| c.face.is_some_and(|f| f > 0.2)), "口播里每帧都有脸：{all:?}");
    assert!(bars.iter().all(|c| c.face == Some(0.0) && c.why.contains("没找到脸")), "{all:?}");
    let _ = std::fs::remove_dir_all(d);
}

struct Designer;
impl yunxin_engine::Brain for Designer {
    fn koubo(&self, _: &[yunxin_ai::brain::Line]) -> Result<yunxin_ai::brain::Plan, String> {
        Err("不用".into())
    }
    fn cover(&self, a: &yunxin_ai::cover::CoverAsk) -> Result<Vec<yunxin_ai::cover::Design>, String> {
        assert!(a.words.iter().any(|w| w == "今天说说租车押金怎么退"), "要把字幕给 AI：{:?}", a.words);
        assert_eq!(a.styles.len(), 19);
        assert!(a.place.is_empty() || (a.place == "小红书" && a.size == (1080, 1440)), "{:?} {:?}", a.place, a.size);
        let d = |style: &str, title: &str, sub: &str| yunxin_ai::cover::Design { style: style.into(), title: title.into(), sub: sub.into(), why: "大字".into() };
        Ok(vec![d("pop", "押金怎么退", "一天88块"), d("tag-red", "租车押金", "")])
    }
}

fn image_size(f: &Path) -> (u32, u32) {
    let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0"]).arg(f).output().unwrap();
    let t = String::from_utf8_lossy(&o.stdout);
    let (w, h) = t.trim().split_once(',').unwrap();
    (w.parse().unwrap(), h.parse().unwrap())
}

#[test]
fn 一键做封面_记进草稿_出图_能撤销() {
    let (mut s, d) = fresh("auto");
    place(&mut s, &[("糊.mp4", BLURRED.0, BLURRED.1), ("清楚.mp4", SHARP, None)]);
    captions(&mut s, &["大家好", "今天说说租车押金怎么退", "一天只要88块"]);
    let r = Reporter::silent();

    let plain = s.run("yunxin.cover-auto", &json!({}), &r).unwrap();
    assert_eq!(plain.data["title"], "今天说说租车押金怎么退");
    assert_eq!((plain.data["style"].as_str(), plain.data["ai"].as_bool()), (Some("classic"), Some(false)));
    let file = PathBuf::from(plain.data["image"].as_str().unwrap());
    assert!(file.starts_with(s.dir.join("导出")) && file.is_file(), "{}", file.display());
    assert_eq!(image_size(&file), (1080, 1920));
    let cover = s.project().cover.clone().unwrap();
    assert_eq!((cover.text.as_deref(), cover.style.as_deref(), cover.sub), (Some("今天说说租车押金怎么退"), Some("classic"), None));
    assert_eq!(cover.at, plain.data["at"].as_i64());

    s.brain = Some(Box::new(Designer));
    let ai = s.run("yunxin.cover-auto", &json!({ "platform": "xiaohongshu" }), &r).unwrap();
    assert_eq!((ai.data["title"].as_str(), ai.data["sub"].as_str(), ai.data["style"].as_str()), (Some("押金怎么退"), Some("一天88块"), Some("pop")));
    assert_eq!(ai.data["designs"].as_array().unwrap().len(), 2);
    let cands = ai.data["candidates"].as_array().unwrap();
    assert!(!cands.is_empty() && cands.iter().all(|c| c["at"].is_i64() && c["score"].is_f64() && c["why"].is_string()));
    let file = PathBuf::from(ai.data["image"].as_str().unwrap());
    assert!(file.file_name().unwrap().to_string_lossy().ends_with("-封面-小红书.jpg"));
    assert_eq!(image_size(&file), (1080, 1440));
    assert_eq!(s.project().cover.clone().unwrap().sub.as_deref(), Some("一天88块"));

    let fixed = s.run("yunxin.cover-auto", &json!({ "style": "tag-red", "ask": "大字醒目" }), &r).unwrap();
    assert_eq!(fixed.data["style"], "tag-red");
    assert!(fixed.data["designs"].as_array().unwrap().iter().all(|d| d["style"] == "tag-red"));

    s.undo().unwrap();
    assert_eq!(s.project().cover.clone().unwrap().style.as_deref(), Some("pop"));
    s.undo().unwrap();
    s.undo().unwrap();
    assert!(s.project().cover.is_none());

    assert!(s.run("yunxin.cover-auto", &json!({ "style": "neon" }), &r).is_err());
    assert!(s.run("yunxin.cover-auto", &json!({ "platform": "youtube" }), &r).is_err());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn 空草稿_没有画面直说() {
    let (mut s, d) = fresh("empty");
    let e = s.run("yunxin.cover-auto", &Value::Null, &Reporter::silent()).unwrap_err();
    assert!(e.to_string().contains("没有能当封面的画面"), "{e}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
#[ignore]
fn 封面样式对照() {
    let Some(out) = std::env::var_os("YX_COVER_SHEET").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&out).unwrap();
    let (mut s, d) = fresh("sheet");
    let frame = out.join("frame.png");
    let sample = common::sample();
    assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", "5", "-i"]).arg(&sample).args(["-frames:v", "1", "-vf", "scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"]).arg(&frame).status().unwrap().success());
    std::fs::copy(&frame, s.dir.join("assets/frame.png")).unwrap();
    still(&mut s, "assets/frame.png", 2);
    let (title, sub) = ("周末自驾去哪玩", "三条路线一次说清");
    let mut list = Vec::new();
    for (id, name, _) in cover::styles() {
        let file = out.join(format!("new-{id}.jpg"));
        let t = cover::CoverText { title: title.into(), sub: sub.into(), style: id.into() };
        cover::export(s.project(), &s.dir, 1_000_000, &t, &file, &s.config.font_dirs, None).unwrap();
        list.push(json!({ "style": id, "name": name, "file": file, "w": 1080, "h": 1920 }));
    }
    std::fs::write(out.join("new.json"), serde_json::to_string_pretty(&json!({ "frame": frame, "title": title, "sub": sub, "styles": list })).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(d);
}
