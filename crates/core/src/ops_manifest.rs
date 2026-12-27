
use crate::ops::Op;
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};

fn samples() -> Vec<(Value, &'static [(&'static str, &'static str)])> {
    let clip = json!({ "id": "c1", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "a.png" } });
    let cue = json!({ "start": 0, "end": 1_000_000, "text": "字", "words": [{ "text": "字", "start": 0, "end": 1_000_000 }], "second": "two" });
    vec![
        (json!({ "op": "add_track", "kind": "video", "at": 1, "name": "轨", "id": "t9" }), &[]),
        (json!({ "op": "remove_track", "track": "t1" }), &[]),
        (json!({ "op": "move_track", "track": "t1", "to": 1 }), &[]),
        (json!({ "op": "set_track", "track": "t1", "path": "/hidden", "value": true }), &[]),
        (json!({ "op": "add_clip", "track": "t1", "clip": clip }), &[("clip", "Clip")]),
        (json!({ "op": "overwrite_clip", "track": "t1", "at": 0, "clip": clip }), &[("clip", "Clip")]),
        (json!({ "op": "insert_clip", "track": "t1", "at": 0, "clip": clip }), &[("clip", "Clip")]),
        (json!({ "op": "split", "clip": "c1", "at": 500_000 }), &[]),
        (json!({ "op": "delete", "clips": ["c1"], "ripple": true }), &[]),
        (json!({ "op": "trim", "clip": "c1", "edge": "start", "to": 100_000, "ripple": true }), &[]),
        (json!({ "op": "move", "clip": "c1", "start": 100_000, "track": "t2" }), &[]),
        (json!({ "op": "slip", "clip": "c1", "by": 100_000 }), &[]),
        (json!({ "op": "set_speed", "clip": "c1", "speed": { "constant": 2.0 }, "ripple": true }), &[("speed", "Speed")]),
        (json!({ "op": "cut_range", "start": 0, "end": 100_000 }), &[]),
        (json!({ "op": "set", "clip": "c1", "path": "/visual/opacity", "value": 0.5 }), &[]),
        (json!({ "op": "set_keyframe", "clip": "c1", "prop": "x", "at": 0, "value": 1.5, "ease": "linear" }), &[]),
        (json!({ "op": "remove_keyframe", "clip": "c1", "prop": "x", "at": 0 }), &[]),
        (json!({ "op": "add_transition", "clip": "c1", "kind": "fade", "duration": 500_000 }), &[]),
        (json!({ "op": "remove_transition", "clip": "c1" }), &[]),
        (json!({ "op": "freeze", "clip": "c1", "at": 0, "duration": 3_000_000, "id": "c9" }), &[]),
        (json!({ "op": "reverse", "clip": "c1" }), &[]),
        (json!({ "op": "mirror", "clip": "c1", "vertical": true }), &[]),
        (json!({ "op": "rotate", "clip": "c1", "degrees": 90.5 }), &[]),
        (json!({ "op": "crop", "clip": "c1", "crop": { "left": 0.1, "top": 0.0, "right": 0.0, "bottom": 0.0 } }), &[("crop", "Crop")]),
        (json!({ "op": "replace_source", "clip": "c1", "source": { "type": "image", "path": "b.png" } }), &[("source", "Source")]),
        (json!({ "op": "add_cue", "track": "t1", "cue": cue, "id": "c9" }), &[("cue", "CueInput")]),
        (json!({ "op": "edit_cue", "clip": "c1", "text": "字", "words": [{ "text": "字", "start": 0, "end": 1_000_000 }], "second": "two" }), &[("words", "WordTime[]")]),
        (json!({ "op": "set_cues", "track": "t1", "cues": [cue] }), &[("cues", "CueInput[]")]),
        (json!({ "op": "link", "clips": ["c1", "c2"] }), &[]),
        (json!({ "op": "unlink", "clips": ["c1", "c2"] }), &[]),
        (json!({ "op": "make_compound", "clips": ["c1", "c2"], "id": "c9" }), &[]),
        (json!({ "op": "break_compound", "clip": "c1" }), &[]),
        (json!({ "op": "open_compound", "clip": "c1", "id": "tl9" }), &[]),
        (json!({ "op": "duplicate", "clips": ["c1"] }), &[]),
        (json!({ "op": "paste", "track": "t1", "at": 0, "clips": [clip] }), &[("clips", "Clip[]")]),
        (json!({ "op": "detach_audio", "clip": "c1", "id": "c9" }), &[]),
        (json!({ "op": "set_project", "path": "/name", "value": "草稿" }), &[]),
        (json!({ "op": "add_marker", "at": 0, "label": "看这里", "id": "m9" }), &[]),
        (json!({ "op": "remove_marker", "marker": "m1" }), &[]),
        (json!({ "op": "set_marker", "marker": "m1", "at": 1000000, "color": "#AABBCC" }), &[]),
        (json!({ "op": "rename_marker", "marker": "m1", "label": "看这里" }), &[]),
        (json!({ "op": "add_timeline", "name": "竖版", "id": "tl9" }), &[]),
        (json!({ "op": "duplicate_timeline", "timeline": "tl1", "name": "竖版", "id": "tl9" }), &[]),
        (json!({ "op": "rename_timeline", "timeline": "tl1", "name": "竖版" }), &[]),
        (json!({ "op": "remove_timeline", "timeline": "tl1" }), &[]),
        (json!({ "op": "switch_timeline", "timeline": "tl1" }), &[]),
        (json!({ "op": "move_timeline", "timeline": "tl1", "to": 1 }), &[]),
        (json!({ "op": "nest_timeline", "timeline": "tl1", "track": "t1", "at": 0, "id": "c9" }), &[]),
    ]
}

pub const INTERNAL: &[&str] = &["patch"];

fn parse<T: DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}

fn expected(err: &str) -> Option<Vec<String>> {
    let rest = err.split_once("unknown variant `~?~`, expected ")?.1;
    Some(rest.split('`').skip(1).step_by(2).map(String::from).collect())
}

pub fn names() -> Vec<String> {
    expected(&parse::<Op>(&json!({ "op": "~?~" })).err().unwrap_or_default()).unwrap_or_default()
}

fn field(sample: &Value, key: &str, of: Option<&str>) -> Value {
    let v = &sample[key];
    let with = |x: Value| {
        let mut s = sample.clone();
        s[key] = x;
        parse::<Op>(&s)
    };
    let mut f = Map::new();
    if let Some(name) = of {
        f.insert("type".into(), json!(if v.is_array() { "array" } else { "object" }));
        f.insert("of".into(), json!(name));
        let obj = if let Some(a) = v.as_array() { a.first().cloned().unwrap_or(Value::Null) } else { v.clone() };
        if let Some(o) = obj.as_object() {
            let req: Vec<&String> = o
                .keys()
                .filter(|k| {
                    let mut x = obj.clone();
                    x.as_object_mut().unwrap().remove(*k);
                    with(if v.is_array() { json!([x]) } else { x }).is_err_and(|e| e.contains("missing field"))
                })
                .collect();
            f.insert("required".into(), json!(req));
        }
        return Value::Object(f);
    }
    if with(json!({ "x": 1 })).is_ok() && with(json!("x")).is_ok() {
        f.insert("type".into(), json!("any"));
        return Value::Object(f);
    }
    let t = match v {
        Value::Bool(_) => "bool",
        Value::Number(_) if with(json!(1.5)).is_ok() => "number",
        Value::Number(_) => "integer",
        Value::Array(a) if a.iter().all(Value::is_string) => "ids",
        Value::String(s) if crate::fields::is_color(s) => "color",
        Value::String(_) if key == "path" => "string",
        Value::String(_) => match with(json!("~?~")).err().as_deref().and_then(expected) {
            Some(values) => {
                f.insert("values".into(), json!(values));
                "enum"
            }
            None if ["clip", "track", "marker", "id"].contains(&key) => "id",
            None => "string",
        },
        _ => "any",
    };
    f.insert("type".into(), json!(t));
    Value::Object(f)
}

pub fn manifest() -> Value {
    let mut ops = Map::new();
    for (sample, objects) in samples() {
        let name = sample["op"].as_str().unwrap().to_string();
        parse::<Op>(&sample).unwrap_or_else(|e| panic!("{name} 的样子 core 不认：{e}"));
        let mut fields = Map::new();
        let mut required = Vec::new();
        for key in sample.as_object().unwrap().keys().filter(|k| *k != "op") {
            let of = objects.iter().find(|(k, _)| k == key).map(|x| x.1);
            fields.insert(key.clone(), field(&sample, key, of));
            let mut less = sample.clone();
            less.as_object_mut().unwrap().remove(key);
            if parse::<Op>(&less).is_err_and(|e| e.contains("missing field")) {
                required.push(key.clone());
            }
        }
        ops.insert(name, json!({ "fields": fields, "required": required }));
    }
    json!({
        "version": 1,
        "about": "core 的编辑操作（Op）每一种的字段：type 见 ops_manifest.rs；required 是必填的；不在 fields 里的字段 core 报错（“delete 没有 rippl 这一项，是不是 ripple？”），整批不做。internal 是撤销重做自己用的，界面不许发。",
        "ops": ops,
        "internal": INTERNAL,
    })
}

pub fn missing_samples() -> Vec<String> {
    let have: Vec<String> = samples().iter().map(|s| s.0["op"].as_str().unwrap().to_string()).collect();
    names().into_iter().filter(|n| !have.contains(n) && !INTERNAL.contains(&n.as_str())).collect()
}
