
mod common;

use serde_json::json;
use std::path::PathBuf;
use yunxin_core::{to_secs, Op, Reporter, Source, TrackKind};
use yunxin_engine::{Config, OneClick, Session};

#[path = "common/talk_cache.rs"]
mod talk_cache;
const EXPECTED: [(f64, f64); 6] = [(3.43, 6.52), (10.735, 11.585), (14.52, 15.35), (19.625, 24.395), (26.41, 27.36), (30.25, 31.34)];

use common::sample;

fn skipped(why: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "跳过：{why}");
}

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn project(name: &str, config: Config) -> (Session, PathBuf) {
    let file = sample();
    let dir = fresh(name);
    let mut s = Session::create(&dir, "验收口播", config).unwrap();
    let rels = s.import(&[file], false).unwrap();
    assert_eq!(s.place_videos(&rels).unwrap(), 1);
    assert_eq!(s.project().stage.height, 1920, "竖着拍的定成竖屏");
    (s, dir)
}

fn seed(s: &Session) {
    let rel = s.project().tracks[0].clips[0].source.path().unwrap().to_string();
    let key = yunxin_media::file_key(&s.abs(&rel)).unwrap();
    let dir = s.dir.join(".yunxin/talk").join(key);
    talk_cache::seed(&dir);
}

fn no_models() -> Config {
    Config { speech_dir: None, ..Config::from_env() }
}

#[test]
fn 口播试听_只剪确认过的范围() {
    let (mut s, dir) = project("talk-plan", no_models());
    seed(&s);
    let r = Reporter::silent();
    let before = s.project().clone();
    let marked = s.mark_auto(None, 0.7).unwrap().data;
    assert_eq!(marked["ranges"], json!(EXPECTED));
    assert_eq!(marked["locked"], false);
    assert!(marked["end"].as_f64().unwrap() > 31.34);
    assert!(marked["planId"].is_string());
    let confirm = json!({ "planId": marked["planId"] });
    let changed = s.mark_auto(None, 0.4).unwrap().data;
    assert_ne!(marked["planId"], changed["planId"]);
    assert!(s.run("yunxin.talk-cut", &confirm, &r).unwrap_err().message.contains("重新核对"));
    assert_eq!(s.project(), &before);
    let track = before.tracks[0].id.clone();
    s.apply(&[Op::SetTrack { track: track.clone(), path: "/locked".into(), value: json!(true) }], "锁轨").unwrap();
    assert_eq!(s.read_talk(None).unwrap().data["locked"], true);
    assert!(s.cut_talk(None).unwrap_err().message.contains("锁住"));
    s.apply(&[Op::SetTrack { track, path: "/locked".into(), value: json!(false) }], "解锁").unwrap();
    s.apply(&[Op::SetProject { path: "/name".into(), value: json!("更新的草稿") }], "改名").unwrap();
    assert!(s.run("yunxin.talk-cut", &json!({ "planId": changed["planId"] }), &r).unwrap_err().message.contains("重新核对"));
    let fresh = s.read_talk(None).unwrap().data;
    let done = s.run("yunxin.talk-cut", &json!({ "planId": fresh["planId"] }), &r).unwrap();
    assert_eq!(done.data["ranges"], fresh["ranges"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn 口播试听_首个剪点后的锁定配乐要保留原位置() {
    let (mut s, dir) = project("talk-locked-bed", no_models());
    seed(&s);
    let speech = s.project().tracks[0].clips[0].clone();
    let src = speech.source.path().unwrap().to_string();
    let mut music = speech;
    music.id = "bed-clip".into();
    music.start = 8_000_000;
    music.src_out = 1_000_000;
    music.source = Source::Audio { path: "music.wav".into(), duration: None, stream: None };
    assert_eq!(s.mark_auto(Some(&src), 0.7).unwrap().data["lockedAudio"], false);
    let set = |path: &str, value: bool| Op::SetTrack { track: "bed".into(), path: path.into(), value: json!(value) };
    s.apply(&[
        Op::AddTrack { id: Some("bed".into()), kind: TrackKind::Audio, at: None, name: "配乐".into() },
        Op::AddClip { track: "bed".into(), clip: music },
        set("/locked", true),
    ], "锁定配乐").unwrap();
    let script = s.read_talk(Some(&src)).unwrap().data;
    assert_eq!(script["lockedAudio"], true);
    assert_eq!(script["locked"], false);
    s.apply(&[set("/locked", false), set("/muted", true), set("/locked", true)], "配乐静音").unwrap();
    assert_eq!(s.read_talk(Some(&src)).unwrap().data["lockedAudio"], false);
    s.cut_talk(Some(&src)).unwrap();
    assert_eq!(s.project().tracks.iter().find(|t| t.id.as_str() == "bed").unwrap().clips[0].start, 8_000_000);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn 规则剪口播_刀口跟现版一样_字幕跟着() {
    let (mut s, dir) = project("rules", no_models());
    seed(&s);
    let read = s.read_talk(None).unwrap();
    assert!(read.lines[0].contains("行"), "{}", read.text());
    let marked = s.mark_auto(None, 0.7).unwrap();
    assert_eq!(marked.data["places"], 6, "{}", marked.text());
    let before = to_secs(yunxin_core::duration(s.project()));
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = seen.clone();
    s.on_change = Some(Box::new(move |c: &yunxin_engine::Change| keep.lock().unwrap().push((c.ops.len(), c.notes.to_vec()))));
    let cut = s.cut_talk(None).unwrap();
    let (n, notes) = seen.lock().unwrap()[0].clone();
    assert_eq!(n, 6);
    assert!(notes.iter().all(|x| !x.is_empty()), "{notes:?}");
    assert!(notes.iter().any(|x| x.contains("重说，留第3行")), "{notes:?}");
    assert!(notes.iter().any(|x| x.contains("停顿")), "{notes:?}");
    s.on_change = None;
    let ranges: Vec<(f64, f64)> = serde_json::from_value(cut.data["ranges"].clone()).unwrap();
    assert_eq!(ranges, EXPECTED);
    assert!((cut.data["seconds"].as_f64().unwrap() - 11.58).abs() < 0.005, "{}", cut.text());
    let after = to_secs(yunxin_core::duration(s.project()));
    assert!((before - after - 11.58).abs() < 0.01, "{before} → {after}");
    assert_eq!(s.project().tracks[0].clips.len(), 7, "切成 7 段，首尾相接");
    assert_eq!(s.read_talk(None).unwrap().data["places"], 0);
    assert!(s.cut_talk(None).unwrap_err().message.contains("已经剪掉"));

    let caps = s.captions(None).unwrap();
    let cues = caps.data["cues"].as_u64().unwrap();
    assert!(cues >= 5, "{}", caps.text());
    let track = s.project().tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap();
    assert_eq!(track.clips.len() as u64, cues);
    let all: String = track.clips.iter().map(|c| match &c.source { Source::Cue(q) => q.text.clone(), _ => String::new() }).collect();
    let first: String = read.data["lines"][0]["text"].as_str().unwrap().chars().filter(|c| c.is_alphanumeric()).collect();
    assert_eq!(first.chars().count(), 12);
    assert!(all.chars().filter(|c| c.is_alphanumeric()).take(12).eq(first.chars()), "字幕开头跟剪前的第一行不一致");
    assert!(!all.contains("呃"), "剪掉的语气词不该在字幕里：{all}");
    assert!(track.clips.iter().all(|c| c.end() <= yunxin_core::duration(s.project()) + 1));
    s.captions(None).unwrap();
    assert_eq!(s.project().tracks.iter().filter(|t| t.kind == TrackKind::Caption).count(), 1);

    let mut again = Session::open(&dir, no_models()).unwrap();
    assert_eq!(again.project(), s.project());
    again.undo().unwrap();
    again.undo().unwrap();
    assert_eq!(again.undo().unwrap().as_deref(), Some("剪口播"));
    assert!((to_secs(yunxin_core::duration(again.project())) - before).abs() < 0.001);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn one_click_at_300_steps_is_one_undo_even_after_reopen_and_manual_edits() {
    let (mut s, dir) = project("oneclick-limit", no_models());
    seed(&s);
    let name = |n: usize| Op::SetProject { path: "/name".into(), value: n.to_string().into() };
    for n in 1..300 {
        s.editor.apply(&[name(n)], "改名").unwrap();
    }
    assert_eq!(s.editor.depth(), 300);
    let start = s.project().clone();
    s.one_click(&OneClick { fields: json!({ "title": "口播", "music": false }), ..Default::default() }, None, &Reporter::silent()).unwrap();
    assert_eq!((s.editor.depth(), s.editor.undo_label()), (300, Some("一键成片")));
    s.apply(&[name(301)], "改名").unwrap();
    drop(s);
    let mut reopened = Session::open(&dir, no_models()).unwrap();
    assert_eq!(reopened.undo_one_click().unwrap(), 2);
    assert_eq!(reopened.project(), &start);
    assert_eq!(reopened.editor.depth(), 298);
    assert!(reopened.undo_one_click().is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn 一键成片_规则_有配乐会变小_能整个撤回() {
    let (mut s, dir) = project("oneclick", no_models());
    let lib = dir.join("library");
    std::fs::create_dir_all(lib.join("music")).unwrap();
    let tone: Vec<_> = (0..24_000 * 45).map(|i| 0.1 * (std::f32::consts::TAU * 440.0 * i as f32 / 24_000.0).sin()).collect();
    std::fs::write(lib.join("music/tone.wav"), yunxin_ai::tts::wav::encode(&tone)).unwrap();
    std::fs::write(lib.join("index.json"), json!({ "music": [{
        "id": "music/tone", "file": "tone.wav", "license": "CC0-1.0", "mood": "温暖", "seconds": 45, "name": "测试音"
    }] }).to_string()).unwrap();
    s.config.library_dir = Some(lib);
    seed(&s);
    let start = s.project().clone();
    let got = s.one_click(&OneClick { kind: "koubo".into(), fields: json!({ "title": "怎么租车最划算" }), ..Default::default() }, None, &Reporter::silent()).unwrap();
    let text = got.text();
    assert_eq!(got.data["cuts"], 6, "{text}");
    assert!(text.contains("标题「怎么租车最划算」"), "{text}");
    let p = s.project();
    assert!(p.tracks.iter().any(|t| t.kind == TrackKind::Caption && !t.clips.is_empty()));
    let pack = p.tracks.iter().position(|t| t.name == "口播包装").expect("有口播包装轨");
    let tpl = &p.tracks[pack].clips[0];
    assert!(matches!(&tpl.source, Source::Template { template, params, .. } if template == "make:talk" && params["make"]["input"]["texts"]["title"] == "怎么租车最划算"), "{:?}", tpl.source);
    assert!(pack < p.tracks.iter().position(|t| t.kind == TrackKind::Caption).unwrap(), "包装在字幕下面");
    assert!(text.contains("进度条"), "{text}");
    let music: Vec<_> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.name.starts_with("配乐《")).collect();
    assert!(!music.is_empty(), "{text}");
    assert!(music[0].keyframes.contains_key(&yunxin_core::Prop::Volume), "说话时变小");
    assert!(music.iter().map(|c| c.end()).max().unwrap() >= yunxin_core::duration(p) - 1);
    s.one_click(&OneClick { kind: "koubo".into(), ..Default::default() }, None, &Reporter::silent()).unwrap();
    assert_eq!(s.project().tracks.iter().filter(|t| t.name == "配乐").count(), 1);
    assert_eq!(s.project().tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(&c.source, Source::Template { template, .. } if template == "make:talk")).count(), 1, "包装换掉不叠");
    assert_eq!(s.editor.undo_label(), Some("一键成片"));
    s.undo_one_click().unwrap();
    assert_eq!(s.project(), &start);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 局部字幕_多选一次写入_保留其他字幕样式翻译和逐字时间() {
    let dir = fresh("captions-selection");
    let mut s = Session::create(&dir, "分段字幕", no_models()).unwrap();
    let path = "assets/speech.mp4";
    std::fs::write(dir.join(path), b"speech").unwrap();
    let video = Source::Video { path: path.into(), duration: Some(41_000_000) };
    let clip = yunxin_core::Clip::new("speech".into(), video, 0, 0, 41_000_000);
    s.apply(&[Op::AddClip { track: s.project().tracks[0].id.clone(), clip }], "放口播").unwrap();
    seed(&s);
    let r = Reporter::silent();
    let first = s.project().tracks[0].clips[0].id.clone();
    let cue = |id: &str, start| Op::AddCue {
        track: "cap".into(), id: Some(id.into()),
        cue: yunxin_core::CueInput {
            start, end: start + 1_000_000, text: "原文".into(), second: Some("Original".into()),
            words: vec![yunxin_core::WordTime { text: "原文".into(), start: start + 150_000, end: start + 900_000 }],
        },
    };
    s.apply(&[
        Op::Split { clip: first.clone(), at: 28_000_000 },
        Op::Split { clip: first.clone(), at: 12_000_000 },
        Op::AddTrack { kind: TrackKind::Caption, name: "口播字幕".into(), at: None, id: Some("cap".into()) },
        cue("left", 1_000_000), cue("kept", 15_000_000), cue("right", 32_000_000),
        Op::Set { clip: "kept".into(), path: "/caption_style".into(), value: json!(yunxin_core::CaptionStyle::default()) },
        Op::Set { clip: "kept".into(), path: "/caption_style/text/size".into(), value: json!(68.0) },
    ], "准备分段字幕").unwrap();
    let before = s.project().clone();
    let last = before.tracks[0].clips[2].id.clone();
    let clips = json!([last, first]);
    for bad in [json!({"clips": []}), json!({"clip": ""}), json!({"clip": first, "clips": clips}), json!({"clips": [first, "gone"]})] {
        assert!(s.run("yunxin.talk-captions", &bad, &r).is_err());
        assert_eq!(s.project(), &before);
    }
    let data = s.run("yunxin.talk-captions", &json!({"clips": clips}), &r).unwrap().data;
    let caption = |s: &Session| s.project().tracks.iter().find(|t| t.id.as_str() == "cap").unwrap().clips.clone();
    let original = before.tracks.iter().find(|t| t.id.as_str() == "cap").unwrap().clips[1].clone();
    let made = caption(&s);
    assert_eq!(data["cueIds"].as_array().unwrap().len(), made.len() - 1);
    assert_eq!(made.iter().filter(|c| c.start < 28_000_000 && c.end() > 12_000_000).collect::<Vec<_>>(), vec![&original]);
    assert!(made.iter().all(|c| !matches!(c.id.as_str(), "left" | "right")));
    assert_eq!(s.project().tracks[0], before.tracks[0]);
    let mut reopened = Session::open(&dir, no_models()).unwrap();
    assert_eq!(caption(&reopened), made);
    reopened.undo().unwrap();
    assert_eq!(reopened.project(), &before);
    reopened.redo().unwrap();
    assert_eq!(caption(&reopened), made);
    reopened.brain = Some(Box::new(Translator));
    let ids = &data["cueIds"];
    reopened.run("yunxin.talk-two", &json!({"cueIds": ids}), &r).unwrap();
    assert!(caption(&reopened).contains(&original));
    reopened.run("yunxin.talk-two", &json!({"cueIds": ids, "off": true}), &r).unwrap();
    assert_eq!(caption(&reopened), made);
    let mut script = String::new();
    for c in &made {
        if let Source::Cue(q) = &c.source {
            if c.id != original.id {
                script.push_str(&q.text);
            }
        }
    }
    let dry = reopened.run("yunxin.talk-script", &json!({"text": script, "clips": clips, "dry": true}), &r).unwrap().data;
    let confirm = json!({"text": script, "clips": clips, "planId": dry["planId"]});
    assert!(dry["planId"].is_string());
    let mut wrong = confirm.clone();
    wrong["text"] = json!(format!("{script}改稿"));
    assert!(reopened.run("yunxin.talk-script", &wrong, &r).is_err());
    reopened.apply(&[Op::SetProject { path: "/name".into(), value: json!("更新的草稿") }], "改名").unwrap();
    assert!(reopened.run("yunxin.talk-script", &confirm, &r).is_err());
    assert_eq!(caption(&reopened), made);
    let fresh = reopened.run("yunxin.talk-script", &json!({"text": script, "clips": clips, "dry": true}), &r).unwrap().data;
    let done = reopened.run("yunxin.talk-script", &json!({"text": script, "clips": clips, "planId": fresh["planId"]}), &r).unwrap().data;
    assert_eq!(done["cues"], fresh["cues"]);
    assert!(caption(&reopened).contains(&original));
    reopened.undo().unwrap();
    assert_eq!(caption(&reopened), made);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 照稿子出字幕_双语字幕_没ai说要ai() {
    let (mut s, dir) = project("script", no_models());
    seed(&s);
    let r = Reporter::silent();
    let read = s.read_talk(None).unwrap();
    let said: Vec<String> = read.data["lines"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap().to_string()).collect();
    assert!(said.concat().contains("云新"), "{said:?}");
    let script = said.join("\n").replace("云新", "云鑫");
    let got = s.run("yunxin.talk-script", &json!({ "text": script }), &r).unwrap();
    assert!(got.data["ratio"].as_f64().unwrap() > 0.8, "{}", got.text());
    let cap = |s: &Session| -> String {
        let t = s.project().tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap();
        t.clips.iter().map(|c| match &c.source { Source::Cue(q) => q.text.clone(), _ => String::new() }).collect()
    };
    assert!(cap(&s).contains("云鑫") && !cap(&s).contains("云新"), "{}", cap(&s));
    let wrong = s.run("yunxin.talk-script", &json!({ "text": "今天天气不错，我们去公园散步，顺便买点水果回家。" }), &r).unwrap_err();
    assert!(wrong.message.contains("对不上"), "{}", wrong.message);
    assert!(s.run("yunxin.talk-script", &json!({ "text": " " }), &r).is_err());

    let before = s.project().clone();
    let no = s.run("yunxin.talk-two", &json!({}), &r).unwrap_err();
    assert!(no.message.starts_with("需要 AI"), "{}", no.message);
    assert_eq!(s.project(), &before);
    s.brain = Some(Box::new(Translator));
    let two = s.run("yunxin.talk-two", &json!({}), &r).unwrap();
    assert_eq!(two.data["to"], "en", "{}", two.text());
    let cues = |s: &Session| s.project().tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap().clips.iter().map(|c| match &c.source { Source::Cue(q) => (c.id.0.clone(), q.text.clone(), q.second.clone()), _ => panic!() }).collect::<Vec<_>>();
    assert!(cues(&s).iter().all(|(_, t, two)| two.as_deref() == Some(&*format!("EN {}", t.chars().count()))), "{:?}", cues(&s));
    s.run("yunxin.talk-two", &json!({ "off": true }), &r).unwrap();
    assert!(cues(&s).iter().all(|c| c.2.is_none()));
    s.brain = None;
    let (id, text, _) = cues(&s)[0].clone();
    let lines = json!([{ "id": id, "text": text, "two": "Hello  there" }, { "id": id, "text": "改过的字", "two": "x" }]);
    assert_eq!(s.run("yunxin.talk-two", &json!({ "lines": lines }), &r).unwrap().data["cues"], 1);
    assert_eq!(cues(&s)[0].2.as_deref(), Some("Hello there"));
    assert!(s.run("yunxin.talk-two", &json!({ "lines": [{ "id": id, "text": "对不上", "two": "x" }] }), &r).unwrap_err().message.contains("对不上"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 没ai的口播一键成片_按规则剪_标题只用填的() {
    let (mut s, dir) = project("noai", no_models());
    seed(&s);
    let r = Reporter::silent();
    let start = s.project().clone();
    let got = s.run("yunxin.one-click", &json!({ "kind": "koubo", "ask": false, "fields": { "title": "租车怎么最划算", "music": false } }), &r).unwrap();
    let text = got.text();
    assert!(got.data.get("ask").is_none(), "ask:false 不交题：{text}");
    assert_eq!(got.data["cuts"], 6, "{text}");
    assert!(text.contains("标题「租车怎么最划算」") && text.contains("没设 AI"), "{text}");
    assert_eq!(got.data["keywords"], 0, "没 AI 不编重点词");
    s.run("yunxin.auto-undo", &json!({}), &r).unwrap();
    assert_eq!(s.project(), &start);
    let bare = s.run("yunxin.one-click", &json!({ "kind": "koubo", "ask": false, "fields": { "music": false } }), &r).unwrap();
    assert!(bare.text().contains("没想标题") && bare.data["title"] == "", "{}", bare.text());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 逐字稿_改字记进替换表_清掉标记_照稿子先看看() {
    let words = std::env::temp_dir().join(format!("yx-engine-words-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&words);
    let (mut s, dir) = project("transcript", Config { words_file: Some(words.clone()), ..no_models() });
    seed(&s);
    let r = Reporter::silent();
    let rows = s.read_talk(None).unwrap().data["lines"].as_array().unwrap().clone();
    let row = rows.iter().find(|l| l["text"].as_str().unwrap().contains("云新")).expect("有听成云新的一行");
    let n = row["line"].as_u64().unwrap();
    let fixed = row["text"].as_str().unwrap().replace("云新", "云鑫");
    let got = s.run("yunxin.talk-fix", &json!({ "line": n, "text": fixed, "remember": true }), &r).unwrap();
    assert!(got.lines[0].contains("记住了") && got.lines[0].contains("「云新」→「云鑫」"), "{}", got.text());
    let table: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&words).unwrap()).unwrap();
    assert_eq!(table["云新"], "云鑫", "{table}");
    s.run("yunxin.talk-fix", &json!({ "line": n, "text": "" }), &r).unwrap();
    let again = s.read_talk(None).unwrap();
    let line = again.data["lines"].as_array().unwrap().iter().find(|l| l["line"] == n).unwrap()["text"].as_str().unwrap().to_string();
    assert!(line.contains("云鑫") && !line.contains("云新"), "{line}");
    s.run("yunxin.talk-fix", &json!({ "line": 1, "text": "大家好我是小王" }), &r).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&words).unwrap()).unwrap(), table);

    assert_eq!(s.mark_auto(None, 0.7).unwrap().data["places"], 6);
    let cleared = s.run("yunxin.talk-mark", &json!({ "clear": true }), &r).unwrap();
    assert_eq!(cleared.data["places"], 0, "{}", cleared.text());
    assert_eq!(s.run("yunxin.talk-mark", &json!({ "cuts": [] }), &r).unwrap().data["places"], 6, "老的：空 cuts 还是按规则标");

    let script = s.read_talk(None).unwrap().data["lines"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap().to_string()).collect::<Vec<_>>().join("\n");
    let dry = s.run("yunxin.talk-script", &json!({ "text": script, "dry": true }), &r).unwrap();
    assert_eq!(dry.data["dry"], true);
    assert!(dry.data["cues"].as_u64().unwrap() >= 5 && dry.data["ratio"].as_f64().unwrap() > 0.8, "{}", dry.text());
    assert!(dry.data["missed"].is_array() && dry.data["extra"].is_array());
    assert!(s.project().tracks.iter().all(|t| t.kind != TrackKind::Caption), "dry 不放字幕");
    let real = s.run("yunxin.talk-script", &json!({ "text": script }), &r).unwrap();
    assert_eq!(real.data["cues"], dry.data["cues"], "看到的就是放上去的");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_file(&words).unwrap();
}

struct Translator;
impl yunxin_engine::Brain for Translator {
    fn koubo(&self, _: &[yunxin_ai::brain::Line]) -> Result<yunxin_ai::brain::Plan, String> {
        Err("不会".into())
    }
    fn translate(&self, lines: &[String], to: talk::two::Lang) -> Result<Vec<String>, String> {
        assert_eq!(to, talk::two::Lang::En);
        Ok(lines.iter().map(|l| format!("EN {}", l.chars().count())).collect())
    }
}

#[test]
fn 外面的ai来想_先交题_带回答再做() {
    let (mut s, dir) = project("ask", no_models());
    seed(&s);
    let r = Reporter::silent();
    let asked = s.run("yunxin.one-click", &json!({ "kind": "koubo" }), &r).unwrap();
    assert!(asked.data["ask"]["prompt"].as_str().is_some_and(|p| !p.is_empty()));
    assert_eq!(s.project().tracks[0].clips.len(), 1, "交题时什么都没剪");
    let answer = json!({ "cuts": [{ "line": 2, "kind": "retake", "reason": "重说，留第3行", "sure": true }], "title": "租车省钱办法", "sub": "", "keywords": [], "chapters": [] }).to_string();
    let done = s.run("yunxin.one-click", &json!({ "kind": "koubo", "answer": answer, "fields": { "music": false } }), &r).unwrap();
    assert!(done.text().contains("标题「租车省钱办法」"), "{}", done.text());
    assert!(done.data["cuts"].as_u64().unwrap() >= 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 真听一遍_剪出来跟现版差不多() {
    let config = Config::from_env();
    let Some(root) = config.speech_dir.clone().filter(|d| asr::model_dir(d).exists()) else {
        skipped("没有语音识别模型（真听一遍_剪出来跟现版差不多）");
        return;
    };
    let _ = root;
    let (mut s, dir) = project("real", config);
    let t = std::time::Instant::now();
    let heard = s.listen(None, false, &Reporter::silent()).unwrap();
    eprintln!("听了 {:.1} 秒", t.elapsed().as_secs_f64());
    assert!(heard.text().contains("大家好"), "{}", heard.text());
    s.mark_auto(None, 0.7).unwrap();
    let cut = s.cut_talk(None).unwrap();
    let secs = cut.data["seconds"].as_f64().unwrap();
    eprintln!("{}", cut.text());
    assert_eq!(cut.data["cuts"], 6, "{}", cut.text());
    assert!((secs - 11.6).abs() < 0.3, "删了 {secs} 秒");
    assert!(s.captions(None).unwrap().data["cues"].as_u64().unwrap() >= 5);
    let t = std::time::Instant::now();
    s.listen(None, false, &Reporter::silent()).unwrap();
    assert!(t.elapsed().as_secs_f64() < 5.0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 工具_一套十六个_两个门() {
    let dir = fresh("tools");
    let s = Session::create(&dir, "", no_models()).unwrap();
    let one = yunxin_engine::OneSession::new(s);
    let mut tools = yunxin_engine::agent_tools(one.clone());
    let specs = yunxin_ai::Editor::tools(&tools);
    assert_eq!(specs.len(), 16, "跟 MCP 同一套");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut call = |name: &str, args: serde_json::Value| rt.block_on(yunxin_ai::Editor::call(&mut tools, name, args));
    let b = call("jianji_brief", json!({}));
    assert!(b.ok && b.text.contains("主轨"), "{}", b.text);
    let add = json!({ "ops": [{ "op": "add_track", "kind": "text", "id": "tx" }, { "op": "add_clip", "track": "tx", "clip": { "source": { "type": "text", "text": "你好" }, "start": 0, "src_out": 2000000 } }], "notes": ["加轨", "加字"] });
    let got = call("jianji_timeline", add);
    assert!(got.ok && got.text.contains("新建"), "{}", got.text);
    assert!(!call("jianji_timeline", json!({ "ops": [{ "op": "patch" }] })).ok);
    let look = call("jianji_look", json!({ "times": [1.0] }));
    assert!(look.ok && look.data["images"] == 1, "{}", look.text);
    let ex = call("jianji_export", json!({}));
    assert!(ex.ok && ex.text.contains("导出好了"), "{}", ex.text);
    assert!(call("jianji_undo", json!({})).text.contains("撤销了"));
    let acts = call("jianji_actions", json!({}));
    assert!(acts.text.contains("yunxin.pic-mask"), "{}", acts.text);
    assert!(!call("jianji_nope", json!({})).ok);
    assert!(one.session().run("yunxin.make-voice", &json!({ "text": "你好" }), &Reporter::silent()).unwrap_err().message.contains("配音还没设置好"));
    let _ = one.session().apply(&[Op::AddMarker { at: 0, label: "x".into(), id: None }], "标记");
    std::fs::remove_dir_all(&dir).unwrap();
}



struct FakeSpeaker {
    fallback: bool,
}
impl yunxin_engine::Speaker for FakeSpeaker {
    fn voices(&self) -> yunxin_core::Result<Vec<serde_json::Value>> {
        Ok(vec![json!({ "id": "say:Tingting", "name": "电脑声音 婷婷" })])
    }
    fn speak(&self, req: &yunxin_ai::tts::VoiceRequest, _: &Reporter) -> yunxin_core::Result<(yunxin_ai::tts::Speech, Option<String>)> {
        let lines = yunxin_ai::tts::sentences(&req.text);
        let pcm = vec![0f32; 24_000 * lines.len()];
        let sentences: Vec<yunxin_ai::tts::Cue> = lines.iter().enumerate().map(|(i, t)| yunxin_ai::tts::Cue { from: i as f64, to: i as f64 + 0.9, text: t.clone() }).collect();
        let cues = sentences.iter().flat_map(yunxin_ai::tts::caption_lines).collect();
        let speech = yunxin_ai::tts::Speech { wav: yunxin_ai::tts::wav::encode(&pcm), seconds: lines.len() as f64, sentences, cues, missed: vec![], engine: "say".into(), voice: "Tingting".into() };
        Ok((speech, self.fallback.then(|| "这次是电脑自带的声音，不是真人声：没网".to_string())))
    }
}

#[test]
fn ai配音_放上配音轨_按句出字幕_不要字幕就不写() {
    let dir = fresh("voice");
    let mut s = Session::create(&dir, "", no_models()).unwrap();
    let r = Reporter::silent();
    assert!(s.make_voices().unwrap_err().message.contains("配音"));
    s.speaker = Some(Box::new(FakeSpeaker { fallback: true }));
    assert!(s.run("yunxin.make-voices", &json!({}), &r).unwrap().text().contains("say:Tingting"));
    let got = s.run("yunxin.make-voice", &json!({ "text": "大家好。一天只要八十八块，押金全退，随时可以来取车哦！" }), &r).unwrap();
    assert!(got.text().contains("这次是电脑自带的声音"), "说明要转告：{}", got.text());
    let p = s.project();
    let dub = p.tracks.iter().find(|t| t.name == "配音").unwrap();
    assert_eq!((dub.clips[0].start, dub.clips[0].len()), (0, 2_000_000));
    let cap = p.tracks.iter().find(|t| t.name == "配音字幕").unwrap();
    assert!(cap.clips.len() >= 3, "长句在逗号处分开");
    assert!(cap.clips.iter().all(|c| c.end() <= 2_000_000));
    let cues = cap.clips.len();
    let files_before = std::fs::read_dir(dir.join("assets/云鑫/配音")).unwrap().count();
    s.run("yunxin.make-voice", &json!({ "text": "欢迎光临。", "captions": false }), &r).unwrap();
    let p = s.project();
    let dub = p.tracks.iter().find(|t| t.name == "配音").unwrap();
    assert_eq!(dub.clips[1].start, 2_000_000);
    assert_eq!(p.tracks.iter().find(|t| t.name == "配音字幕").unwrap().clips.len(), cues);
    assert_eq!(std::fs::read_dir(dir.join("assets/云鑫/配音")).unwrap().count(), files_before + 1, "只多一个声音文件");
    s.undo().unwrap();
    assert_eq!(s.project().tracks.iter().find(|t| t.name == "配音").unwrap().clips.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 两条时间线_各自生成字幕_自己起的轨道id不跟别的时间线撞() {
    let (mut s, dir) = project("two-timelines", no_models());
    seed(&s);
    let r = Reporter::silent();
    let mut talk = s.project().tracks[0].clips[0].clone();
    s.run("yunxin.talk-captions", &json!({}), &r).unwrap();
    s.run("yunxin.timeline-new", &json!({ "name": "B" }), &r).unwrap();
    let main = s.project().tracks.iter().find(|t| t.main).unwrap().id.clone();
    talk.id = Default::default();
    s.apply(&[Op::AddClip { track: main, clip: talk }], "放口播").unwrap();
    let got = s.run("yunxin.talk-captions", &json!({}), &r).unwrap_or_else(|e| panic!("第二条时间线上生成字幕：{}", e.message));
    assert!(got.data["cues"].as_u64().unwrap() > 0, "{}", got.text());
    assert!(s.project().tracks.iter().any(|t| t.kind == TrackKind::Caption));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn retry_one_click_after_failure_preserves_draft_and_undo_history() {
    let dir = fresh("retry-assembly");
    let mut s = Session::create(&dir, "接着做", no_models()).unwrap();
    let files = s.import(&[sample()], false).unwrap();
    let before = s.project().clone();
    let input = OneClick { kind: "koubo".into(), files: files.clone(), fields: json!({ "music": false }), ask: false, ..Default::default() };
    assert!(s.one_click(&input, None, &Reporter::silent()).is_err(), "没有听写模型应在放入视频之后中止");
    assert_eq!(s.project(), &before);
    assert_eq!(s.editor.depth(), 0);
    let mut resumed = Session::open(&dir, no_models()).unwrap();
    assert_eq!(resumed.project(), &before);
    resumed.place_videos(&files).unwrap();
    seed(&resumed);
    resumed.undo().unwrap();
    let made = resumed.one_click(&input, None, &Reporter::silent()).unwrap();
    assert_eq!(made.data["cuts"], 6);
    resumed.undo().unwrap();
    assert_eq!(resumed.project(), &before);
    std::fs::remove_dir_all(dir).unwrap();
}
