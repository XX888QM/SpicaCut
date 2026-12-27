
use yunxin_templates::make::web::conv::{self, Conv, Inh};
use yunxin_templates::make::web::{css, html, val};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use yunxin_templates::model::*;
use yunxin_templates::shelf::{ClipMotion, Plate, Sticker, TextTemplate, WordArt};

fn src_root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.join("../../target/template-sources")
}

fn dump() -> Value {
    let shelf = src_root().join("shelf");
    let lib = src_root().join("assets/library/index.json");
    let script = format!(
        r#"
import {{ pathToFileURL }} from 'node:url';
import fs from 'node:fs';
const at = (f) => pathToFileURL({shelf:?} + '/' + f).href;
const {{ TEMPLATES }} = await import(at('template-set.mjs'));
const {{ SONGS, fontsOf }} = await import(at('templates.mjs'));
const {{ TEXTS, textPage, saysOf }} = await import(at('texts.mjs'));
const {{ STICKERS }} = await import(at('stickers.mjs'));
const {{ LOOKS, CLIP_MOTIONS }} = await import(at('data.mjs'));
const index = JSON.parse(fs.readFileSync({lib:?}, 'utf8'));
const out = {{
  templates: TEMPLATES.map((t) => ({{ id: t.id, name: t.name, group: t.group, about: t.about, song: t.song, font: t.font ?? 'hei', k: t.k, photos: t.photos, talk: !!t.talk, fonts: fontsOf(t),
    cover: t.scenes.slice(0, t.cover ?? 0).reduce((a, s) => a + s.n, 0) + (t.coverAt ?? 0.62) * t.scenes[t.cover ?? 0].n, beats: t.scenes.reduce((a, s) => a + s.n, 0) }})),
  songs: SONGS, music: index.music,
  texts: TEXTS.map((x) => ({{ id: x.id, name: x.name, group: x.group, w: x.w, h: x.h, fit: x.fit, low: !!x.low, accent: x.accent ?? '#a8d52b', vars: x.vars ?? [], words: x.words, says: saysOf(x), page: textPage(x) }})),
  stickers: STICKERS.flatMap(([g, , list]) => list.map(([id, name, idle, svg]) => ({{ group: g, id, name, idle, svg }}))),
  looks: LOOKS, motions: CLIP_MOTIONS,
}};
console.log(JSON.stringify(out));
"#,
        shelf = shelf.to_string_lossy(),
        lib = lib.to_string_lossy()
    );
    let out = std::process::Command::new("node").args(["--input-type=module", "-e", &script]).output().expect("要装 node");
    if !out.status.success() {
        panic!("node 读现版数据失败：{}", String::from_utf8_lossy(&out.stderr));
    }
    serde_json::from_slice(&out.stdout).expect("node 输出的不是 JSON")
}

fn root_vars(sheet: &css::Sheet) -> HashMap<String, String> {
    let mut v = HashMap::new();
    for r in &sheet.rules {
        if r.sel.parts.iter().all(|(_, c)| c.root) && r.sel.pseudo.is_none() {
            for d in r.decls.iter().filter(|d| d.name.starts_with("--")) {
                v.insert(d.name.trim_start_matches("--").to_string(), d.value.clone());
            }
        }
    }
    v
}

fn sheet_of(doc: &html::El) -> css::Sheet {
    let mut s = String::new();
    doc.styles(&mut s);
    let mut sheet = css::Sheet::default();
    css::parse(&s, &mut sheet);
    sheet
}

fn page(file: &Path, field: Option<String>, stage: (f32, f32), defaults: &HashMap<String, String>, extra: &[(String, String)]) -> (Node, Vec<(String, String)>) {
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("读不了 {}：{e}", file.display()));
    page_src(&src, &file.display().to_string(), field, stage, defaults, extra)
}

fn page_src(src: &str, what: &str, field: Option<String>, _stage: (f32, f32), defaults: &HashMap<String, String>, extra: &[(String, String)]) -> (Node, Vec<(String, String)>) {
    let doc = html::parse(src);
    let sheet = sheet_of(&doc);
    let mut vars = root_vars(&sheet);
    for (k, v) in extra {
        vars.insert(k.clone(), v.clone());
    }
    let root = doc.find_class("s").or_else(|| doc.find_class("stage")).unwrap_or_else(|| panic!("{what} 里没有 .s"));
    let mut c = Conv { sheet: &sheet, defaults: defaults.clone(), field, found: vec![], kit: false };
    let mut chain = vec![(root, 0usize)];
    let n = c.element(&mut chain, &Inh::root(vars), None).expect("根节点转不出来");
    (n, c.found)
}

fn set_texts(n: &mut Node, texts: &HashMap<String, String>) {
    if let Kind::Text { text, field: Some(f) } = &mut n.kind {
        if let Some(v) = texts.get(f) {
            *text = v.clone();
        }
    }
    for c in &mut n.children {
        set_texts(c, texts);
    }
}

fn max_len(s: &str) -> usize {
    let n = s.chars().count();
    ((n as f32 * 1.8).ceil() as usize + 2).clamp(6, 40)
}

fn r3(v: f64) -> f64 {
    let q = (v * 8.0).round() / 8.0;
    if (v - q).abs() < 0.01 {
        q
    } else {
        (v * 1000.0).round() / 1000.0
    }
}

fn template(t: &Value, d: &Value) -> Template {
    let id = t["id"].as_str().unwrap();
    let dir = src_root().join(format!("assets/library/templates/yx-{id}"));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("saved.json")).unwrap()).unwrap();
    let song = &d["songs"][t["song"].as_str().unwrap()];
    let beat = song["beat"].as_f64().unwrap();
    let file = format!("community-music-{}.m4a", song["file"].as_str().unwrap());
    let music_meta = d["music"].as_array().unwrap().iter().find(|m| m["file"] == file.as_str()).cloned().unwrap_or(Value::Null);
    let k = &t["k"];
    let a = k["a"].as_str().unwrap().to_string();
    let theme: BTreeMap<String, String> = BTreeMap::from([
        ("a".into(), a.clone()),
        ("b".into(), k["b"].as_str().map(String::from).unwrap_or(a.clone())),
        ("ink".into(), k["ink"].as_str().unwrap_or("#ffffff").into()),
        ("bg".into(), k["bg"].as_str().unwrap_or("#000000").into()),
        ("font".into(), t["font"].as_str().unwrap().into()),
    ]);
    let defaults: HashMap<String, String> = theme.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let stage = (1080.0, 1920.0);
    let mut kf = String::new();
    for (name, body) in saved["keyframes"].as_object().unwrap() {
        kf += &format!("@keyframes {name} {{ {} }}\n", body.as_str().unwrap());
    }
    let mut kf_sheet = css::Sheet::default();
    css::parse(&kf, &mut kf_sheet);

    let clips_v = saved["clips"].as_array().unwrap();
    let mut slot_order: Vec<usize> = (0..clips_v.len()).filter(|&i| clips_v[i]["clip"]["src"] == "slot.html").collect();
    slot_order.sort_by(|&x, &y| {
        let (a, b) = (&clips_v[x], &clips_v[y]);
        a["at"].as_f64().unwrap().total_cmp(&b["at"].as_f64().unwrap()).then(a["track"].as_u64().cmp(&b["track"].as_u64()))
    });
    let mut fields = Vec::new();
    let mut slots = vec![];
    let mut clips = Vec::new();
    let mut page_no = 0;
    for (ci, c) in clips_v.iter().enumerate() {
        let cl = &c["clip"];
        let src = cl["src"].as_str().unwrap();
        let start = c["at"].as_f64().unwrap() / beat;
        let secs = cl["time"][1].as_f64().unwrap() - cl["time"][0].as_f64().unwrap();
        let beats = secs / beat;
        let track = c["track"].as_u64().unwrap() as u32;
        let (name, body) = if src == "slot.html" {
            let si = slot_order.iter().position(|&x| x == ci).unwrap();
            let style = cl["style"].as_str().unwrap_or("");
            let fake = html::El { tag: "img".into(), attrs: vec![("style".into(), style.into())], kids: vec![] };
            let mut c2 = Conv { sheet: &kf_sheet, defaults: defaults.clone(), field: None, found: vec![], kit: false };
            let mut chain = vec![(&fake, 0usize)];
            let mut n = c2.element(&mut chain, &Inh::root(HashMap::new()), None).unwrap();
            n.kind = Kind::Media { slot: si, fit: Fit::Cover };
            n.layout.abs = true;
            n.layout.hug = false;
            let bx = &cl["box"];
            let f = |k: &str, d: f64| bx[k].as_f64().unwrap_or(d) as f32;
            n.layout.left = Some(Len::px(f("x", 0.0)));
            n.layout.top = Some(Len::px(f("y", 0.0)));
            n.layout.width = Some(Len::px(f("w", 1080.0)));
            n.layout.height = Some(Len::px(f("h", 1920.0)));
            n.look.rotate = f("r", 0.0);
            let label = cl["attrs"]["data-name"].as_str().unwrap_or("画面").to_string();
            slots.push((si, Slot { label: label.clone(), start: r3(start), beats: r3(beats), fit: Fit::Cover, speed: 1.0 }));
            let root = Node { layout: Layout { width: Some(Len::px(1080.0)), height: Some(Len::px(1920.0)), ..Default::default() }, children: vec![n], ..Default::default() };
            (label, Body::Layer { root: Box::new(root) })
        } else if let Some(kind) = src.strip_prefix("cut-").and_then(|x| x.strip_suffix(".html")) {
            ("转场".into(), Body::Transition { id: kind.into() })
        } else if let Some(kind) = src.strip_prefix("fx-").and_then(|x| x.strip_suffix(".html")) {
            ("氛围".into(), Body::Effect { id: kind.into() })
        } else {
            let props: Vec<Value> = cl["attrs"]["data-props"].as_str().and_then(|p| serde_json::from_str(p).ok()).unwrap_or_default();
            let names: Vec<String> = props.iter().filter(|p| p["type"] == "text").map(|p| p["name"].as_str().unwrap().to_string()).collect();
            let prefix = (!names.is_empty()).then(|| {
                page_no += 1;
                format!("p{page_no}")
            });
            let (mut root, found) = page(&dir.join("files").join(src), prefix.clone(), stage, &defaults, &[("beat".into(), format!("{beat}s"))]);
            let mut texts = HashMap::new();
            if let Some(p) = &prefix {
                for o in cl["overrides"].as_array().unwrap() {
                    if let (Some(at), Some(tx)) = (o["at"].as_str(), o["text"].as_str()) {
                        if let Some(n) = at.strip_prefix(".t") {
                            texts.insert(format!("{p}.{n}"), tx.to_string());
                        }
                    }
                }
                set_texts(&mut root, &texts);
                for (i, label) in names.iter().enumerate() {
                    let fid = format!("{p}.{}", i + 1);
                    let def = texts.get(&fid).cloned().or_else(|| found.iter().find(|(f, _)| f == &fid).map(|x| x.1.clone())).unwrap_or_default();
                    if !found.iter().any(|(f, _)| f == &fid) {
                        eprintln!("  {id}：{src} 里找不到 {fid}");
                    }
                    fields.push(Field { id: fid, max_len: max_len(&def), default: def, label: label.clone() });
                }
            }
            let name = match src {
                "bg.html" => "背景".to_string(),
                "top.html" => "边框".to_string(),
                _ => format!("文字·{}", names.first().cloned().unwrap_or_default()),
            };
            (name, Body::Layer { root: Box::new(root) })
        };
        clips.push(Clip { track, start: r3(start), beats: r3(beats), name, body });
    }
    slots.sort_by_key(|s| s.0);
    let slots: Vec<Slot> = slots.into_iter().map(|s| s.1).collect();
    let placeholder = k["slot"].as_array().map(|v| v.iter().filter_map(|c| Color::hex(c.as_str()?)).collect()).unwrap_or_default();
    Template {
        id: id.into(),
        name: t["name"].as_str().unwrap().into(),
        group: t["group"].as_str().unwrap().into(),
        about: t["about"].as_str().unwrap_or("").into(),
        stage: Size { w: 1080.0, h: 1920.0 },
        music: Music {
            id: music_meta["id"].as_str().map(String::from).unwrap_or_else(|| format!("music/{}", song["file"].as_str().unwrap())),
            file,
            license: music_meta["license"].as_str().unwrap_or("CC0-1.0").into(),
            beat,
            from: song["from"].as_f64().unwrap(),
        },
        beats: t["beats"].as_f64().unwrap(),
        cover: r3(t["cover"].as_f64().unwrap()),
        talk: t["talk"].as_bool().unwrap_or(false),
        themes: vec![Theme { name: "默认".into(), vars: theme }],
        placeholder,
        fields,
        slots,
        clips,
        fonts: t["fonts"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect(),
        samples: t["photos"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect(),
    }
}

fn text_template(x: &Value) -> TextTemplate {
    let id = x["id"].as_str().unwrap();
    let (w, h) = (x["w"].as_f64().unwrap() as f32, x["h"].as_f64().unwrap() as f32);
    let mut vars: BTreeMap<String, String> = BTreeMap::from([("accent".into(), x["accent"].as_str().unwrap().into()), ("ink".into(), "#ffffff".into()), ("font".into(), "hei".into())]);
    let mut labels = BTreeMap::from([("accent".to_string(), "主色".to_string()), ("font".to_string(), "字体".to_string())]);
    for v in x["vars"].as_array().unwrap() {
        let k = v[1].as_str().unwrap().trim_start_matches("--").to_string();
        vars.insert(k.clone(), v[2].as_str().unwrap().into());
        labels.insert(k, v[0].as_str().unwrap().into());
    }
    let defaults: HashMap<String, String> = vars.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let (mut root, found) = page_src(x["page"].as_str().unwrap(), id, Some("t".into()), (w, h), &defaults, &[("__stage".into(), format!("{w}x{h}"))]);
    let says: HashMap<String, String> = x["says"].as_array().unwrap().iter().map(|s| (format!("t.{}", &s["at"].as_str().unwrap()[2..]), s["text"].as_str().unwrap().to_string())).collect();
    set_texts(&mut root, &says);
    let fields = x["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|wd| {
            let fid = format!("t.{}", &wd["at"].as_str().unwrap()[2..]);
            if !found.iter().any(|(f, _)| f == &fid) {
                eprintln!("  文字模板 {id} 里找不到 {fid}");
            }
            let def = says.get(&fid).cloned().unwrap_or_default();
            Field { id: fid, label: wd["name"].as_str().unwrap().into(), max_len: max_len(&def), default: def }
        })
        .collect();
    root.layout.abs = false;
    TextTemplate { id: id.into(), name: x["name"].as_str().unwrap().into(), group: x["group"].as_str().unwrap().into(), size: Size { w, h }, fit: x["fit"].as_f64().unwrap() as f32, low: x["low"].as_bool().unwrap(), fields, vars, var_labels: labels, root }
}

fn word_art(l: &Value) -> WordArt {
    let a = l.as_array().unwrap();
    let v = a[3].as_object().unwrap();
    let g = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
    let cur = Color::WHITE;
    let none = |_: &str| None;
    let color = g("--color").and_then(|c| val::color(&c, &cur, &none)).unwrap_or(Color::WHITE);
    let mut style = TextStyle {
        font: conv::font_key(&g("--font").unwrap_or_default()),
        size: Len::em(1.0),
        weight: g("--weight").and_then(|w| w.parse().ok()).unwrap_or(800),
        color: color.clone(),
        line_height: 1.15,
        spacing: g("--spacing").and_then(|s| val::len(&s, 0.0)).unwrap_or(Len::em(0.02)),
        stroke_under: true,
        ..Default::default()
    };
    style.gradient = g("--fill").and_then(|f| val::paint(&f, 0.0, &cur, &none));
    if let (Some(w), Some(c)) = (g("--stroke").and_then(|w| val::len(&w, 0.0)), g("--stroke-color").and_then(|c| val::color(&c, &cur, &none))) {
        style.stroke = Some((w, c));
    }
    style.shadows = g("--shadow").map(|s| val::shadows(&s, 0.0, &color, &none)).unwrap_or_default();
    let plate = g("--box").map(|b| Plate {
        fill: val::background(&b, 0.0, &cur, &none),
        padding: val::four(&val::words(&g("--box-pad").unwrap_or_default()).iter().filter_map(|w| val::len(w, 0.0)).collect::<Vec<_>>()),
        radius: g("--box-radius").and_then(|r| val::len(&r, 0.0)).unwrap_or_default(),
    });
    WordArt {
        id: a[0].as_str().unwrap().into(),
        name: a[1].as_str().unwrap().into(),
        about: a[2].as_str().unwrap().into(),
        style,
        plate,
        filters: g("--glow").map(|f| val::filters(&f, 0.0, &color, &none)).unwrap_or_default(),
    }
}

fn keyframes_anim(name: &str, body: &str, secs: f64, ease_s: &str, slot: &str) -> Anim {
    let mut sheet = css::Sheet::default();
    css::parse(&format!("@keyframes k {{ {body} }}"), &mut sheet);
    let c = Conv { sheet: &sheet, defaults: HashMap::new(), field: None, found: vec![], kit: false };
    let m: HashMap<String, String> = HashMap::from([("animation".to_string(), format!("k {secs}s {ease_s} {}", match slot {
        "in" => "backwards",
        "out" => "forwards",
        _ => "infinite",
    }))]);
    let mut a = c.anims(&m, &HashMap::new(), 16.0, &Color::WHITE, 1.0).pop().expect("动画转不出来");
    a.name = name.into();
    a
}

fn sticker(s: &Value) -> Sticker {
    let svg_body = s["svg"].as_str().unwrap();
    let draw = svg_body.contains("class=\"draw\"");
    let idle = s["idle"].as_str().map(String::from);
    let enter = if draw {
        keyframes_anim("draw", "from { stroke-dashoffset: 100.5 } to { stroke-dashoffset: 0 }", 0.6, "cubic-bezier(.5,0,.3,1)", "in")
    } else {
        keyframes_anim("pop", "0% { opacity: 0; scale: .4 } 65% { opacity: 1; scale: 1.1 } 100% { scale: 1 }", 0.45, "cubic-bezier(.2,.8,.2,1)", "in")
    };
    let idle_anim = idle.as_deref().map(|i| {
        let (secs, ease, body) = match i {
            "bounce" => (1.0, "ease-in-out", "0%, 100% { translate: 0 0 } 50% { translate: 0 -6% }"),
            "wiggle" => (1.2, "ease-in-out", "0%, 100% { rotate: -5deg } 50% { rotate: 5deg }"),
            "pulse" => (1.1, "ease-in-out", "0%, 100% { scale: 1 } 50% { scale: 1.07 }"),
            "float" => (2.0, "ease-in-out", "0%, 100% { translate: 0 -3% } 50% { translate: 0 4% }"),
            _ => (6.0, "linear", "to { rotate: 360deg }"),
        };
        let mut a = keyframes_anim(i, body, secs, ease, "loop");
        a.delay = At::secs(0.45);
        a
    });
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\" overflow=\"visible\">{svg_body}</svg>");
    Sticker { id: s["id"].as_str().unwrap().into(), name: s["name"].as_str().unwrap().into(), group: s["group"].as_str().unwrap().into(), idle, draw, svg, enter, idle_anim }
}

fn motion(m: &Value) -> ClipMotion {
    let slot = m["slot"].as_str().unwrap();
    let anim = keyframes_anim(m["id"].as_str().unwrap(), m["body"].as_str().unwrap(), m["secs"].as_f64().unwrap(), m["ease"].as_str().unwrap(), slot);
    ClipMotion { id: m["id"].as_str().unwrap().into(), name: m["name"].as_str().unwrap().into(), slot: slot.into(), anim }
}

fn write<T: serde::Serialize>(path: &Path, v: &T) {
    let s = serde_json::to_string_pretty(v).unwrap();
    std::fs::write(path, s + "\n").unwrap_or_else(|e| panic!("写不了 {}：{e}", path.display()));
}

fn main() {
    let d = dump();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    std::fs::create_dir_all(out.join("templates")).unwrap();
    let only: Vec<String> = std::env::args().skip(1).collect();
    for t in d["templates"].as_array().unwrap() {
        let id = t["id"].as_str().unwrap();
        if !only.is_empty() && !only.iter().any(|o| o == id) {
            continue;
        }
        let tpl = template(t, &d);
        write(&out.join(format!("templates/{id}.json")), &tpl);
        println!("模板 {id} {}：{} 段，{} 个空位，{} 句字", tpl.name, tpl.clips.len(), tpl.slots.len(), tpl.fields.len());
    }
    if only.is_empty() {
        let texts: Vec<TextTemplate> = d["texts"].as_array().unwrap().iter().map(text_template).collect();
        write(&out.join("texts.json"), &texts);
        let looks: Vec<WordArt> = d["looks"].as_array().unwrap().iter().map(word_art).collect();
        write(&out.join("looks.json"), &looks);
        let stickers: Vec<Sticker> = d["stickers"].as_array().unwrap().iter().map(sticker).collect();
        write(&out.join("stickers.json"), &stickers);
        let motions: Vec<ClipMotion> = d["motions"].as_array().unwrap().iter().map(motion).collect();
        write(&out.join("motions.json"), &motions);
        println!("文字模板 {}，花字 {}，贴纸 {}，片段动画 {}", texts.len(), looks.len(), stickers.len(), motions.len());
    }
}
