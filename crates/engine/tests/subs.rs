
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use serde_json::{json, Value};
use std::path::PathBuf;
use yunxin_core::{Reporter, Source, TrackKind};
use yunxin_engine::{Config, Session};

fn fresh(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-subs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d, name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    (s, d)
}
fn run(s: &mut Session, name: &str, input: Value) -> yunxin_engine::Reply {
    s.run(name, &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{name} {input}：{}", e.message))
}
fn cues(s: &Session, track: &str) -> Vec<(i64, i64, String)> {
    let t = s.project().tracks.iter().find(|t| t.id.as_str() == track).unwrap();
    t.clips.iter().map(|c| (c.start, c.end(), match &c.source { Source::Cue(q) => q.text.clone(), _ => String::new() })).collect()
}

#[test]
fn 导入字幕文件() {
    let (mut s, dir) = fresh("import");
    std::fs::write(dir.join("口播.srt"), "1\n00:00:01,000 --> 00:00:02,500\n大家好\n\n2\n00:00:03,000 --> 00:00:04,000\n<b>今天</b>看车\n").unwrap();
    let r = run(&mut s, "yunxin.caption-import", json!({ "path": "口播.srt" }));
    let id = r.data["track"].as_str().unwrap().to_string();
    let t = s.project().tracks.iter().find(|t| t.id.as_str() == id).unwrap();
    assert_eq!((t.kind, t.name.as_str()), (TrackKind::Caption, "口播"), "新的一条字幕轨，名字是文件名");
    assert_eq!(cues(&s, &id), vec![(1_000_000, 2_500_000, "大家好".into()), (3_000_000, 4_000_000, "今天看车".into())]);
    s.undo().unwrap();
    assert!(s.project().tracks.iter().all(|t| t.id.as_str() != id));
    s.redo().unwrap();
    let vtt = dir.join("别的.vtt");
    std::fs::write(&vtt, "WEBVTT\n\n00:00.500 --> 00:01.000\nHello\n").unwrap();
    run(&mut s, "yunxin.caption-import", json!({ "path": vtt.display().to_string(), "track": id, "at": 10 }));
    assert_eq!(cues(&s, &id), vec![(10_500_000, 11_000_000, "Hello".into())]);
    std::fs::write(dir.join("乱.srt"), "随便写的").unwrap();
    let before = s.project().clone();
    let e = s.run("yunxin.caption-import", &json!({ "path": "乱.srt" }), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("没读到字幕"), "{}", e.message);
    assert_eq!(*s.project(), before);
    std::fs::remove_dir_all(&dir).unwrap();
}

struct Translator;
impl yunxin_engine::Brain for Translator {
    fn koubo(&self, _: &[yunxin_ai::brain::Line]) -> Result<yunxin_ai::brain::Plan, String> {
        Err("不会".into())
    }
    fn translate(&self, lines: &[String], to: talk::two::Lang) -> Result<Vec<String>, String> {
        Ok(lines.iter().enumerate().map(|(i, _)| format!("{}:{i}", to.code())).collect())
    }
}

#[test]
fn 翻译字幕成新的一条() {
    let (mut s, dir) = fresh("translate");
    std::fs::write(dir.join("a.srt"), "1\n00:00:01,000 --> 00:00:02,000\n大家好\n\n2\n00:00:02,000 --> 00:00:03,000\n今天看车\n").unwrap();
    let id = run(&mut s, "yunxin.caption-import", json!({ "path": "a.srt" })).data["track"].as_str().unwrap().to_string();
    s.apply(&[yunxin_core::Op::AddTrack { kind: TrackKind::Sticker, at: None, name: String::new(), id: None }], "贴纸轨").unwrap();
    s.apply(&[yunxin_core::Op::SetTrack { track: id.as_str().into(), path: "/caption_style/highlight".into(), value: json!("#ffd400") }], "样式").unwrap();
    let before = s.project().clone();
    let e = s.run("yunxin.caption-translate", &json!({ "track": id, "to": "ja" }), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("需要 AI"), "{}", e.message);
    assert_eq!(*s.project(), before);
    assert!(s.run("yunxin.caption-translate", &json!({ "track": id, "to": "xx" }), &Reporter::silent()).is_err());
    s.brain = Some(Box::new(Translator));
    let r = run(&mut s, "yunxin.caption-translate", json!({ "track": id, "to": "ja" }));
    let new = r.data["track"].as_str().unwrap().to_string();
    let p = s.project();
    let (ia, ib) = (p.tracks.iter().position(|t| t.id.as_str() == id).unwrap(), p.tracks.iter().position(|t| t.id.as_str() == new).unwrap());
    assert_eq!(ib, ia + 1, "放在原来那条上面");
    assert_eq!(p.tracks[ib].name, "a（日本語）");
    assert_eq!(p.tracks[ib].caption_style, p.tracks[ia].caption_style, "样式照抄");
    assert_eq!(cues(&s, &new), vec![(1_000_000, 2_000_000, "ja:0".into()), (2_000_000, 3_000_000, "ja:1".into())]);
    assert_eq!(cues(&s, &id)[0].2, "大家好", "原来的不动");
    s.brain = None;
    let r = run(&mut s, "yunxin.caption-translate", json!({ "track": id, "to": "en", "lines": ["Hi all", "Cars today"] }));
    assert_eq!(cues(&s, r.data["track"].as_str().unwrap())[1].2, "Cars today");
    assert!(s.run("yunxin.caption-translate", &json!({ "track": id, "to": "en", "lines": ["一条"] }), &Reporter::silent()).is_err(), "条数对不上不放");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 从文件加字体跟着草稿走() {
    let (mut s, dir) = fresh("font");
    let font = test_fonts::alternate();
    let family = yunxin_render_text::FontLib::new().load_file(&font).unwrap().remove(0);
    let local = format!("assets/草稿字体.{}", font.extension().unwrap().to_str().unwrap());
    let r = run(&mut s, "yunxin.font-add", json!({ "path": font.display().to_string() }));
    assert_eq!(r.data["family"], family);
    let file = r.data["file"].as_str().unwrap().to_string();
    assert!(file.starts_with("assets/fonts/") && dir.join(&file).exists(), "拷进草稿：{file}");
    assert_eq!(s.project().fonts.len(), 1);
    let again = run(&mut s, "yunxin.font-add", json!({ "path": font.display().to_string() }));
    assert_eq!(again.data["file"].as_str().unwrap(), file);
    assert_eq!(std::fs::read_dir(dir.join("assets/fonts")).unwrap().count(), 1);
    std::fs::copy(&font, dir.join(&local)).unwrap();
    let inplace = run(&mut s, "yunxin.font-add", json!({ "path": local }));
    assert_eq!(inplace.data["file"], local);
    assert_eq!(s.project().fonts.len(), 1, "同一个字体家族只记一条（换成新的文件）");
    s.save().unwrap();
    drop(s);
    let s = Session::open(&dir, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    assert_eq!(s.project().fonts[0].family, family);
    let mut s = s;
    std::fs::write(dir.join("假.ttf"), "不是字体").unwrap();
    assert!(s.run("yunxin.font-add", &json!({ "path": "假.ttf" }), &Reporter::silent()).unwrap_err().message.contains("读不懂"));
    assert!(s.run("yunxin.font-add", &json!({ "path": "a.txt" }), &Reporter::silent()).unwrap_err().message.contains("不是字体文件"));
    std::fs::remove_dir_all(&dir).unwrap();
}
