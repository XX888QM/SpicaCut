
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use yunxin_render_text as rt;

pub const FX_CATALOG: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../../../crates/render-fx/catalog.json"));
pub const FEATURE_INPUTS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../../../crates/engine/inputs.json"));
pub const MODELS_CATALOG: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../../../crates/models/catalog.json"));

fn catalog() -> Value {
    serde_json::from_str(FX_CATALOG).unwrap()
}


const LIMITS: &[(&str, f64, f64)] = &[
    ("/size", 1.0, 2000.0),
    ("/letter_spacing", -0.5, 2.0),
    ("/line_height", 0.5, 4.0),
    ("/strokes/*/width", 0.0, 0.5),
    ("/shadows/*/x", -2.0, 2.0),
    ("/shadows/*/y", -2.0, 2.0),
    ("/shadows/*/blur", 0.0, 2.0),
    ("/background/radius", 0.0, 2.0),
    ("/background/pad_x", 0.0, 2.0),
    ("/background/pad_y", 0.0, 2.0),
    ("/transform/scale_x", 0.01, 100.0),
    ("/transform/scale_y", 0.01, 100.0),
    ("/transform/rotation", -360.0, 360.0),
    ("/mask/x", -1.0, 1.0),
    ("/mask/y", -1.0, 1.0),
    ("/mask/w", 0.0, 2.0),
    ("/mask/h", 0.0, 2.0),
    ("/mask/rotation", -360.0, 360.0),
    ("/mask/feather", 0.0, 1.0),
    ("/mask/radius", 0.0, 0.5),
    ("/adjust/blur", 0.0, 200.0),
    ("/adjust/glow", 0.0, 200.0),
    ("/adjust/hue", -180.0, 180.0),
    ("/duration", 1.0, 3_600_000_000.0),
    ("/fade_in", 0.0, 3_600_000_000.0),
    ("/fade_out", 0.0, 3_600_000_000.0),
    ("/stage/width", 2.0, 16384.0),
    ("/stage/height", 2.0, 16384.0),
    ("/fps/num", 1.0, 240000.0),
    ("/fps/den", 1.0, 10000.0),
];

const DOC_RANGES: &[(&str, f64, f64, &str)] = &[
];

fn name_lists() -> Vec<(String, Option<&'static str>, String)> {
    let mut v = vec![("/visual/filter/name".to_string(), None, "filter".to_string()), ("/source/word_art".into(), None, "word_art".into()), ("/source/name".into(), Some("effect"), "effect".into())];
    for base in ["/visual/anim", "/caption_style/anim"] {
        for s in ["in", "out", "loop"] {
            v.push((format!("{base}/{s}/name"), None, format!("anim_{s}")));
        }
    }
    v
}

pub fn enums() -> BTreeMap<String, Vec<String>> {
    let cat = catalog();
    let ids = |sec: &str, f: &dyn Fn(&Value) -> bool| cat[sec].as_array().unwrap().iter().filter(|x| f(x)).map(|x| x["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let mut filters = ids("filters", &|_| true);
    filters.extend(ids("looks", &|_| true));
    let mut out = BTreeMap::from([
        ("transition".to_string(), ids("transitions", &|_| true)),
        ("filter".into(), filters),
        ("effect".into(), ids("effects", &|_| true)),
        ("word_art".into(), rt::presets::WORD_ART.iter().map(|w| w.0.to_string()).collect()),
    ]);
    for s in ["in", "out", "loop"] {
        let mut v = ids("animations", &|x: &Value| x["slot"] == s);
        v.extend(text_anims().into_iter().filter(|a| a.3 == s).map(|a| a.0));
        out.insert(format!("anim_{s}"), v);
    }
    out
}

pub fn text_anims() -> Vec<(String, String, String, &'static str)> {
    use rt::anim::{sample, Phase};
    let lay = rt::Layout { glyphs: vec![], lines: vec![], width: 100.0, height: 100.0, size: 100.0, vertical: false };
    let still = |name: &str, p: f32| {
        let x = sample(&lay, &[(Phase::In, name, p)]).block;
        [x.dx / 100.0, x.dy / 100.0, x.sx - 1.0, x.sy - 1.0, x.rotate / 360.0, x.opacity - 1.0].iter().all(|d| d.abs() < 1e-3)
    };
    let mut out = Vec::new();
    for ((base, cn), (_, en)) in rt::anim::NAMES.iter().zip(rt::anim::NAMES_EN) {
        match *base {
            "type" => out.push(("typewriter".to_string(), cn.to_string(), en.to_string(), "in")),
            "wipe" => out.push((base.to_string(), cn.to_string(), en.to_string(), "in")),
            "wipe-out" => out.push((base.to_string(), cn.to_string(), en.to_string(), "out")),
            _ => {
                let slot = match (still(base, 0.0), still(base, 1.0)) {
                    (false, true) => "in",
                    (true, false) => "out",
                    (true, true) => "loop",
                    _ => panic!("文字动画 {base} 头尾都不是原样，分不出是入场还是出场"),
                };
                out.push((format!("{base}:char"), format!("逐字{cn}"), format!("{en} by Letter"), slot));
                if slot != "loop" {
                    out.push((format!("{base}:line"), format!("逐行{cn}"), format!("{en} by Line"), slot));
                }
            }
        }
    }
    out
}


fn ends_with_pattern(path: &str, suffix: &str) -> bool {
    let (p, s): (Vec<&str>, Vec<&str>) = (path.split('/').collect(), suffix.split('/').skip(1).collect());
    p.len() >= s.len() && p[p.len() - s.len()..].iter().zip(&s).all(|(a, b)| b == &"*" || a == b)
}

fn scope(list: &[Value], kind_at: &str) -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let names = name_lists();
    let mut all: Vec<Value> = Vec::new();
    for f in list {
        all.push(f.clone());
        if f["items"]["type"] == "pair" {
            let path = f["path"].as_str().unwrap();
            all.push(json!({ "path": format!("{path}/*"), "type": "array", "on": f["on"] }));
            for k in ["0", "1"] {
                let mut it = f["items"][k].clone();
                it["path"] = json!(format!("{path}/*/{k}"));
                it["on"] = f["on"].clone();
                all.push(it);
            }
        }
    }
    for f in &all {
        let path = f["path"].as_str().unwrap();
        let mut s = Map::new();
        let t = match f["type"].as_str().unwrap() {
            "number" => "num",
            "integer" => "int",
            "string" | "enum" => "str",
            "bool" => "bool",
            "color" => "color",
            "object" => "obj",
            "array" => "arr",
            other => panic!("core 清单里有新类型 {other}，合同要跟上"),
        };
        s.insert("t".into(), json!(t));
        if f["optional"] == true {
            s.insert("null".into(), json!(true));
        }
        for k in ["under", "required", "values", "shape"] {
            if let Some(x) = f.get(k) {
                s.insert(k.into(), if k == "shape" { json!(true) } else { x.clone() });
            }
        }
        let (mut min, mut max) = (f["min"].as_f64().or(f["min_exclusive"].as_f64()), f["max"].as_f64().or(f["max_exclusive"].as_f64()));
        let doc = DOC_RANGES.iter().find(|(suf, ..)| ends_with_pattern(path, suf));
        let (dmin, dmax) = (min.or(doc.map(|d| d.1)), max.or(doc.map(|d| d.2)));
        if dmin.is_some() || dmax.is_some() {
            s.insert("doc".into(), json!({ "min": dmin, "max": dmax }));
        }
        if let Some((_, a, b)) = LIMITS.iter().filter(|(suf, ..)| ends_with_pattern(path, suf)).max_by_key(|(suf, ..)| suf.len()) {
            min = Some(min.map_or(*a, |m| m.max(*a)));
            max = Some(max.map_or(*b, |m| m.min(*b)));
        }
        if let Some(m) = min {
            s.insert("min".into(), json!(m));
        }
        if let Some(m) = max {
            s.insert("max".into(), json!(m));
        }
        if f.get("min_exclusive").is_some() && f["min_exclusive"].as_f64() == min {
            s.insert("min_ex".into(), json!(true));
        }
        if f.get("max_exclusive").is_some() && f["max_exclusive"].as_f64() == max {
            s.insert("max_ex".into(), json!(true));
        }
        let on: Option<Vec<String>> = match &f["on"] {
            Value::String(k) => Some(vec![k.clone()]),
            Value::Array(a) => Some(a.iter().map(|x| x.as_str().unwrap().to_string()).collect()),
            _ => None,
        };
        if let Some(on) = &on {
            s.insert("when".into(), json!({ "at": kind_at, "is": on }));
        }
        for (p, kind, list) in &names {
            if p == path && kind.is_none_or(|k| on.as_ref().is_some_and(|on| on.iter().any(|x| x == k))) {
                s.insert("of".into(), json!(list));
            }
        }
        out.entry(path.to_string()).or_default().push(Value::Object(s));
    }
    out
}

pub fn contract() -> Value {
    let m = yunxin_core::fields::manifest();
    let mut keyframes = BTreeMap::new();
    for f in m["clip"].as_array().unwrap() {
        if let Some(k) = f["keyframe"].as_str() {
            keyframes.insert(k.to_string(), f["path"].clone());
        }
    }
    let fx = catalog();
    let fx_params: BTreeMap<String, Value> = fx["effects"][0]["params"].as_array().unwrap().iter().map(|p| (p["key"].as_str().unwrap().to_string(), json!({ "t": "num", "min": p["min"], "max": p["max"] }))).collect();
    assert!(fx["effects"].as_array().unwrap().iter().all(|e| e["params"] == fx["effects"][0]["params"]), "特效参数不再一样了，合同要按特效分开");
    let clip_fx: BTreeMap<String, Value> = m["effects"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, e)| {
            let ps: BTreeMap<String, Value> = e["params"].as_object().unwrap().iter().map(|(k, p)| (k.clone(), json!({ "t": if p["type"] == "integer" { "int" } else { "num" }, "min": p["min"], "max": p["max"] }))).collect();
            (name.clone(), json!(ps))
        })
        .collect();
    let mut not_drawn: BTreeMap<String, Map<String, Value>> = ["clip", "track", "project"].iter().map(|s| (s.to_string(), Map::new())).collect();
    for x in m["not_drawn"].as_array().into_iter().flatten() {
        let (sc, path) = (x["scope"].as_str().unwrap(), x["path"].as_str().unwrap());
        let default = m[sc].as_array().unwrap().iter().find(|e| e["path"] == path).and_then(|e| e.get("default")).cloned().unwrap_or(Value::Null);
        not_drawn.get_mut(sc).unwrap().insert(path.into(), json!({ "why": x["why"], "default": default }));
    }
    json!({
        "ops": yunxin_core::ops_manifest::manifest()["ops"],
        "features": serde_json::from_str::<Value>(FEATURE_INPUTS).unwrap(),
        "not_drawn": not_drawn,
        "clip": scope(m["clip"].as_array().unwrap(), "/source/type"),
        "track": scope(m["track"].as_array().unwrap(), "/kind"),
        "project": scope(m["project"].as_array().unwrap(), ""),
        "refused": m["refused"],
        "enums": enums(),
        "clip_effects": clip_fx,
        "effect_params": fx_params,
        "keyframes": keyframes,
    })
}


fn r4(x: f32) -> f64 {
    (x as f64 * 10000.0).round() / 10000.0
}
fn rgba(c: rt::Rgba) -> yunxin_core::Color {
    yunxin_core::Color(c.0)
}
fn paint(p: &rt::Paint) -> yunxin_core::Paint {
    match p {
        rt::Paint::Solid(c) => yunxin_core::Paint::Solid(rgba(*c)),
        rt::Paint::Linear { angle, stops } => yunxin_core::Paint::Linear { angle: r4(*angle), stops: stops.iter().map(|(a, c)| (r4(*a), rgba(*c))).collect() },
    }
}

pub fn core_style(s: &rt::TextStyle) -> yunxin_core::TextStyle {
    use yunxin_core::{Shadow, Stroke, TextAlign, TextBox, TextStyle};
    let default_family = rt::TextStyle::default().families.into_iter().next();
    TextStyle {
        font: s.families.first().filter(|f| Some(*f) != default_family.as_ref()).cloned().unwrap_or_default(),
        size: r4(s.size),
        weight: s.weight,
        italic: s.italic,
        underline: s.underline,
        align: match s.align {
            rt::Align::Left => TextAlign::Left,
            rt::Align::Center => TextAlign::Center,
            rt::Align::Right => TextAlign::Right,
        },
        vertical: s.vertical,
        letter_spacing: r4(s.letter_spacing),
        line_height: r4(s.line_height),
        fill: paint(&s.fill),
        strokes: s.strokes.iter().map(|k| Stroke { color: rgba(k.color), width: r4(k.width) }).collect(),
        shadows: s.shadows.iter().map(|k| Shadow { color: rgba(k.color), x: r4(k.x), y: r4(k.y), blur: r4(k.blur) }).collect(),
        background: s.background.as_ref().map(|b| TextBox { paint: paint(&b.paint), opacity: r4(b.opacity), radius: r4(b.radius), pad_x: r4(b.pad_x), pad_y: r4(b.pad_y) }),
    }
}

pub fn pack_fonts() -> Vec<(String, String)> {
    let cat: Value = serde_json::from_str(MODELS_CATALOG).unwrap();
    let pack = cat["packs"].as_array().unwrap().iter().find(|p| p["id"] == "fonts-cn-1").expect("字体包 fonts-cn-1");
    let norm = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    let mut out = Vec::new();
    for f in pack["files"].as_array().unwrap() {
        let mut files: Vec<&str> = f["include"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        files.push(f["dest"].as_str().unwrap());
        for file in files.into_iter().filter(|x| x.ends_with(".ttf") || x.ends_with(".otf")) {
            let stem = file.rsplit('/').next().unwrap().split(['-', '.']).next().unwrap();
            let (fam, cn) = rt::fonts::CHINESE_NAMES.iter().find(|(fam, _)| norm(fam) == norm(stem)).unwrap_or_else(|| panic!("字体 {file} 在文字引擎的中文名表里没有"));
            if !out.iter().any(|(f, _): &(String, String)| f == fam) {
                out.push((fam.to_string(), cn.to_string()));
            }
        }
    }
    out
}

pub fn library() -> Value {
    let cat = catalog();
    let m = yunxin_core::fields::manifest();
    let pick = |sec: &str, keys: &[&str]| -> Vec<Value> {
        cat[sec].as_array().unwrap().iter().map(|x| Value::Object(keys.iter().filter_map(|k| x.get(*k).map(|v| (k.to_string(), v.clone()))).collect::<Map<_, _>>())).collect()
    };
    let mut filters = pick("filters", &["id", "name", "name_en", "group_name", "group_name_en"]);
    filters.extend(pick("looks", &["id", "name", "name_en", "group_name", "group_name_en"]));
    let style = |s: rt::TextStyle| {
        let mut v = serde_json::to_value(core_style(&s)).unwrap();
        v.as_object_mut().unwrap().remove("size");
        v
    };
    let inputs: Value = serde_json::from_str(FEATURE_INPUTS).unwrap();
    let mode = &inputs["yunxin.voice"]["properties"]["mode"];
    let voices: Vec<Value> = yunxin_core::fields::VOICES.iter().map(|id| json!({ "id": id, "name": mode["labels"][id].as_str().unwrap_or_else(|| panic!("engine 的变声 {id} 没中文名")), "name_en": mode["labels_en"][id] })).collect();
    let values = |scope: &str, path: &str| m[scope].as_array().unwrap().iter().find(|f| f["path"] == path).map(|f| f["values"].clone()).unwrap_or_else(|| panic!("core 清单里没有 {path} 的名字"));
    json!({
        "animations": pick("animations", &["id", "name", "name_en", "slot", "group", "duration_ms"]),
        "transitions": pick("transitions", &["id", "name", "name_en", "group_name", "group_name_en", "duration_ms"]),
        "filters": filters,
        "effects": pick("effects", &["id", "name", "name_en", "group_name", "group_name_en", "params"]),
        "word_art": rt::presets::WORD_ART.iter().map(|(id, name, about)| { let en = rt::presets::WORD_ART_EN.iter().find(|e| e.0 == *id).expect("花字没英文名"); json!({ "id": id, "name": name, "name_en": en.1, "about": about, "about_en": en.2, "style": style(rt::presets::word_art(id).unwrap()) }) }).collect::<Vec<_>>(),
        "caption_looks": rt::presets::CAPTION_LOOKS.iter().map(|(id, name)| json!({ "id": id, "name": name, "name_en": rt::presets::CAPTION_LOOKS_EN.iter().find(|e| e.0 == *id).expect("字幕样式没英文名").1, "style": style(rt::presets::caption_look(id).unwrap()) })).collect::<Vec<_>>(),
        "clip_effects": m["effects"].as_object().unwrap().iter().map(|(id, e)| json!({ "id": id, "params": e["params"].as_object().unwrap().iter().map(|(k, p)| json!({ "key": k, "label": p["label"], "label_en": p["label_en"], "min": p["min"], "max": p["max"], "default": p["default"] })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "fonts": pack_fonts().into_iter().map(|(family, name)| json!({ "family": family, "name": name })).collect::<Vec<_>>(),
        "voices": voices,
        "looks": inputs["yunxin.pic-look"]["properties"]["name"]["enum"].as_array().expect("engine 的 pic-look 没写成枚举").iter().filter_map(Value::as_str).filter(|id| id.starts_with("look-")).map(|id| json!({ "id": id, "name": inputs["yunxin.pic-look"]["properties"]["name"]["labels"][id], "name_en": inputs["yunxin.pic-look"]["properties"]["name"]["labels_en"][id] })).collect::<Vec<_>>(),
        "text_anims": text_anims().into_iter().map(|(id, name, en, slot)| json!({ "id": id, "name": name, "name_en": en, "slot": slot })).collect::<Vec<_>>(),
        "enums": { "blend": values("clip", "/visual/blend"), "mask_shape": values("clip", "/visual/mask/shape"), "karaoke": values("track", "/caption_style/karaoke") },
    })
}


#[derive(Default)]
struct Node {
    entry: Option<Value>,
    kids: BTreeMap<String, Node>,
}

fn tree(list: &[Value], base: &str, kind: &str) -> Node {
    let mut root = Node::default();
    for f in list {
        let path = f["path"].as_str().unwrap();
        let on_kind = match &f["on"] {
            Value::String(k) => k == kind,
            Value::Array(a) => a.iter().any(|x| x == kind),
            _ => true,
        };
        let Some(rest) = path.strip_prefix(base).and_then(|r| r.strip_prefix('/')).filter(|_| on_kind) else { continue };
        let mut n = &mut root;
        for seg in rest.split('/') {
            n = n.kids.entry(seg.to_string()).or_default();
        }
        n.entry = Some(f.clone());
    }
    root
}

fn ts_of(n: &Node, path: &str, refs: &[(&str, &str)]) -> String {
    if let Some((_, name)) = refs.iter().find(|(p, _)| *p == path) {
        return name.to_string();
    }
    let e = n.entry.as_ref();
    let ty = e.and_then(|e| e["type"].as_str()).unwrap_or("object");
    if e.is_some_and(|e| e.get("shape").is_some()) && (path.ends_with("/fill") || path.ends_with("/paint")) {
        return "Paint".into();
    }
    if ty == "array" {
        return format!("{}[]", n.kids.get("*").map_or("unknown".into(), |k| ts_of(k, &format!("{path}/*"), refs)));
    }
    if !n.kids.is_empty() {
        let fields: Vec<String> = n
            .kids
            .iter()
            .map(|(k, kid)| {
                let ke = kid.entry.as_ref();
                let opt = ke.is_some_and(|e| e["optional"] == true);
                let arr = ke.is_some_and(|e| e["type"] == "array");
                let t = ts_of(kid, &format!("{path}/{k}"), refs);
                format!("{k}{}: {t}{}", if opt || arr { "?" } else { "" }, if opt { " | null" } else { "" })
            })
            .collect();
        return format!("{{ {} }}", fields.join("; "));
    }
    match ty {
        "number" | "integer" => "number".into(),
        "bool" => "boolean".into(),
        "enum" => e.unwrap()["values"].as_array().unwrap().iter().map(|v| v.to_string().replace('"', "'")).collect::<Vec<_>>().join(" | "),
        _ => "string".into(),
    }
}

fn op_ts(name: &str, spec: &Value) -> String {
    let req: Vec<&str> = spec["required"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    let mut fs = vec![format!("op: '{name}'")];
    for (k, f) in spec["fields"].as_object().unwrap() {
        let t = match (f["type"].as_str().unwrap(), f["of"].as_str()) {
            (_, Some("Clip")) => {
                let need: Vec<String> = f["required"].as_array().unwrap().iter().map(|x| format!("'{}'", x.as_str().unwrap())).collect();
                format!("Partial<Clip> & Pick<Clip, {}>", need.join(" | "))
            }
            (_, Some("CueInput")) => "CueInput".into(),
            (_, Some("CueInput[]")) => "CueInput[]".into(),
            (_, Some(of)) => of.to_string(),
            ("id" | "string" | "color", _) => "string".into(),
            ("ids", _) => "string[]".into(),
            ("integer" | "number", _) => if ["at", "start", "end", "to", "duration"].contains(&k.as_str()) && f["type"] == "integer" { "Us".into() } else { "number".into() },
            ("bool", _) => "boolean".into(),
            ("enum", _) if k == "prop" => "string".into(),
            ("enum", _) => f["values"].as_array().unwrap().iter().map(|v| format!("'{}'", v.as_str().unwrap())).collect::<Vec<_>>().join(" | "),
            _ => "unknown".into(),
        };
        fs.push(format!("{k}{}: {t}", if req.contains(&k.as_str()) { "" } else { "?" }));
    }
    format!("{{ {} }}", fs.join("; "))
}

fn core_types() -> String {
    let m = yunxin_core::fields::manifest();
    let text = tree(m["clip"].as_array().unwrap(), "/source/style", "text");
    let cap = tree(m["track"].as_array().unwrap(), "/caption_style", "caption");
    let refs = [("/caption_style/text", "TextStyle"), ("/caption_style/second", "TextStyle")];
    let mut s = String::new();
    s.push_str("import type { Clip, Crop, Source, Speed, Us, WordTime } from './types';\n");
    s.push_str("export type Paint = { solid: string } | { linear: { angle: number; stops: [number, string][] } };\n");
    s.push_str(&format!("export interface TextStyle {}\n", ts_of(&text, "/source/style", &refs)));
    s.push_str(&format!("export interface CaptionStyle {}\n", ts_of(&cap, "/caption_style", &refs)));
    let ops = yunxin_core::ops_manifest::manifest();
    s.push_str("export interface CueInput { start: Us; end: Us; text: string; words?: WordTime[]; second?: string }\n");
    s.push_str("export type Op =\n");
    for (name, spec) in ops["ops"].as_object().unwrap() {
        s.push_str(&format!("  | {}\n", op_ts(name, spec)));
    }
    s.push_str(";\n");
    s
}



fn lines(m: impl IntoIterator<Item = (String, Value)>) -> String {
    let ts = |v: &Value| match v {
        Value::Array(a) if a.iter().any(Value::is_object) && a.len() > 2 => format!("[\n{}\n  ]", a.iter().map(|x| format!("    {x},")).collect::<Vec<_>>().join("\n")),
        _ => v.to_string(),
    };
    let body: Vec<String> = m.into_iter().map(|(k, v)| format!("  {}: {},", serde_json::to_string(&k).unwrap(), ts(&v))).collect();
    format!("{{\n{}\n}}", body.join("\n"))
}

pub fn ts_files() -> Vec<(&'static str, String)> {
    let c = contract();
    let mut s = String::new();
    s.push_str("export interface Spec { t: string; null?: boolean; under?: string; required?: string[]; values?: string[]; shape?: boolean; min?: number; max?: number; min_ex?: boolean; max_ex?: boolean; when?: { at: string; is: string[] }; of?: string; doc?: { min: number | null; max: number | null } }\n");
    s.push_str("export interface Param { t: string; min: number; max: number }\n");
    s.push_str("export interface OpField { type: string; values?: string[]; of?: string; required?: string[] }\nexport interface OpSpec { fields: Record<string, OpField>; required: string[] }\n");
    s.push_str("export interface FeatureInput { type?: string | string[]; enum?: unknown[]; minimum?: number; maximum?: number; minItems?: number; maxItems?: number; items?: FeatureInput; prefixItems?: FeatureInput[]; properties?: Record<string, FeatureInput>; required?: string[]; additionalProperties?: boolean; description?: string; labels?: Record<string, string>; labels_en?: Record<string, string>; counts?: Record<string, number>; 'x-file'?: 'read' | 'write' }\n");
    for (k, ty) in [("clip", "Record<string, Spec[]>"), ("track", "Record<string, Spec[]>"), ("project", "Record<string, Spec[]>"), ("refused", "Record<string, string[]>"), ("enums", "Record<string, string[]>"), ("clip_effects", "Record<string, Record<string, Param>>"), ("effect_params", "Record<string, Param>"), ("keyframes", "Record<string, string>"), ("not_drawn", "Record<string, Record<string, { why: string; default: unknown }>>"), ("features", "Record<string, FeatureInput>"), ("ops", "Record<string, OpSpec>")] {
        s.push_str(&format!("export const {}: {ty} = {};\n", k.to_uppercase(), lines(c[k].as_object().unwrap().iter().map(|(a, b)| (a.clone(), b.clone())))));
    }

    let lib = library();
    let mut l = String::new();
    l.push_str("import type { CoreTextStyle } from './coreStyle';\n");
    l.push_str("export interface Named { id: string; name: string; name_en?: string; group_name?: string; group_name_en?: string }\n");
    l.push_str("export interface Lib {\n  animations: (Named & { slot: 'in' | 'out' | 'loop'; group: string; duration_ms: number })[];\n  transitions: (Named & { duration_ms: number })[];\n  filters: Named[];\n  effects: (Named & { params: { key: string; name: string; name_en?: string; min: number; max: number; default: number }[] })[];\n  word_art: (Named & { about: string; about_en?: string; style: Omit<CoreTextStyle, 'size'> })[];\n  caption_looks: (Named & { style: Omit<CoreTextStyle, 'size'> })[];\n  clip_effects: { id: string; params: { key: string; label: string; label_en?: string; min: number; max: number; default: number }[] }[];\n  fonts: { family: string; name: string }[];\n  voices: { id: string; name: string; name_en?: string }[];\n  text_anims: (Named & { slot: 'in' | 'out' | 'loop' })[];\n  looks: Named[];\n  enums: Record<string, string[]>;\n}\n");
    l.push_str(&format!("export const LIB: Lib = {};\n", lines(lib.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())))));
    vec![("harness/contract.gen.ts", s), ("props/library.gen.ts", l), ("core.gen.ts", core_types())]
}

pub fn recording_dir() -> std::path::PathBuf {
    std::env::var_os("YX_RECORDING_DIR").filter(|d| !d.is_empty()).map(std::path::PathBuf::from).unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())
}


pub fn sources_hash(roots: &[String]) -> String {
    fn walk(src: &std::path::Path, rel: &str, out: &mut Vec<String>) {
        let abs = src.join(rel);
        if abs.is_file() {
            if (rel.ends_with(".ts") || rel.ends_with(".tsx")) && !rel.ends_with(".test.ts") {
                out.push(rel.to_string());
            }
            return;
        }
        for e in std::fs::read_dir(&abs).unwrap_or_else(|e| panic!("{rel}：{e}")) {
            let name = e.unwrap().file_name().to_string_lossy().to_string();
            if name != "node_modules" && name != "realcore" {
                walk(src, &format!("{rel}/{name}"), out);
            }
        }
    }
    let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut list = Vec::new();
    for r in roots {
        walk(&src, r, &mut list);
    }
    list.sort();
    let mut h: u64 = 0xcbf29ce484222325;
    let mut eat = |b: &[u8]| {
        for x in b {
            h = (h ^ *x as u64).wrapping_mul(0x100000001b3);
        }
    };
    for f in &list {
        eat(f.as_bytes());
        eat(&[0]);
        eat(&std::fs::read(src.join(f)).unwrap());
        eat(&[0]);
    }
    format!("{h:016x}")
}

pub fn ui_fresh(fx: &Value) -> Result<(), String> {
    let roots: Vec<String> = fx["sources"]["roots"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if roots.is_empty() {
        return Err("里面没有界面指纹（老格式），要重录".into());
    }
    if sources_hash(&roots) != fx["sources"]["hash"].as_str().unwrap_or_default() {
        return Err("界面改过了，还是旧界面录的，要重录".into());
    }
    Ok(())
}
