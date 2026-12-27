
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use yunxin_core::*;
use yunxin_render::{FileSources, Gpu, ProjectRenderer};
use yunxin_templates::gpu::TemplateSources;

const W: u32 = 360;
const H: u32 = 640;
const TIMES: [Us; 3] = [200_000, 1_500_000, 2_800_000];

const NOT_PICTURE: &[(&str, &str, &str)] = &[
    ("clip", "/audio/denoise", "声音"),
    ("clip", "/audio/muted", "声音"),
    ("clip", "/audio/fade_in", "声音"),
    ("clip", "/audio/fade_out", "声音"),
    ("clip", "/audio/voice", "声音"),
    ("clip", "/audio/volume", "声音"),
    ("clip", "/name", "片段名，只在时间线上显示"),
    ("clip", "/visual/effects/*", "整个效果：下面按每个效果名、每个参数逐个比"),
    ("clip", "/visual/effects/*/name", "同上：每个效果名逐个比"),
    ("clip", "/visual/effects/*/params/*", "同上：每个效果的每个参数逐个比"),
    ("clip", "/source/params", "模板参数（素材、字、配色）：模板关卡（contract 的 templates 测试）真套模板比"),
    ("track", "/locked", "只管能不能改"),
    ("track", "/main", "主轨（磁吸）"),
    ("track", "/muted", "声音"),
    ("track", "/solo", "声音（独奏只管出声，core query::audible）"),
    ("track", "/name", "轨道名"),
    ("track", "/height", "时间线轨道高度"),
    ("track", "/caption_style", "整块：里面每项逐个比"),
    ("track", "/caption_style/text/shadows/*", "整条阴影：x、y、模糊、颜色逐个比"),
    ("track", "/caption_style/text/strokes/*", "整条描边：宽、颜色逐个比"),
    ("track", "/caption_style/second/shadows/*", "整条阴影：逐项比"),
    ("track", "/caption_style/second/strokes/*", "整条描边：逐项比"),
    ("clip", "/caption_style/text/shadows/*", "整条阴影：逐项比"),
    ("clip", "/caption_style/text/strokes/*", "整条描边：逐项比"),
    ("clip", "/caption_style/second/shadows/*", "整条阴影：逐项比"),
    ("clip", "/caption_style/second/strokes/*", "整条描边：逐项比"),
    ("clip", "/source/style/shadows/*", "整条阴影：逐项比"),
    ("clip", "/source/style/strokes/*", "整条描边：逐项比"),
    ("clip", "/source/runs/*", "单独改的一整截（第八波 M5）：from、to、颜色、字号、粗细、字体逐个比"),
    ("project", "/cover", "封面：导出封面时用，不画在片子里（export_cover 关卡管）"),
    ("project", "/cover/at", "封面"),
    ("project", "/cover/designs", "封面设计由 cover_design 测试画"),
    ("project", "/cover/image", "封面"),
    ("project", "/cover/text", "封面"),
    ("project", "/cover/sub", "封面"),
    ("project", "/cover/style", "封面"),
    ("project", "/cover/main", "导出时选择主封面"),
    ("project", "/meta", "随便记的字"),
    ("project", "/fonts", "草稿带的字体文件：render 的 draft_fonts 测试管"),
    ("project", "/fonts/*", "同上"),
    ("project", "/fonts/*/family", "同上"),
    ("project", "/fonts/*/file", "同上"),
    ("project", "/name", "草稿名"),
    ("project", "/settings/linkage", "剪辑规则（联动）"),
    ("project", "/settings/magnet", "剪辑规则（磁吸）"),
    ("project", "/stage/fps/num", "帧率：不改一帧的样子"),
    ("project", "/stage/fps/den", "帧率"),
    ("project", "/stage/width", "舞台大小：导出按它定输出尺寸（导出关卡管）"),
    ("project", "/stage/height", "舞台大小：导出按它定输出尺寸"),
    ("clip", "/visual/curves/master/*", "曲线的一个点 [x, y]：整条曲线、点的 x 逐个比"),
    ("clip", "/visual/curves/red/*", "曲线的一个点：同上"),
    ("clip", "/visual/curves/green/*", "曲线的一个点：同上"),
    ("clip", "/visual/curves/blue/*", "曲线的一个点：同上"),
];

fn sample(under: &str) -> Option<Value> {
    let lib = yunxin_ui_contract::enums();
    let first = |k: &str| json!(lib[k][0]);
    let text_box = json!({ "paint": { "solid": "#ff0000" }, "opacity": 1.0, "radius": 0.0, "pad_x": 0.2, "pad_y": 0.1 });
    Some(match under.rsplit_once("/anim/").map(|x| x.1).unwrap_or("") {
        "in" => json!({ "name": first("anim_in"), "duration": 1_000_000 }),
        "out" => json!({ "name": first("anim_out"), "duration": 1_000_000 }),
        "loop" => json!({ "name": first("anim_loop"), "duration": 1_000_000 }),
        _ => match under {
            "/visual/mask" => json!({ "shape": "rect", "x": 0.0, "y": 0.0, "w": 0.6, "h": 0.6, "rotation": 0.0, "feather": 0.0, "radius": 0.0, "invert": false }),
            "/visual/filter" => json!({ "name": first("filter"), "intensity": 1.0 }),
            "/visual/stroke" | "/visual/mask_stroke" => json!({ "color": "#ff0000", "width": 12.0, "position": "inside", "style": "solid" }),
            "/visual/shadow" => json!({ "color": "#ff0000", "x": 16.0, "y": 16.0, "blur": 8.0 }),
            "/visual/inner_shadow" => json!({ "color": "#ff0000", "x": 16.0, "y": 16.0, "blur": 8.0, "spread": 4.0 }),
            "/visual/fade" => json!({ "left": true, "size": 15.0 }),
            u if u.ends_with("/background") => text_box,
            u if u.ends_with("/shadows/*") => json!({ "color": "#ff0000", "x": 0.1, "y": 0.1, "blur": 0.1 }),
            u if u.ends_with("/strokes/*") => json!({ "color": "#ff0000", "width": 0.1 }),
            "/caption_style" => json!({ "text": { "size": 52.0, "fill": { "solid": "#ff0000" } }, "highlight": "#ffd400" }),
            "/caption_style/second" => json!(TextStyle { size: 40.0, ..Default::default() }),
            "/source/runs/*" => json!({ "from": 0, "to": 2, "color": "#ff0000" }),
            u if u.starts_with("/visual/curves/") && u.ends_with("/*") && u.matches('*').count() == 1 => json!([0.5, 0.65]),
            "/visual/legacy_filter/*" => json!(["contrast", 1.8]),
            "/stage/motion_blur" => json!({ "samples": 8, "shutter": 0.5 }),
            _ => return None,
        },
    })
}

fn tries(path: &str, e: &Value, cur: &Value, names: &BTreeMap<String, Vec<String>>) -> std::result::Result<Vec<Value>, String> {
    let num = |x: f64| json!(x);
    let curf = cur.as_f64().unwrap_or(0.0);
    let ends = |s: &str| path.ends_with(s);
    let fixed: Option<Vec<Value>> = match () {
        _ if ends("/transform/x") || ends("/transform/y") => Some(vec![num(curf + 80.0)]),
        _ if ends("/transform/rotation") => Some(vec![num(curf + 30.0)]),
        _ if ends("/transform/scale_x") || ends("/transform/scale_y") => Some(vec![num(0.6)]),
        _ if ends("/mask/x") || ends("/mask/y") => Some(vec![num(curf + 0.2)]),
        _ if ends("/mask/w") || ends("/mask/h") => Some(vec![num(0.3)]),
        _ if ends("/mask/rotation") => Some(vec![num(30.0)]),
        _ if ends("/mask/feather") || ends("/mask/radius") => Some(vec![num(0.2)]),
        _ if path == "/visual/fill" => Some(vec![json!({ "type": "color", "color": "#00ff00" }), json!({ "type": "blur" }), json!({ "type": "cover" })]),
        _ if matches!(path, "/visual/shadow/x" | "/visual/shadow/y" | "/visual/inner_shadow/x" | "/visual/inner_shadow/y") => Some(vec![num(-20.0)]),
        _ if matches!(path, "/visual/shadow/blur" | "/visual/inner_shadow/blur" | "/visual/inner_shadow/spread" | "/visual/backdrop_blur" | "/visual/stroke/width" | "/visual/mask_stroke/width") => Some(vec![num(24.0)]),
        _ if ends("/adjust/blur") || ends("/adjust/glow") => Some(vec![num(20.0)]),
        _ if ends("/adjust/hue") => Some(vec![num(90.0)]),
        _ if ends("/duration") && path.contains("/anim/") => Some(vec![json!(cur.as_i64().unwrap_or(1_000_000) / 2)]),
        _ if ends("/size") => Some(vec![num(curf.max(20.0) * 1.5)]),
        _ if ends("/letter_spacing") => Some(vec![num(0.3)]),
        _ if ends("/line_height") => Some(vec![num(2.5)]),
        _ if ends("/strokes/*/width") => Some(vec![num(0.2)]),
        _ if ends("/shadows/*/x") || ends("/shadows/*/y") => Some(vec![num(0.3)]),
        _ if ends("/shadows/*/blur") => Some(vec![num(0.5)]),
        _ if ends("/background/radius") => Some(vec![num(0.5)]),
        _ if ends("/background/pad_x") => Some(vec![num(0.6)]),
        _ if ends("/background/pad_y") => Some(vec![num(0.5)]),
        _ if ends("/source/max_width") => Some(vec![num(0.09)]),
        _ if ends("/caption_style/max_width") => Some(vec![num(0.3)]),
        _ if ends("/runs/*/from") => Some(vec![json!(1)]),
        _ if ends("/runs/*/to") => Some(vec![json!(5)]),
        _ if ends("/runs/*/size") => Some(vec![num(1.8)]),
        _ if ends("/fill") || ends("/paint") => Some(vec![json!({ "solid": "#ff0000" }), json!({ "solid": "#0000ff" }), json!({ "linear": { "angle": 90.0, "stops": [[0.0, "#ff0000"], [1.0, "#0000ff"]] } })]),
        _ if path == "/stage/background" => Some(vec![json!({ "type": "color", "color": "#ff0000" }), json!({ "type": "blur", "amount": 1.0 }), json!({ "type": "image", "path": "media/bg.png" })]),
        _ if ends("/font") => Some(vec![json!("Songti SC")]),
        _ if path == "/visual/lut" => Some(vec![json!("assets/暖色.cube")]),
        _ if path == "/visual/legacy_filter" => Some(vec![json!([["contrast", 1.5], ["saturate", 1.8]])]),
        _ if path == "/source/text" => Some(vec![json!("换成别的字了")]),
        _ if path == "/source/second" => Some(vec![json!("Another line")]),
        _ if path == "/source/words" => Some(vec![json!([{ "text": "第一句字幕", "start": 0, "end": 2_900_000 }])]),
        _ if path == "/source/template" => Some(vec![json!("card")]),
        _ if path == "/source/name" => Some(vec![json!(if cur == &json!("heart") { "star" } else { "bokeh" })]),
        _ if path == "/source/params/*" => Some(vec![json!({ "intensity": 0.2 }), json!({ "speed": 3.0 }), json!({ "seed": 7 })]),
        _ => None,
    };
    if let Some(v) = fixed {
        return Ok(v);
    }
    let ty = e["type"].as_str().unwrap_or("");
    let list = match path {
        "/visual/filter/name" => Some("filter"),
        "/source/word_art" => Some("word_art"),
        _ if path.ends_with("/anim/in/name") => Some("anim_in"),
        _ if path.ends_with("/anim/out/name") => Some("anim_out"),
        _ if path.ends_with("/anim/loop/name") => Some("anim_loop"),
        _ => None,
    };
    if let Some(l) = list {
        let pick = names[l].iter().find(|n| Value::String((*n).clone()) != *cur).ok_or(format!("{l} 名字表空的"))?;
        return Ok(vec![json!(pick)]);
    }
    Ok(match ty {
        "bool" => vec![json!(!cur.as_bool().unwrap_or(false))],
        "enum" => e["values"].as_array().unwrap().iter().filter(|v| *v != cur).cloned().collect(),
        "color" => vec![json!(if cur == &json!("#ff00ff") { "#00ffff" } else { "#ff00ff" })],
        "number" | "integer" => {
            let (lo, hi) = (e["min"].as_f64().or(e["min_exclusive"].as_f64()), e["max"].as_f64().or(e["max_exclusive"].as_f64()));
            let (Some(lo), Some(hi)) = (lo, hi) else { return Err(format!("{path} 只有一头的范围，没写改成多少（加到 drawn.rs 的 tries）")) };
            let x = if (curf - lo).abs() <= (hi - curf).abs() { lo + 0.75 * (hi - lo) } else { lo + if e.get("min_exclusive").is_some() { 0.01 * (hi - lo) } else { 0.0 } };
            vec![if ty == "integer" { json!(x.round() as i64) } else { json!(x) }]
        }
        _ => return Err(format!("{path}（{ty}）没写改成什么（加到 drawn.rs 的 tries）")),
    })
}


fn files() -> PathBuf {
    let d = std::env::temp_dir().join("yunxin-ui-drawn");
    for sub in ["media", "assets", ".yunxin/faces"] {
        std::fs::create_dir_all(d.join(sub)).unwrap();
    }
    let png = |name: &str, n: u32, f: &dyn Fn(u32, u32) -> [u8; 3]| {
        let mut px = Vec::new();
        for y in 0..n {
            for x in 0..n {
                px.extend_from_slice(&f(x, y));
                px.push(255);
            }
        }
        yunxin_render::harness::write_png(&d.join("media").join(name), n, n, &px).unwrap();
    };
    png("under.png", 64, &|_, y| if y < 32 { [0x30, 0x60, 0xc0] } else { [0xe0, 0xc0, 0x40] });
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/drawn_face.json");
    let face: Value = serde_json::from_slice(&std::fs::read(local).expect("画面回归需要本机的五官点位样本")).unwrap();
    let mesh: Vec<[f32; 2]> = face["mesh"].as_array().unwrap().chunks(2).map(|c| [c[0].as_f64().unwrap() as f32 * 128.0, c[1].as_f64().unwrap() as f32 * 128.0]).collect();
    let inside = |p: [f32; 2], r: std::ops::Range<usize>| {
        let q = &mesh[r];
        let (mut c, mut j) = (false, q.len() - 1);
        for i in 0..q.len() {
            if (q[i][1] > p[1]) != (q[j][1] > p[1]) && p[0] < (q[j][0] - q[i][0]) * (p[1] - q[i][1]) / (q[j][1] - q[i][1]) + q[i][0] {
                c = !c;
            }
            j = i;
        }
        c
    };
    let feature = |x: u32, y: u32| -> Option<[u8; 3]> {
        use yunxin_core::faces::mesh::{INNER_LIPS, LEFT_EYE, LIPS, RIGHT_EYE};
        let p = [x as f32 + 0.5, y as f32 + 0.5];
        if inside(p, INNER_LIPS) {
            return Some([226, 214, 168]);
        }
        if inside(p, LIPS) {
            return Some([186, 72, 82]);
        }
        for e in [LEFT_EYE, RIGHT_EYE] {
            if inside(p, e.clone()) {
                let c = [(mesh[e.start][0] + mesh[e.start + 3][0]) / 2.0, (mesh[e.start][1] + mesh[e.start + 3][1]) / 2.0];
                return Some(if (p[0] - c[0]).hypot(p[1] - c[1]) < 1.5 { [58, 40, 32] } else { [192, 188, 184] });
            }
        }
        None
    };
    png("subject.png", 128, &|x, y| {
        if let Some(c) = feature(x, y) {
            return c;
        }
        let n = ((x * 7 + y * 13) % 5) as i32 * 8 - 16;
        let c = |v: i32| (v + n).clamp(0, 255) as u8;
        match (x < 64, y < 64) {
            (true, true) => [(x * 4) as u8, (y * 4) as u8, 200 - (x * 2) as u8],
            (false, true) => [0, 255, 0],
            (true, false) => [c(0xD8), c(0xA0), c(0x7C)],
            (false, false) => [((x * 2) as u8).saturating_sub(if [(82, 90), (86, 95), (80, 97)].contains(&(x, y)) { 24 } else { 0 }); 3],
        }
    });
    png("matte.png", 128, &|x, _| if x < 64 { [255; 3] } else { [0; 3] });
    let coverage = |x: u32, y: u32| {
        let (x, y) = (x as f32 - 64., y as f32);
        let inside = (26. - x.hypot(y - 37.)).max(49. - x.hypot(y - 108.));
        (0.5 + inside / 6.).clamp(0., 1.)
    };
    png("portrait-matte.png", 128, &|x, y| [(255. * coverage(x, y)).round() as u8; 3]);
    png("green-screen.png", 128, &|x, y| {
        let a = coverage(x, y);
        let screen = [24., 245. - 0.75 * x as f32, 36.];
        let subject = if y < 63 { [228., 147., 102.] } else { [207., 44., 65.] };
        std::array::from_fn(|i| (subject[i] * a + screen[i] * (1. - a)).round() as u8)
    });
    png("bg.png", 32, &|x, y| [(x * 8) as u8, 40, (y * 8) as u8]);
    std::fs::write(d.join("assets/暖色.cube"), "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n").unwrap();
    let run = json!({ "start": 0, "frames": vec![face["row"].clone(); 100], "mesh": vec![face["mesh"].clone(); 100] });
    std::fs::write(d.join(".yunxin/faces/f.json"), json!({ "spans": [{ "from": 0, "fps": 1.0, "count": 100, "mesh": true, "faces": [run] }] }).to_string()).unwrap();
    d
}

fn clip(id: &str, source: Value, extra: Value) -> Value {
    let mut c = json!({ "id": id, "start": 0, "src_in": 0, "src_out": 3_000_000, "source": source });
    for (k, v) in extra.as_object().unwrap() {
        c[k] = v.clone();
    }
    c
}

fn base_of(kind: &str, scope: &str, path: &str, e: &Value) -> (Value, &'static str, &'static str) {
    let (mut pj, cid, tid) = scene(kind);
    if path.starts_with("/visual/mask_stroke") {
        pj["tracks"][1]["clips"][0]["visual"]["mask"] = sample("/visual/mask").unwrap();
    }
    if path == "/visual/backdrop_blur" {
        pj["tracks"][1]["clips"][0]["visual"]["opacity"] = json!(0.5);
    }
    if path.starts_with("/stage/motion_blur") {
        pj["tracks"].as_array_mut().unwrap().last_mut().unwrap()["clips"][0]["keyframes"] = json!({ "rotation": [{ "at": 0, "value": 0 }, { "at": 3_000_000, "value": 3600 }] });
    }
    let mut ups: Vec<String> = Vec::new();
    if let Some(u) = e["under"].as_str() {
        ups.push(u.to_string());
    }
    if let Some(i) = path.find("/*/") {
        ups.push(path[..i + 2].to_string());
    }
    for u in ups {
        let Some(s) = sample(&u) else { continue };
        let obj = match scope {
            "clip" => &mut pj["tracks"].as_array_mut().unwrap().last_mut().unwrap()["clips"][0],
            "track" => pj["tracks"].as_array_mut().unwrap().last_mut().unwrap(),
            _ => &mut pj,
        };
        let at = ptr(&u);
        if obj.pointer(&at).is_none_or(Value::is_null) {
            set_ptr(obj, &at, s);
        }
    }
    (pj, cid, tid)
}

fn scene(kind: &str) -> (Value, &'static str, &'static str) {
    let under = json!({ "id": "t0", "kind": "video", "main": true, "clips": [clip("u", json!({ "type": "image", "path": "media/under.png" }), json!({}))] });
    let track = |id: &str, kind: &str, c: Value| json!({ "id": id, "kind": kind, "clips": [c] });
    let (tracks, cid, tid) = match kind {
        "text" => (vec![track("t1", "text", clip("c", json!({ "type": "text", "text": "两行文字示范\n短", "style": { "size": 40 } }), json!({})))], "c", "t1"),
        "cue" => {
            let mut t = track("t1", "caption", clip("c", json!({ "type": "cue", "text": "第一句字幕很长很长很长很长很长很长很长很长", "second": "Second line here",
                "words": [{ "text": "第一句字幕", "start": 0, "end": 1_000_000 }, { "text": "很长很长很长很长很长很长很长很长", "start": 1_000_000, "end": 3_000_000 }] }), json!({})));
            t["caption_style"] = json!({ "highlight": "#ffd400" });
            (vec![t], "c", "t1")
        }
        "sticker" => (vec![track("t1", "sticker", clip("c", json!({ "type": "sticker", "name": "heart" }), json!({})))], "c", "t1"),
        "effect" => (vec![track("t1", "effect", clip("c", json!({ "type": "effect", "name": "snow" }), json!({})))], "c", "t1"),
        "solid" => (vec![track("t1", "video", clip("c", json!({ "type": "solid", "color": "#00ff88" }), json!({ "visual": { "transform": { "scale_x": 0.4, "scale_y": 0.4 } } })))], "c", "t1"),
        "template" => (vec![track("t1", "video", clip("c", json!({ "type": "template", "template": "road", "params": {} }), json!({})))], "c", "t1"),
        _ => (
            vec![
                under,
                track("t1", "video", clip("c", json!({ "type": "image", "path": "media/subject.png" }), json!({ "visual": { "transform": { "scale_x": 0.8, "scale_y": 0.8 } }, "matte": [{ "from": 0, "to": 100_000_000, "file": "media/matte.png" }], "face_points": ".yunxin/faces/f.json" }))),
            ],
            "c",
            "t1",
        ),
    };
    (json!({ "version": 1, "stage": { "width": W, "height": H, "background": { "type": "color", "color": "#808080" } }, "tracks": tracks }), cid, tid)
}


struct Painter {
    r: ProjectRenderer,
    src: TemplateSources<FileSources>,
}

impl Painter {
    fn frames(&mut self, p: &Project) -> Vec<Vec<u8>> {
        TIMES
            .iter()
            .map(|&t| {
                self.r.render_at(p, t, (W, H), &mut self.src).unwrap_or_else(|e| panic!("画不出来：{e}"));
                self.r.compositor().read_rgba().unwrap()
            })
            .collect()
    }
}

fn changed(a: &[Vec<u8>], b: &[Vec<u8>]) -> usize {
    a.iter().zip(b).map(|(x, y)| x.chunks(4).zip(y.chunks(4)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(m, n)| m.abs_diff(*n) > 3)).count()).sum()
}

fn ptr(path: &str) -> String {
    path.replace('*', "0")
}

struct Case {
    scope: &'static str,
    path: String,
    label: String,
    kind: String,
    base: Project,
    ops: Vec<Value>,
}

#[test]
fn every_picture_field_is_drawn() {
    let m = yunxin_core::fields::manifest();
    let names = yunxin_ui_contract::enums();
    let not_drawn: BTreeMap<(String, String), String> = m["not_drawn"]
        .as_array()
        .expect("core 的字段表里没有 not_drawn（fields.rs 的 NOT_DRAWN）")
        .iter()
        .map(|x| ((x["scope"].as_str().unwrap().into(), x["path"].as_str().unwrap().into()), x["why"].as_str().unwrap().into()))
        .collect();
    let skip = |scope: &str, path: &str| NOT_PICTURE.iter().any(|(s, p, _)| *s == scope && *p == path);
    let mut cases: Vec<Case> = Vec::new();
    let mut problems: Vec<String> = Vec::new();



    for scope in ["clip", "track", "project"] {
        for e in m[scope].as_array().unwrap() {
            let path = e["path"].as_str().unwrap().to_string();
            if skip(scope, &path) {
                continue;
            }
            let kinds: Vec<String> = match &e["on"] {
                Value::String(k) => vec![k.clone()],
                Value::Array(a) => a.iter().map(|x| x.as_str().unwrap().to_string()).collect(),
                _ => vec![],
            };
            let kind = if path.starts_with("/caption_style") {
                "cue".to_string()
            } else if path.starts_with("/source") {
                kinds.first().cloned().unwrap_or_default()
            } else {
                "image".to_string()
            };
            if path.starts_with("/source") && !["text", "cue", "sticker", "effect", "solid", "template"].contains(&kind.as_str()) {
                problems.push(format!("{scope} {path}（{kind}）：这种素材没有小场景，加到 drawn.rs 的 scene"));
                continue;
            }
            let (pj, cid, tid) = base_of(&kind, scope, &path, e);
            let base = Project::from_json(&pj.to_string()).unwrap_or_else(|err| panic!("{kind} 场景 core 读不进：{err}"));
            let cur = now(&base, scope, &path, e);
            let vals = if e["type"] == "object" && e["optional"] == true && e.get("shape").is_none() {
                match (cur.is_null(), sample(&path)) {
                    (true, Some(s)) => Ok(vec![s]),
                    (true, None) => Err(format!("{path}：整块对象没写样子（加到 drawn.rs 的 sample）")),
                    (false, _) => Ok(vec![Value::Null]),
                }
            } else if e["type"] == "array" {
                let item = sample(&format!("{path}/*")).or_else(|| if path == "/visual/effects" { Some(json!({})) } else { None });
                match item {
                    _ if path == "/visual/effects" => Ok(vec![]),
                    Some(it) if cur.as_array().is_none_or(Vec::is_empty) => Ok(vec![json!([it])]),
                    Some(_) => Ok(vec![json!([])]),
                    None => Err(format!("{path}：数组没写一项的样子（加到 drawn.rs 的 sample）")),
                }
            } else {
                tries(&path, e, &cur, &names)
            };
            let vals = match vals {
                Ok(v) => v,
                Err(msg) => {
                    problems.push(msg);
                    continue;
                }
            };
            for v in vals.into_iter().filter(|v| *v != cur) {
                let at = if path == "/source/params/*" { "/source/params".to_string() } else { ptr(&path) };
                let op = match scope {
                    "clip" => json!({ "op": "set", "clip": cid, "path": at, "value": v }),
                    "track" => json!({ "op": "set_track", "track": tid, "path": at, "value": v }),
                    _ => json!({ "op": "set_project", "path": at, "value": v }),
                };
                let short = v.to_string();
                cases.push(Case { scope, path: path.clone(), label: format!("{path}={}", if short.len() > 40 { format!("{}…", &short[..short.char_indices().nth(38).map_or(short.len(), |x| x.0)]) } else { short }), kind: kind.clone(), base: base.clone(), ops: vec![op] });
            }
        }
    }

    let (pj, ..) = scene("image");
    let base = Project::from_json(&pj.to_string()).unwrap();
    for (name, fx) in m["effects"].as_object().unwrap() {
        cases.push(Case { scope: "clip", path: format!("/visual/effects/{name}"), label: format!("/visual/effects={name}"), kind: "image".into(), base: base.clone(), ops: vec![json!({ "op": "set", "clip": "c", "path": "/visual/effects", "value": [{ "name": name, "params": {} }] })] });
        let on = apply(&base, &[serde_json::from_value(json!({ "op": "set", "clip": "c", "path": "/visual/effects", "value": [{ "name": name, "params": {} }] })).unwrap()]).unwrap().project;
        for (k, p) in fx["params"].as_object().unwrap() {
            let d = p["default"].as_f64().unwrap();
            let (lo, hi) = (p["min"].as_f64().unwrap(), p["max"].as_f64().unwrap());
            let v = if (d - lo).abs() <= (hi - d).abs() { lo + 0.75 * (hi - lo) } else { lo };
            let v = if p["type"] == "integer" { json!(v.round() as i64) } else { json!(v) };
            let prep = if name == "cutout" && matches!(k.as_str(), "color_rgb" | "key_softness" | "key_tolerance") {
                Some(("mode", json!(3)))
            } else {
                k.strip_suffix("_rgb").filter(|a| fx["params"].get(*a).is_some()).map(|a| (a, json!(1.0)))
            };
            let base = if let Some((param, value)) = prep {
                apply(&on, &[serde_json::from_value(json!({ "op": "set", "clip": "c", "path": format!("/visual/effects/0/params/{param}"), "value": value })).unwrap()]).unwrap().project
            } else { on.clone() };
            cases.push(Case { scope: "clip", path: format!("/visual/effects/{name}/params/{k}"), label: format!("/visual/effects/{name}/params/{k}={v}"), kind: "image".into(), base, ops: vec![json!({ "op": "set", "clip": "c", "path": format!("/visual/effects/0/params/{k}"), "value": v })] });
        }
    }

    for e in m["clip"].as_array().unwrap() {
        let Some(prop) = e["keyframe"].as_str() else { continue };
        let path = e["path"].as_str().unwrap();
        if skip("clip", path) {
            continue;
        }
        let (pj, cid, _) = base_of("image", "clip", path, e);
        let base = Project::from_json(&pj.to_string()).unwrap();
        let cur = now(&base, "clip", path, e);
        let Ok(vals) = tries(path, e, &cur, &names) else { continue };
        let v = vals[0].as_f64().unwrap();
        cases.push(Case {
            scope: "clip",
            path: format!("keyframe:{prop}"),
            label: format!("关键帧 {prop}={v}"),
            kind: "image".into(),
            base,
            ops: [0, 3_000_000].iter().map(|at| json!({ "op": "set_keyframe", "clip": cid, "prop": prop, "at": at, "value": v })).collect(),
        });
    }

    let files = files();
    let gpu = Gpu::new().expect("这台电脑开不了 GPU，看不了画面");
    let fonts = || {
        let mut f = yunxin_render_text::FontLib::new();
        f.load_system();
        f
    };
    let mut pt = Painter { r: ProjectRenderer::new(&gpu, fonts()), src: TemplateSources::new(FileSources::new(&files), &gpu, fonts(), &files, (W, H)) };
    let mut before: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    let (mut good, mut waiting) = (0, Vec::new());
    let mut tried: BTreeMap<(String, String), bool> = BTreeMap::new();
    for c in &cases {
        let ops: Vec<Op> = match c.ops.iter().map(|o| serde_json::from_value(o.clone())).collect() {
            Ok(o) => o,
            Err(err) => {
                problems.push(format!("{}：core 读不懂这个改动（drawn.rs 写错了）：{err}", c.label));
                continue;
            }
        };
        let after = match apply(&c.base, &ops) {
            Ok(a) => a.project,
            Err(err) => {
                problems.push(format!("{}：真 core 不收（drawn.rs 写错了）：{}", c.label, err.message));
                continue;
            }
        };
        let seen = tried.entry((c.scope.to_string(), c.path.clone())).or_insert(false);
        if after == c.base {
            continue;
        }
        *seen = true;
        let key = format!("{}#{}", c.kind, serde_json::to_string(&c.base).unwrap());
        if !before.contains_key(&key) {
            let f = pt.frames(&c.base);
            before.insert(key.clone(), f);
        }
        let n = changed(&before[&key], &pt.frames(&after));
        if let Some(err) = pt.src.error.take() {
            problems.push(format!("{}：模板画不出来：{err}", c.label));
        }
        let path = c.path.strip_prefix("keyframe:").and_then(|p| m["clip"].as_array().unwrap().iter().find(|e| e["keyframe"] == p)).and_then(|e| e["path"].as_str()).unwrap_or(&c.path);
        let listed = not_drawn.get(&(c.scope.to_string(), path.to_string())).or_else(|| not_drawn.get(&(c.scope.to_string(), c.label.clone())));
        match (n > 0, listed) {
            (true, None) => {
                good += 1;
                println!("好 {}：变了 {n} 点", c.label);
            }
            (false, Some(why)) => waiting.push(format!("{}（{why}）", c.label)),
            (true, Some(_)) => problems.push(format!("{}：画出来了（变了 {n} 点），从 crates/core/src/fields.rs 的 NOT_DRAWN 里拿掉", c.label)),
            (false, None) => problems.push(format!("{}：core 收了、画面没变（要么画出来，要么写进 crates/core/src/fields.rs 的 NOT_DRAWN 并写原因）", c.label)),
        }
    }
    for w in &waiting {
        println!("待画 {w}");
    }
    for (scope, path) in not_drawn.keys() {
        let hit = cases.iter().any(|c| c.scope == scope && (c.path == *path || c.label == *path || c.path.strip_prefix("keyframe:").is_some_and(|p| m["clip"].as_array().unwrap().iter().any(|e| e["keyframe"] == p && e["path"] == path.as_str()))));
        if !hit {
            problems.push(format!("NOT_DRAWN 里的 {scope} {path} 字段表里没有（写错了还是字段没了）"));
        }
    }
    for ((scope, path), hit) in &tried {
        if !hit {
            problems.push(format!("{scope} {path}：试的值都跟现在一样，没比到（改 drawn.rs 的 tries）"));
        }
    }
    println!("比了 {} 项：画出来 {good}，待画 {}，不对 {}", cases.len(), waiting.len(), problems.len());
    assert!(problems.is_empty(), "{} 处不对：\n{}", problems.len(), problems.join("\n"));
}

fn now(p: &Project, scope: &str, path: &str, e: &Value) -> Value {
    let v = serde_json::to_value(p).unwrap();
    let target = match scope {
        "clip" => v["tracks"].as_array().unwrap().last().unwrap()["clips"][0].clone(),
        "track" => v["tracks"].as_array().unwrap().last().unwrap().clone(),
        _ => v,
    };
    target.pointer(&ptr(path)).cloned().or_else(|| e.get("default").cloned()).unwrap_or(Value::Null)
}

fn set_ptr(o: &mut Value, path: &str, v: Value) {
    let ks: Vec<&str> = path.split('/').skip(1).collect();
    let mut x = o;
    for k in &ks[..ks.len() - 1] {
        if let Ok(i) = k.parse::<usize>() {
            if !x.is_array() {
                *x = json!([]);
            }
            let a = x.as_array_mut().unwrap();
            while a.len() <= i {
                a.push(json!({}));
            }
            x = &mut a[i];
        } else {
            if !x.is_object() {
                *x = Value::Object(Map::new());
            }
            x = x.as_object_mut().unwrap().entry(k.to_string()).or_insert(Value::Null);
            if x.is_null() {
                *x = Value::Object(Map::new());
            }
        }
    }
    let last = ks[ks.len() - 1];
    if let Ok(i) = last.parse::<usize>() {
        if !x.is_array() {
            *x = json!([]);
        }
        let a = x.as_array_mut().unwrap();
        while a.len() <= i {
            a.push(Value::Null);
        }
        a[i] = v;
    } else {
        if !x.is_object() {
            *x = Value::Object(Map::new());
        }
        x.as_object_mut().unwrap().insert(last.to_string(), v);
    }
}


fn moved(a: &[Vec<u8>], b: &[Vec<u8>], level: u8) -> f64 {
    let n: usize = a.iter().zip(b).map(|(x, y)| x.chunks(4).zip(y.chunks(4)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(m, n)| m.abs_diff(*n) > level)).count()).sum();
    n as f64 / (a.len() * (W * H) as usize) as f64
}

const FLOOR: (f64, u8) = (0.01, 8);
const FLOORS: &[(&str, f64, u8, &str)] = &[
    ("/visual/effects/reshape/params/*", 0.0005, 8, "只挪脸颊、眼睛那几块"),
    ("/visual/effects/beauty/params/sharpen", 0.002, 8, "锐化只在边上"),
    ("/visual/effects/beauty/params/smooth", 0.002, 3, "只磨肤色那块的噪点（样图噪点 ±16 级、放大过）"),
    ("/visual/effects/beauty/params/blush", 0.0009, 8, "腮红只在两边脸颊（量到 0.19%）"),
    ("/visual/effects/beauty/params/dark_circles", 0.0002, 8, "黑眼圈只在两眼下面一条（量到 0.04%）"),
    ("/visual/effects/beauty/params/even", 0.00025, 8, "匀肤只把脸上的皮肤往灰拉一点（量到 0.05%）"),
    ("/visual/effects/beauty/params/eye_bright", 0.0002, 8, "亮眼只在两只眼的眼白上（量到 0.04%）"),
    ("/visual/effects/beauty/params/lip", 0.001, 8, "唇色只在嘴唇上（量到 0.23%）"),
    ("/visual/effects/beauty/params/shadow", 0.0025, 8, "眼影只在两边眼皮上（量到 0.54%）"),
    ("/visual/effects/beauty/params/teeth", 0.0008, 8, "白牙只在张开的嘴里（量到 0.17%）"),
    ("/visual/effects/beauty/params/blemish", 0.00001, 3, "只淡化样图右脸颊上那三个一像素的小斑"),
    ("/visual/effects/beauty/params/detail", 0.0019, 3, "只在脸上的皮肤加回细纹理（量到 0.38%）"),
    ("/visual/effects/beauty/params/texture", 0.0004, 3, "磨皮时脸上的皮肤留多少细纹理（量到 0.09%）"),
    ("/visual/effects/cutout/params/softness", 0.0005, 8, "只在遮罩的边上"),
    ("/visual/effects/chroma_key/params/softness", 0.002, 8, "只在抠掉那块的边上"),
    ("/visual/effects/chroma_key/params/spill", 0.0005, 8, "只压抠掉那块边上的绿"),
    ("/source/style/*", 0.001, 8, "字只占画面一小块"),
    ("/caption_style/text/*", 0.001, 8, "字幕只占画面一小块"),
    ("/visual/mask/feather", 0.002, 8, "只在蒙版边上"),
    ("/visual/corner_radius", 0.002, 8, "只在四个角"),
];

fn floor_of(path: &str) -> (f64, u8, &'static str) {
    FLOORS.iter().filter(|(p, ..)| ends_with_glob(path, p)).max_by_key(|(p, ..)| p.len()).map_or((FLOOR.0, FLOOR.1, ""), |x| (x.1, x.2, x.3))
}

fn ends_with_glob(path: &str, pat: &str) -> bool {
    let (p, q): (Vec<&str>, Vec<&str>) = (path.split('/').collect(), pat.split('/').collect());
    let star_tail = q.last() == Some(&"*");
    if p.len() < q.len() || (!star_tail && p.len() != q.len()) {
        return false;
    }
    q.iter().zip(&p).all(|(a, b)| *a == "*" || a == b)
}

#[test]
fn every_slider_moves_the_picture_enough() {
    let file = yunxin_ui_contract::recording_dir().join("controls.json");
    let fx: Value = serde_json::from_str(&std::fs::read_to_string(&file).expect("先在 harness 里点遍属性面板（npx playwright test contract；recheck.sh 第 ③ 步）录下 controls.json")).unwrap();
    if let Err(e) = yunxin_ui_contract::ui_fresh(&fx) {
        panic!("controls.json：{e}：cd app/ui/src/editor/harness && ./recheck.sh");
    }
    let m = yunxin_core::fields::manifest();
    let skip = |scope: &str, path: &str| NOT_PICTURE.iter().any(|(s, p, _)| *s == scope && *p == path) && !path.starts_with("/visual/effects");
    let not_drawn: Vec<(String, String)> = m["not_drawn"].as_array().into_iter().flatten().map(|x| (x["scope"].as_str().unwrap().into(), x["path"].as_str().unwrap().into())).collect();
    let pattern = |scope: &str, path: &str| -> Option<(String, Value)> {
        m[scope].as_array().unwrap().iter().find(|e| ends_with_glob(path, e["path"].as_str().unwrap()) && e["path"].as_str().unwrap().split('/').count() == path.split('/').count()).map(|e| (e["path"].as_str().unwrap().to_string(), e.clone()))
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut jobs: Vec<(String, String, Project, Vec<Value>, String)> = Vec::new();
    let mut problems = Vec::new();
    for c in fx["controls"].as_array().unwrap() {
        let (scope, path, label) = (c["scope"].as_str().unwrap(), c["path"].as_str().unwrap(), c["label"].as_str().unwrap());
        let (lo, hi) = (c["vMin"].as_f64().unwrap(), c["vMax"].as_f64().unwrap());
        let effect = c["effect"].as_str();
        if !seen.insert(format!("{scope}|{path}|{effect:?}|{lo}|{hi}")) {
            continue;
        }
        if let (Some(name), true) = (effect, path.starts_with("/visual/effects/")) {
            let k = path.rsplit('/').next().unwrap();
            let d = m["effects"][name]["params"][k]["default"].as_f64().unwrap_or(0.0);
            let v = if (hi - d).abs() >= (lo - d).abs() { hi } else { lo };
            let v = if m["effects"][name]["params"][k]["type"] == "integer" { json!(v.round() as i64) } else { json!(v) };
            let field = format!("/visual/effects/{name}/params/{k}");
            let mut check = |pj: Value, params: Value, note: &str| {
                let enable = json!({ "op": "set", "clip": "c", "path": "/visual/effects", "value": [{ "name": name, "params": params }] });
                let on = apply(&Project::from_json(&pj.to_string()).unwrap(), &[serde_json::from_value(enable).unwrap()]).unwrap().project;
                jobs.push((label.into(), format!("{field}={v}{note}"), on, vec![json!({ "op": "set", "clip": "c", "path": format!("/visual/effects/0/params/{k}"), "value": v })], field.clone()));
            };
            let (mut pj, ..) = scene("image");
            if name == "cutout" && matches!(k, "key_tolerance" | "key_softness" | "despill" | "shrink") {
                let c = &mut pj["tracks"][1]["clips"][0];
                c["source"]["path"] = json!("media/green-screen.png");
                if matches!(k, "despill" | "shrink") {
                    c["matte"][0]["file"] = json!("media/portrait-matte.png");
                    check(pj.clone(), json!({ "mode": 1 }), "（模型遮罩）");
                }
                pj["tracks"][1]["clips"][0]["matte"] = json!([]);
                check(pj, json!({ "mode": 3 }), "（颜色抠像）");
            } else {
                check(pj, json!({}), "");
            }
            continue;
        }
        if let (Some(_), true) = (effect, path.starts_with("/source/params/")) {
            let k = path.rsplit('/').next().unwrap();
            let (pj, ..) = scene("effect");
            let base = Project::from_json(&pj.to_string()).unwrap();
            let d = fx_default(k);
            let v = if (hi - d).abs() >= (lo - d).abs() { hi } else { lo };
            jobs.push((label.into(), format!("{path}={v}（雪）"), base, vec![json!({ "op": "set", "clip": "c", "path": "/source/params", "value": { k: v } })], path.into()));
            continue;
        }
        let Some((pat, e)) = pattern(scope, path) else {
            problems.push(format!("「{label}」写的 {scope} {path} 字段表里没有"));
            continue;
        };
        if skip(scope, &pat) || not_drawn.contains(&(scope.to_string(), pat.clone())) {
            continue;
        }
        let kinds: Vec<String> = match &e["on"] {
            Value::Array(a) => a.iter().map(|x| x.as_str().unwrap().to_string()).collect(),
            Value::String(k) => vec![k.clone()],
            _ => vec![],
        };
        let kind = if pat.starts_with("/caption_style") { "cue".to_string() } else if pat.starts_with("/source") { kinds.first().cloned().unwrap_or_default() } else { "image".to_string() };
        let (mut pj, cid, tid) = base_of(&kind, scope, &pat, &e);
        if pat.starts_with("/visual/mask/") {
            pj["tracks"][1]["clips"][0]["visual"]["mask"]["h"] = json!(0.3);
        }
        let base = Project::from_json(&pj.to_string()).unwrap();
        let cur = now(&base, scope, &pat, &e).as_f64().unwrap_or(0.0);
        let v = if (hi - cur).abs() >= (lo - cur).abs() { hi } else { lo };
        let v = if e["unit"].as_str().is_some_and(|u| u.starts_with('度')) { (v + cur) / 2.0 } else { v };
        let v = if e["type"] == "integer" { json!(v.round() as i64) } else { json!(v) };
        let at = ptr(&pat);
        let op = match scope {
            "clip" => json!({ "op": "set", "clip": cid, "path": at, "value": v }),
            "track" => json!({ "op": "set_track", "track": tid, "path": at, "value": v }),
            _ => json!({ "op": "set_project", "path": at, "value": v }),
        };
        jobs.push((label.into(), format!("{pat}={v}"), base, vec![op], pat));
    }
    assert!(jobs.len() >= 30, "录到的滑块太少（{}），点遍了吗", jobs.len());

    let files = files();
    let gpu = Gpu::new().expect("这台电脑开不了 GPU，看不了画面");
    let fonts = || {
        let mut f = yunxin_render_text::FontLib::new();
        f.load_system();
        f
    };
    let mut pt = Painter { r: ProjectRenderer::new(&gpu, fonts()), src: TemplateSources::new(FileSources::new(&files), &gpu, fonts(), &files, (W, H)) };
    for (label, what, base, ops, field) in &jobs {
        let ops: Vec<Op> = match ops.iter().map(|o| serde_json::from_value(o.clone())).collect() {
            Ok(o) => o,
            Err(err) => {
                problems.push(format!("「{label}」{what}：core 读不懂：{err}"));
                continue;
            }
        };
        let after = match apply(base, &ops) {
            Ok(a) => a.project,
            Err(err) => {
                problems.push(format!("「{label}」{what}：真 core 不收：{}", err.message));
                continue;
            }
        };
        let (floor, level, why) = floor_of(field);
        let share = moved(&pt.frames(base), &pt.frames(&after), level);
        let pct = |x: f64| format!("{:.2}%", x * 100.0);
        if share < floor {
            problems.push(format!("「{label}」拉到头（{what}）画面只明显变了 {}，不到 {}{}：单位、换算写小了？", pct(share), pct(floor), if why.is_empty() { String::new() } else { format!("（{why}）") }));
        } else {
            println!("好 「{label}」{what}：明显变了 {}（至少 {}）", pct(share), pct(floor));
        }
    }
    println!("滑块拉到头看画面：{} 个，不对 {}", jobs.len(), problems.len());
    assert!(problems.is_empty(), "{} 处不对：\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn tiny_hue_is_caught() {
    let (pj, ..) = scene("image");
    let base = Project::from_json(&pj.to_string()).unwrap();
    let files = files();
    let gpu = Gpu::new().expect("开不了 GPU");
    let mut f = yunxin_render_text::FontLib::new();
    f.load_system();
    let mut pt = Painter { r: ProjectRenderer::new(&gpu, f), src: TemplateSources::new(FileSources::new(&files), &gpu, yunxin_render_text::FontLib::new(), &files, (W, H)) };
    let set = |v: f64| apply(&base, &[serde_json::from_value(json!({ "op": "set", "clip": "c", "path": "/visual/adjust/hue", "value": v })).unwrap()]).unwrap().project;
    let b = pt.frames(&base);
    let (floor, level, _) = floor_of("/visual/adjust/hue");
    let (small, big) = (moved(&b, &pt.frames(&set(1.0)), level), moved(&b, &pt.frames(&set(90.0)), level));
    assert!(small < floor, "转 1 度不该算变够：{small}");
    assert!(big >= floor, "转 90 度要算变够：{big}");
}

fn fx_default(key: &str) -> f64 {
    let cat: Value = serde_json::from_str(yunxin_ui_contract::FX_CATALOG).unwrap();
    cat["effects"][0]["params"].as_array().unwrap().iter().find(|p| p["key"] == key).and_then(|p| p["default"].as_f64()).unwrap_or(0.0)
}

#[test]
fn unbound_sliders_do_what_they_show() {
    let file = yunxin_ui_contract::recording_dir().join("controls.json");
    let fx: Value = serde_json::from_str(&std::fs::read_to_string(&file).expect("先跑 recheck.sh 录下 controls.json")).unwrap();
    if let Err(e) = yunxin_ui_contract::ui_fresh(&fx) {
        panic!("controls.json：{e}：cd app/ui/src/editor/harness && ./recheck.sh");
    }
    let list = fx["unbound"].as_array().expect("controls.json 里没有 unbound：重录（recheck.sh）");
    for l in ["转场时长", "倍数", "时长"] {
        assert!(list.iter().any(|x| x["label"] == l), "没录到「{l}」推到两头发的操作");
    }
    let d = files();
    for (n, c) in [("red.png", [230u8, 30, 30]), ("blue.png", [30, 60, 230])] {
        let px: Vec<u8> = (0..16 * 16).flat_map(|_| [c[0], c[1], c[2], 255]).collect();
        yunxin_render::harness::write_png(&d.join("media").join(n), 16, 16, &px).unwrap();
    }
    let gpu = Gpu::new().expect("这台电脑开不了 GPU");
    let mut r = ProjectRenderer::new(&gpu, yunxin_render_text::FontLib::new());
    let mut src = FileSources::new(&d);
    let mut seen = std::collections::BTreeSet::new();
    let mut bad = Vec::new();
    for x in list {
        let (label, shown) = (x["label"].as_str().unwrap(), x["shown"].as_f64().unwrap());
        let ops: Vec<Op> = serde_json::from_value(x["ops"].clone()).unwrap();
        let ops_json = x["ops"].as_array().unwrap();
        let (ok, what) = match label {
            "转场时长" => {
                let op = ops_json.iter().find(|o| o["op"] == "add_transition").expect("转场时长没发 add_transition");
                let (cid, kind, dur) = (op["clip"].as_str().unwrap(), op["kind"].as_str().unwrap(), op["duration"].as_i64().unwrap());
                if !seen.insert(format!("{kind}|{dur}")) {
                    continue;
                }
                let img = |id: &str, f: &str, start: i64| json!({ "id": id, "source": { "type": "image", "path": format!("media/{f}") }, "start": start, "src_in": 0, "src_out": 10_000_000 });
                let pj = json!({ "version": 1, "stage": { "width": W, "height": H }, "tracks": [{ "id": "t0", "kind": "video", "main": true, "clips": [img("前一段", "red.png", 0), img(cid, "blue.png", 10_000_000)] }] });
                let mut each = Vec::new();
                for (k, low) in [(kind, 0.8), ("dissolve", 0.92)] {
                    let mut op = op.clone();
                    op["kind"] = json!(k);
                    let p = apply(&Project::from_json(&pj.to_string()).unwrap(), &[serde_json::from_value(op).unwrap()]).unwrap_or_else(|e| panic!("真 core 不收转场：{e}")).project;
                    let mut at = |t: Us| {
                        r.render_at(&p, t, (90, 160), &mut src).unwrap();
                        r.compositor().read_rgba().unwrap()
                    };
                    let (red, blue) = (at(7_000_000), at(13_000_000));
                    let step = ((shown * 1e6 / 120.0) as Us).max(4_000);
                    let span = (shown * 1e6 * 0.75) as Us + 300_000;
                    let mut mid = Vec::new();
                    let mut t = 10_000_000 - span;
                    while t <= 10_000_000 + span {
                        let f = at(t);
                        let off = |g: &[u8]| f.iter().zip(g).any(|(a, b)| a.abs_diff(*b) > 3);
                        if off(&red) && off(&blue) {
                            mid.push(t);
                        }
                        t += step;
                    }
                    let got = mid.last().zip(mid.first()).map_or(0.0, |(b, a)| (b - a + step) as f64 / 1e6);
                    let tol = 2.0 * step as f64 / 1e6;
                    each.push((got >= shown * low - tol && got <= shown + tol, format!("「{k}」{got:.3} 秒")));
                }
                (each.iter().all(|e| e.0), format!("显示 {shown} 秒，真画出来 {}", each.iter().map(|e| e.1.as_str()).collect::<Vec<_>>().join("、")))
            }
            "倍数" | "时长" => {
                let before = Project::from_json(&x["before"].to_string()).unwrap();
                let cid = ops_json.iter().find_map(|o| o["clip"].as_str()).unwrap();
                let after = apply(&before, &ops).unwrap_or_else(|e| panic!("真 core 不收变速：{e}")).project;
                let c = after.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id.as_str() == cid).unwrap();
                let (len, srcl) = ((c.end() - c.start) as f64 / 1e6, (c.src_out - c.src_in) as f64 / 1e6);
                let want = if label == "倍数" { srcl / shown } else { shown };
                ((len - want).abs() <= want * 0.01 + 0.002, format!("显示 {shown}，片段真变成 {len:.3} 秒（素材 {srcl:.2} 秒，该是 {want:.3} 秒）"))
            }
            other => (false, format!("没写怎么量「{other}」")),
        };
        println!("{} {label}：{what}", if ok { "好" } else { "坏" });
        if !ok {
            bad.push(format!("{label}：{what}"));
        }
    }
    assert!(bad.is_empty(), "不绑字段的滑块，效果跟显示的对不上：\n{}", bad.join("\n"));
}
