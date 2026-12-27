
use serde_json::{json, Value};
use yunxin_core::*;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fields.json");

fn manifest() -> Value {
    yunxin_core::fields::manifest()
}

#[test]
fn text_source_keeps_the_existing_draft_shape() {
    let old: Source = serde_json::from_value(json!({"type":"text","text":"旧标题"})).unwrap();
    let mut saved = serde_json::to_value(old).unwrap();
    assert_eq!(saved["type"], "text");
    assert_eq!(saved["text"], "旧标题");
    assert!(saved.get("max_width").is_none());
    saved["max_width"] = json!(0.75);
    saved["runs"] = json!([{"from":0,"to":1,"weight":700}]);
    let restored: Source = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(serde_json::to_value(&restored).unwrap(), saved);
    assert!(std::mem::size_of::<Source>() < std::mem::size_of::<TextContent>());
}

#[test]
fn fields_json_is_current() {
    let now = serde_json::to_string_pretty(&manifest()).unwrap() + "\n";
    if std::env::var_os("YUNXIN_WRITE_FIELDS").is_some() {
        std::fs::write(FILE, &now).unwrap();
    }
    let saved = std::fs::read_to_string(FILE).unwrap_or_default();
    assert!(saved == now, "fields.json 过期了：cd crates/core && YUNXIN_WRITE_FIELDS=1 cargo test --test fields");
}

fn entry<'a>(m: &'a Value, scope: &str, path: &str) -> &'a Value {
    m[scope].as_array().unwrap().iter().find(|e| e["path"] == path).unwrap_or_else(|| panic!("{scope} 没有 {path}"))
}

#[test]
fn every_number_has_range_or_unit_and_paths_are_unique() {
    let m = manifest();
    for scope in ["clip", "track", "project"] {
        let list = m[scope].as_array().unwrap();
        let mut seen = std::collections::HashSet::new();
        for e in list {
            let key = format!("{} {}", e["path"], e["on"]);
            assert!(seen.insert(key.clone()), "重复：{key}");
            if matches!(e["type"].as_str(), Some("number" | "integer")) {
                assert!(e.get("unit").is_some() || e.get("min").is_some() || e.get("min_exclusive").is_some() || e.get("note").is_some(), "{scope} {} 没写范围单位（加到 fields.rs 的 NOTES）", e["path"]);
            }
        }
    }
}

#[test]
fn known_fields_have_the_right_truth() {
    let m = manifest();
    assert_eq!(entry(&m, "project", "/cover/designs")["type"], "array", "各比例封面整组保存");
    let e = entry(&m, "clip", "/visual/adjust/brightness");
    assert_eq!((e["min"].as_f64(), e["max"].as_f64(), e["keyframe"].as_str()), (Some(-1.0), Some(1.0), Some("brightness")));
    assert_eq!(entry(&m, "clip", "/visual/blend")["values"].as_array().unwrap().len(), 17);
    assert!(entry(&m, "clip", "/visual/blend")["values"].as_array().unwrap().contains(&json!("soft_light")));
    assert!(entry(&m, "clip", "/visual/blend")["values"].as_array().unwrap().contains(&json!("luminosity")));
    let fade = entry(&m, "clip", "/visual/adjust/fade");
    assert_eq!((fade["min"].as_f64(), fade["max"].as_f64(), fade.get("keyframe")), (Some(0.0), Some(1.0), None), "褪色 0–1，不能打关键帧");
    assert_eq!(entry(&m, "clip", "/visual/mask/shape")["type"], "enum");
    assert_eq!(entry(&m, "clip", "/visual/mask")["optional"], true);
    assert_eq!(entry(&m, "clip", "/visual/mask")["required"], json!(["shape"]));
    assert_eq!(entry(&m, "clip", "/visual/anim/in")["required"], json!(["name", "duration"]));
    assert_eq!(entry(&m, "clip", "/visual/effects/*/params/*")["type"], "number");
    assert_eq!(entry(&m, "clip", "/visual/mask/feather")["keyframe"], "mask_feather");
    assert_eq!(entry(&m, "clip", "/visual/mask/feather")["under"], "/visual/mask");
    assert!(entry(&m, "clip", "/disabled").get("optional").is_none(), "不是 Option 的不能给 null");
    assert_eq!(entry(&m, "clip", "/audio/volume")["enforced"], true);
    assert_eq!(entry(&m, "clip", "/audio/fade_in")["type"], "integer");
    assert_eq!(entry(&m, "clip", "/audio/voice")["values"].as_array().unwrap().len(), 20);
    let w = entry(&m, "clip", "/source/style/weight");
    assert_eq!((w["type"].as_str(), w["min"].as_f64(), w["on"].as_str()), (Some("integer"), Some(100.0), Some("text")));
    assert_eq!(entry(&m, "clip", "/source/style/strokes/*/color")["type"], "color");
    assert_eq!(entry(&m, "clip", "/source/style/align")["values"], json!(["left", "center", "right"]));
    assert_eq!(entry(&m, "clip", "/source/style/letter_spacing")["unit"], "em（字号的倍数）");
    assert!(entry(&m, "clip", "/source/style/fill")["shape"].as_str().unwrap().contains("solid"));
    assert_eq!(entry(&m, "track", "/caption_style/karaoke")["values"], json!(["sung", "word", "box", "pop", "color", "reveal", "fade", "rise", "pop_in", "blur", "grow", "bump", "mark", "underline"]));
    assert_eq!(entry(&m, "track", "/caption_style/second/size")["on"], json!(["caption"]));
    assert_eq!(entry(&m, "project", "/settings/magnet")["type"], "bool");
    assert_eq!(m["effects"]["chroma_key"]["params"]["color_rgb"]["default"], 65280.0);
    assert_eq!(m["effects"]["beauty"]["params"]["smooth"]["max"], 1.0);
    assert_eq!(m["effects_not_drawn"], json!([]));
    assert_eq!(m["effects"]["reshape"]["params"]["slim"]["max"], 1.0);
    assert_eq!(m["effects"]["cutout"]["params"]["softness"]["default"], 0.3);
    assert!(m["keyframe"]["eases"].as_array().unwrap().contains(&json!("ease_in_out")));
    let paths: Vec<&str> = m["clip"].as_array().unwrap().iter().filter_map(|e| e["path"].as_str()).collect();
    for bad in ["/source/style/bold", "/source/style/color", "/source/style/stroke", "/source/style/line_spacing", "/start", "/speed", "/face_mask", "/matte"] {
        assert!(!paths.contains(&bad), "{bad} 不该在");
    }
}

#[test]
fn cutout_mode_is_optional_and_discrete() {
    assert_eq!(manifest()["effects"]["cutout"]["params"]["mode"]["type"], "integer");
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.tracks[0].clips.push(Clip::new("v".into(), Source::Image { path: "a.png".into() }, 0, 0, SECOND));
    let set = |params| apply(&p, &[Op::Set { clip: "v".into(), path: "/visual/effects".into(), value: json!([{"name":"cutout","params":params}]) }]);
    assert!(set(json!({"softness":0.3})).is_ok());
    for mode in 0..=4 {
        assert!(set(json!({"mode":mode})).is_ok());
    }
    for mode in [-1., 1.5, 5.] {
        assert!(set(json!({"mode":mode})).is_err());
    }
}

#[test]
fn every_listed_path_is_accepted_by_core() {
    let m = manifest();
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.tracks.push(Track::new("tc".into(), TrackKind::Caption));
    p.tracks.push(Track::new("tt".into(), TrackKind::Text));
    p.tracks.push(Track::new("ta".into(), TrackKind::Audio));
    p.tracks[0].clips.push(Clip::new("v".into(), Source::Video { path: "a.mp4".into(), duration: None }, 0, 0, 1_000_000));
    p.tracks[2].clips.push(Clip::new("x".into(), Source::Text(Box::new(TextContent { text: "字".into(), ..Default::default() })), 0, 0, 1_000_000));
    p.tracks[3].clips.push(Clip::new("a".into(), Source::Audio { path: "a.m4a".into(), duration: None, stream: None }, 0, 0, 1_000_000));
    let sample = |e: &Value| -> Option<Value> {
        let v = match e["type"].as_str()? {
            "number" | "integer" => {
                let lo = e["min"].as_f64().or(e["min_exclusive"].as_f64().map(|x| x + 0.5)).unwrap_or(0.0);
                let x = e["max"].as_f64().map_or(lo.max(e["default"].as_f64().unwrap_or(lo)), |hi| (lo + hi) / 2.0).min(e["max_exclusive"].as_f64().map_or(f64::MAX, |x| x - 0.25));
                if e["type"] == "integer" { json!(x.round() as i64) } else { json!(x) }
            }
            "bool" => json!(true),
            "color" => json!("#12345678"),
            "enum" => e["values"][0].clone(),
            "string" => json!("s"),
            _ => return None,
        };
        Some(v)
    };
    let whole = |list: &Value, e: &Value| -> Option<Value> {
        let mut o = serde_json::Map::new();
        for k in e["required"].as_array()? {
            let k = k.as_str()?;
            let want = format!("{}/{k}", e["path"].as_str()?);
            let child = list.as_array()?.iter().find(|c| c["path"] == want)?;
            o.insert(k.into(), sample(child)?);
        }
        Some(Value::Object(o))
    };
    let mut tried = 0;
    for e in m["clip"].as_array().unwrap() {
        let path = e["path"].as_str().unwrap();
        let on = e["on"].as_str().or_else(|| e["on"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str())).unwrap_or("video");
        let clip = match on {
            "video" => "v",
            "text" => "x",
            "audio" => "a",
            _ => continue,
        };
        if path.contains('*') || e.get("under").is_some() || (e["optional"] == true && e["type"] != "object") {
            continue;
        }
        let Some(value) = sample(e).or_else(|| (e["type"] == "object" && e.get("required").is_some()).then(|| whole(&m["clip"], e)).flatten()) else { continue };
        apply(&p, &[Op::Set { clip: clip.into(), path: path.into(), value: value.clone() }]).unwrap_or_else(|err| panic!("{path} = {value}：{err}"));
        tried += 1;
    }
    for e in m["track"].as_array().unwrap() {
        let path = e["path"].as_str().unwrap();
        if path.contains('*') || e.get("under").is_some() || e["optional"] == true || path == "/main" {
            continue;
        }
        let Some(value) = sample(e) else { continue };
        apply(&p, &[Op::SetTrack { track: "tc".into(), path: path.into(), value: value.clone() }]).unwrap_or_else(|err| panic!("轨道 {path} = {value}：{err}"));
        tried += 1;
    }
    for e in m["project"].as_array().unwrap() {
        let path = e["path"].as_str().unwrap();
        if path.contains('*') || e["optional"] == true {
            continue;
        }
        let Some(value) = sample(e) else { continue };
        apply(&p, &[Op::SetProject { path: path.into(), value: value.clone() }]).unwrap_or_else(|err| panic!("草稿 {path} = {value}：{err}"));
        tried += 1;
    }
    assert!(tried > 60, "只试了 {tried} 条");
    assert!(apply(&p, &[Op::Set { clip: "x".into(), path: "/source/style/bold".into(), value: json!(true) }]).is_err());
}

#[test]
fn colour_tools_are_optional_in_files() {
    let old = r#"{"version":1,"stage":{"width":1080,"height":1920},"tracks":[{"id":"t1","kind":"video","clips":[{"id":"c1","start":0,"src_in":0,"src_out":1000000,"source":{"type":"image","path":"a.png"},"visual":{"opacity":0.5}}]}]}"#;
    let p = Project::from_json(old).unwrap();
    let json = p.to_json();
    assert!(!json.contains("hsl") && !json.contains("curves") && !json.contains("wheels"), "没改的不该写进文件");
    let set = |p: &Project, path: &str, v: serde_json::Value| apply(p, &[serde_json::from_value(serde_json::json!({ "op": "set", "clip": "c1", "path": path, "value": v })).unwrap()]).unwrap().project;
    let q = set(&p, "/visual/hsl/orange/saturation", serde_json::json!(-0.3));
    let c = &q.tracks[0].clips[0].visual;
    assert_eq!(c.hsl.orange.saturation, -0.3);
    let v: serde_json::Value = serde_json::from_str(&q.to_json()).unwrap();
    assert_eq!(v["tracks"][0]["clips"][0]["visual"]["hsl"], serde_json::json!({ "orange": { "hue": 0.0, "saturation": -0.3, "lightness": 0.0 } }));
    let q = set(&q, "/visual/curves/master", serde_json::json!([[0.5, 0.6]]));
    let q = set(&q, "/visual/wheels/shadows/b", serde_json::json!(0.2));
    assert_eq!(q.tracks[0].clips[0].visual.curves.master, vec![[0.5, 0.6]]);
    assert_eq!(q.tracks[0].clips[0].visual.wheels.shadows.b, 0.2);
    let back = set(&set(&set(&q, "/visual/hsl", serde_json::json!({})), "/visual/curves", serde_json::json!({})), "/visual/wheels/shadows/b", serde_json::json!(0));
    assert_eq!(back.to_json(), json, "改回去以后跟原来一样");
}

#[test]
fn every_effect_and_param_has_english() {
    let m = manifest();
    let mut missing = Vec::new();
    for (name, e) in m["effects"].as_object().unwrap() {
        if e["label_en"].as_str().unwrap_or("").is_empty() { missing.push(name.clone()); }
        for (k, p) in e["params"].as_object().unwrap() {
            if p["label_en"].as_str().unwrap_or("").is_empty() { missing.push(format!("{name}/{k}")); }
        }
    }
    assert!(missing.is_empty(), "这些没有英文叫法：{missing:?}");
}
