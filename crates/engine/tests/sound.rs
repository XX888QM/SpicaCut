
use serde_json::json;
use std::path::PathBuf;
use yunxin_core::{Clip, Id, Op, Reporter, Source, Speed, TrackKind};
use yunxin_engine::{Config, Session};

fn fresh(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-sound-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d, name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    (s, d)
}

fn speech(seconds: f64) -> Vec<f32> {
    let rate = 24_000.0;
    let mut seed: u32 = 3;
    let mut phi = 0f64;
    (0..(seconds * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let w = seed as f64 / u32::MAX as f64 - 0.5;
            phi += 2.0 * std::f64::consts::PI * (140.0 + 25.0 * (3.0 * t).sin()) / rate;
            let u = (t % 0.25) / 0.18;
            let voiced = if u < 1.0 { 0.5 - 0.5 * (2.0 * std::f64::consts::PI * u).cos() } else { 0.0 };
            let v: f64 = (1..30).map(|h| (h as f64 * phi).sin() / h as f64).sum::<f64>() * 0.15 * voiced;
            let s = if (t % 0.75) > 0.68 { 0.3 * w } else { 0.0 };
            (v + s + 0.004 * w) as f32
        })
        .collect()
}

fn put(s: &mut Session, name: &str, x: &[f32]) -> Id {
    let rel = format!("assets/{name}.wav");
    std::fs::write(s.abs(&rel), yunxin_ai::tts::wav::encode(x)).unwrap();
    let source = s.source_of(&rel).unwrap();
    let len = source.duration().unwrap();
    let tid = Id::from(format!("a-{name}").as_str());
    let ops = [Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) }, Op::AddClip { track: tid, clip: Clip::new(Id::default(), source, 0, 0, len) }];
    s.apply(&ops, "放声音").unwrap()[1].clone()
}

fn voice_of(s: &Session, id: &Id) -> Option<String> {
    yunxin_core::query::find_clip(s.project(), id).unwrap().1.audio.voice.clone()
}

fn mix(s: &Session) -> Vec<f32> {
    let mut m = yunxin_export::build_mixer(&s.tools().unwrap(), s.project(), &s.dir).unwrap();
    let mut out = vec![0f32; 48_000 * 2 * 2];
    m.render(48_000, &mut out);
    out
}

#[test]
fn 人声增强_进混音_响度不变_能撤销_off还原_跟变声二选一() {
    let (mut s, dir) = fresh("enhance");
    let r = Reporter::silent();
    let id = put(&mut s, "talk", &speech(4.0));
    let plain = mix(&s);
    let lufs = |x: &[f32]| yunxin_audio::loudness::measure(x, 2, 48_000).integrated;

    let got = s.run("yunxin.voice-enhance", &json!({ "clips": [id.as_str()] }), &r).unwrap();
    assert!(got.text().contains("加上了人声增强") && got.data["clips"] == json!([id.as_str()]), "{}", got.text());
    assert_eq!(voice_of(&s, &id).as_deref(), Some("enhance"));
    let done = mix(&s);
    let diff: f32 = done.iter().zip(&plain).map(|(a, b)| (a - b).abs()).sum::<f32>() / plain.len() as f32;
    assert!(diff > 0.002, "混出来跟原声一样（差 {diff}）");
    assert!((lufs(&done) - lufs(&plain)).abs() <= 1.0, "响度 {:.2} → {:.2}", lufs(&plain), lufs(&done));
    assert!(done.iter().all(|v| v.abs() <= 0.9), "破音");

    s.run("yunxin.voice-enhance", &json!({ "clips": [id.as_str()], "amount": 0.5 }), &r).unwrap();
    assert_eq!(voice_of(&s, &id).as_deref(), Some("enhance:50"));
    s.undo().unwrap();
    assert_eq!(voice_of(&s, &id).as_deref(), Some("enhance"));
    assert!(s.run("yunxin.voice-enhance", &json!({ "clips": [id.as_str()], "off": true }), &r).unwrap().text().contains("去掉了"));
    assert_eq!(voice_of(&s, &id), None);
    assert_eq!(mix(&s), plain);
    s.run("yunxin.voice", &json!({ "clips": [id.as_str()], "mode": "robot" }), &r).unwrap();
    assert!(s.run("yunxin.voice-enhance", &json!({ "off": true }), &r).unwrap().text().contains("没有加过"));
    assert_eq!(voice_of(&s, &id).as_deref(), Some("robot"));
    let swapped = s.run("yunxin.voice", &json!({ "clips": [id.as_str()], "mode": "enhance" }), &r).unwrap();
    assert!(swapped.text().contains("机器人"), "{}", swapped.text());
    assert_eq!(voice_of(&s, &id).as_deref(), Some("enhance"));
    s.run("yunxin.voice", &json!({ "clips": [id.as_str()], "mode": "off" }), &r).unwrap();
    assert_eq!(voice_of(&s, &id), None);
    assert!(s.run("yunxin.voice-enhance", &json!({ "clips": [id.as_str()], "amount": 3 }), &r).is_err());
    assert!(s.run("yunxin.voice-enhance", &json!({ "clips": ["nope"] }), &r).is_err());
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 试听_不改草稿_出4秒wav_从播放头起_够快() {
    let (mut s, dir) = fresh("try");
    let r = Reporter::silent();
    let id = put(&mut s, "talk", &speech(10.0));
    let other = put(&mut s, "talk2", &speech(5.0));
    let before = s.project().clone();
    let depth = s.editor.depth();
    let json_before = std::fs::read_to_string(s.dir.join(yunxin_engine::FILE)).unwrap();
    let mut files = Vec::new();
    for mode in ["off", "denoise", "enhance", "girl", "robot"] {
        let got = s.run("yunxin.voice-try", &json!({ "clip": id.as_str(), "mode": mode, "at": 3.0 }), &r).unwrap();
        let file = PathBuf::from(got.data["file"].as_str().unwrap());
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(bytes.len(), 44 + 4 * 48_000 * 2 * 2, "{mode}：4 秒 48 kHz 立体声 16 位");
        assert_eq!((got.data["from"].as_f64(), got.data["to"].as_f64()), (Some(3.0), Some(7.0)), "从播放头起");
        assert!(file.starts_with(s.dir.join(".yunxin/try")));
        println!("试听 {mode}：{} 毫秒", got.data["ms"]);
        files.push((mode, bytes));
    }
    assert!(files.windows(2).all(|w| w[0].1 != w[1].1), "每种处理听起来都不一样");
    let tail = s.run("yunxin.voice-try", &json!({ "clip": id.as_str(), "mode": "enhance", "amount": 0.3, "at": 99.0 }), &r).unwrap();
    assert_eq!(tail.data["from"].as_f64(), Some(0.0));
    assert!(s.run("yunxin.voice-try", &json!({ "clip": id.as_str(), "mode": "vocals" }), &r).is_err(), "人声分离不试听");
    assert!(s.run("yunxin.voice-try", &json!({ "clip": id.as_str() }), &r).is_err(), "要给 mode");
    assert_eq!(s.project(), &before);
    assert_eq!(s.editor.depth(), depth);
    assert_eq!(std::fs::read_to_string(s.dir.join(yunxin_engine::FILE)).unwrap(), json_before);
    s.run("yunxin.voice-try", &json!({ "clip": other.as_str(), "mode": "off" }), &r).unwrap();
    let left: Vec<String> = std::fs::read_dir(s.dir.join(".yunxin/try")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(left.iter().all(|f| f.starts_with(&format!("{}-", other.as_str()))), "{left:?}");
    drop(s);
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

fn ff(out: &std::path::Path, args: &[&str]) {
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().unwrap().success();
    assert!(ok, "造素材失败");
}

#[test]
fn ai配音_画面等配音说完_放慢最多四成_视频定格_图片拉长_一步撤销() {
    let (mut s, dir) = fresh("hold");
    let r = Reporter::silent();
    s.speaker = Some(Box::new(FakeSpeaker { each: 4.0 }));
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let (png, mp4) = (src.join("图.png"), src.join("视频.mp4"));
    ff(&png, &["-f", "lavfi", "-i", "color=c=red:s=320x240", "-frames:v", "1"]);
    ff(&mp4, &["-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25:duration=3", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"]);
    let rels = s.import(&[png, mp4], true).unwrap();
    let main = s.project().tracks.iter().find(|t| t.main).unwrap().id.clone();
    let (img, vid) = (s.source_of(&rels[0]).unwrap(), s.source_of(&rels[1]).unwrap());
    let vlen = vid.duration().unwrap();
    s.apply(&[Op::AddClip { track: main.clone(), clip: Clip::new(Id::from("pic"), img, 0, 0, 2_000_000) }, Op::AddClip { track: main.clone(), clip: Clip::new(Id::from("vid"), vid, 2_000_000, 0, vlen) }], "放画面").unwrap();
    let start = s.project().clone();
    let depth = s.editor.depth();
    let text = "第一句话说完了。第二句话也说完了。";

    s.run("yunxin.make-voice", &json!({ "text": text, "at": 0.0, "captions": false }), &r).unwrap();
    assert_eq!(s.project().tracks.iter().find(|t| t.main).unwrap().clips, start.tracks.iter().find(|t| t.main).unwrap().clips);
    s.undo().unwrap();
    assert_eq!(s.project(), &start);

    let got = s.run("yunxin.make-voice", &json!({ "text": text, "at": 0.0, "hold": true }), &r).unwrap();
    assert!(got.text().contains("放慢到 0.71 倍") && got.text().contains("定格"), "{}", got.text());
    assert_eq!(s.editor.depth(), depth + 1, "配音连画面拉长是一步撤销");
    let p = s.project();
    let clips = &p.tracks.iter().find(|t| t.main).unwrap().clips;
    let mut by_start: Vec<&Clip> = clips.iter().collect();
    by_start.sort_by_key(|c| c.start);
    assert_eq!(by_start.len(), 3, "{by_start:?}");
    assert_eq!((by_start[0].id.as_str(), by_start[0].start, by_start[0].end()), ("pic", 0, 2_800_000), "图片拉长四成");
    assert_eq!(by_start[1].id.as_str(), "vid");
    assert!(matches!(by_start[1].speed, Speed::Constant(k) if (k - 1.0 / 1.4).abs() < 1e-9), "{:?}", by_start[1].speed);
    assert_eq!(by_start[1].start, 2_800_000);
    assert!(matches!(by_start[2].source, Source::Freeze { .. }), "最后的视频后面接定格");
    assert_eq!((by_start[2].start, by_start[2].end()), (by_start[1].end(), 8_500_000));
    let voice_end = p.tracks.iter().find(|t| t.name == "配音").unwrap().clips[0].end();
    assert_eq!(voice_end, 8_000_000);
    s.undo().unwrap();
    assert_eq!(s.project(), &start, "一步撤回去");

    let (face, plate) = (yunxin_core::MaskRegion { x: 0.4, y: 0.3, w: 0.2, h: 0.3, oval: true }, yunxin_core::MaskRegion { x: 0.05, y: 0.7, w: 0.3, h: 0.1, oval: false });
    let mut frames = vec![vec![]; 75];
    frames[50] = vec![face, plate];
    let mask = yunxin_core::FaceMask { from: 0, fps: 25.0, cell: 0.05, frames, ok: true, leaks: vec![], faces: true, picks: vec![yunxin_core::MaskPick { at: 1_900_000, x: 0.06, y: 0.71, w: 0.28, h: 0.08 }] };
    s.apply(&[Op::Trim { clip: Id::from("vid"), edge: yunxin_core::Edge::End, to: 4_012_000, ripple: true }, Op::Set { clip: Id::from("vid"), path: "/face_mask".into(), value: serde_json::to_value(&mask).unwrap() }], "裁短、打码").unwrap();
    s.run("yunxin.make-voice", &json!({ "text": text, "at": 0.0, "hold": true, "captions": false }), &r).unwrap();
    let fz = s.project().tracks.iter().find(|t| t.main).unwrap().clips.iter().find(|c| matches!(c.source, Source::Freeze { .. })).unwrap().clone();
    let Source::Freeze { at, .. } = fz.source else { unreachable!() };
    assert!((at as f64 * 25e-6 - 49.59).abs() < 0.01, "定格点 {at}");
    let m = fz.face_mask.expect("定格得带上打码");
    assert_eq!((m.from, m.frames), (at, vec![vec![face, plate]]), "定格挡的得是画面上那一帧（第 50 帧）");
    assert_eq!(m.picks, vec![yunxin_core::MaskPick { at, x: plate.x, y: plate.y, w: plate.w, h: plate.h }]);
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.project(), &start);

    s.apply(&[Op::Delete { clips: vec![Id::from("vid")], ripple: false }], "只留图").unwrap();
    let got = s.run("yunxin.make-voice", &json!({ "text": "就一句话。", "hold": true, "captions": false }), &r).unwrap();
    let p = s.project();
    let pic = yunxin_core::query::find_clip(p, &Id::from("pic")).unwrap().1;
    let voice = &p.tracks.iter().find(|t| t.name == "配音").unwrap().clips[0];
    assert_eq!(voice.start, 2_000_000, "不给时间接在片尾");
    assert_eq!(pic.end(), voice.end() + 500_000, "{}", got.text());
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 克隆声音_列在前面_用不了换电脑声音并说明() {
    let root = std::env::temp_dir().join(format!("yx-sound-clone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("声音库")).unwrap();
    std::fs::write(root.join("声音库/老板-参考.wav"), "").unwrap();
    use yunxin_engine::Speaker;
    let sp = yunxin_engine::AiSpeaker::new().with_clone(yunxin_ai::tts::LocalTts::new(root.join("没装"), root.join("声音库")));
    let v = sp.voices().unwrap();
    assert!(!v.iter().any(|voice| voice["id"] == "lib:老板-参考.wav"));
    assert!(v.iter().any(|voice| voice["name"].as_str().is_some_and(|s| s.contains("没找到克隆配音的工具"))));
    if !v.iter().any(|voice| voice["engine"] == "say") {
        std::fs::remove_dir_all(&root).unwrap();
        eprintln!("这台电脑没有中文声音，跳过念的那半");
        return;
    }
    let r = Reporter::silent();
    let req = |voice: &str| yunxin_ai::tts::VoiceRequest { text: "好的。".into(), voice: voice.into(), ..Default::default() };
    let (s, note) = sp.speak(&req("lib:老板-参考.wav"), &r).unwrap();
    assert_eq!(s.engine, "say");
    assert!(note.as_deref().is_some_and(|n| n.contains("不是真人声") && n.contains("没找到克隆配音的工具")), "{note:?}");
    assert!(sp.speak(&req(""), &r).unwrap().1.is_some_and(|n| n.contains("没找到克隆配音的工具")));
    let (s, note) = yunxin_engine::AiSpeaker::new().speak(&req("lib:老板-参考.wav"), &r).unwrap();
    assert_eq!((s.engine.as_str(), note.as_deref()), ("say", Some("这台电脑没设克隆声音，这次是电脑自带的声音")));
    std::fs::remove_dir_all(&root).unwrap();
}

fn talking(seconds: f64) -> Vec<f32> {
    (0..(seconds * 24_000.0) as usize).map(|i| { let t = i as f64 / 24_000.0; (if t % 1.0 < 0.5 { 0.5 } else { 0.0005 } * (2.0 * std::f64::consts::PI * 400.0 * t).sin()) as f32 }).collect()
}

fn music(seconds: f64) -> Vec<f32> {
    (0..(seconds * 24_000.0) as usize).map(|i| 0.2 * (i as f32 * 2.0 * std::f32::consts::PI * 330.0 / 24_000.0).sin()).collect()
}

fn clip_of(s: &Session, id: &Id) -> Clip {
    yunxin_core::query::find_clip(s.project(), id).unwrap().1.clone()
}

#[test]
fn 配乐自动变小_音量能调_加淡入淡出_去掉还原手画的线_改过的不动_切开的也认() {
    let (mut s, dir) = fresh("duck");
    let r = Reporter::silent();
    put(&mut s, "talk", &talking(8.0));
    let bgm = put(&mut s, "bgm", &music(8.0));
    let key = |at: i64, value: f64| Op::SetKeyframe { clip: bgm.clone(), prop: yunxin_core::Prop::Volume, at, value, ease: Default::default() };
    s.apply(&[key(1_000_000, 0.8), key(5_000_000, 0.3)], "画音量线").unwrap();
    let before = s.project().tracks.clone();

    assert!(s.run("yunxin.duck", &json!({ "speak": -5, "between": -20 }), &r).is_err(), "说话时比句间还响");
    assert!(s.run("yunxin.duck", &json!({ "speak": -70 }), &r).is_err(), "超出 −60–0");
    let got = s.run("yunxin.duck", &json!({ "speak": -30, "between": -6 }), &r).unwrap();
    assert!(got.text().contains("-30 dB") && got.text().contains("淡入淡出"), "{}", got.text());
    let c = clip_of(&s, &bgm);
    let (lo, hi) = (10f64.powf(-30.0 / 20.0), 10f64.powf(-6.0 / 20.0));
    let keys = &c.keyframes[&yunxin_core::Prop::Volume];
    assert!(keys.iter().all(|k| (k.value - lo).abs() < 1e-4 || (k.value - hi).abs() < 1e-4) && keys.iter().any(|k| (k.value - lo).abs() < 1e-4), "{keys:?}");
    assert_eq!((c.audio.volume, c.audio.fade_in, c.audio.fade_out), (1.0, 1_500_000, 2_000_000), "8 秒的配乐：淡入 1.5 秒、淡出到四分之一（2 秒）");

    assert!(s.run("yunxin.duck", &json!({ "off": true }), &r).unwrap().text().contains("还原"));
    assert_eq!(s.project().tracks, before);
    assert!(s.run("yunxin.duck", &json!({ "off": true }), &r).is_err(), "没有变小过的了");

    s.run("yunxin.duck", &json!({}), &r).unwrap();
    s.apply(&[key(3_000_000, 0.5)], "又改了一下").unwrap();
    let edited = s.project().tracks.clone();
    assert!(s.run("yunxin.duck", &json!({ "off": true }), &r).unwrap().text().contains("又改过，没动"));
    assert_eq!(s.project().tracks, edited);

    s.undo().unwrap();
    let right = s.apply(&[Op::Split { clip: bgm.clone(), at: 4_000_000 }], "切开").unwrap()[0].clone();
    assert!(s.run("yunxin.duck", &json!({ "off": true }), &r).unwrap().text().contains("2 段"));
    for id in [&bgm, &right] {
        assert_eq!(clip_of(&s, id).keyframes, before.iter().flat_map(|t| &t.clips).find(|c| c.id == bgm).unwrap().keyframes, "{id}");
        assert_eq!(clip_of(&s, id).audio.volume, 1.0);
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 调成一样响_最多放大5倍_太小声的点名() {
    let (mut s, dir) = fresh("even");
    let r = Reporter::silent();
    let quiet: Vec<f32> = music(4.0).iter().map(|v| v * 0.01).collect();
    let id = put(&mut s, "quiet", &quiet);
    let got = s.run("yunxin.even", &json!({ "clips": [id.as_str()] }), &r).unwrap();
    assert_eq!(clip_of(&s, &id).audio.volume, 5.0, "{}", got.text());
    assert!(got.text().contains("只能调到最大（5 倍）"), "{}", got.text());
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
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

#[test]
fn 踩点_给速度提示只在它附近找() {
    let (mut s, dir) = fresh("bpm");
    let r = Reporter::silent();
    let id = put(&mut s, "drums", &drums(120.0, 20));
    let n = |s: &mut Session, input: serde_json::Value| s.run("yunxin.beats", &input, &r).unwrap().data["marks"].as_u64().unwrap();
    let auto = n(&mut s, json!({ "clip": id.as_str(), "every": 1 }));
    let told = n(&mut s, json!({ "clip": id.as_str(), "every": 1, "bpm": 120 }));
    let half = n(&mut s, json!({ "clip": id.as_str(), "every": 1, "bpm": 60 }));
    assert_eq!(told, auto, "提示对了跟自己认的一样");
    assert!((half as f64 - auto as f64 / 2.0).abs() <= 2.0, "提示 60：拍子少一半（{half} / {auto}）");
    assert!(s.run("yunxin.beats", &json!({ "clip": id.as_str(), "bpm": 500 }), &r).is_err());
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restore_processed_sources_after_reopening() {
    let (mut s, d) = fresh("restore-sources");
    let r = Reporter::silent();
    let main = s.project().tracks[0].id.clone();
    let original = Source::Video { path: "original.mp4".into(), duration: Some(8_000_000) };
    let smooth = Source::Video { path: "smooth.mp4".into(), duration: Some(4_000_000) };
    let saved = json!({ "smooth.mp4": { "source": original, "from": 2_000_000 } });
    let sound = "assets/云鑫/人声分离/abc-0-2/vocals.wav";
    let records = json!({ "v": { "source": original, "aid": "v-vocals", "volume": 0.6, "made": sound } });
    let mut v = Clip::new("v".into(), smooth, 0, 500_000, 3_000_000);
    v.audio.volume = 0.0;
    let a = Clip::new("v-vocals".into(), Source::Audio { path: sound.into(), duration: None, stream: None }, 0, 0, 2_500_000);
    s.apply(&[
        Op::AddClip { track: main, clip: v },
        Op::AddTrack { kind: TrackKind::Audio, at: None, name: "人声".into(), id: Some("ta".into()) },
        Op::AddClip { track: "ta".into(), clip: a },
        Op::Link { clips: vec!["v".into(), "v-vocals".into()] },
        Op::SetProject { path: "/meta/interpolated".into(), value: json!(saved.to_string()) },
        Op::SetProject { path: "/meta/separated".into(), value: json!(records.to_string()) },
    ], "放片段").unwrap();
    let mut s = Session::open(&d, Config::from_env()).unwrap();
    let before = s.project().clone();
    let off = json!({ "clip": "v", "smooth": "off" });
    assert!(s.run("yunxin.motion-edit", &off, &r).is_err());
    assert_eq!(&before, s.project());
    std::fs::write(d.join("original.mp4"), b"fixture").unwrap();
    s.run("yunxin.motion-edit", &off, &r).unwrap();
    let after = s.project().clone();
    let v = yunxin_core::query::find_clip(&after, &"v".into()).unwrap().1;
    assert_eq!((v.src_in, v.src_out, &v.source), (2_500_000, 5_000_000, &original));
    s.run("yunxin.voice", &json!({ "clips": ["v"], "mode": "off" }), &r).unwrap();
    let v = yunxin_core::query::find_clip(s.project(), &"v".into()).unwrap().1;
    assert_eq!(v.audio.volume, 0.6);
    assert!(v.link.is_none());
    assert!(yunxin_core::query::find_clip(s.project(), &"v-vocals".into()).is_none());
    s.undo().unwrap();
    assert_eq!(s.project(), &after);
    s.undo().unwrap();
    assert_eq!(s.project(), &before);
    std::fs::remove_dir_all(d).unwrap();
}
