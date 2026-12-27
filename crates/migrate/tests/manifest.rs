
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use yunxin_migrate::convert::{convert, MediaInfo, Options};
use yunxin_migrate::film::parse_film;

const KNOWN: &[&str] = &[
];

const CATALOG: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../render-fx/catalog.json"));

mod common;
use common::fixture;

fn import(name: &str) -> Value {
    let dir = fixture(name);
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.clone(), out_dir: dir, ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((1920.0, 1080.0)) });
    serde_json::to_value(convert(&film, &opts, &mut probe).project).unwrap()
}

fn matches(pattern: &str, path: &str) -> bool {
    let (a, b): (Vec<&str>, Vec<&str>) = (pattern.split('/').collect(), path.split('/').collect());
    a.len() == b.len() && a.iter().zip(&b).all(|(p, x)| *p == "*" || p == x)
}

fn leaves(v: &Value, at: String, whole: &dyn Fn(&str) -> bool, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Array(_) if whole(&at) => out.push((at, v.clone())),
        Value::Object(o) if !o.is_empty() => o.iter().for_each(|(k, x)| leaves(x, format!("{at}/{k}"), whole, out)),
        Value::Array(a) if !a.is_empty() => a.iter().enumerate().for_each(|(i, x)| leaves(x, format!("{at}/{i}"), whole, out)),
        _ => out.push((at, v.clone())),
    }
}

fn item_problems(desc: &Value, x: &Value) -> Vec<String> {
    let num = |x: &Value| x.as_f64().filter(|n| n.is_finite());
    match desc["type"].as_str().unwrap_or_default() {
        "pair" => match x.as_array().filter(|a| a.len() == 2) {
            Some(a) => item_problems(&desc["0"], &a[0]).into_iter().chain(item_problems(&desc["1"], &a[1])).collect(),
            None => vec![format!("{x} 不是两项的 [名字, 数]")],
        },
        "enum" if desc["values"].as_array().is_some_and(|v| v.contains(x)) => vec![],
        "enum" => vec![format!("{x}：core 不认这一种")],
        "number" => match num(x) {
            None => vec![format!("{x} 不是数")],
            Some(n) if desc["min"].as_f64().is_some_and(|l| n < l) || desc["max"].as_f64().is_some_and(|h| n > h) => vec![format!("{n} 超出 {}–{}", desc["min"], desc["max"])],
            Some(_) => vec![],
        },
        "string" if x.is_string() => vec![],
        "string" => vec![format!("{x} 不是字")],
        t => vec![format!("字段表 items 的写法 {t:?} 这个测试认不得")],
    }
}

fn problems(p: &Value) -> BTreeSet<String> {
    let m = yunxin_core::fields::manifest();
    let cat: Value = serde_json::from_str(CATALOG).unwrap();
    let ids = |sec: &str| cat[sec].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect::<BTreeSet<_>>();
    let (filters, anims, transitions) = (ids("filters").union(&ids("looks")).cloned().collect::<BTreeSet<_>>(), ids("animations"), ids("transitions"));
    let not_drawn: Vec<(String, String)> = m["not_drawn"].as_array().unwrap().iter().map(|x| (x["scope"].as_str().unwrap().into(), x["path"].as_str().unwrap().into())).collect();
    let mut out = BTreeSet::new();
    let check = |out: &mut BTreeSet<String>, scope: &str, kind: &str, obj: &Value, plain: &Value, skip: &[&str]| {
        let entries = m[scope].as_array().unwrap();
        let mut ls = Vec::new();
        let whole = |path: &str| entries.iter().any(|e| e["type"] == "array" && e.get("items").is_some() && matches(e["path"].as_str().unwrap(), path));
        leaves(obj, String::new(), &whole, &mut ls);
        for (path, v) in ls {
            if skip.iter().any(|s| path == *s || path.starts_with(&format!("{s}/"))) || v.is_null() || plain.pointer(&path) == Some(&v) {
                continue;
            }
            if let Some(rest) = path.strip_prefix("/visual/effects/") {
                let i: usize = rest.split('/').next().unwrap().parse().unwrap();
                let name = obj["visual"]["effects"][i]["name"].as_str().unwrap_or_default();
                match m["effects"].get(name) {
                    None => {
                        out.insert(format!("片段效果 {name}：core 的效果表里没有，画面不画"));
                    }
                    Some(e) => {
                        if m["effects_not_drawn"].as_array().unwrap().iter().any(|x| x == name) {
                            out.insert(format!("片段效果 {name}：画面不画（effects_not_drawn）"));
                        }
                        if let Some(k) = rest.split("/params/").nth(1) {
                            let p = &e["params"][k];
                            if p.is_null() {
                                out.insert(format!("片段效果 {name} 没有参数 {k}"));
                            } else if v.as_f64().is_some_and(|x| x < p["min"].as_f64().unwrap() || x > p["max"].as_f64().unwrap()) {
                                out.insert(format!("片段效果 {name}.{k} = {v} 超出 {}–{}", p["min"], p["max"]));
                            }
                        }
                    }
                }
                continue;
            }
            if let Some(rest) = path.strip_prefix("/keyframes/") {
                let prop = rest.split('/').next().unwrap();
                match entries.iter().find(|e| e["keyframe"] == prop) {
                    None => {
                        out.insert(format!("关键帧 {prop}：core 没有这个属性"));
                    }
                    Some(e) if not_drawn.iter().any(|(s, p)| s == scope && e["path"] == p.as_str()) => {
                        out.insert(format!("关键帧 {prop}：画面不画（NOT_DRAWN）"));
                    }
                    _ => {}
                }
                continue;
            }
            let on = |e: &&Value| match &e["on"] {
                Value::String(k) => k == kind,
                Value::Array(a) => a.iter().any(|x| x == kind),
                _ => true,
            };
            let Some(e) = entries.iter().filter(on).find(|e| matches(e["path"].as_str().unwrap(), &path) || e.get("shape").is_some() && path.starts_with(e["path"].as_str().unwrap())) else {
                out.insert(format!("{scope}（{kind}）{path}：core 的字段表里没有"));
                continue;
            };
            let ep = e["path"].as_str().unwrap();
            if let (Some(items), Value::Array(list)) = (e.get("items"), &v) {
                for (i, x) in list.iter().enumerate() {
                    for msg in item_problems(items, x) {
                        out.insert(format!("{ep}/{i}：{msg}"));
                    }
                }
            }
            if let Some(x) = v.as_f64() {
                let lo = e["min"].as_f64().or(e["min_exclusive"].as_f64());
                let hi = e["max"].as_f64().or(e["max_exclusive"].as_f64());
                if lo.is_some_and(|l| x < l) || hi.is_some_and(|h| x > h) {
                    out.insert(format!("{ep} = {x} 超出 {lo:?}–{hi:?}"));
                }
            }
            if let (Some(vals), Some(s)) = (e["values"].as_array(), v.as_str()) {
                if !vals.iter().any(|x| x == s) {
                    out.insert(format!("{ep} = {s}：core 不认这一种"));
                }
            }
            let named = |set: &BTreeSet<String>, what: &str, out: &mut BTreeSet<String>| {
                if let Some(s) = v.as_str().filter(|s| !set.contains(*s)) {
                    out.insert(format!("{what} {s}：画面引擎的素材表里没有，画面不画"));
                }
            };
            if ep == "/visual/filter/name" {
                named(&filters, "滤镜", out);
            }
            if ep.starts_with("/visual/anim/") && ep.ends_with("/name") {
                named(&anims, "动画", out);
            }
            if not_drawn.iter().any(|(s, p)| s == scope && p == ep) && e.get("default") != Some(&v) {
                out.insert(format!("{ep} = {v}：画面不画（NOT_DRAWN）"));
            }
        }
    };
    let clip_skip = ["/id", "/start", "/src_in", "/src_out", "/speed", "/link", "/reverse", "/source/type", "/source/path", "/source/duration", "/source/stream", "/source/at", "/source/tracks", "/source/template", "/source/params", "/source/words", "/transition", "/face_mask", "/steady", "/matte", "/face_points", "/len"];
    for t in p["tracks"].as_array().unwrap() {
        let tk: yunxin_core::TrackKind = serde_json::from_value(t["kind"].clone()).unwrap();
        let plain = serde_json::to_value(yunxin_core::Track::new("t".into(), tk)).unwrap();
        check(&mut out, "track", t["kind"].as_str().unwrap(), t, &plain, &["/id", "/kind", "/clips"]);
        for c in t["clips"].as_array().unwrap() {
            let kind = c["source"]["type"].as_str().unwrap();
            let source: yunxin_core::Source = serde_json::from_value(c["source"].clone()).unwrap();
            let plain = serde_json::to_value(yunxin_core::Clip::new("c".into(), source, 0, 0, 1)).unwrap();
            check(&mut out, "clip", kind, c, &plain, &clip_skip);
            if let (Some(id), "template") = (c["source"]["template"].as_str(), kind) {
                if let Err(e) = yunxin_templates::source::resolve(id, &c["source"]["params"]) {
                    println!("  （{id}：{e}）");
                    let id = id.split_once(':').map_or(id.to_string(), |(a, _)| format!("{a}:…"));
                    out.insert(format!("模板片段 {id}：模板模块套不出来，画面不画"));
                }
            }
            if let Some(k) = c["transition"]["kind"].as_str().filter(|k| !transitions.contains(*k)) {
                out.insert(format!("转场 {k}：画面引擎的素材表里没有，画面不画"));
            }
        }
    }
    let plain = serde_json::to_value(yunxin_core::Project::new(1080, 1920, yunxin_core::Fps::new(30, 1))).unwrap();
    check(&mut out, "project", "", p, &plain, &["/version", "/next_id", "/tracks", "/markers"]);
    out
}

fn old_filters() -> Value {
    use yunxin_migrate::{css::parse_decls, report::Report, style};
    let decls = parse_decls("filter: brightness(1.1) contrast(90%) saturate(120%) blur(4px) hue-rotate(30deg) grayscale(0.5) invert(0.3) sepia(0.4) drop-shadow(0 0 6px #ffffff)");
    let mut rep = Report::default();
    let placed = style::placement(&decls, (1080.0, 1920.0), Some((1920.0, 1080.0)), false, "滤镜", &mut rep);
    let (visual, _) = style::look(&decls, &placed, (1080.0, 1920.0), "滤镜", &mut rep);
    let mut c = yunxin_core::Clip::new("c1".into(), yunxin_core::Source::Image { path: "a.png".into() }, 0, 0, 1_000_000);
    c.visual = visual;
    let mut t = yunxin_core::Track::new("t1".into(), yunxin_core::TrackKind::Video);
    t.clips.push(c);
    let mut p = yunxin_core::Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
    p.tracks.push(t);
    serde_json::to_value(p).unwrap()
}

#[test]
fn 数组字段按字段表的描述查() {
    let mut c = yunxin_core::Clip::new("c1".into(), yunxin_core::Source::Image { path: "a.png".into() }, 0, 0, 1_000_000);
    c.visual.legacy_filter = vec![("contrast".into(), 1.5), ("blur".into(), 2.0)];
    c.visual.curves.master = vec![[0.0, 0.1], [1.0, 0.9]];
    c.visual.curves.red = vec![[0.0, 0.0], [1.0, 1.5]];
    let mut t = yunxin_core::Track::new("t1".into(), yunxin_core::TrackKind::Video);
    t.clips.push(c);
    let mut p = yunxin_core::Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
    p.tracks.push(t);
    let mut v = serde_json::to_value(p).unwrap();
    let last = v["tracks"].as_array().unwrap().len() - 1;
    v["tracks"][last]["clips"][0]["visual"]["bogus"] = serde_json::json!(1);
    let got: Vec<String> = problems(&v).into_iter().collect();
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(got.iter().any(|x| x.starts_with("/visual/legacy_filter/1：") && x.contains("blur")), "{got:?}");
    assert!(got.iter().any(|x| x.starts_with("/visual/curves/red/*/*") && x.contains("1.5")), "{got:?}");
    assert!(got.iter().any(|x| x.contains("/visual/bogus：core 的字段表里没有")), "{got:?}");
}

#[test]
fn 迁移写的都合字段表_都画得出() {
    let mut all = BTreeSet::new();
    for name in ["real", "all", "滤镜", "make/talk", "make/product", "make/car", "make/promo", "make/promo-voice"] {
        let p = if name == "滤镜" { old_filters() } else { import(name) };
        for x in problems(&p) {
            println!("{name}：{x}");
            all.insert(x);
        }
    }
    let known: BTreeSet<String> = KNOWN.iter().map(|s| s.to_string()).collect();
    for k in known.intersection(&all) {
        println!("已知没过 迁移：{k}");
    }
    let new: Vec<&String> = all.difference(&known).collect();
    let fixed: Vec<&String> = known.difference(&all).collect();
    assert!(new.is_empty(), "迁移写出来的草稿新出了 {} 处 core 不认或画不出来的：\n{}", new.len(), new.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
    assert!(fixed.is_empty(), "这几处修好了，从 tests/manifest.rs 的 KNOWN 里拿掉：{fixed:?}");
}
