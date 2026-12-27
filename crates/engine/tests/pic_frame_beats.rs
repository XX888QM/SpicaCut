
mod common;

use base64::Engine as _;
use serde_json::{json, Value};
use std::path::PathBuf;
use yunxin_core::{Clip, Id, Op, Reporter, TrackKind};
use yunxin_engine::{Config, Session};

const S: i64 = 1_000_000;

struct Gone(PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn session(name: &str) -> (Session, Gone) {
    let d = std::env::temp_dir().join(format!("yx-m8-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d.join("草稿"), name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    (s, Gone(d))
}

fn run(s: &mut Session, name: &str, input: Value) -> yunxin_core::Result<yunxin_engine::Reply> {
    s.run(name, &input, &Reporter::silent())
}

#[test]
fn pic_frame_gives_the_source_second_and_a_jpeg() {
    let (mut s, _d) = session("截画面");
    let sample = common::sample();
    let rel = s.import(&[sample], false).unwrap().remove(0);
    s.apply(&[
        Op::AddTrack { kind: TrackKind::Video, at: None, name: String::new(), id: Some(Id::from("tv")) },
        Op::AddClip { track: Id::from("tv"), clip: Clip::new(Id::from("v"), s.source_of(&rel).unwrap(), 2 * S, 1_500_000, 4_500_000) },
        Op::AddTrack { kind: TrackKind::Video, at: None, name: String::new(), id: Some(Id::from("tv2")) },
        Op::AddClip { track: Id::from("tv2"), clip: Clip::new(Id::from("v2"), s.source_of(&rel).unwrap(), 2 * S, 3 * S, 6 * S) },
    ], "放片段").unwrap();
    let (before, steps) = (s.project().clone(), s.editor.history().0.len());

    let got = run(&mut s, "yunxin.pic-frame", json!({ "at": 3.0 })).unwrap();
    assert_eq!((got.data["clip"].as_str(), got.data["at"].as_f64()), (Some("v"), Some(2.5)), "片子第 3 秒是素材第 2.5 秒：{}", got.lines.join(""));
    let image = got.data["image"].as_str().unwrap();
    let jpg = base64::engine::general_purpose::STANDARD.decode(image.strip_prefix("data:image/jpeg;base64,").expect("data URL")).unwrap();
    assert!(jpg.len() > 1000 && jpg.starts_with(&[0xFF, 0xD8]), "不是 JPEG（{} 字节）", jpg.len());
    assert!(got.data["masks"].is_null(), "没打码时 masks 是 null");
    assert!(got.lines[0].contains("素材第 2.5 秒"), "{:?}", got.lines);
    let preferred = run(&mut s, "yunxin.pic-frame", json!({ "at": 3.0, "clips": ["v2"] })).unwrap();
    assert_eq!((preferred.data["clip"].as_str(), preferred.data["at"].as_f64()), (Some("v2"), Some(4.0)));

    s.apply(&[Op::Reverse { clip: Id::from("v") }], "倒放").unwrap();
    assert_eq!(run(&mut s, "yunxin.pic-frame", json!({ "at": 3.0, "clips": ["v"] })).unwrap().data["at"].as_f64(), Some(3.5));
    s.undo().unwrap();

    assert!(run(&mut s, "yunxin.pic-frame", json!({ "at": 1.0 })).unwrap_err().message.contains("没有视频"));
    assert!(!run(&mut s, "yunxin.pic-frame", json!({})).unwrap_err().message.is_empty(), "缺 at");
    assert_eq!((s.project(), s.editor.history().0.len()), (&before, steps), "截画面不改草稿、不进撤销记录");
}

#[test]
fn beats_whole_and_file_only_read() {
    let (mut s, d) = session("认拍子");
    let rate = 24_000.0;
    let drums: Vec<f32> = (0..(rate as usize * 10))
        .map(|i| {
            let k = (i as f64 / rate - 0.25).rem_euclid(0.5);
            (0.9 * (2.0 * std::f64::consts::PI * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp()) as f32
        })
        .collect();
    let wav = yunxin_ai::tts::wav::encode(&drums);
    std::fs::write(s.abs("assets/bgm.wav"), &wav).unwrap();
    let outside = d.0.join("外面的配乐.wav");
    std::fs::write(&outside, &wav).unwrap();
    s.apply(&[
        Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(Id::from("ta")) },
        Op::AddClip { track: Id::from("ta"), clip: Clip::new(Id::from("a"), s.source_of("assets/bgm.wav").unwrap(), 0, 4 * S, 7 * S) },
    ], "放配乐").unwrap();
    let (before, steps) = (s.project().clone(), s.editor.history().0.len());

    let beats = |v: &Value| v["beats"].as_array().unwrap().iter().map(|b| b.as_f64().unwrap()).collect::<Vec<_>>();
    let file = run(&mut s, "yunxin.beats", json!({ "file": outside.to_str().unwrap() })).unwrap();
    let b = beats(&file.data);
    assert!((file.data["bpm"].as_f64().unwrap() - 120.0).abs() < 2.0, "{:?}", file.data["bpm"]);
    assert!(b.len() >= 15 && b[0] < 0.8 && *b.last().unwrap() > 9.0, "整个文件的拍子：{b:?}");
    assert!(b.windows(2).all(|w| (w[1] - w[0] - 0.5).abs() < 0.05), "每拍 0.5 秒：{b:?}");

    let whole = run(&mut s, "yunxin.beats", json!({ "clip": "a", "whole": true })).unwrap();
    assert_eq!(beats(&whole.data), b, "同一个文件，拍子一样");
    assert_eq!(whole.data["clip"], "a");
    assert_eq!(run(&mut s, "yunxin.beats", json!({ "clips": ["a", "别的"], "whole": true })).unwrap().data, whole.data);
    assert_eq!(run(&mut s, "yunxin.beats", json!({ "whole": true })).unwrap().data, whole.data);
    assert_eq!(beats(&run(&mut s, "yunxin.beats", json!({ "file": "assets/bgm.wav" })).unwrap().data), b);

    assert_eq!((s.project(), s.editor.history().0.len()), (&before, steps), "只认拍子：不打标记、草稿和撤销记录不动");
    assert!(run(&mut s, "yunxin.beats", json!({})).unwrap_err().message.contains("clip"), "什么都没给要直说");
    run(&mut s, "yunxin.beats", json!({ "clip": "a", "every": 1 })).unwrap();
    assert!(s.project().markers.iter().filter(|m| m.label == "节拍").count() >= 5);
}
