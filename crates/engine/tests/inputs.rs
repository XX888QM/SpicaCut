
mod common;

use serde_json::Value;
use std::path::PathBuf;
use yunxin_core::{Clip, Id, Op, Reporter, TrackKind};
use yunxin_engine::{inputs, Config, Session};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/inputs.json");
const RECORDED: &str = "features.json";
const DIALOG: &str = "template-dialog.json";

fn recording(name: &str) -> PathBuf {
    let dir = std::env::var_os("YX_RECORDING_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/ui/src/editor/harness/contract"));
    dir.join(name)
}

#[test]
fn 每个功能都有输入写法_没有多的() {
    let names: Vec<String> = yunxin_engine::tools::actions().as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap().to_string()).collect();
    let missing: Vec<&String> = names.iter().filter(|n| inputs::input(n).is_none()).collect();
    assert!(missing.is_empty(), "这些功能没写输入写法（在 crates/engine/src/inputs.rs 的 input 里加一行）：{missing:?}");
    for a in yunxin_engine::glue::actions() {
        assert_eq!(a.input["type"], "object", "{} 的 feature_list 没带上输入写法", a.id);
    }
    assert_eq!(inputs::all().as_object().unwrap().len(), names.len());
}

#[test]
fn inputs_json_没过期() {
    let now = serde_json::to_string_pretty(&inputs::all()).unwrap() + "\n";
    if std::env::var_os("YUNXIN_WRITE_INPUTS").is_some() {
        std::fs::write(FILE, &now).unwrap();
    }
    assert!(std::fs::read_to_string(FILE).unwrap_or_default() == now, "inputs.json 过期了：cd crates/engine && YUNXIN_WRITE_INPUTS=1 cargo test --test inputs，再跑界面的 recheck.sh");
}

#[test]
fn 带中文名的枚举_都有英文名() {
    fn walk(v: &Value, at: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Object(l)) = m.get("labels") {
                    for (k, zh) in l {
                        if m["labels_en"][k].as_str().unwrap_or("").is_empty() {
                            out.push(format!("{at} {k}（{}）", zh.as_str().unwrap_or("")));
                        }
                    }
                }
                for (k, x) in m { walk(x, &format!("{at}/{k}"), out); }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, at, out)),
            _ => {}
        }
    }
    let mut missing = Vec::new();
    walk(&yunxin_engine::inputs::all(), "", &mut missing);
    assert!(missing.is_empty(), "这些没有英文名（补在 inputs.rs 的 LABELS_EN）：{missing:?}");
}

#[test]
fn 枚举照代码() {
    let v = inputs::input("yunxin.voice").unwrap();
    let modes: Vec<&str> = v["properties"]["mode"]["enum"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    for id in yunxin_core::fields::VOICES {
        assert!(modes.contains(&id), "变声 {id} 没在 mode 里");
        assert!(v["properties"]["mode"]["labels"][id].as_str().is_some_and(|l| !l.is_empty()), "{id} 没中文名");
    }
    let film = inputs::input("yunxin.make-film").unwrap();
    for spec in yunxin_templates::template_specs().into_iter().filter(|s| s.make.is_some()) {
        for f in &spec.fields {
            assert!(film["properties"].get(&f.id).is_some(), "一键成片模板 {} 的字段 {} 界面会发，make-film 的写法里没有", spec.id, f.id);
        }
    }
}

const NOT_REPLAYED: &[(&str, &str)] = &[
    ("yunxin.pic-mask", "要人脸模型；打码在 e2e 阶段四真跑"),
    ("yunxin.pic-cutout", "要人像抠图模型"),
    ("yunxin.pic-reshape", "要人脸模型"),
    ("yunxin.pic-face", "要人脸模型和 478 点人脸关键点模型"),
    ("yunxin.motion-edit", "防抖、补帧逐帧算画面，慢；e2e 阶段四真跑"),
    ("yunxin.talk-listen", "要语音识别模型；口播真软件脚本真跑"),
];
const NEED_MODEL_MODES: [&str; 2] = ["vocals", "accompaniment"];
fn may_do_nothing(name: &str, input: &Value) -> bool {
    (name == "yunxin.voice" && input["mode"] == "off") || name == "yunxin.even" || name == "yunxin.pic-shots"
}

fn fixture(kinds: &serde_json::Map<String, Value>) -> (Session, PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("yx-ui-inputs-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    let mut s = Session::create(&d, "界面输入重放", Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    let rate = 24_000.0;
    let drums: Vec<f32> = (0..(rate as usize * 40))
        .map(|i| {
            let t = i as f64 / rate;
            let k = (t - 0.25).rem_euclid(0.5);
            (0.9 * (2.0 * std::f64::consts::PI * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp()) as f32
        })
        .collect();
    std::fs::write(s.abs("assets/drums.wav"), yunxin_ai::tts::wav::encode(&drums)).unwrap();
    let sample = common::sample();
    let video = s.import(&[sample], false).unwrap().remove(0);
    let main = s.project().tracks.iter().find(|t| t.main).map(|t| t.id.clone()).expect("新草稿有主轨");
    let mut ops = vec![Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(Id::from("ta")) }];
    let (mut at_v, mut at_a) = (0, 0);
    for (id, kind) in kinds {
        let (track, rel, at) = match kind.as_str() {
            Some("audio") => (Id::from("ta"), "assets/drums.wav".to_string(), &mut at_a),
            _ => (main.clone(), video.clone(), &mut at_v),
        };
        let source = s.source_of(&rel).unwrap();
        let len = source.duration().unwrap().min(if kind == "audio" { 40_000_000 } else { 6_000_000 });
        ops.push(Op::AddClip { track, clip: Clip::new(Id::from(id.as_str()), source, *at, 0, len) });
        *at += len;
    }
    s.apply(&ops, "放片段").unwrap();
    (s, d)
}

#[test]
fn 界面发的功能输入_照写法_真跑() {
    let text = std::fs::read_to_string(recording(RECORDED)).expect("先在 harness 里跑 npx playwright test features（点遍功能按钮，录下 contract/features.json）；recheck.sh 会跑");
    let fx: Value = serde_json::from_str(&text).unwrap();
    let calls = fx["calls"].as_array().unwrap();
    assert!(calls.len() >= 20, "录到的功能调用太少（{}），点遍了吗", calls.len());
    let mut bad = Vec::new();
    for c in calls {
        let (name, input) = (c["name"].as_str().unwrap(), &c["input"]);
        for p in inputs::check(name, input) {
            bad.push(format!("{name} {input}：{p}"));
        }
    }
    assert!(bad.is_empty(), "界面发的功能输入跟 engine 的写法对不上：\n{}", bad.join("\n"));

    let (mut s, dir) = fixture(fx["kinds"].as_object().unwrap());
    let r = Reporter::silent();
    let (mut ran, mut skipped) = (0, Vec::new());
    for c in calls {
        let (name, input) = (c["name"].as_str().unwrap(), &c["input"]);
        if let Some((_, why)) = NOT_REPLAYED.iter().find(|x| x.0 == name) {
            skipped.push(format!("{name}（{why}）"));
            continue;
        }
        if name == "yunxin.voice" && input["mode"].as_str().is_some_and(|m| NEED_MODEL_MODES.contains(&m)) {
            skipped.push(format!("{name} {}（要人声分离模型）", input["mode"]));
            continue;
        }
        let before = s.project().clone();
        let mut primed = false;
        if input.get("off") == Some(&Value::Bool(true)) {
            if let Some(on) = calls.iter().rev().find(|x| x["name"] == name && x["input"].get("off").is_none()) {
                primed = s.run(name, &on["input"], &r).is_ok();
            }
        }
        match s.run(name, input, &r) {
            Err(e) => bad.push(format!("{name} {input}：真 engine 不收：{}", e.message)),
            Ok(got) => {
                ran += 1;
                println!("好 {name} {input}：{}", got.lines.first().cloned().unwrap_or_default());
                if s.project() == &before && !primed && !may_do_nothing(name, input) {
                    bad.push(format!("{name} {input}：说做好了，草稿没变"));
                }
            }
        }
        while s.project() != &before {
            if s.undo().unwrap().is_none() {
                bad.push(format!("{name} {input}：撤不回去了"));
                break;
            }
        }
    }
    skipped.sort();
    skipped.dedup();
    for x in &skipped {
        println!("没重放 {x}");
    }
    println!("界面录下 {} 次功能调用：照写法全查过；真跑 {ran} 次", calls.len());
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn 模板对话框_一键成片的输入_照写法_真做() {
    let text = std::fs::read_to_string(recording(DIALOG)).expect("先在 harness 里跑 npx playwright test template-dialog（recheck.sh 第 ③ 步）");
    let fx: Value = serde_json::from_str(&text).unwrap();
    let make = fx["make"].as_array().unwrap();
    assert_eq!(make.len(), 4, "一键成片 4 套都要点到");
    let mut bad = Vec::new();
    for m in make {
        for p in inputs::check("yunxin.make-film", &m["input"]) {
            bad.push(format!("{}：{p}", m["template"]));
        }
    }
    let kinds = serde_json::json!({ "v1": "video" });
    let (mut s, dir) = fixture(kinds.as_object().unwrap());
    let photo = |name: &str, w: u32, h: u32| {
        let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, 120, 255]).collect();
        yunxin_render::harness::write_png(&s.abs(name), w, h, &px).unwrap();
    };
    std::fs::create_dir_all(s.abs("media")).unwrap();
    for (n, w, h) in [("media/照片1.png", 270, 360), ("media/照片2.png", 360, 270), ("media/照片3.png", 300, 300), ("media/门头.png", 270, 480)] {
        photo(n, w, h);
    }
    std::fs::copy(common::sample(), s.abs("media/走一圈.mp4")).unwrap();
    let r = Reporter::silent();
    for m in make {
        let (name, input) = (m["template"].as_str().unwrap(), &m["input"]);
        let before = s.project().clone();
        let mut got = s.run("yunxin.make-film", input, &r);
        if got.as_ref().is_ok_and(|g| g.data["ask"] == true) {
            let mut again = input.clone();
            again["mode"] = serde_json::json!("append");
            got = s.run("yunxin.make-film", &again, &r);
        }
        match got {
            Err(e) => bad.push(format!("{name}：真 engine 不收：{}", e.message)),
            Ok(g) if s.project() == &before => bad.push(format!("{name}：说做好了，草稿没变：{}", g.text())),
            Ok(g) => println!("好 {name}：{}", g.lines.first().cloned().unwrap_or_default()),
        }
        while s.project() != &before && s.undo().unwrap().is_some() {}
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}

#[test]
#[ignore]
fn 界面发的重功能_装了模型_真跑() {
    let store = std::env::var_os("YX_MODELS_STORE").map(PathBuf::from).expect("要 YX_MODELS_STORE（模型库存放目录），accept.sh 的「重功能」会给");
    let pack = |id: &str| -> PathBuf {
        let d = store.join("packs").join(id);
        let v = std::fs::read_dir(&d).ok().and_then(|r| r.flatten().map(|e| e.path()).find(|p| p.is_dir() && p.join(".installed.json").is_file()));
        v.unwrap_or_else(|| panic!("跳过：没装模型 {id}（{}）", d.display()))
    };
    let speech = std::env::temp_dir().join(format!("yx-heavy-speech-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&speech);
    std::fs::create_dir_all(&speech).unwrap();
    std::os::unix::fs::symlink(store.join("packs/asr-runtime-macos"), speech.join("程序")).unwrap();
    let _ = pack("asr-runtime-macos");
    let config = Config {
        speech_dir: Some(speech.clone()),
        library_dir: None,
        face_model: Some(pack("face-yunet").join("face_detection_yunet_2023mar.onnx")),
        separation_dir: Some(pack("vocal-split-spleeter")),
        matting_model: Some(pack("matting-modnet").join("portrait.onnx")),
        face_mesh_model: Some(pack("face-mesh-478").join("face_mesh_478.onnx")),
        ..Config::from_env()
    };
    let text = std::fs::read_to_string(recording(RECORDED)).expect("先跑 recheck.sh 录 features.json");
    let fx: Value = serde_json::from_str(&text).unwrap();
    let calls: Vec<&Value> = fx["calls"].as_array().unwrap().iter().filter(|c| {
        let n = c["name"].as_str().unwrap();
        NOT_REPLAYED.iter().any(|x| x.0 == n && n != "yunxin.talk-listen") || (n == "yunxin.voice" && c["input"]["mode"].as_str().is_some_and(|m| NEED_MODEL_MODES.contains(&m)))
    }).collect();
    assert!(calls.len() >= 10, "界面录到的重功能调用太少（{}）", calls.len());
    let (mut s, dir) = fixture(fx["kinds"].as_object().unwrap());
    s.config = config;
    let r = Reporter::silent();
    let mut bad = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for c in calls {
        let (name, input) = (c["name"].as_str().unwrap(), &c["input"]);
        if !seen.insert(format!("{name}{input}")) {
            continue;
        }
        let before = s.project().clone();
        let mut primed = false;
        let switch = ["off", "kind", "steady"].into_iter().find(|k| input[*k] == "off" || (*k == "off" && input[*k] == true));
        if let Some(k) = switch {
            let on = fx["calls"].as_array().unwrap().iter().rev().find(|x| x["name"] == name && if k == "off" { x["input"].get("off").is_none() } else { x["input"].get(k).is_some_and(|v| v != "off") });
            if let Some(on) = on {
                primed = s.run(name, &on["input"], &r).is_ok();
            }
        }
        if input.get("smooth").is_some() {
            let clip = Id::from(input["clip"].as_str().unwrap());
            s.apply(&[Op::SetSpeed { clip, speed: yunxin_core::Speed::Constant(0.5), ripple: true }], "先放慢").unwrap();
        }
        let _ = primed;
        let mid = s.project().clone();
        let t = std::time::Instant::now();
        match s.run(name, input, &r) {
            Err(e) => bad.push(format!("{name} {input}：真 engine 不收：{}", e.message)),
            Ok(got) => {
                println!("好 {name} {input}（{:.1} 秒）：{}", t.elapsed().as_secs_f64(), got.lines.first().cloned().unwrap_or_default());
                if s.project() == &mid {
                    bad.push(format!("{name} {input}：说做好了，草稿没变"));
                }
                if got.data.get("ok") == Some(&Value::Bool(false)) {
                    bad.push(format!("{name} {input}：没做干净：{}", got.lines.join("；")));
                }
            }
        }
        while s.project() != &before {
            if s.undo().unwrap().is_none() {
                bad.push(format!("{name} {input}：撤不回去了"));
                break;
            }
        }
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&speech);
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}
