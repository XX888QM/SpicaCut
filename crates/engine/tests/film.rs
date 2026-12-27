
mod common;

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::{Reporter, Source, Speed, TrackKind};
use yunxin_engine::{Config, OneClick, Session};

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-film-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn spoken_brand() -> String {
    std::env::var("YX_E2E_SPOKEN_BRAND").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "星河租车".into())
}

fn no_models() -> Config {
    Config { speech_dir: None, face_model: None, ..Config::from_env() }
}

fn ff(out: &Path, input: &str, video_secs: Option<u32>) {
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", input]);
    match video_secs {
        Some(n) => c.args(["-f", "lavfi", "-i", &format!("sine=frequency=330:duration={n}"), "-t", &n.to_string(), "-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac", "-shortest"]),
        None => c.args(["-frames:v", "1"]),
    };
    assert!(c.arg(out).status().unwrap().success(), "造素材失败：{input}");
}

fn with_photos(name: &str) -> (Session, PathBuf, Vec<String>) {
    let dir = fresh(name);
    let mut s = Session::create(&dir, name, no_models()).unwrap();
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let mut files = vec![];
    for (i, pat) in ["testsrc2=size=1200x900", "smptehdbars=size=900x1200", "mandelbrot=size=800x800"].iter().enumerate() {
        let f = src.join(format!("照片{}.png", i + 1));
        ff(&f, pat, None);
        files.push(f);
    }
    let rels = s.import(&files, true).unwrap();
    (s, dir, rels)
}

fn ours(s: &Session, tag: &str) -> Vec<yunxin_core::Clip> {
    s.project().tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(&c.source, Source::Template { template, .. } if template == tag)).cloned().collect()
}

#[test]
fn 模板出片_接在片尾_再做换掉_有画面先问() {
    let (mut s, dir, photos) = with_photos("make");
    let r = Reporter::silent();
    assert!(s.run("yunxin.make-film", &json!({ "template": "product" }), &r).unwrap_err().message.contains("还没填产品名"));
    assert!(s.run("yunxin.make-film", &json!({ "template": "product", "name": "桂花糕", "photos": ["../x.png"] }), &r).unwrap_err().message.contains("找不到"));
    assert!(s.run("yunxin.make-film", &json!({ "template": "nope" }), &r).unwrap_err().message.contains("template"));
    let input = json!({ "template": "product", "theme": "blue", "name": "手工桂花糕", "photos": photos, "points": "现做现卖|每天早上六点出锅\n不加防腐剂", "price": "39.9元", "shop": "星河小铺" });
    let got = s.run("yunxin.make-film", &input, &r).unwrap();
    assert_eq!(got.data["mode"], "append", "{}", got.text());
    assert!(got.lines[0].starts_with("产品介绍做好了") && got.lines[0].contains("没填行动按钮"), "{}", got.text());
    let made = ours(&s, "make:product");
    assert_eq!(made.len(), 1);
    let c = &made[0];
    let Source::Template { params, duration, .. } = &c.source else { panic!() };
    assert_eq!(*duration, Some(c.len()));
    assert!((yunxin_core::to_secs(c.len()) - got.data["seconds"].as_f64().unwrap()).abs() < 1e-3);
    assert_eq!(params["make"]["input"]["photos"][0]["width"], 1200, "照片带真宽高");
    assert_eq!(params["make"]["input"]["photos"][1]["height"], 1200);
    assert!(s.project().tracks[0].clips.iter().any(|x| x.id == c.id), "放在主轨");
    let (_, inst) = yunxin_templates::source::resolve("make:product", params).unwrap();
    assert_eq!(inst.duration, c.len());
    let png = yunxin_engine::glue::frames(&s, &[1.0]).unwrap();
    assert!(png[0].len() > 20_000, "第 1 秒的画面太小，可能是空的：{} 字节", png[0].len());

    let outside = fresh("make-outside");
    std::fs::create_dir_all(&outside).unwrap();
    ff(&outside.join("外面.png"), "testsrc2=size=640x480", None);
    let abs = outside.join("外面.png").to_string_lossy().into_owned();
    let up = format!("../{}/外面.png", outside.file_name().unwrap().to_string_lossy());
    let got = s.run("yunxin.make-film", &json!({ "template": "product", "name": "外面的图", "photos": [abs, up] }), &r).unwrap();
    let c = ours(&s, "make:product")[0].clone();
    let Source::Template { params, .. } = &c.source else { panic!() };
    assert_eq!(params["make"]["input"]["photos"][0]["path"], abs.as_str(), "{}", got.text());
    assert_eq!(params["make"]["input"]["photos"][1]["path"], up.as_str());
    assert_eq!(params["make"]["input"]["photos"][1]["width"], 640, "草稿外面的相对路径也读得到");
    assert!(yunxin_engine::glue::frames(&s, &[1.0]).unwrap()[0].len() > 20_000);
    std::fs::remove_dir_all(&outside).unwrap();

    let outside = fresh("make-two");
    std::fs::create_dir_all(&outside).unwrap();
    let mut abs = vec![];
    for i in 0..11 {
        let f = outside.join(format!("图{i}.png"));
        ff(&f, "testsrc2=size=320x240", None);
        abs.push(f.to_string_lossy().into_owned());
    }
    let got = s.run("yunxin.make-film", &json!({ "template": "product", "name": "两张", "photos": &abs[..2], "mode": "append" }), &r).unwrap();
    assert_eq!(got.data["shots"], json!(["产品-开场", "产品-照片1"]), "{}", got.text());
    assert_eq!(got.data["photos"], json!(&abs[..2]));
    assert!(got.text().contains("用了 2 个照片/视频：图0.png、图1.png"), "{}", got.text());
    let got = s.run("yunxin.make-film", &json!({ "template": "product", "name": "一张", "photos": &abs[..1], "mode": "append" }), &r).unwrap();
    assert!(got.text().contains("只做开场"), "{}", got.text());
    let got = s.run("yunxin.make-film", &json!({ "template": "product", "name": "很多", "photos": abs, "mode": "append" }), &r).unwrap();
    assert_eq!(got.data["photos"].as_array().unwrap().len(), 9);
    assert!(got.text().contains("这几个没用上：图9.png、图10.png"), "{}", got.text());
    let e = s.run("yunxin.make-film", &json!({ "template": "product", "name": "坏", "photos": [abs[0], 5] }), &r).unwrap_err();
    assert!(e.message.contains("photos[1] 要填字或对象"), "{}", e.message);
    s.run("yunxin.make-film", &json!({ "template": "product", "name": "两张", "photos": [{ "path": abs[0] }, { "path": abs[1] }], "mode": "replace" }), &r).unwrap();
    std::fs::remove_dir_all(&outside).unwrap();

    let got = s.run("yunxin.make-film", &json!({ "template": "product", "name": "手工桂花糕（新）", "photos": photos }), &r).unwrap();
    assert_eq!(got.data["mode"], "again");
    let made = ours(&s, "make:product");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].start, 0);
    ff(&dir.join("assets/v.mp4"), "testsrc2=size=320x240:rate=30", Some(2));
    s.place_videos(&["assets/v.mp4".into()]).unwrap();
    let before = s.project().clone();
    let ask = s.run("yunxin.make-film", &json!({ "template": "promo", "title": "开业大酬宾" }), &r).unwrap();
    assert_eq!(ask.data["ask"], true);
    assert_eq!(s.project(), &before);
    let got = s.run("yunxin.make-film", &json!({ "template": "promo", "title": "开业大酬宾", "offers": ["全场八折", "满一百送二十"], "now": "88", "mode": "append" }), &r).unwrap();
    let promo = ours(&s, "make:promo");
    assert_eq!(promo[0].start, before.tracks[0].clips.iter().map(|c| c.end()).max().unwrap(), "{}", got.text());
    s.run("yunxin.make-film", &json!({ "template": "promo", "title": "开业大酬宾", "mode": "replace" }), &r).unwrap();
    let pics: Vec<_> = s.project().tracks.iter().filter(|t| t.kind != TrackKind::Audio).flat_map(|t| &t.clips).collect();
    assert_eq!(pics.len(), 1);
    assert_eq!(pics[0].start, 0);
    s.undo().unwrap();
    assert_eq!(ours(&s, "make:promo").len(), 1);
    assert_eq!(ours(&s, "make:product").len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 口播包装_盖在视频上_字幕下面_再做换掉() {
    let dir = fresh("pack");
    let mut s = Session::create(&dir, "包装", no_models()).unwrap();
    ff(&dir.join("assets/talk.mp4"), "testsrc2=size=360x640:rate=30", Some(8));
    s.place_videos(&["assets/talk.mp4".into()]).unwrap();
    s.apply(&[yunxin_core::Op::AddTrack { kind: TrackKind::Caption, at: None, name: "字幕".into(), id: None }], "字幕轨").unwrap();
    let r = Reporter::silent();
    assert!(s.run("yunxin.make-film", &json!({ "template": "talk", "title": "租车", "keywords": [{ "at": 30.0, "text": "押金全退" }] }), &r).unwrap_err().message.contains("不在这段视频里"));
    let got = s.run("yunxin.make-film", &json!({ "template": "talk", "title": "租车怎么最划算|三个办法", "keywords": [{ "at": 4.0, "text": "押金全退" }], "brand": "星河租车", "phone": "138 0000 0000" }), &r).unwrap();
    let text = got.text();
    assert!(text.contains("标题") && text.contains("进度条") && text.contains("关注页"), "{text}");
    let p = s.project();
    let pack = p.tracks.iter().position(|t| t.name == "口播包装").unwrap();
    assert!(pack > 0 && pack < p.tracks.iter().position(|t| t.kind == TrackKind::Caption).unwrap(), "盖在画面上、字幕下面");
    let c = &p.tracks[pack].clips[0];
    assert_eq!(c.start, 0);
    assert!(yunxin_core::to_secs(c.len()) > 11.0, "关注页接在视频后面 3.8 秒：{}", yunxin_core::to_secs(c.len()));
    let got = s.run("yunxin.make-film", &json!({ "template": "talk", "title": "新标题" }), &r).unwrap();
    assert!(got.lines[0].contains("重新") && got.text().contains("没填店名"), "{}", got.text());
    assert_eq!(ours(&s, "make:talk").len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

struct FakeSpeaker {
    each: f64,
}
impl yunxin_engine::Speaker for FakeSpeaker {
    fn voices(&self) -> yunxin_core::Result<Vec<serde_json::Value>> {
        Ok(vec![])
    }
    fn speak(&self, req: &yunxin_ai::tts::VoiceRequest, _: &Reporter) -> yunxin_core::Result<(yunxin_ai::tts::Speech, Option<String>)> {
        let lines = yunxin_ai::tts::sentences(&req.text);
        let pcm = vec![0f32; (24_000.0 * self.each) as usize * lines.len()];
        let sentences: Vec<yunxin_ai::tts::Cue> = lines.iter().enumerate().map(|(i, t)| yunxin_ai::tts::Cue { from: i as f64 * self.each, to: (i as f64 + 0.9) * self.each, text: t.clone() }).collect();
        let cues = sentences.clone();
        Ok((yunxin_ai::tts::Speech { wav: yunxin_ai::tts::wav::encode(&pcm), seconds: self.each * lines.len() as f64, sentences, cues, missed: vec![], engine: "say".into(), voice: "Tingting".into() }, None))
    }
}

struct Writer;
impl yunxin_engine::Brain for Writer {
    fn koubo(&self, _: &[yunxin_ai::brain::Line]) -> Result<yunxin_ai::brain::Plan, String> {
        Err("不用".into())
    }
    fn copy(&self, _: yunxin_ai::brain::CopyKind, _: &yunxin_ai::brain::Facts, _: usize) -> Result<yunxin_ai::brain::AdCopy, String> {
        let voice = (1..=7).map(|i| format!("第{i}句，桂花糕现做现卖。")).collect::<String>() + "价格398元/天。";
        Ok(yunxin_ai::brain::AdCopy { voice, tagline: "老手艺的味道".into(), points: vec!["现做现卖|每天早上出锅".into(), "不加防腐剂".into()], dropped: vec![] })
    }
}

#[test]
fn 产品介绍一键成片_ai写文案_配音长了画面跟着拉长_能整个撤回() {
    let (mut s, dir, photos) = with_photos("product");
    let start = s.project().clone();
    s.speaker = Some(Box::new(FakeSpeaker { each: 4.0 }));
    let r = Reporter::silent();
    let o = OneClick { kind: "product".into(), files: photos.clone(), fields: json!({ "name": "手工桂花糕", "points": ["现做现卖", "不加防腐剂"], "price": "39.9元", "brand": "星河小铺", "captions": true }), ..Default::default() };
    let got = s.one_click(&o, Some(&Writer), &r).unwrap();
    let text = got.text();
    assert!(text.contains("产品介绍做好了") && text.contains("这是 AI 写的") && text.contains("画面放慢"), "{text}");
    assert_eq!(s.editor.depth(), 1, "整个一键成片是一步撤销");
    assert_eq!(s.editor.undo_label(), Some("一键成片"));
    let p = s.project();
    let film = ours(&s, "make:product");
    let Source::Template { params, .. } = &film[0].source else { panic!() };
    assert_eq!(params["make"]["input"]["texts"]["tagline"], "老手艺的味道", "AI 写的一句话介绍上了画面");
    assert!(matches!(film[0].speed, Speed::Constant(k) if (k - 1.0 / 1.4).abs() < 1e-6), "配音 32 秒，画面最多慢四成：{:?}", film[0].speed);
    assert_eq!(film.len(), 2, "还不够长：结尾那页多停");
    let voice = p.tracks.iter().find(|t| t.name == "一键配音").unwrap();
    assert_eq!(voice.clips.len(), 1);
    let pictures_end = film.iter().map(|c| c.end()).max().unwrap();
    assert!(pictures_end >= voice.clips[0].end(), "念完之前画面不黑：画面到 {pictures_end}，配音到 {}", voice.clips[0].end());
    let cues: Vec<usize> = p.tracks.iter().filter(|t| t.name == "一键配音字幕").map(|t| t.clips.len()).collect();
    assert_eq!(cues, [8], "{text}");
    let caps = &p.tracks.iter().find(|t| t.name == "一键配音字幕").unwrap().clips;
    let starts: Vec<i64> = caps.iter().map(|c| c.start).collect();
    assert_eq!(starts, (0..8).map(|k| k * 4_000_000).collect::<Vec<_>>());
    assert!(matches!(&caps[7].source, Source::Cue(q) if q.text == "价格398元/天"), "{:?}", caps[7].source);
    s.one_click(&o, Some(&Writer), &r).unwrap();
    assert_eq!(s.project().tracks.iter().filter(|t| t.name == "一键配音").flat_map(|t| &t.clips).count(), 1);
    assert_eq!(ours(&s, "make:product").len(), 2);
    let gone = s.run("yunxin.auto-clean", &json!({ "what": "voice" }), &r).unwrap();
    assert!(s.project().tracks.iter().filter(|t| t.name.starts_with("一键配音")).all(|t| t.clips.is_empty()), "{}", gone.text());
    assert_eq!(ours(&s, "make:product").len(), 2);
    assert!(s.run("yunxin.auto-clean", &json!({ "what": "voice" }), &r).unwrap_err().message.contains("没有一键成片配的音"));
    assert!(s.run("yunxin.auto-clean", &json!({ "what": "photo" }), &r).is_err());
    assert!(s.run("yunxin.auto-undo", &json!({}), &r).unwrap().text().contains("整个撤回"));
    assert_eq!(s.project(), &start);
    assert!(s.run("yunxin.auto-undo", &json!({}), &r).is_err(), "撤过了就没得撤");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 活动促销一键成片_外面的ai先交题_带回答再做() {
    let (mut s, dir, photos) = with_photos("promo");
    s.speaker = Some(Box::new(FakeSpeaker { each: 1.0 }));
    let r = Reporter::silent();
    assert!(s.run("yunxin.one-click", &json!({ "kind": "promo" }), &r).unwrap_err().message.contains("活动标题"));
    let fields = json!({ "title": "开业大酬宾", "offers": ["全场八折", "满一百送二十"], "now": "88", "deadline": "12月31日", "music": false });
    let asked = s.run("yunxin.one-click", &json!({ "kind": "promo", "files": photos, "fields": fields }), &r).unwrap();
    assert!(asked.data["ask"]["prompt"].as_str().is_some_and(|p| p.contains("开业大酬宾")), "{}", asked.data);
    assert!(ours(&s, "make:promo").is_empty(), "交题时什么都没做");
    let answer = json!({ "voice": ["开业大酬宾来了！", "全场八折，满一百送二十。", "现价只要88元。", "销量破10万单。", "12月31日截止，快来！"] }).to_string();
    let done = s.run("yunxin.one-click", &json!({ "kind": "promo", "files": photos, "fields": fields, "answer": answer }), &r).unwrap();
    let text = done.text();
    assert!(text.contains("活动促销做好了") && text.contains("没要配乐") && text.contains("扔了"), "{text}");
    let p = s.project();
    let cap = p.tracks.iter().find(|t| t.name == "一键配音字幕").expect("有配音字幕");
    assert!(!cap.clips.is_empty());
    let y = cap.caption_style.as_ref().unwrap().transform.y;
    assert!((y / 1920.0 + 0.5 - 0.76).abs() < 0.005, "字幕中心在画面高 {:.3}", y / 1920.0 + 0.5);
    let Source::Template { params, .. } = &ours(&s, "make:promo")[0].source else { panic!() };
    assert_eq!(params["captions"], true);
    let plain = s.run("yunxin.one-click", &json!({ "kind": "promo", "files": photos, "fields": { "title": "开业大酬宾", "now": "88", "captions": false, "music": false }, "answer": answer }), &r).unwrap();
    let Source::Template { params, .. } = &ours(&s, "make:promo")[0].source else { panic!() };
    assert!(params.get("captions").is_none(), "{}", plain.text());
    assert!(s.project().tracks.iter().filter(|t| t.kind == TrackKind::Caption).all(|t| t.clips.is_empty()));
    assert!(!done.data["copy"]["voice"].as_str().unwrap().contains("10万"));
    assert_eq!(ours(&s, "make:promo").len(), 1);
    let quiet = s.run("yunxin.one-click", &json!({ "kind": "promo", "files": photos, "fields": { "title": "开业大酬宾", "voice": false, "music": false } }), &r).unwrap();
    assert!(quiet.text().contains("没选配音"), "{}", quiet.text());
    assert!(s.project().tracks.iter().filter(|t| t.name == "一键配音").all(|t| t.clips.is_empty()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 没ai没配音_产品促销用填的原话_车辆模板照做() {
    let (mut s, dir, photos) = with_photos("noai");
    let r = Reporter::silent();
    for (kind, fields, done) in [
        ("product", json!({ "name": "手工桂花糕", "points": ["现做现卖"], "price": "39.9元", "music": false }), "产品介绍做好了"),
        ("promo", json!({ "title": "开业大酬宾", "offers": ["全场八折"], "now": "88", "music": false, "mode": "replace" }), "活动促销做好了"),
    ] {
        let got = s.run("yunxin.one-click", &json!({ "kind": kind, "ask": false, "files": photos, "fields": fields }), &r).unwrap();
        let text = got.text();
        assert!(got.data.get("ask").is_none() && text.contains(done), "{kind}：{text}");
        assert!(!text.contains("AI 写的"), "{text}");
        assert!(text.contains("没配上音"), "没设配音要明说：{text}");
        let facts: yunxin_ai::brain::Facts = serde_json::from_value(fields.clone()).unwrap();
        let ck = if kind == "promo" { yunxin_ai::brain::CopyKind::Promo } else { yunxin_ai::brain::CopyKind::Product };
        assert_eq!(got.data["copy"]["voice"], yunxin_ai::brain::plain_copy(ck, &facts).voice, "用的是填的原话");
    }
    let car = s.run("yunxin.make-film", &json!({ "template": "car", "photos": photos, "name": "比亚迪秦", "price": "88元/天", "mode": "replace" }), &r).unwrap();
    assert!(!ours(&s, "make:car").is_empty(), "{}", car.text());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[path = "common/talk_cache.rs"]
mod talk_cache;

use common::sample;

fn skipped(why: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "跳过：{why}");
}

fn grab(file: &Path, t: f64, png: &Path, wide: bool) -> (f64, f64) {
    let size = if wide { "scale=480:270" } else { "scale=270:480" };
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", &format!("{t:.2}"), "-i"]).arg(file).args(["-frames:v", "1", "-vf", size]).arg(png).status().unwrap().success();
    assert!(ok, "抽不出第 {t} 秒");
    let raw = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(png).args(["-f", "rawvideo", "-pix_fmt", "gray", "-"]).output().unwrap().stdout;
    let n = raw.len() as f64;
    let mean = raw.iter().map(|&v| v as f64).sum::<f64>() / n;
    let sd = (raw.iter().map(|&v| (v as f64 - mean).powi(2)).sum::<f64>() / n).sqrt();
    (mean, sd)
}

#[test]
fn 命令行_三种一键成片_导出抽帧() {
    let file = sample();
    let bin = env!("CARGO_BIN_EXE_yunxin");
    let root = fresh("cli3");
    let words = root.with_extension("words.json");
    std::fs::write(&words, r#"{"完车": "还车"}"#).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(bin).env("YUNXIN_WORDS", &words).args(args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(out.status.success(), "yunxin {args:?} 失败：{text}{}", String::from_utf8_lossy(&out.stderr));
        text
    };
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let real = src.join("门店.jpg");
    assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", "5", "-i"]).arg(&file).args(["-frames:v", "1"]).arg(&real).status().unwrap().success());
    ff(&src.join("车.png"), "testsrc2=size=1200x900", None);
    ff(&src.join("花.png"), "mandelbrot=size=800x800", None);
    let sheet = root.join("sheet");
    std::fs::create_dir_all(&sheet).unwrap();
    let mut row = 0;
    let mut check = |name: &str, dir: &Path, expect_secs: Option<f64>| {
        let out = dir.join("成片.mp4");
        let ex = run(&["export", dir.to_str().unwrap(), "--out", out.to_str().unwrap()]);
        assert!(ex.contains("导出好了") && !ex.contains('✗'), "{name}：{ex}");
        let s = Session::open(dir, Config::from_env()).unwrap();
        let dur = yunxin_core::to_secs(yunxin_core::duration(s.project()));
        if let Some(e) = expect_secs {
            assert!((dur - e).abs() < 0.1, "{name} 片长 {dur}，该是 {e}");
        }
        let tools = yunxin_media::Tools::locate(None).unwrap();
        let (w, h) = (s.project().stage.width, s.project().stage.height);
        let expect = yunxin_export::Expect { frames: (dur * 30.0).round() as u64, fps: yunxin_export::Fps::new(30, 1), width: w, height: h, audio: true };
        if let Some(cap) = s.project().tracks.iter().find(|t| t.name == "一键配音字幕") {
            let y = cap.caption_style.as_ref().map_or(0.0, |c| c.transform.y) / h as f64 + 0.5;
            let want = if h > w { 0.74..0.78 } else { 0.86..0.90 };
            assert!(want.contains(&y), "{name} 字幕中心在 {y:.3}");
        }
        assert_eq!(yunxin_export::verify(&tools, &out, &expect).unwrap(), Vec::<String>::new(), "{name}");
        let tpl = s.project().tracks.iter().flat_map(|t| &t.clips).find(|c| matches!(&c.source, Source::Template { template, .. } if template != "make:talk")).cloned();
        let times: Vec<f64> = match &tpl {
            Some(c) => {
                let Source::Template { template, params, .. } = &c.source else { unreachable!() };
                let (_, inst) = yunxin_templates::source::resolve(template, params).unwrap();
                let mut mids: Vec<f64> = inst.clips.iter().filter_map(|x| c.time_of_moment(x.start + x.dur / 2)).map(yunxin_core::to_secs).collect();
                mids.sort_by(f64::total_cmp);
                mids.dedup_by(|a, b| (*a - *b).abs() < 0.3);
                let more: Vec<f64> = inst.clips.iter().filter_map(|x| c.time_of_moment(x.start + x.dur / 4)).map(yunxin_core::to_secs).collect();
                mids.extend(more.into_iter().take(5usize.saturating_sub(mids.len())));
                mids.sort_by(f64::total_cmp);
                mids.truncate(5);
                let mut seams: Vec<f64> = inst.clips.iter().filter(|x| x.start > 0).filter_map(|x| c.time_of_moment(x.start)).map(yunxin_core::to_secs).collect();
                seams.sort_by(f64::total_cmp);
                mids.push(seams[seams.len() / 2] - 0.1);
                mids
            }
            None => [0.04, 0.2, 0.4, 0.6, 0.8, 0.97].iter().map(|f| dur * f).collect(),
        };
        assert_eq!(times.len(), 6, "{name}：{times:?}");
        let mut last = None;
        for (k, &t) in times.iter().enumerate() {
            let cell = if w > h { sheet.join(format!("wide-{:02}.png", k + 1)) } else { sheet.join(format!("{:02}.png", row * 6 + k + 1)) };
            let (mean, sd) = grab(&out, t, &cell, w > h);
            eprintln!("{name} 第 {t:.1} 秒：亮度 {mean:.0}，起伏 {sd:.0}");
            assert!(mean > 12.0 && sd > 8.0, "{name} 第 {t:.1} 秒是黑的或一片纯色（亮度 {mean:.0}，起伏 {sd:.0}）");
            assert_ne!(last, Some((mean, sd)), "{name} 第 {t:.1} 秒跟上一张一模一样，画面没动");
            last = Some((mean, sd));
        }
        if h > w {
            row += 1;
        }
    };

    let d = root.join("口播");
    let ds = d.to_str().unwrap();
    run(&["new", ds, "--name", "口播"]);
    run(&["import", ds, file.to_str().unwrap()]);
    if Config::from_env().speech_dir.is_none() {
        let key = yunxin_media::file_key(&d.join("assets").join(file.file_name().unwrap())).unwrap();
        let cache = d.join(".yunxin/talk").join(key);
        talk_cache::seed(&cache);
    }
    let brand = spoken_brand();
    let fields = json!({"brand":brand, "phone":"029-8888 8888"}).to_string();
    let one = run(&["one-click", ds, "--title", "租车怎么最划算", "--fields", &fields]);
    assert!(one.contains("剪了 6 处") && one.contains("口播包装加好了") && one.contains("关注页"), "{one}");
    if Config::from_env().speech_dir.is_some() {
        let b = run(&["brief", ds]);
        assert!(b.contains(&brand) && !b.contains("云新") && b.contains("还车") && !b.contains("完车"), "{b}");
    }
    check("口播", &d, Some(33.5));

    let d = root.join("产品");
    let ds = d.to_str().unwrap();
    run(&["new", ds, "--name", "产品"]);
    let rels: Vec<String> = run(&["import", ds, real.to_str().unwrap(), src.join("车.png").to_str().unwrap(), src.join("花.png").to_str().unwrap()]).lines().map(String::from).collect();
    let mut args = vec!["one-click", ds, "--kind", "product", "--fields", r#"{"name":"汉兰达七座","tagline":"一家人出游正好","points":["七座大空间|行李也放得下","省油|百公里六个油","手续全"],"price":"398元/天","brand":"星河租车","phone":"029-8888 8888"}"#];
    args.extend(rels.iter().map(String::as_str));
    let one = run(&args);
    assert!(one.contains("产品介绍做好了") && one.contains("配好了") && one.contains("条字幕"), "{one}");
    check("产品", &d, None);

    let d = root.join("促销");
    let ds = d.to_str().unwrap();
    run(&["new", ds, "--name", "促销"]);
    let rels: Vec<String> = run(&["import", ds, src.join("车.png").to_str().unwrap(), real.to_str().unwrap()]).lines().map(String::from).collect();
    let mut args = vec!["one-click", ds, "--kind", "promo", "--fields", r#"{"title":"开业大酬宾","offers":["新客首租八折","满三天送一天"],"was":"498","now":"398","deadline":"12月31日","button":"马上预订","brand":"星河租车","phone":"029-8888 8888"}"#];
    args.extend(rels.iter().map(String::as_str));
    let one = run(&args);
    assert!(one.contains("活动促销做好了") && one.contains("配好了") && one.contains("条字幕"), "{one}");
    check("促销", &d, None);

    let d = root.join("横屏");
    let ds = d.to_str().unwrap();
    run(&["new", ds, "--name", "横屏"]);
    let rels: Vec<String> = run(&["import", ds, src.join("车.png").to_str().unwrap(), real.to_str().unwrap(), src.join("花.png").to_str().unwrap()]).lines().map(String::from).collect();
    let mut args = vec!["one-click", ds, "--kind", "product", "--fields", r#"{"shape":"landscape","name":"汉兰达七座","tagline":"一家人出游正好","points":["七座大空间|行李也放得下","省油|百公里六个油","手续全"],"price":"398元/天","brand":"星河租车","phone":"029-8888 8888"}"#];
    args.extend(rels.iter().map(String::as_str));
    let one = run(&args);
    assert!(one.contains("产品介绍做好了"), "{one}");
    check("横屏", &d, None);

    let shots = std::env::var_os("SHOTS").map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("yx-film-shots-{}", std::process::id())));
    std::fs::create_dir_all(&shots).unwrap();
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(sheet.join("%02d.png")).args(["-vf", "tile=6x3:padding=6:color=white", "-frames:v", "1"]).arg(shots.join("一键成片三种-带字幕.png")).status().unwrap().success();
    assert!(ok);
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(sheet.join("wide-%02d.png")).args(["-vf", "tile=3x2:padding=6:color=white", "-frames:v", "1"]).arg(shots.join("产品介绍-横屏.png")).status().unwrap().success();
    assert!(ok);
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::remove_file(&words).unwrap();
}

#[test]
fn 字幕里的数字按比例排_没装字体包也一样() {
    let cap = yunxin_core::CaptionStyle::default();
    let st = yunxin_render_text::core_style::text_style(&cap.text, None, 1.0);
    let bare = || {
        let mut f = yunxin_render_text::FontLib::new();
        f.load_system();
        f
    };
    let with_pack = || Session::create(&fresh("fonts"), "", no_models()).map(|s| s.fonts()).unwrap();
    for (name, mut fonts) in [("只有系统字体", bare()), ("带字体包", with_pack())] {
        let lay = yunxin_render_text::layout::layout(&mut fonts, "价格398元/天", &st, Default::default());
        let em = st.size;
        let adv: Vec<f32> = lay.glyphs.iter().map(|g| g.advance / em).collect();
        assert_eq!(adv.len(), 8, "{name}");
        for (k, a) in [(0, adv[0]), (1, adv[1]), (5, adv[5]), (7, adv[7])] {
            assert!((0.95..=1.05).contains(&a), "{name}：第 {k} 个汉字宽 {a:.2} 格，不是一整格（用错字体了）");
        }
        for (k, a) in adv[2..5].iter().enumerate() {
            assert!((0.4..=0.7).contains(a), "{name}：第 {} 个数字宽 {a:.2} 格，不是按比例的半角", k + 1);
        }
        assert!(lay.glyphs.iter().all(|g| g.font == lay.glyphs[0].font), "{name}：一句话混了几种字体");
    }
}

#[test]
fn 真听_店名和替换表当热词() {
    let config = Config::from_env();
    let file = sample();
    if config.speech_dir.clone().filter(|d| asr::model_dir(d).exists()).is_none() {
        skipped("没有语音识别模型（真听_店名和替换表当热词）");
        return;
    }
    let dir = fresh("hot");
    let words = dir.with_extension("words.json");
    std::fs::write(&words, r#"{"完车": "还车"}"#).unwrap();
    let mut s = Session::create(&dir, "热词", Config { words_file: Some(words.clone()), ..config }).unwrap();
    let rels = s.import(&[file], false).unwrap();
    s.place_videos(&rels).unwrap();
    let brand = spoken_brand();
    let o = OneClick { kind: "koubo".into(), fields: json!({ "brand": brand, "music": false }), ..Default::default() };
    s.one_click(&o, None, &Reporter::silent()).unwrap();
    let key = yunxin_media::file_key(&s.abs(&rels[0])).unwrap();
    let raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(".yunxin/talk").join(key).join("chars.json")).unwrap()).unwrap();
    let heard: String = raw["chars"].as_array().unwrap().iter().filter_map(|c| c[0].as_str()).collect();
    assert!(heard.contains(&brand) && !heard.contains("云新"), "店名当热词：{heard}");
    assert!(heard.contains("还车") && !heard.contains("完车"), "替换表的词当热词：{heard}");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_file(&words).unwrap();
}

#[test]
fn 横屏草稿出横屏版() {
    let (mut s, dir, photos) = with_photos("wide");
    let r = Reporter::silent();
    let got = s.run("yunxin.make-film", &json!({ "template": "product", "name": "横屏", "photos": &photos[..2], "shape": "landscape" }), &r).unwrap();
    assert_eq!((s.project().stage.width, s.project().stage.height), (1920, 1080), "{}", got.text());
    assert_eq!(got.data["wide"], true);
    assert!(!got.text().contains("留黑"));
    let c = ours(&s, "make:product")[0].clone();
    let Source::Template { params, .. } = &c.source else { panic!() };
    assert_eq!(params["wide"], true);
    let (t, inst) = yunxin_templates::source::resolve("make:product", params).unwrap();
    assert_eq!((t.stage.w, t.stage.h), (1920.0, 1080.0));
    assert_eq!(inst.duration, c.len(), "时长按横屏版算");
    let got = s.run("yunxin.make-film", &json!({ "template": "promo", "title": "横屏促销", "mode": "append" }), &r).unwrap();
    assert_eq!(got.data["wide"], true);
    assert!(yunxin_engine::glue::frames(&s, &[1.0]).unwrap()[0].len() > 20_000);
    std::fs::remove_dir_all(&dir).unwrap();
}
