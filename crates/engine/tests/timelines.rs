
use serde_json::{json, Value};
use std::path::PathBuf;
use yunxin_core::{Clip, Color, Id, Op, Reporter, Source};
use yunxin_engine::{Config, Session};

const S: i64 = 1_000_000;

fn fresh(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-tl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d, name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    (s, d)
}
fn run(s: &mut Session, name: &str, input: Value) -> yunxin_engine::Reply {
    s.run(name, &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{name} {input}：{}", e.message))
}
fn solid(color: [u8; 4], len: i64) -> Clip {
    Clip::new(Id::default(), Source::Solid { color: Color(color) }, 0, 0, len)
}
fn main_track(s: &Session) -> Id {
    s.project().tracks.iter().find(|t| t.main).unwrap().id.clone()
}
fn active(r: &yunxin_engine::Reply) -> String {
    r.data["timelines"].as_array().unwrap().iter().find(|t| t["active"] == true).unwrap()["name"].as_str().unwrap().to_string()
}

#[test]
fn 功能表里的时间线功能_真跑() {
    let (mut s, dir) = fresh("功能");
    let t = main_track(&s);
    s.apply(&[Op::AddClip { track: t, clip: solid([200, 0, 0, 255], 2 * S) }], "红").unwrap();
    let r = run(&mut s, "yunxin.timeline-new", json!({ "name": "竖版预告" }));
    assert_eq!((active(&r).as_str(), r.data["timelines"].as_array().unwrap().len()), ("竖版预告", 2));
    assert!(r.lines[0].contains("竖版预告"));
    let t = main_track(&s);
    s.apply(&[Op::AddClip { track: t, clip: solid([0, 0, 200, 255], S) }], "蓝").unwrap();
    let b = s.brief();
    assert!(b.contains("2 条时间线") && b.contains("「竖版预告」（眼前这条）"), "{b}");
    let r = run(&mut s, "yunxin.timeline-switch", json!({ "timeline": "时间线01" }));
    assert_eq!(active(&r), "时间线01");
    assert_eq!(yunxin_core::duration(s.project()), 2 * S);
    run(&mut s, "yunxin.timeline-rename", json!({ "name": "横版" }));
    let r = run(&mut s, "yunxin.timeline-copy", json!({ "timeline": "横版" }));
    assert_eq!(active(&r), "横版 副本");
    let r = run(&mut s, "yunxin.timeline-move", json!({ "timeline": "横版 副本", "to": 0 }));
    let order: Vec<&str> = r.data["timelines"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(order, ["横版 副本", "横版", "竖版预告"]);
    let r = run(&mut s, "yunxin.timeline-nest", json!({ "timeline": "竖版预告" }));
    let id = r.data["created"].as_array().unwrap().last().unwrap().as_str().unwrap().to_string();
    let c = yunxin_core::query::find_clip(s.project(), &id.as_str().into()).unwrap().1;
    assert_eq!((c.start, c.len(), c.timeline.is_some()), (2 * S, S, true));
    run(&mut s, "yunxin.timeline-delete", json!({ "timeline": "横版" }));
    assert_eq!(s.project().timelines.len(), 2);
    let before = s.project().clone();
    let e = s.run("yunxin.timeline-switch", &json!({ "timeline": "没有这条" }), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("有的是"), "{}", e.message);
    assert!(s.run("yunxin.timeline-switch", &json!({}), &Reporter::silent()).unwrap_err().message.contains("timeline"));
    assert!(s.run("yunxin.timeline-new", &json!({ "nmae": "x" }), &Reporter::silent()).is_err());
    assert_eq!(s.project(), &before);
    drop(s);
    let mut s = Session::open(&dir, Config::from_env()).unwrap();
    assert_eq!(s.project(), &before);
    let mut n = 0;
    while !s.project().timelines.is_empty() {
        assert!(s.undo().unwrap().is_some(), "撤到新建时间线之前");
        n += 1;
    }
    assert_eq!(n, 8, "新建、蓝、切换、改名、复制、调顺序、放进来、删，一步一步撤");
    assert_eq!(yunxin_core::duration(s.project()), 2 * S, "回到只有一条、红色 2 秒的样子");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 导出别的时间线_不用切过去() {
    let (mut s, dir) = fresh("导出");
    let t = main_track(&s);
    s.apply(&[Op::SetProject { path: "/stage/width".into(), value: json!(360) }, Op::SetProject { path: "/stage/height".into(), value: json!(640) }], "小画布").unwrap();
    s.apply(&[Op::AddClip { track: t, clip: solid([200, 0, 0, 255], 2 * S) }], "红 2 秒").unwrap();
    run(&mut s, "yunxin.timeline-new", json!({ "name": "短的" }));
    let t = main_track(&s);
    s.apply(&[Op::AddClip { track: t, clip: solid([0, 0, 200, 255], S) }], "蓝 1 秒").unwrap();
    run(&mut s, "yunxin.timeline-switch", json!({ "timeline": "时间线01" }));
    let before = s.project().clone();
    let r = run(&mut s, "yunxin.timeline-export", json!({ "timeline": "短的" }));
    assert!(r.lines[0].contains("短的"), "{:?}", r.lines);
    let file = PathBuf::from(r.data["file"].as_str().unwrap());
    assert!(file.file_name().unwrap().to_string_lossy().contains("-短的"), "文件名带上时间线的名字：{}", file.display());
    assert_eq!((r.data["from"].as_i64(), r.data["to"].as_i64()), (Some(0), Some(S)), "导的是 1 秒的那条");
    assert!(!r.lines.iter().any(|l| l.starts_with('✗')), "导完查过：{:?}", r.lines);
    assert_eq!(s.project(), &before, "没切过去，草稿没变");
    let r = run(&mut s, "yunxin.timeline-export", json!({ "timeline": "时间线01", "to": 1.0 }));
    assert_eq!(r.data["to"].as_i64(), Some(S));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}


fn put_wav(s: &mut Session, name: &str, x: &[f32]) -> Id {
    let rel = format!("assets/{name}.wav");
    std::fs::write(s.abs(&rel), yunxin_ai::tts::wav::encode(x)).unwrap();
    let source = s.source_of(&rel).unwrap();
    let len = source.duration().unwrap();
    let tid = Id::from(format!("a-{name}").as_str());
    let ops = [Op::AddTrack { kind: yunxin_core::TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) }, Op::AddClip { track: tid, clip: Clip::new(Id::default(), source, 0, 0, len) }];
    s.apply(&ops, "放声音").unwrap()[1].clone()
}
fn talking(seconds: f64) -> Vec<f32> {
    (0..(seconds * 24_000.0) as usize).map(|i| { let t = i as f64 / 24_000.0; (if t % 1.0 < 0.5 { 0.5 } else { 0.0005 } * (2.0 * std::f64::consts::PI * 400.0 * t).sin()) as f32 }).collect()
}
fn tone(seconds: f64, hz: f32) -> Vec<f32> {
    (0..(seconds * 24_000.0) as usize).map(|i| 0.2 * (i as f32 * 2.0 * std::f32::consts::PI * hz / 24_000.0).sin()).collect()
}
fn drums(bpm: f64, seconds: usize) -> Vec<f32> {
    let p = 60.0 / bpm;
    (0..seconds * 24_000)
        .map(|i| {
            let t = i as f64 / 24_000.0;
            let k = ((t - 0.25) % p + p) % p;
            if t < 0.25 {
                return 0.0;
            }
            (0.9 * (2.0 * std::f64::consts::PI * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp()) as f32
        })
        .collect()
}
fn clip_now(s: &Session, id: &Id) -> Clip {
    yunxin_core::query::find_clip(s.project(), id).unwrap_or_else(|| panic!("眼前这条时间线上没有 {id}")).1.clone()
}
fn to_a(s: &mut Session) {
    run(s, "yunxin.timeline-switch", json!({ "timeline": "时间线01" }));
}

#[test]
fn 两条时间线_配乐自动变小_乙上用过_回甲还能去掉并还原_复制出来的也认() {
    let (mut s, dir) = fresh("duck");
    put_wav(&mut s, "talk-a", &talking(8.0));
    let bgm = put_wav(&mut s, "bgm-a", &tone(8.0, 330.0));
    let before = s.project().tracks.clone();
    run(&mut s, "yunxin.duck", json!({}));
    let ducked = s.project().tracks.clone();
    run(&mut s, "yunxin.timeline-new", json!({ "name": "B" }));
    put_wav(&mut s, "talk-b", &talking(6.0));
    put_wav(&mut s, "bgm-b", &tone(6.0, 220.0));
    run(&mut s, "yunxin.duck", json!({}));
    to_a(&mut s);
    assert_eq!(s.project().tracks, ducked);
    let got = s.run("yunxin.duck", &json!({ "off": true }), &Reporter::silent()).unwrap_or_else(|e| panic!("回到 A 去掉并还原：{}", e.message));
    assert!(got.text().contains("还原"), "{}", got.text());
    assert_eq!(s.project().tracks, before, "A 回到变小之前");
    run(&mut s, "yunxin.timeline-switch", json!({ "timeline": "B" }));
    assert!(run(&mut s, "yunxin.duck", json!({ "off": true })).text().contains("还原"));
    to_a(&mut s);
    run(&mut s, "yunxin.duck", json!({}));
    run(&mut s, "yunxin.timeline-copy", json!({}));
    assert!(run(&mut s, "yunxin.duck", json!({ "off": true })).text().contains("还原"), "副本认得");
    assert!(!s.project().tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == bgm), "副本的片段是新 id");
    to_a(&mut s);
    assert!(run(&mut s, "yunxin.duck", json!({ "off": true })).text().contains("还原"), "原来那条也还认得");
    assert_eq!(s.project().tracks, before);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn put_png(s: &mut Session, name: &str, color: &str) -> Id {
    let rel = format!("assets/{name}.png");
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={color}:s=96x96"), "-frames:v", "1"]).arg(s.abs(&rel)).status().unwrap().success();
    assert!(ok, "ffmpeg 没画出图");
    let source = s.source_of(&rel).unwrap();
    let t = main_track(s);
    let at = yunxin_core::duration(s.project());
    s.apply(&[Op::AddClip { track: t, clip: Clip::new(Id::default(), source, at, 0, 2 * S) }], "放图").unwrap()[0].clone()
}

#[test]
fn 两条时间线_智能调色_乙上调过_回甲不把自己调的当成用户调的_去掉也找得到() {
    let (mut s, dir) = fresh("color");
    let a = put_png(&mut s, "blue-a", "0x30458a");
    run(&mut s, "yunxin.color-auto", json!({}));
    let graded = clip_now(&s, &a).visual.adjust;
    assert_ne!(graded, Default::default(), "偏蓝发暗的图要调");
    run(&mut s, "yunxin.timeline-new", json!({ "name": "B" }));
    put_png(&mut s, "red-b", "0x8a3a30");
    run(&mut s, "yunxin.color-auto", json!({}));
    to_a(&mut s);
    let got = s.run("yunxin.color-auto", &json!({}), &Reporter::silent()).unwrap_or_else(|e| panic!("回到 A 再调一次：{}", e.message));
    assert!(!got.text().contains("自己调过"), "A 上是智能调色自己调的，不是用户调的：{}", got.text());
    s.run("yunxin.color-auto", &json!({ "off": true }), &Reporter::silent()).unwrap_or_else(|e| panic!("回到 A 去掉：{}", e.message));
    assert_eq!(clip_now(&s, &a).visual.adjust, Default::default(), "A 去干净了");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 两条时间线_卡点特效_乙上加过_回甲再加是换掉_去掉也找得到() {
    let (mut s, dir) = fresh("beatfx");
    let t = main_track(&s);
    let a = s.apply(&[Op::AddClip { track: t, clip: solid([200, 0, 0, 255], 6 * S) }], "红").unwrap()[0].clone();
    put_wav(&mut s, "bgm-a", &drums(120.0, 8));
    run(&mut s, "yunxin.beat-fx", json!({ "fx": "zoom" }));
    let keys = clip_now(&s, &a).keyframes[&yunxin_core::Prop::ScaleX].clone();
    run(&mut s, "yunxin.timeline-new", json!({ "name": "B" }));
    let t = main_track(&s);
    s.apply(&[Op::AddClip { track: t, clip: solid([0, 0, 200, 255], 6 * S) }], "蓝").unwrap();
    put_wav(&mut s, "bgm-b", &drums(100.0, 8));
    run(&mut s, "yunxin.beat-fx", json!({ "fx": "zoom" }));
    to_a(&mut s);
    let got = s.run("yunxin.beat-fx", &json!({ "fx": "zoom" }), &Reporter::silent()).unwrap_or_else(|e| panic!("回到 A 再加一次：{}", e.message));
    assert!(!got.text().contains("没加"), "A 上的是卡点自己打的关键帧：{}", got.text());
    assert_eq!(clip_now(&s, &a).keyframes[&yunxin_core::Prop::ScaleX], keys, "换掉，不叠一层");
    s.run("yunxin.beat-fx", &json!({ "off": true }), &Reporter::silent()).unwrap_or_else(|e| panic!("回到 A 去掉：{}", e.message));
    assert!(!clip_now(&s, &a).keyframes.contains_key(&yunxin_core::Prop::ScaleX), "A 去干净了");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 两条时间线_踩点_乙上踩过_回甲再踩是换掉_挪过的音乐也认() {
    let (mut s, dir) = fresh("beats");
    let music = put_wav(&mut s, "bgm-a", &drums(120.0, 12));
    let count = |s: &Session| s.project().markers.iter().filter(|m| m.label == "节拍").count();
    run(&mut s, "yunxin.beats", json!({ "clip": music.as_str(), "every": 1 }));
    let n = count(&s);
    s.apply(&[Op::Move { clip: music.clone(), start: 2 * S, track: None }], "挪音乐").unwrap();
    run(&mut s, "yunxin.timeline-new", json!({ "name": "B" }));
    let other = put_wav(&mut s, "bgm-b", &drums(100.0, 8));
    run(&mut s, "yunxin.beats", json!({ "clip": other.as_str(), "every": 1 }));
    to_a(&mut s);
    run(&mut s, "yunxin.beats", json!({ "clip": music.as_str(), "every": 1 }));
    assert_eq!(count(&s), n, "上次踩的点换掉，不叠（挪到 2 秒前面的那几个也是）");
    assert!(s.project().markers.iter().all(|m| m.at >= 2 * S - 1_000), "都在挪过以后的音乐上");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}
