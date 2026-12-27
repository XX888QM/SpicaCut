
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::OnceLock;
use yunxin_core::*;
use yunxin_ui_contract::*;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}


const RECHECK: &str = "cd app/ui/src/editor/harness && ./recheck.sh（重新生成合同 → 点遍属性面板、跑时间线和看画面那几步重录 → 真 core 重放、画前后两帧比，编译过的话约 1 分半）";

fn fresh(fx: &Value, file: &str) {
    if let Err(e) = ui_fresh(fx) {
        panic!("{file}：{e}：{RECHECK}");
    }
}


#[test]
fn recordings_are_from_this_ui() {
    let mut stale = Vec::new();
    for f in ["payloads.json", "controls.json", "timeline-ops.json", "pixels.json", "features.json", "template-dialog.json", "templates.json"] {
        let fx: Value = serde_json::from_str(&std::fs::read_to_string(yunxin_ui_contract::recording_dir().join(f)).unwrap_or_default()).unwrap_or(Value::Null);
        if let Err(e) = ui_fresh(&fx) {
            stale.push(format!("{f}：{e}"));
        }
    }
    assert!(stale.is_empty(), "{stale:?}：{RECHECK}");
}

#[test]
fn generated_files_are_current() {
    let update = std::env::var("UPDATE").is_ok_and(|v| v == "1");
    let mut stale = Vec::new();
    for (rel, text) in ts_files() {
        let path = dir().join("../..").join(rel);
        if update {
            std::fs::write(&path, &text).unwrap();
        } else if std::fs::read_to_string(&path).unwrap_or_default() != text {
            stale.push(rel);
        }
    }
    assert!(stale.is_empty(), "{stale:?} 过期了：UPDATE=1 cargo test 重新生成");
}

#[test]
fn library_counts() {
    let lib = library();
    assert_eq!((lib["word_art"].as_array().unwrap().len(), lib["caption_looks"].as_array().unwrap().len(), lib["animations"].as_array().unwrap().len()), (18, 18, 45));
    assert_eq!(lib["fonts"].as_array().unwrap().len(), 9, "字体包 9 款");
}


fn same(sent: &Value, got: &Value) -> bool {
    match (sent, got) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-9,
        (Value::String(a), Value::String(b)) => a == b || (Color::parse(a).is_some() && Color::parse(a) == Color::parse(b)),
        (Value::Object(a), Value::Object(b)) => a.iter().all(|(k, x)| same(x, b.get(k).unwrap_or(&Value::Null))),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y)),
        (Value::Null, Value::Null) => true,
        (Value::Array(a), Value::Null) => a.is_empty(),
        (a, b) => a == b,
    }
}

fn known(orig: &Value, back: &Value, path: &str, out: &mut Vec<String>) {
    match (orig, back) {
        (Value::Object(a), Value::Object(b)) => a.iter().for_each(|(k, x)| match b.get(k) {
            Some(y) => known(x, y, &format!("{path}/{k}"), out),
            None if x.is_null() || x == &json!([]) || x == &json!({}) || x == &json!(false) => {}
            None => out.push(format!("{path}/{k}")),
        }),
        (Value::Array(a), Value::Array(b)) => a.iter().zip(b).enumerate().for_each(|(i, (x, y))| known(x, y, &format!("{path}/{i}"), out)),
        _ => {}
    }
}

fn clip_json(p: &Project, id: &str) -> Option<Value> {
    query::find_clip(p, &Id::from(id)).map(|(_, c)| serde_json::to_value(c).unwrap())
}
fn track_json(p: &Project, id: &str) -> Option<Value> {
    p.tracks.iter().find(|t| t.id.as_str() == id).map(|t| serde_json::to_value(t).unwrap())
}

fn field_manifest() -> &'static Value {
    static FIELDS: OnceLock<Value> = OnceLock::new();
    FIELDS.get_or_init(yunxin_core::fields::manifest)
}

fn same_omitted_grade(p: &Project, id: &str, path: &str, sent: &Value) -> bool {
    fn known_keys(path: &str, v: &Value, fields: &[Value]) -> bool {
        if let Some(obj) = v.as_object() {
            let prefix = format!("{path}/");
            return fields.iter().any(|f| f["path"].as_str().is_some_and(|p| p.starts_with(&prefix)))
                && obj.iter().all(|(key, value)| !key.contains('/') && known_keys(&format!("{path}/{key}"), value, fields));
        }
        fields.iter().any(|f| f["path"] == path)
    }
    fn equal<T: serde::de::DeserializeOwned + PartialEq>(sent: &Value, actual: &T) -> bool {
        serde_json::from_value::<T>(sent.clone()).is_ok_and(|v| &v == actual)
    }
    if !matches!(path, "/visual/hsl" | "/visual/curves" | "/visual/wheels") {
        return false;
    }
    let Some((_, clip)) = query::find_clip(p, &Id::from(id)) else { return false };
    let fields = field_manifest()["clip"].as_array().unwrap();
    known_keys(path, sent, fields) && match path {
        "/visual/hsl" => equal(sent, &clip.visual.hsl),
        "/visual/curves" => equal(sent, &clip.visual.curves),
        "/visual/wheels" => equal(sent, &clip.visual.wheels),
        _ => false,
    }
}

fn readback(p: &Project, op: &Value) -> std::result::Result<(), String> {
    let s = |k: &str| op[k].as_str().unwrap_or_default().to_string();
    let obj = match s("op").as_str() {
        "set" => clip_json(p, &s("clip")),
        "set_track" => track_json(p, &s("track")),
        "set_project" => Some(serde_json::to_value(p).unwrap()),
        _ => return Ok(()),
    };
    let got = obj.as_ref().and_then(|o| o.pointer(&s("path"))).cloned().unwrap_or(Value::Null);
    let scope = match s("op").as_str() { "set" => "clip", "set_track" => "track", _ => "project" };
    let path = s("path");
    if same(&op["value"], &got) || (got.is_null() && (default_of(scope, &path).is_some_and(|d| same(&op["value"], &d))
        || (scope == "clip" && same_omitted_grade(p, &s("clip"), &path, &op["value"])))) {
        Ok(())
    } else {
        Err(format!("读回来是 {got}"))
    }
}

#[test]
fn readback_absent_counts_only_for_default() {
    assert_eq!(default_of("clip", "/visual/hsl/red/lightness").and_then(|d| d.as_f64()), Some(0.0));
    assert_eq!(default_of("clip", "/visual/wheels/shadows/level").and_then(|d| d.as_f64()), Some(0.0));
    let p = Project::from_json(&json!({ "version": 1, "stage": { "width": 360, "height": 640 }, "tracks": [{ "id": "t", "kind": "video", "clips": [{ "id": "c", "source": { "type": "solid", "color": "#000000" }, "start": 0, "src_in": 0, "src_out": 1_000_000 }] }] }).to_string()).unwrap();
    assert!(readback(&p, &json!({ "op": "set", "clip": "c", "path": "/visual/hsl/red/lightness", "value": 0 })).is_ok());
    assert!(readback(&p, &json!({ "op": "set", "clip": "c", "path": "/visual/hsl/red/lightness", "value": 0.4 })).is_err());
    let read = |path, value| readback(&p, &json!({ "op": "set", "clip": "c", "path": path, "value": value }));
    assert!(read("/visual/hsl", json!({ "magenta": { "hue": 0.0, "lightness": 0.0, "saturation": 0.0 } })).is_ok());
    assert!(read("/visual/curves", json!({ "blue": [] })).is_ok());
    assert!(read("/visual/wheels", json!({})).is_ok());
    assert!(read("/visual/hsl", json!({ "magenta": { "hue": 1e-12 } })).is_err());
    assert!(read("/visual/hsl", json!({ "magenta": { "made_up": 0.0 } })).is_err());
    assert!(read("/visual/hsl", json!({ "magenta/hue": 0.0 })).is_err());
    assert!(read("/visual/curves", json!({ "blue": [[0.5, 0.5]] })).is_err());
    assert!(read("/visual/wheels", json!({ "shadows": { "r": 0.25 } })).is_err());
    let tint = serde_json::from_value(json!({ "op": "set", "clip": "c", "path": "/visual/hsl/magenta/hue", "value": 0.3 })).unwrap();
    let tinted = apply(&p, &[tint]).unwrap().project;
    let clear = json!({ "op": "set", "clip": "c", "path": "/visual/hsl", "value": { "magenta": { "hue": 0.0 } } });
    assert!(readback(&tinted, &clear).is_err());
    let restored = apply(&tinted, &[serde_json::from_value(clear.clone()).unwrap()]).unwrap().project;
    assert_eq!(clip_json(&restored, "c").unwrap().pointer("/visual/hsl"), None);
    assert!(readback(&restored, &clear).is_ok());
}

fn default_of(scope: &str, path: &str) -> Option<Value> {
    let m = field_manifest();
    let parts: Vec<&str> = path.split('/').collect();
    m[scope].as_array()?.iter().find(|e| {
        let pat: Vec<&str> = e["path"].as_str().unwrap_or("").split('/').collect();
        pat.len() == parts.len() && pat.iter().zip(&parts).all(|(a, b)| *a == "*" || a == b)
    }).and_then(|e| e.get("default").cloned())
}

#[test]
fn inspector_payloads_work_on_real_core() {
    let text = std::fs::read_to_string(yunxin_ui_contract::recording_dir().join("payloads.json")).expect("先在 harness 里跑 npx playwright test contract（点遍属性面板，录下 payloads.json）");
    let fx: Value = serde_json::from_str(&text).unwrap();
    fresh(&fx, "payloads.json");
    let mut p = Project::from_json(&fx["project"].to_string()).unwrap_or_else(|e| panic!("样机草稿 core 不认：{e}"));
    let mut extra = Vec::new();
    known(&fx["project"], &serde_json::to_value(&p).unwrap(), "", &mut extra);
    assert!(extra.is_empty(), "样机草稿里有 core 不认的字段（会被悄悄丢掉）：{extra:?}");
    let mut bad = Vec::new();
    let steps = fx["steps"].as_array().unwrap();
    assert!(steps.len() > 100, "录到的改动太少（{}），点遍了吗", steps.len());
    for (i, step) in steps.iter().enumerate() {
        let ops = step["ops"].as_array().unwrap();
        let before = p.clone();
        let mut failed = false;
        for op in ops {
            let parsed: Op = match serde_json::from_value(op.clone()) {
                Ok(o) => o,
                Err(err) => {
                    bad.push(format!("第 {i} 批 core 读不懂：{err}\n    {op}"));
                    failed = true;
                    break;
                }
            };
            match apply(&p, &[parsed]) {
                Ok(a) => {
                    p = a.project;
                    if let Err(m) = readback(&p, op) {
                        bad.push(format!("第 {i} 批 {m}\n    {op}"));
                    }
                }
                Err(err) => {
                    bad.push(format!("第 {i} 批 真 core 不收：{}\n    {op}", err.message));
                    failed = true;
                    break;
                }
            }
        }
        if failed {
            p = before;
        }
    }
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn linked_speed_keeps_text_keyframes_and_adjacent_cues_editable() {
    let p = Project::from_json(&json!({
        "version": 1, "stage": { "width": 360, "height": 640 }, "settings": { "magnet": true, "linkage": true },
        "tracks": [
            { "id": "main", "kind": "video", "main": true, "clips": [
                { "id": "v1", "source": { "type": "video", "path": "a.mp4" }, "start": 0, "src_out": 4_000_000 },
                { "id": "v2", "source": { "type": "video", "path": "b.mp4" }, "start": 4_000_000, "src_out": 4_000_000 },
            ] },
            { "id": "words", "kind": "text", "clips": [
                { "id": "title", "source": { "type": "text", "text": "标题", "word_art": "gold" }, "start": 5_000_000, "src_out": 2_000_000 },
            ] },
            { "id": "captions", "kind": "caption", "clips": [
                { "id": "s1", "source": { "type": "cue", "text": "前一句字幕" }, "start": 4_500_000, "src_out": 500_000 },
            ] },
        ],
    }).to_string()).unwrap();
    let op = |v| serde_json::from_value::<Op>(v).unwrap();
    let changed = apply(&p, &[op(json!({ "op": "set_speed", "clip": "v1", "speed": { "constant": 0.5 } }))]).unwrap().project;
    let clip = |p: &Project, id: &str| query::find_clip(p, &Id::from(id)).unwrap().1.clone();
    let title = clip(&changed, "title");
    let boundary = clip(&changed, "s1").end();
    assert_eq!((title.start, boundary), (9_000_000, 9_000_000));
    let key = |at| op(json!({ "op": "set_keyframe", "clip": "title", "prop": "x", "at": at, "value": 37 }));
    let cue = |start| op(json!({ "op": "add_cue", "track": "captions", "id": "s2", "cue": { "start": start, "end": boundary + 500_000, "text": "后一条字幕" } }));
    assert!(apply(&changed, &[key(5_100_000)]).is_err(), "旧位置已不在文字片段内");
    assert!(apply(&changed, &[cue(boundary - 10_000)]).is_err(), "不能和旧字幕重叠");
    let got = apply(&changed, &[key(title.start + 100_000), cue(boundary)]).unwrap().project;
    assert_eq!(clip(&got, "title").keyframes[&Prop::X][0].at, 100_000);
    assert_eq!(clip(&got, "s2").start, clip(&got, "s1").end(), "新字幕紧挨前一句");
}

#[test]
fn timeline_ops_work_on_real_core() {
    let text = std::fs::read_to_string(yunxin_ui_contract::recording_dir().join("timeline-ops.json")).expect("先在 harness 里跑 npx playwright test timeline-b3，录下 timeline-ops.json");
    let fx: Value = serde_json::from_str(&text).unwrap();
    fresh(&fx, "timeline-ops.json");
    let recs = fx["records"].as_array().unwrap();
    assert!(recs.len() >= 10, "录到的太少（{}）", recs.len());
    let mut bad = Vec::new();
    for r in recs {
        let name = r["name"].as_str().unwrap_or("?");
        let p = match Project::from_json(&r["before"].to_string()) {
            Ok(p) => p,
            Err(e) => {
                bad.push(format!("{name}：草稿 core 读不进来：{}", e.message));
                continue;
            }
        };
        let ops: Vec<Op> = match serde_json::from_value(r["ops"].clone()) {
            Ok(o) => o,
            Err(e) => {
                bad.push(format!("{name}：core 读不懂这批：{e}\n    {}", r["ops"]));
                continue;
            }
        };
        match apply(&p, &ops) {
            Err(e) => bad.push(format!("{name}：真 core 不收：{}\n    {}", e.message, r["ops"])),
            Ok(a) if a.project == p => bad.push(format!("{name}：真 core 收了但草稿没变\n    {}", r["ops"])),
            Ok(a) => {
                let clips = |p: &Project| p.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
                if r["more"].as_bool() == Some(true) && clips(&a.project) <= clips(&p) {
                    bad.push(format!("{name}：应该多出片段，没多（{} → {}）", clips(&p), clips(&a.project)));
                }
                for l in r["look"].as_array().into_iter().flatten() {
                    let at = l["at"].as_str().unwrap_or_default();
                    let got = look(&a.project, at);
                    if let Some(other) = l["same"].as_str() {
                        let o = look(&a.project, other);
                        if got.is_null() || got != o {
                            bad.push(format!("{name}：界面上 {at} 跟 {other} 一样，真 core 读回来是 {got} / {o}"));
                        }
                    } else if !(same(&l["want"], &got) || got.is_null() && matches!(&l["want"], Value::Bool(false) | Value::Null) || got.is_null() && l["want"] == json!("")) {
                        bad.push(format!("{name}：界面上 {at} 是 {}，真 core 读回来是 {got}", l["want"]));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} 批不对：\n{}", bad.len(), bad.join("\n"));
}

fn look(p: &Project, at: &str) -> Value {
    if at == "#markers" {
        let mut ms: Vec<Value> = p.markers.iter().map(|m| json!([m.at, m.label, m.id])).collect();
        ms.sort_by_key(|m| m[0].as_i64());
        return Value::Array(ms);
    }
    let split = |s: &str| s.find(['/', '#']).map_or((s.to_string(), String::new()), |i| (s[..i].to_string(), s[i..].to_string()));
    let (obj, rest) = if let Some(s) = at.strip_prefix("clip:") {
        let (id, rest) = split(s);
        (clip_json(p, &id), rest)
    } else if let Some(s) = at.strip_prefix("track:") {
        let (id, rest) = split(s);
        if rest == "#spans" {
            let Some(t) = p.tracks.iter().find(|t| t.id.as_str() == id) else { return Value::Null };
            let mut spans: Vec<Value> = t.clips.iter().map(|c| json!([c.start, c.end(), serde_json::to_value(&c.source).unwrap()["type"]])).collect();
            spans.sort_by_key(|s| s[0].as_i64());
            return Value::Array(spans);
        }
        (track_json(p, &id), rest)
    } else {
        (Some(serde_json::to_value(p).unwrap()), at.to_string())
    };
    obj.and_then(|o| o.pointer(&rest).cloned()).unwrap_or(Value::Null)
}

#[test]
fn feature_calls_are_current() {
    let text = std::fs::read_to_string(yunxin_ui_contract::recording_dir().join("features.json")).expect("先在 harness 里跑 npx playwright test features，录下 features.json");
    let fx: Value = serde_json::from_str(&text).unwrap();
    fresh(&fx, "features.json");
    assert!(fx["calls"].as_array().is_some_and(|c| c.len() >= 20), "features.json 里录到的功能调用太少");
}


fn pixel_files() -> PathBuf {
    let d = std::env::temp_dir().join("yunxin-ui-pixels");
    std::fs::create_dir_all(d.join("media")).unwrap();
    std::fs::create_dir_all(d.join("assets")).unwrap();
    let png = |name: &str, f: &dyn Fn(u32, u32) -> [u8; 3]| {
        let mut px = Vec::new();
        for y in 0..64 {
            for x in 0..64 {
                px.extend_from_slice(&f(x, y));
                px.push(255);
            }
        }
        yunxin_render::harness::write_png(&d.join("media").join(name), 64, 64, &px).unwrap();
    };
    png("base.png", &|_, _| [0x99, 0x66, 0x55]);
    png("green.png", &|_, _| [0, 255, 0]);
    png("skin.png", &|x, y| {
        let n = ((x * 7 + y * 13) % 5) as i32 * 6 - 12;
        [(0xD8 + n).clamp(0, 255) as u8, (0xA0 + n).clamp(0, 255) as u8, (0x7C + n).clamp(0, 255) as u8]
    });
    let body = |x: u32, y: u32| ((x as f64 - 31.5) / 16.0).powi(2) + ((y as f64 - 31.5) / 26.0).powi(2) <= 1.0;
    png("person.png", &|x, y| if body(x, y) { [0xE0, 0x20, 0x20] } else { [0x00, 0xC8, 0xDC] });
    png("person-matte.png", &|x, y| if body(x, y) { [255; 3] } else { [0; 3] });
    face_files(&d);
    let big = |name: &str, f: &dyn Fn(u32, u32) -> [u8; 3]| {
        let px: Vec<u8> = (0..160).flat_map(|y| (0..90).flat_map(move |x| { let c = f(x, y); [c[0], c[1], c[2], 255] })).collect();
        yunxin_render::harness::write_png(&d.join("media").join(name), 90, 160, &px).unwrap();
    };
    big("quad.png", &|x, y| match (x < 45, y < 80) { (true, true) => [230, 40, 40], (false, true) => [40, 200, 60], (true, false) => [40, 60, 230], (false, false) => [240, 240, 240] });
    big("bands.png", &|_, y| BAND_RGB[(y / 20) as usize]);
    big("tones.png", &|_, y| [(16 + 32 * (y / 20)) as u8; 3]);
    std::fs::write(d.join("assets/暖色.cube"), "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n").unwrap();
    d
}

const BAND_RGB: [[u8; 3]; 8] = [[0xf0, 0x50, 0x3c], [0xf5, 0x93, 0x31], [0xf2, 0xd2, 0x3c], [0x4c, 0xc4, 0x6a], [0x3f, 0xc6, 0xc9], [0x4f, 0x7d, 0xf2], [0x9a, 0x5c, 0xf0], [0xe0, 0x4f, 0xc8]];
const BANDS: [&str; 8] = ["红", "橙", "黄", "绿", "青", "蓝", "紫", "品红"];

fn face_files(d: &std::path::Path) {
    let (w, h) = (256u32, 256u32);
    let ell = |x: f64, y: f64, cx: f64, cy: f64, rx: f64, ry: f64| ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0;
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
            let mut c = if (x / 8) % 2 == 0 { [70u8, 80, 120] } else { [150, 160, 190] };
            if ell(fx, fy, 128.0, 135.0, 80.0, 105.0) {
                c = [232, 182, 150];
            }
            if ell(fx, fy, 98.0, 118.0, 13.0, 7.0) || ell(fx, fy, 158.0, 118.0, 13.0, 7.0) {
                c = [30, 22, 22];
            }
            if ell(fx, fy, 128.0, 185.0, 22.0, 6.0) {
                c = [190, 60, 70];
            }
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let png = d.join("media/face.png");
    yunxin_render::harness::write_png(&png, w, h, &px).unwrap();
    let mp4 = d.join("media/face.mp4");
    if !mp4.exists() {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-loop", "1", "-i"])
            .arg(&png)
            .args(["-t", "4", "-r", "30", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "8"])
            .arg(&mp4)
            .status()
            .expect("要装 ffmpeg");
        assert!(ok.success());
    }
    let p = |x: f64, y: f64| [x / 256.0, y / 256.0];
    let row: Vec<f64> = [p(98.0, 118.0), p(158.0, 118.0), p(128.0, 150.0), p(106.0, 185.0), p(150.0, 185.0), p(48.0, 30.0), p(160.0, 210.0)].concat().into_iter().chain([1.0]).collect();
    let frames = vec![row; 120];
    std::fs::write(d.join("media/face-points.json"), json!({ "spans": [{ "from": 0, "fps": 30.0, "count": 120, "faces": [{ "start": 0, "frames": frames }] }] }).to_string()).unwrap();
}

fn n3_geometry(name: &str, a: &[u8], b: &[u8]) -> (bool, String) {
    let all = |_: &[u8]| true;
    type R = (usize, usize, usize, usize);
    let (s0, s1) = (|r: R| stats(a, r, &all), |r: R| stats(b, r, &all));
    let near = |x: [f64; 6], y: [f64; 6]| (0..3).map(|i| (x[i] - y[i]).abs()).sum::<f64>() < 40.0;
    let black = |x: [f64; 6]| x[3] < 15.0;
    let rgb = |x: [f64; 6]| format!("({:.0},{:.0},{:.0})", x[0], x[1], x[2]);
    let (tl, tr, bl, br) = ((40, 60, 140, 260), (220, 60, 320, 260), (40, 380, 140, 580), (220, 380, 320, 580));
    let edges = [(5, 200, 95, 440), (130, 10, 230, 180), (265, 200, 355, 440), (130, 460, 230, 630)];
    match name {
        "镜像左右" => (near(s1(tl), s0(tr)) && near(s1(tr), s0(tl)) && near(s1(bl), s0(br)) && near(s1(br), s0(bl)), format!("左上 {} → {}（右上原来 {}）", rgb(s0(tl)), rgb(s1(tl)), rgb(s0(tr)))),
        "镜像上下" => (near(s1(tl), s0(bl)) && near(s1(bl), s0(tl)) && near(s1(tr), s0(br)) && near(s1(br), s0(tr)), format!("左上 {} → {}（左下原来 {}）", rgb(s0(tl)), rgb(s1(tl)), rgb(s0(bl)))),
        n if n.starts_with("裁剪") => {
            let own = ["裁剪左", "裁剪上", "裁剪右", "裁剪下"].iter().position(|x| *x == n).expect("裁剪哪边");
            let ok = (0..4).all(|i| if i == own { black(s1(edges[i])) && !black(s0(edges[i])) } else { near(s1(edges[i]), s0(edges[i])) });
            (ok, format!("左、上、右、下四条边：{}", (0..4).map(|i| format!("{}→{}", rgb(s0(edges[i])), rgb(s1(edges[i])))).collect::<Vec<_>>().join(" ")))
        }
        "位置X" => { let m = (190, 60, 230, 260); (near(s1(m), s0(tl)) && near(s0(m), s0(tr)) && black(s1((5, 100, 50, 540))) && near(s1((190, 400, 230, 580)), s0(bl)), format!("右上靠中间那块 {} → {}（左上是 {}）", rgb(s0(m)), rgb(s1(m)), rgb(s0(tl)))) }
        "位置Y" => { let m = (40, 330, 140, 370); (near(s1(m), s0(tl)) && near(s0(m), s0(bl)) && black(s1((100, 5, 260, 50))) && near(s1((220, 330, 320, 370)), s0(tr)), format!("左下靠中间那块 {} → {}（左上是 {}）", rgb(s0(m)), rgb(s1(m)), rgb(s0(tl)))) }
        "旋转" => { let (u, d) = ((190, 90, 210, 110), (150, 530, 170, 550)); (near(s1(u), s0(tl)) && near(s1(d), s0(br)), format!("顶上 {} → {}，底下 {} → {}（顺时针该是红、白）", rgb(s0(u)), rgb(s1(u)), rgb(s0(d)), rgb(s1(d)))) }
        other => (false, format!("没写怎么查「{other}」")),
    }
}

fn n3_band(name: &str, a: &[u8], b: &[u8]) -> (bool, String) {
    let all = |_: &[u8]| true;
    let own = BANDS.iter().position(|c| name == format!("HSL{c}")).expect("HSL 颜色名");
    let drop: Vec<f64> = (0..8).map(|i| { let r = (40, 80 * i + 15, 320, 80 * i + 65); stats(a, r, &all)[5] - stats(b, r, &all)[5] }).collect();
    let mut order: Vec<usize> = (0..8).collect();
    order.sort_by(|x, y| drop[*y].total_cmp(&drop[*x]));
    (order[0] == own && drop[own] > 15.0 && drop[order[1]] < drop[own] * 0.8, format!("掉色最多的是「{}」{:.0}，第二「{}」{:.0}（各条：{}）", BANDS[order[0]], drop[order[0]], BANDS[order[1]], drop[order[1]], drop.iter().map(|d| format!("{d:.0}")).collect::<Vec<_>>().join(" ")))
}

#[test]
fn swapped_controls_are_caught() {
    use yunxin_render::{FileSources, Gpu, ProjectRenderer};
    let files = pixel_files();
    let gpu = Gpu::new().expect("这台电脑开不了 GPU");
    let mut r = ProjectRenderer::new(&gpu, yunxin_render_text::FontLib::new());
    let mut src = FileSources::new(&files);
    let img = |f: &str| json!({ "version": 1, "stage": { "width": 360, "height": 640 }, "tracks": [{ "id": "t", "kind": "video", "main": true, "clips": [{ "id": "q", "source": { "type": "image", "path": format!("media/{f}") }, "start": 0, "src_in": 0, "src_out": 3_000_000 }] }] });
    let mut frame = |pj: &Value, ops: Value| {
        let p = apply(&Project::from_json(&pj.to_string()).unwrap(), &serde_json::from_value::<Vec<Op>>(ops).unwrap()).unwrap().project;
        r.render_at(&p, 1_000_000, (360, 640), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let set = |path: &str, v: Value| json!([{ "op": "set", "clip": "q", "path": path, "value": v }]);
    let quad = img("quad.png");
    let base = frame(&quad, json!([]));
    let cases: [(&str, Value, bool); 9] = [
        ("镜像左右", json!([{ "op": "mirror", "clip": "q" }]), true),
        ("镜像左右", json!([{ "op": "mirror", "clip": "q", "vertical": true }]), false),
        ("裁剪左", set("/visual/crop/left", json!(0.3)), true),
        ("裁剪左", set("/visual/crop/top", json!(0.3)), false),
        ("位置X", set("/visual/transform/x", json!(60)), true),
        ("位置X", set("/visual/transform/y", json!(60)), false),
        ("位置X", set("/visual/transform/x", json!(-60)), false),
        ("旋转", set("/visual/transform/rotation", json!(30)), true),
        ("旋转", set("/visual/transform/rotation", json!(-30)), false),
    ];
    for (name, ops, want) in cases {
        let got = n3_geometry(name, &base, &frame(&quad, ops.clone()));
        assert_eq!(got.0, want, "{name} 用 {ops} 该{}：{}", if want { "过" } else { "抓到" }, got.1);
    }
    let bands = img("bands.png");
    let b0 = frame(&bands, json!([]));
    assert!(n3_band("HSL绿", &b0, &frame(&bands, set("/visual/hsl/green/saturation", json!(-1.0)))).0, "绿写到绿该过");
    assert!(!n3_band("HSL绿", &b0, &frame(&bands, set("/visual/hsl/yellow/saturation", json!(-1.0)))).0, "绿写到黄要抓到");
}

fn stats(f: &[u8], (x0, y0, x1, y1): (usize, usize, usize, usize), keep: &dyn Fn(&[u8]) -> bool) -> [f64; 6] {
    let mut v: Vec<[f64; 4]> = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let p = &f[(y * 360 + x) * 4..][..4];
            if keep(p) {
                let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
                v.push([r, g, b, r.max(g).max(b) - r.min(g).min(b)]);
            }
        }
    }
    assert!(!v.is_empty(), "{x0},{y0}–{x1},{y1} 这块一个点都没有（字没画出来？）");
    let n = v.len() as f64;
    let m = |i: usize| v.iter().map(|p| p[i]).sum::<f64>() / n;
    let lum = |p: &[f64; 4]| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
    let l = v.iter().map(lum).sum::<f64>() / n;
    let sd = (v.iter().map(|p| (lum(p) - l).powi(2)).sum::<f64>() / n).sqrt();
    [m(0), m(1), m(2), l, sd, m(3)]
}

#[test]
fn inspector_changes_show_in_the_picture() {
    use yunxin_render::{FileSources, Gpu, ProjectRenderer};
    let fx: Value = serde_json::from_str(&std::fs::read_to_string(yunxin_ui_contract::recording_dir().join("pixels.json")).expect("先在 harness 里跑 npx playwright test pixels")).unwrap();
    fresh(&fx, "pixels.json");
    let files = pixel_files();
    let gpu = Gpu::new().expect("这台电脑开不了 GPU，看不了画面");
    let mut fonts = yunxin_render_text::FontLib::new();
    fonts.load_system();
    let mut r = ProjectRenderer::new(&gpu, fonts);
    let mut src = FileSources::new(&files);
    let mut frame = |p: &Project, t: Us| {
        r.render_at(p, t, (360, 640), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let all = |_: &[u8]| true;
    let bright = |p: &[u8]| p[0].max(p[1]).max(p[2]) > 150;
    let (inner, corner, edge, green, skin, text, cap_l, cap_r, side) =
        ((110, 250, 250, 390), (91, 231, 95, 235), (91, 300, 100, 340), (30, 45, 80, 95), (275, 40, 335, 100), (90, 505, 270, 575), (64, 577, 180, 640), (240, 577, 296, 640), (5, 250, 80, 390));
    let mut bad = Vec::new();
    let mut sheet: Vec<(String, Vec<u8>, Vec<u8>)> = Vec::new();
    let mut tones: Vec<(String, f64)> = Vec::new();
    for rec in fx["records"].as_array().unwrap() {
        let name = rec["name"].as_str().unwrap().to_string();
        let before = Project::from_json(&rec["before"].to_string()).unwrap_or_else(|e| panic!("{name}：{e}"));
        let ops: Vec<Op> = serde_json::from_value(rec["ops"].clone()).unwrap();
        let after = apply(&before, &ops).unwrap_or_else(|e| panic!("{name}：真 core 不收：{e}")).project;
        let late = ops.iter().find_map(|o| serde_json::to_value(o).ok()?["clip"].as_str().and_then(|c| clip_json(&before, c))).and_then(|c| c["start"].as_i64()).filter(|s| *s >= 10_000_000);
        let t = match name.as_str() { "入场动画" => 20_000, "打字机" => 400_000, _ => late.map_or(2_500_000, |s| s + 2_000_000) };
        let (a, b) = (frame(&before, t), frame(&after, t));
        type Reg = (usize, usize, usize, usize);
        let s0 = |reg: Reg, keep: &dyn Fn(&[u8]) -> bool| stats(&a, reg, keep);
        let s1 = |reg: Reg, keep: &dyn Fn(&[u8]) -> bool| stats(&b, reg, keep);
        let ok = match name.as_str() {
            "HSL" => { let (x, y) = (s0(skin, &all), s1(skin, &all)); (y[5] - x[5] > 10.0, format!("色彩浓度 {:.0} → {:.0}（橙色饱和度 +100）", x[5], y[5])) }
            "曲线" => { let (x, y) = (s0(skin, &all), s1(skin, &all)); (y[3] - x[3] > 10.0, format!("亮度 {:.0} → {:.0}（亮度曲线中间往上拖）", x[3], y[3])) }
            "色轮" => { let (x, y) = (s0(skin, &all), s1(skin, &all)); ((y[2] - y[0]) - (x[2] - x[0]) > 8.0, format!("蓝减红 {:.0} → {:.0}（中间调往蓝推）", x[2] - x[0], y[2] - y[0])) }
            "亮度" => { let (x, y) = (s0(inner, &all), s1(inner, &all)); (y[3] - x[3] > 15.0, format!("亮度 {:.0} → {:.0}", x[3], y[3])) }
            "饱和度" => { let (x, y) = (s0(inner, &all), s1(inner, &all)); (y[5] - x[5] > 15.0, format!("色彩浓度 {:.0} → {:.0}", x[5], y[5])) }
            "暗角" => { let (x, y) = (s0(edge, &all), s1(edge, &all)); (x[3] - y[3] > 8.0, format!("边上亮度 {:.0} → {:.0}", x[3], y[3])) }
            "滤镜" => { let (x, y) = (s0(inner, &all), s1(inner, &all)); let d = (0..3).map(|i| (x[i] - y[i]).abs()).sum::<f64>(); (d > 8.0, format!("颜色变了 {d:.0}")) }
            "滤镜强度" => {
                let mut none = after.clone();
                for c in none.tracks.iter_mut().flat_map(|t| t.clips.iter_mut()) {
                    c.visual.filter = None;
                }
                let z = stats(&frame(&none, t), inner, &all);
                let (x, y) = (s0(inner, &all), s1(inner, &all));
                let d = |p: &[f64; 6]| (0..3).map(|i| (p[i] - z[i]).abs()).sum::<f64>();
                (d(&y) < d(&x) * 0.6, format!("离没滤镜 {:.0} → {:.0}", d(&x), d(&y)))
            }
            "LUT" => { let (x, y) = (s0(inner, &all), s1(inner, &all)); ((y[2] - y[0]) - (x[2] - x[0]) > 30.0, format!("蓝减红 {:.0} → {:.0}（反色 LUT）", x[2] - x[0], y[2] - y[0])) }
            "圆角" => { let (x, y) = (s0(corner, &all), s1(corner, &all)); (x[3] - y[3] > 30.0 && y[3] < 30.0, format!("角上亮度 {:.0} → {:.0}", x[3], y[3])) }
            "入场动画" => { let (x, y) = (s0(inner, &all), s1(inner, &all)); (y[3] < x[3] * 0.3, format!("开头亮度 {:.0} → {:.0}", x[3], y[3])) }
            "智能抠像" => {
                let (bg0, bg1) = (s0((281, 286, 292, 298), &all), s1((281, 286, 292, 298), &all));
                let (p0, p1) = (s0((309, 312, 321, 328), &all), s1((309, 312, 321, 328), &all));
                (bg0[1] + bg0[2] > 300.0 && bg1[3] < 20.0 && p1[0] > 180.0 && (p1[0] - p0[0]).abs() < 15.0, format!("人旁边亮度 {:.0} → {:.0}，人的红 {:.0} → {:.0}", bg0[3], bg1[3], p0[0], p1[0]))
            }
            "色度抠图" => { let (x, y) = (s0(green, &all), s1(green, &all)); let g = |p: &[f64; 6]| p[1] - (p[0] + p[2]) / 2.0; (g(&x) > 150.0 && g(&y) < 40.0, format!("绿 {:.0} → {:.0}", g(&x), g(&y))) }
            "美颜" => { let (x, y) = (s0(skin, &all), s1(skin, &all)); (y[3] - x[3] > 2.0 && y[3] - x[3] < 12.0, format!("亮度 {:.1} → {:.1}，噪声 {:.1} → {:.1}", x[3], y[3], x[4], y[4])) }
            "美型" => {
                let (mut face, mut far) = (0.0f64, 0u8);
                for y in 0..640usize {
                    for x in 0..360usize {
                        let d = (0..3).map(|k| a[(y * 360 + x) * 4 + k].abs_diff(b[(y * 360 + x) * 4 + k])).max().unwrap();
                        if (120..240).contains(&x) && (102..222).contains(&y) {
                            face += d as f64 / (120.0 * 120.0);
                        } else if !(115..245).contains(&x) || !(97..227).contains(&y) {
                            far = far.max(d);
                        }
                    }
                }
                (face > 0.3 && far == 0, format!("脸那块平均变了 {face:.2}，外面最多变了 {far}"))
            }
            "大眼" => {
                let dark = |f: &[u8]| (145..172usize).flat_map(|y| (150..212usize).map(move |x| (x, y))).filter(|&(x, y)| f[(y * 360 + x) * 4..][..3].iter().all(|v| *v < 90)).count();
                let (x, y) = (dark(&a), dark(&b));
                (y as f64 > x as f64 * 1.08, format!("眼睛的黑点 {x} → {y}"))
            }
            "字体" => {
                let lit = |f: &[u8]| (505..575usize).flat_map(|y| (90..270usize).map(move |x| (x, y))).filter(|&(x, y)| bright(&f[(y * 360 + x) * 4..][..4])).count();
                let moved = (505..575usize).flat_map(|y| (90..270usize).map(move |x| (x, y))).filter(|&(x, y)| (0..3).any(|k| a[(y * 360 + x) * 4 + k].abs_diff(b[(y * 360 + x) * 4 + k]) > 80)).count();
                let (n0, n1) = (lit(&a), lit(&b));
                (n0 > 300 && n1 * 2 > n0 && moved * 3 > n0, format!("字的亮点 {n0} → {n1}，变了的点 {moved}"))
            }
            "打字机" => {
                let lit = |f: &[u8], x0: usize, x1: usize| (505..575usize).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| bright(&f[(y * 360 + x) * 4..][..4])).count();
                let (l0, l1, r0, r1) = (lit(&a, 92, 148), lit(&b, 92, 148), lit(&a, 212, 268), lit(&b, 212, 268));
                (r0 > 100 && r1 * 10 < r0 && l1 * 2 > l0, format!("第一个字亮点 {l0} → {l1}，第三个字 {r0} → {r1}"))
            }
            "花字" => { let (x, y) = (s0(text, &bright), s1(text, &bright)); ((y[0] - y[2]) - (x[0] - x[2]) > 40.0, format!("字的红减蓝 {:.0} → {:.0}（白 → 金）", x[0] - x[2], y[0] - y[2])) }
            "逐字高亮" => {
                let (l0, l1, r0, r1) = (stats(&a, cap_l, &bright), stats(&b, cap_l, &bright), stats(&a, cap_r, &bright), stats(&b, cap_r, &bright));
                let warm = |p: &[f64; 6]| p[0] - p[2];
                (warm(&l1) - warm(&l0) > 40.0 && warm(&r1) - warm(&r0) < 20.0, format!("念过的左半 {:.0} → {:.0}，没念的右半 {:.0} → {:.0}", warm(&l0), warm(&l1), warm(&r0), warm(&r1)))
            }
            "字幕预设" => { let (x, y) = (s0(cap_r, &bright), s1(cap_r, &bright)); ((y[0] - y[2]) - (x[0] - x[2]) > 40.0, format!("右半红减蓝 {:.0} → {:.0}（白 → 黄字）", x[0] - x[2], y[0] - y[2])) }
            "模糊铺底" => { let (x, y) = (s0(side, &all), s1(side, &all)); (y[3] - x[3] > 20.0, format!("两边亮度 {:.0} → {:.0}", x[3], y[3])) }
            n if n.starts_with("镜像") || n.starts_with("裁剪") || n.starts_with("位置") || n == "旋转" => n3_geometry(n, &a, &b),
            n if n.starts_with("HSL") && n != "HSL" => n3_band(n, &a, &b),
            n if n.starts_with("曲线") && n != "曲线" => {
                let own = ["曲线红", "曲线绿", "曲线蓝"].iter().position(|x| *x == n).expect("曲线通道");
                let (x, y) = (s0((40, 250, 320, 390), &all), s1((40, 250, 320, 390), &all));
                let d: Vec<f64> = (0..3).map(|i| y[i] - x[i]).collect();
                (d[own] > 8.0 && (0..3).filter(|i| *i != own).all(|i| d[i].abs() < d[own] / 3.0), format!("中灰的红绿蓝各变了 {:.0} {:.0} {:.0}", d[0], d[1], d[2]))
            }
            n if n.starts_with("色轮") && n != "色轮" => {
                let d: Vec<f64> = (0..8).map(|i| { let r = (40, 80 * i + 15, 320, 80 * i + 65); (s1(r, &all)[3] - s0(r, &all)[3]).abs() }).collect();
                let sum: f64 = d.iter().sum();
                let at = (0..8).map(|i| i as f64 * d[i]).sum::<f64>() / sum.max(1e-9);
                tones.push((n.to_string(), at));
                (sum > 4.0, format!("八条灰各变了 {}，重心在第 {at:.2} 条", d.iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(" ")))
            }
            other => (false, format!("没写怎么查「{other}」")),
        };
        println!("{} {name}：{}", if ok.0 { "好" } else { "坏" }, ok.1);
        if !ok.0 {
            bad.push(format!("{name}：{}", ok.1));
        }
        sheet.push((name, a, b));
    }
    let order: Vec<&str> = { let mut t = tones.clone(); t.sort_by(|a, b| a.1.total_cmp(&b.1)); t.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().into_iter().map(|n| ["色轮暗部", "色轮中间调", "色轮亮部"].into_iter().find(|x| *x == n).unwrap()).collect() };
    println!("{} 色轮先后：{}", if order == ["色轮暗部", "色轮中间调", "色轮亮部"] { "好" } else { "坏" }, tones.iter().map(|(n, a)| format!("{n} 第 {a:.2} 条")).collect::<Vec<_>>().join("，"));
    if order != ["色轮暗部", "色轮中间调", "色轮亮部"] {
        bad.push(format!("色轮：三个亮暗变化的重心由暗到亮该是暗部、中间调、亮部，现在是 {order:?}"));
    }
    let (cw, ch, per) = (180usize, 320usize, 4usize);
    let rows = sheet.len().div_ceil(per);
    let (w, h) = (per * (cw * 2 + 8), rows * (ch + 8));
    let mut out = vec![40u8; w * h * 4];
    for (i, (_, a, b)) in sheet.iter().enumerate() {
        for (k, f) in [a, b].into_iter().enumerate() {
            let (ox, oy) = ((i % per) * (cw * 2 + 8) + k * cw, (i / per) * (ch + 8));
            for y in 0..ch {
                for x in 0..cw {
                    let s = ((y * 2) * 360 + x * 2) * 4;
                    out[((oy + y) * w + ox + x) * 4..][..4].copy_from_slice(&f[s..s + 4]);
                }
            }
        }
    }
    let path = std::env::temp_dir().join("yunxin-ui-pixels/对照.png");
    yunxin_render::harness::write_png(&path, w as u32, h as u32, &out).unwrap();
    println!("对照图：{}", path.display());
    assert!(bad.is_empty(), "画面没按预期变：\n{}", bad.join("\n"));
}
