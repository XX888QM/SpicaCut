
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, Color, Id, Op, Reporter, Source, Us, SECOND};
use yunxin_engine::{inputs, Config, Session};


struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn int(&mut self, a: i64, b: i64) -> i64 {
        a + (self.next() % ((b - a) as u64 + 1)) as i64
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn real(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const SEED: u64 = 0x5EED_2026_1218;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-ef-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn session(name: &str) -> (Session, PathBuf) {
    let d = temp(name);
    let cfg = Config { speech_dir: None, library_dir: None, face_model: None, separation_dir: None, matting_model: None, ..Config::from_env() };
    let mut s = Session::create(&d, name, cfg).unwrap();
    s.autosave = false;
    (s, d)
}

fn snapshot(s: &Session) -> String {
    serde_json::to_string(s.project()).unwrap()
}

#[allow(dead_code)]
fn run(s: &mut Session, name: &str, input: Value) -> yunxin_engine::Reply {
    s.run(name, &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{name} {input}：{}", e.message))
}

fn main_track(s: &Session) -> Id {
    s.project().tracks.iter().find(|t| t.main).unwrap().id.clone()
}

fn solid(rgb: [u8; 3], start: Us, len: Us) -> Clip {
    Clip::new(Id::default(), Source::Solid { color: Color([rgb[0], rgb[1], rgb[2], 255]) }, start, 0, len)
}

fn feature_names() -> Vec<String> {
    yunxin_engine::tools::actions().as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap().to_string()).collect()
}


fn types_of(s: &Value) -> Vec<String> {
    match &s["type"] {
        Value::String(t) => vec![t.clone()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
        _ => vec![],
    }
}

fn any_text(r: &mut Rng) -> String {
    let pool = ["", "a", "桂花糕", "星河租车 138 0000 0000", "../../etc/passwd", "带\n换行", "😀 表情", "\u{0}零字符", "C:\\路径\\文件.mp4", "assets/配乐.mp3", "'\";<>&"];
    match r.below(4) {
        0 => "很长的字".repeat(r.int(1, 300) as usize),
        _ => r.pick(&pool).to_string(),
    }
}

fn gen(s: &Value, r: &mut Rng, depth: usize) -> Value {
    if let Some(e) = s["enum"].as_array() {
        return r.pick(e).clone();
    }
    let types = types_of(s);
    let t = if types.is_empty() { "any".to_string() } else { r.pick(&types).clone() };
    let lo = s["minimum"].as_f64();
    let hi = s["maximum"].as_f64();
    match t.as_str() {
        "object" => {
            let mut o = Map::new();
            match s["properties"].as_object() {
                Some(props) => {
                    let required: Vec<&str> = s["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    for (k, p) in props {
                        if required.contains(&k.as_str()) {
                            o.insert(k.clone(), gen(p, r, depth + 1));
                        } else if depth < 4 && r.chance(0.5) {
                            o.insert(k.clone(), if r.chance(0.1) { Value::Null } else { gen(p, r, depth + 1) });
                        }
                    }
                }
                None => {
                    for i in 0..r.below(3) {
                        o.insert(format!("k{i}"), json!(any_text(r)));
                    }
                }
            }
            Value::Object(o)
        }
        "array" => {
            let min = s["minItems"].as_u64().unwrap_or(0) as usize;
            let max = s["maxItems"].as_u64().map_or(min + 3, |m| m as usize).min(min + 6);
            let n = min + r.below(max - min + 1);
            let items = s.get("items").cloned().unwrap_or(json!({ "type": "string" }));
            Value::Array((0..n).map(|i| if depth < 5 { gen(s["prefixItems"].get(i).unwrap_or(&items), r, depth + 1) } else { json!("x") }).collect())
        }
        "string" => json!(any_text(r)),
        "boolean" => json!(r.chance(0.5)),
        "integer" => {
            let (a, b) = (lo.unwrap_or(-1e6).ceil() as i64, hi.unwrap_or(1e6).floor() as i64);
            json!(match r.below(4) {
                0 => a,
                1 => b,
                _ => r.int(a, b),
            })
        }
        "number" => {
            let (a, b) = (lo.unwrap_or(-1e7), hi.unwrap_or(1e7));
            match r.below(5) {
                0 => json!(a),
                1 => json!(b),
                2 => json!(r.int(a.ceil() as i64, b.floor() as i64)),
                _ => json!(r.real(a, b)),
            }
        }
        _ => json!(any_text(r)),
    }
}

#[derive(Clone, Debug)]
enum Step {
    Key(String),
    At(usize),
}

fn nodes(s: &Value, v: &Value, at: &mut Vec<Step>, out: &mut Vec<(Vec<Step>, Value)>) {
    out.push((at.clone(), s.clone()));
    if let (Some(o), Some(props)) = (v.as_object(), s["properties"].as_object()) {
        for (k, x) in o {
            if let Some(p) = props.get(k) {
                if !x.is_null() {
                    at.push(Step::Key(k.clone()));
                    nodes(p, x, at, out);
                    at.pop();
                }
            }
        }
    }
    if let (Some(a), Some(items)) = (v.as_array(), s.get("items")) {
        for (i, x) in a.iter().enumerate() {
            at.push(Step::At(i));
            nodes(s["prefixItems"].get(i).unwrap_or(items), x, at, out);
            at.pop();
        }
    }
}

fn get_mut<'a>(v: &'a mut Value, path: &[Step]) -> &'a mut Value {
    path.iter().fold(v, |v, s| match s {
        Step::Key(k) => &mut v[k.as_str()],
        Step::At(i) => &mut v[*i],
    })
}

fn last_name(path: &[Step]) -> String {
    match path.last() {
        Some(Step::Key(k)) => k.clone(),
        Some(Step::At(i)) => format!("[{i}]"),
        None => "输入".into(),
    }
}

fn fits(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "number" => v.as_f64().is_some(),
        "integer" => v.as_i64().is_some() || v.as_u64().is_some(),
        _ => true,
    }
}

fn break_one(s: &Value, v: &Value, r: &mut Rng) -> Option<(Value, String)> {
    let mut all = Vec::new();
    nodes(s, v, &mut Vec::new(), &mut all);
    let (path, ns) = all[r.below(all.len())].clone();
    let mut out = v.clone();
    let here = get_mut(&mut out, &path);
    let name = last_name(&path);
    match r.below(6) {
        0 if here.is_object() && ns["additionalProperties"] == false => {
            here["zz未知参数"] = json!(1);
            Some((out, "没有 zz未知参数 这个参数".into()))
        }
        1 if here.is_object() => {
            let req: Vec<String> = ns["required"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
            let k = req.get(r.below(req.len().max(1)))?.clone();
            here.as_object_mut()?.remove(&k);
            Some((out, format!("要有 {k}")))
        }
        2 => {
            let types = types_of(&ns);
            if types.is_empty() {
                return None;
            }
            let wrong = [json!("错的字"), json!(true), json!({}), json!([]), json!(1.5), json!(7)];
            let w = wrong.iter().filter(|w| !types.iter().any(|t| fits(t, w))).cloned().collect::<Vec<_>>();
            if w.is_empty() || path.is_empty() {
                return None;
            }
            *here = r.pick(&w).clone();
            Some((out, name))
        }
        3 if ns["enum"].is_array() => {
            let e = ns["enum"].as_array()?;
            let bad = if e.iter().all(Value::is_number) { json!(99_999) } else { json!("不在表里的值") };
            if e.contains(&bad) {
                return None;
            }
            *here = bad;
            Some((out, "不认得".into()))
        }
        4 if here.is_number() && (ns["minimum"].is_number() || ns["maximum"].is_number()) && ns["enum"].is_null() => {
            let int = here.is_i64() || here.is_u64();
            let step = if int { 1.0 } else { 1e-3 };
            let x = match (ns["minimum"].as_f64(), ns["maximum"].as_f64()) {
                (Some(lo), _) if r.chance(0.5) || ns["maximum"].is_null() => lo - step,
                (_, Some(hi)) => hi + step,
                (Some(lo), None) => lo - step,
                _ => return None,
            };
            *here = if int { json!(x as i64) } else { json!(x) };
            Some((out, "要在".into()))
        }
        5 if here.is_array() && (ns["minItems"].is_u64() || ns["maxItems"].is_u64()) => {
            let a = here.as_array_mut()?;
            match (ns["minItems"].as_u64(), ns["maxItems"].as_u64()) {
                (Some(lo), _) if lo > 0 && (r.chance(0.5) || ns["maxItems"].is_null()) => a.truncate(lo as usize - 1),
                (_, Some(hi)) => {
                    let item = ns.get("items").map_or(json!("x"), |it| gen(it, r, 9));
                    while a.len() <= hi as usize {
                        a.push(item.clone());
                    }
                }
                _ => return None,
            }
            Some((out, name))
        }
        _ => None,
    }
}


#[test]
fn 输入写法_照写法造的合规输入_全都查得过() {
    let mut r = Rng::new(SEED ^ 1);
    let mut cases = 0;
    for name in feature_names() {
        let schema = inputs::input(&name).unwrap();
        for k in 0..40 {
            let v = gen(&schema, &mut r, 0);
            let bad = inputs::check(&name, &v);
            assert!(bad.is_empty(), "种子 {} 第 {k} 个：{name} 照写法造的 {v} 被挡了：{bad:?}", SEED ^ 1);
            cases += 1;
        }
    }
    eprintln!("合规输入 {cases} 个");
}

#[test]
fn 输入写法_改坏任意一处都查得出_还点名() {
    let mut r = Rng::new(SEED ^ 2);
    let (mut cases, mut tried) = (0, 0);
    for name in feature_names() {
        let schema = inputs::input(&name).unwrap();
        while tried < 100_000 {
            tried += 1;
            let v = gen(&schema, &mut r, 0);
            let Some((bad, say)) = break_one(&schema, &v, &mut r) else { continue };
            let got = inputs::check(&name, &bad).join("；");
            assert!(!got.is_empty(), "种子 {} ：{name} 改坏的 {bad}（原来 {v}）没查出来", SEED ^ 2);
            assert!(got.contains(&say), "{name} 改坏的 {bad} 报的是「{got}」，没点出「{say}」");
            cases += 1;
            if cases % 25 == 0 {
                break;
            }
        }
    }
    assert!(cases >= 25 * feature_names().len() / 2, "改坏的用例太少：{cases}");
    eprintln!("改坏的输入 {cases} 个");
}

#[test]
fn 功能入口_输入不对一步不做_草稿撤销和文件都不变() {
    let (mut s, dir) = session("bad-input");
    let t = main_track(&s);
    s.apply(&[Op::AddClip { track: t, clip: solid([200, 30, 30], 0, 2 * SECOND) }], "红").unwrap();
    s.apply(&[Op::AddMarker { at: 500_000, label: "我的".into(), id: None }], "标记").unwrap();
    let files = |d: &Path| -> Vec<(String, u64)> {
        let mut v: Vec<(String, u64)> = walk_files(d).into_iter().map(|p| (p.strip_prefix(d).unwrap().to_string_lossy().into_owned(), std::fs::metadata(&p).map_or(0, |m| m.len()))).collect();
        v.sort();
        v
    };
    let (before, depth, on_disk) = (snapshot(&s), s.editor.depth(), files(&dir));
    let mut r = Rng::new(SEED ^ 3);
    let mut cases = 0;
    let titles: Map<String, Value> = yunxin_engine::tools::actions().as_array().unwrap().iter().map(|a| (a["id"].as_str().unwrap().to_string(), a["title"].clone())).collect();
    for name in feature_names() {
        let schema = inputs::input(&name).unwrap();
        let mut n = 0;
        for _ in 0..2000 {
            let v = gen(&schema, &mut r, 0);
            let Some((bad, _)) = break_one(&schema, &v, &mut r) else { continue };
            let e = s.run(&name, &bad, &Reporter::silent()).expect_err(&format!("{name} {bad} 应该被挡"));
            assert!(e.message.contains(&format!("「{}」的输入不对", titles[&name].as_str().unwrap())), "{name}：{}", e.message);
            assert_eq!(snapshot(&s), before, "种子 {} ：{name} {bad} 报错了草稿却变了", SEED ^ 3);
            assert_eq!(s.editor.depth(), depth, "{name} {bad} 报错了撤销记录却多了");
            n += 1;
            if n == 12 {
                break;
            }
        }
        cases += n;
    }
    assert_eq!(files(&dir), on_disk, "报错的功能在草稿文件夹里留了东西");
    eprintln!("挡回去的输入 {cases} 个");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn walk_files(d: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk_files(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[test]
fn 输入写法_别名和前缀_查出来一样() {
    let mut r = Rng::new(SEED ^ 4);
    let mut cases = 0;
    let pairs: Vec<(String, String)> = inputs::ALIASES.iter().map(|(a, b)| (a.to_string(), b.to_string())).chain(feature_names().into_iter().map(|n| (n.trim_start_matches("yunxin.").to_string(), n))).collect();
    for (a, b) in pairs {
        let schema = inputs::input(&b).unwrap();
        assert_eq!(inputs::input(&a), Some(schema.clone()), "{a} 和 {b} 的写法不一样");
        for _ in 0..10 {
            let v = gen(&schema, &mut r, 0);
            let v = break_one(&schema, &v, &mut r).map_or(v, |x| x.0);
            assert_eq!(inputs::check(&a, &v), inputs::check(&b, &v), "{a} / {b}：{v}");
            cases += 1;
        }
    }
    eprintln!("别名对拍 {cases} 个");
}

#[test]
fn 入口放行的值_功能本身也认_穷举() {
    let (mut s, dir) = session("bounds");
    let mut cases = 0;
    let passes = |name: &str, v: &Value| inputs::check(name, v).is_empty();
    let mut values: Vec<Value> = (-70..=130).map(|n| json!(n)).collect();
    values.extend([json!(true), json!(false), Value::Null, json!(2.0), json!("2")]);
    for v in values {
        let input = json!({ "clip": "没有这段", "every": v });
        let ok = passes("yunxin.beats", &input);
        let want = v.is_boolean() || v.is_null() || v.as_i64().is_some_and(|n| (1..=64).contains(&n));
        assert_eq!(ok, want, "beats every={v}");
        let e = s.run("yunxin.beats", &input, &Reporter::silent()).unwrap_err().message;
        if ok {
            assert!(e.contains("找不到片段"), "every={v} 入口放行了，功能却说：{e}");
        } else {
            assert!(e.contains("输入不对"), "{e}");
        }
        cases += 1;
    }
    for key in ["every", "per"] {
        for n in -20..=80 {
            for name in ["yunxin.beat-fx", "yunxin.beat-arrange"] {
                let input = json!({ "fx": "zoom", key: n });
                let input = if name.ends_with("arrange") { json!({ key: n }) } else { input };
                let ok = passes(name, &input);
                assert_eq!(ok, [1, 2, 4, 8].contains(&n), "{name} {key}={n}");
                let e = s.run(name, &input, &Reporter::silent()).unwrap_err().message;
                assert!(!ok || !e.contains("每几拍"), "{name} {key}={n} 入口放行了，功能却说：{e}");
                cases += 1;
            }
        }
    }
    let grid: Vec<f64> = (-61..=1).map(f64::from).chain([-60.0001, -59.9999, -0.0001, 0.0001]).collect();
    for &a in &grid {
        for &b in &grid {
            let input = json!({ "speak": a, "between": b });
            let ok = passes("yunxin.duck", &input);
            assert_eq!(ok, (-60.0..=0.0).contains(&a) && (-60.0..=0.0).contains(&b), "duck {a} {b}");
            let e = s.run("yunxin.duck", &input, &Reporter::silent()).unwrap_err().message;
            if ok {
                assert!(!e.contains("−60 到 0"), "duck {a} {b} 入口放行了，功能却说超范围：{e}");
                assert_eq!(e.contains("要比句间小"), a > b, "duck {a} {b}：{e}");
            }
            if !ok {
                assert!(s.duck_with(&[], a, b).unwrap_err().message.contains("−60 到 0"), "duck_with {a} {b}");
            }
            cases += 1;
        }
    }
    for k in -200..=0 {
        let t = k as f64 * 0.25;
        let ok = passes("yunxin.even", &json!({ "target": t }));
        assert_eq!(ok, (-40.0..=-5.0).contains(&t), "even {t}");
        let direct = s.even(&[], t).unwrap_err().message;
        assert_eq!(direct.contains("target 是响度"), !ok, "even {t}：{direct}");
        cases += 1;
    }
    for k in 0..=240 {
        let a = k as f64 * 0.005;
        let input = json!({ "amount": a });
        let ok = passes("yunxin.voice-enhance", &input);
        assert_eq!(ok, (0.01..=1.0).contains(&a), "amount {a}");
        let e = s.run("yunxin.voice-enhance", &input, &Reporter::silent()).map(|x| x.text()).unwrap_or_else(|e| e.message);
        assert_eq!(e.contains("amount 是力度") || e.contains("输入不对"), !ok, "amount {a}：{e}");
        cases += 1;
    }
    for k in -20..=640 {
        let b = k as f64 * 0.5;
        let input = json!({ "clip": "没有这段", "bpm": b });
        let ok = passes("yunxin.beats", &input);
        assert_eq!(ok, (0.0..=300.0).contains(&b), "bpm {b}");
        let e = s.run("yunxin.beats", &input, &Reporter::silent()).unwrap_err().message;
        assert_eq!(e.contains("找不到片段"), ok, "bpm {b}：{e}");
        if !ok {
            assert!(s.beats_with(&Id::from("没有这段"), 4, b).unwrap_err().message.contains("bpm"), "beats_with bpm {b}");
        }
        cases += 1;
    }
    eprintln!("边界穷举 {cases} 个");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}


use yunxin_engine::picture::{auto_color, cast, cells, cover, to_adjust, SPLITS, TOP_THIRD};

fn shown(sw: f64, sh: f64, w: f64, h: f64, (x, y, scale, crop): (f64, f64, f64, yunxin_core::Crop), (fh, fv): (bool, bool), (ax, ay): (f64, f64)) -> ([f64; 4], (f64, f64)) {
    let fit = (w / sw).min(h / sh);
    let (bw, bh) = (sw * fit * scale, sh * fit * scale);
    let (left, top) = (w / 2.0 + x - bw / 2.0, h / 2.0 + y - bh / 2.0);
    let (l, r) = if fh { (crop.right, crop.left) } else { (crop.left, crop.right) };
    let (t, b) = if fv { (crop.bottom, crop.top) } else { (crop.top, crop.bottom) };
    let (dx, dy) = (if fh { 1.0 - ax } else { ax }, if fv { 1.0 - ay } else { ay });
    ([left + l * bw, top + t * bh, left + (1.0 - r) * bw, top + (1.0 - b) * bh], (left + dx * bw, top + dy * bh))
}

#[test]
fn 分屏取景_画面正好盖满格子_脸总在格子里_放得下就在正中() {
    let mut r = Rng::new(SEED ^ 10);
    let stages = [(1080.0, 1920.0), (1920.0, 1080.0), (1080.0, 1080.0), (720.0, 1280.0), (3840.0, 2160.0)];
    let mut fixed = vec![
        (1080.0, 1920.0, "tb", 1080.0, 1920.0, TOP_THIRD, (false, false)),
        (1080.0, 1920.0, "tb", 1080.0, 1920.0, (0.5, 0.2), (false, false)),
        (1080.0, 1920.0, "lr", 1080.0, 1920.0, (0.62, 0.3), (true, false)),
        (1920.0, 1080.0, "tb", 1080.0, 1920.0, (0.5, 0.25), (false, false)),
    ];
    let mut cases = 0;
    for k in 0..30_000 {
        let (w, h, kind, sw, sh, anchor, flip) = match fixed.pop() {
            Some(x) => x,
            None => {
                let (w, h) = if r.chance(0.5) { *r.pick(&stages) } else { (r.int(100, 4000) as f64, r.int(100, 4000) as f64) };
                let sw = r.int(16, 8000) as f64;
                let sh = (sw * r.real(0.125, 8.0)).round().max(16.0);
                let a = if r.chance(0.1) { (r.real(-0.3, 1.3), r.real(-0.3, 1.3)) } else { (r.unit(), r.unit()) };
                (w, h, r.pick(&SPLITS).0, sw, sh, a, (r.chance(0.5), r.chance(0.5)))
            }
        };
        for cell in cells(kind, w, h) {
            let got = cover(sw, sh, w, h, cell, anchor, flip);
            let (x, y, scale, crop) = got.clone();
            let say = format!("种子 {} 第 {k} 个：舞台 {w}×{h} {kind} 格子 {cell:?} 素材 {sw}×{sh} 脸 {anchor:?} 镜像 {flip:?} → {got:?}", SEED ^ 10);
            assert!(x.is_finite() && y.is_finite() && scale.is_finite() && scale > 0.0, "{say}");
            for v in [crop.left, crop.top, crop.right, crop.bottom] {
                assert!((0.0..1.0).contains(&v), "裁剪出了 0–1：{say}");
            }
            assert!(crop.left + crop.right < 1.0 && crop.top + crop.bottom < 1.0, "对边加起来不小于 1：{say}");
            let (vis, face) = shown(sw, sh, w, h, got, flip, anchor);
            let eps = 1e-6 * w.max(h);
            let want = [cell[0], cell[1], cell[0] + cell[2], cell[1] + cell[3]];
            for i in 0..4 {
                assert!((vis[i] - want[i]).abs() < eps, "看得见的那块 {vis:?} 没正好盖满格子 {want:?}：{say}");
            }
            if (0.0..=1.0).contains(&anchor.0) && (0.0..=1.0).contains(&anchor.1) {
                assert!(face.0 >= want[0] - eps && face.0 <= want[2] + eps && face.1 >= want[1] - eps && face.1 <= want[3] + eps, "脸 {face:?} 不在格子里：{say}");
                let s = (cell[2] / sw).max(cell[3] / sh);
                let (dw, dh) = (sw * s, sh * s);
                let room = |a: f64, d: f64, c: f64| a * d - c / 2.0 >= 0.0 && a * d - c / 2.0 <= d - c;
                if room(anchor.0, dw, cell[2]) {
                    assert!((face.0 - (cell[0] + cell[2] / 2.0)).abs() < eps, "横向放得下却没放正中：{say}");
                }
                if room(anchor.1, dh, cell[3]) {
                    assert!((face.1 - (cell[1] + cell[3] / 2.0)).abs() < eps, "竖向放得下却没放正中：{say}");
                }
            }
            cases += 1;
        }
    }
    eprintln!("分屏取景 {cases} 格");
}

#[test]
fn 分屏格子_在画面里_不重叠_贴边_穷举() {
    let mut cases = 0;
    let mut check = |w: f64, h: f64| {
        for (kind, _, n) in SPLITS {
            let c = cells(kind, w, h);
            let say = format!("舞台 {w}×{h} {kind}：{c:?}");
            assert_eq!(c.len(), n, "{say}");
            for x in &c {
                assert!(x[2] > 0.0 && x[3] > 0.0 && x[0] >= 0.0 && x[1] >= 0.0 && x[0] + x[2] <= w && x[1] + x[3] <= h, "{say}");
            }
            if kind == "pip" {
                let (a, b) = (c[0], c[1]);
                assert!(b[0] >= a[0] && b[1] >= a[1] && b[0] + b[2] <= a[0] + a[2] && b[1] + b[3] <= a[1] + a[3], "{say}");
            } else {
                for i in 0..c.len() {
                    for j in i + 1..c.len() {
                        let (a, b) = (c[i], c[j]);
                        let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                        assert!(apart, "格子 {i} 和 {j} 重叠：{say}");
                    }
                }
                let min = |f: &dyn Fn(&[f64; 4]) -> f64| c.iter().map(f).fold(f64::INFINITY, f64::min);
                let max = |f: &dyn Fn(&[f64; 4]) -> f64| c.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
                assert!(min(&|x| x[0]) == 0.0 && max(&|x| x[0] + x[2]) == w && min(&|x| x[1]) == 0.0 && max(&|x| x[1] + x[3]) == h, "没贴边：{say}");
            }
            cases += 1;
        }
    };
    for w in 16..=400 {
        for h in 16..=400 {
            check(w as f64, h as f64);
        }
    }
    let mut r = Rng::new(SEED ^ 11);
    for _ in 0..20_000 {
        check(r.int(400, 8000) as f64, r.int(400, 8000) as f64);
    }
    eprintln!("分屏格子 {cases} 种");
}

#[test]
fn 分屏格子_小画布_宽高为正() {
    for w in 1..=15 {
        for h in 1..=400 {
            for (kind, _, _) in SPLITS {
                for (a, b) in [(w, h), (h, w)] {
                    let c = cells(kind, a as f64, b as f64);
                    assert!(c.iter().all(|x| x[2] > 0.0 && x[3] > 0.0), "舞台 {a}×{b} {kind}：{c:?}");
                }
            }
        }
    }
}


fn picture(r: &mut Rng) -> Vec<u8> {
    let n = match r.below(10) {
        0 => r.below(3),
        _ => r.int(64, 2500) as usize,
    };
    let patches: Vec<[u8; 3]> = (0..r.int(1, 5)).map(|_| [r.below(256) as u8, r.below(256) as u8, r.below(256) as u8]).collect();
    let noise = r.int(0, 30) as i32;
    (0..n)
        .flat_map(|_| {
            let p = *r.pick(&patches);
            let j = |v: u8, r: &mut Rng| (v as i32 + r.int(-(noise as i64), noise as i64) as i32).clamp(0, 255) as u8;
            [j(p[0], r), j(p[1], r), j(p[2], r), 255]
        })
        .collect()
}

#[test]
fn 智能调色_任何画面_每项不超上限_色温色调最多零点一() {
    let mut r = Rng::new(SEED ^ 20);
    let mut cases = 0;
    for k in 0..800 {
        let mut px = picture(&mut r);
        if k % 50 == 0 {
            let v = [[0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 0, 255]][k / 50 % 4];
            px = std::iter::repeat_n([v[0], v[1], v[2], 255], 500).flatten().collect();
        }
        let got = to_adjust(auto_color(&px));
        for (f, v) in &got {
            let cap = if *f == "temperature" || *f == "tint" { 0.1 } else { 0.3 };
            assert!(v.is_finite() && v.abs() <= cap + 1e-12, "种子 {} 第 {k} 张：{f} = {v}", SEED ^ 20);
            assert!(((v * 100.0).round() - v * 100.0).abs() < 1e-9, "{f} = {v} 不是两位小数");
        }
        cases += 1;
    }
    eprintln!("智能调色上限 {cases} 张");
}

#[test]
fn 智能调色_最亮的是白的_背景什么颜色都不动色温色调() {
    let mut r = Rng::new(SEED ^ 21);
    let mut cases = 0;
    for k in 0..800 {
        let white = r.int(150, 245) as u8;
        let mut px: Vec<[u8; 4]> = Vec::new();
        let n = r.int(200, 1500) as usize;
        let share = r.real(0.07, 0.4);
        let whites = ((n as f64) * share).ceil() as usize;
        for _ in 0..whites {
            let v = (white as i64 + r.int(0, (249 - white as i64).max(0))).min(249) as u8;
            px.push([v, v, v, 255]);
        }
        let base = if k == 0 { [200u8, 180, 160] } else { [r.below(256) as u8, r.below(256) as u8, r.below(256) as u8] };
        while px.len() < n {
            let p = [base[0] as i64 + r.int(-20, 20), base[1] as i64 + r.int(-20, 20), base[2] as i64 + r.int(-20, 20)].map(|v| v.clamp(0, 255) as u8);
            let y = 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
            let k = if y >= white as f64 - 1.0 { (white as f64 - 2.0) / y.max(1.0) } else { 1.0 };
            px.push([(p[0] as f64 * k) as u8, (p[1] as f64 * k) as u8, (p[2] as f64 * k) as u8, 255]);
        }
        for i in (1..px.len()).rev() {
            px.swap(i, r.below(i + 1));
        }
        let flat: Vec<u8> = px.concat();
        assert_eq!(cast(&flat), (0.0, 0.0), "种子 {} 第 {k} 张：白处 {white}、占 {share:.2}、背景 {base:?}", SEED ^ 21);
        let a = to_adjust(auto_color(&flat));
        assert!(a.iter().filter(|x| x.0 == "temperature" || x.0 == "tint").all(|x| x.1 == 0.0), "{a:?}");
        cases += 1;
    }
    eprintln!("白处不偏 {cases} 张");
}

#[test]
fn 智能调色_偏蓝只往暖拉_偏红只往冷拉() {
    let mut r = Rng::new(SEED ^ 22);
    let mut cases = 0;
    for k in 0..500 {
        let px = picture(&mut r);
        let gain = r.real(1.0, 1.6);
        let tinted = |blue: bool| -> Vec<u8> {
            px.chunks_exact(4)
                .flat_map(|p| {
                    let (lo, hi) = (p[0].min(p[2]) as f64, p[0].max(p[2]) as f64);
                    let hi = (hi * gain).min(255.0) as u8;
                    if blue { [lo as u8, p[1], hi, 255] } else { [hi, p[1], lo as u8, 255] }
                })
                .collect()
        };
        let (b, w) = (cast(&tinted(true)).0, cast(&tinted(false)).0);
        assert!(b >= 0.0, "种子 {} 第 {k} 张：偏蓝的却往冷拉 {b}", SEED ^ 22);
        assert!(w <= 0.0, "种子 {} 第 {k} 张：偏红的却往暖拉 {w}", SEED ^ 22);
        cases += 1;
    }
    eprintln!("偏色方向 {cases} 张");
}

#[test]
fn 智能调色_像素换顺序_结果一样() {
    let mut r = Rng::new(SEED ^ 23);
    let mut cases = 0;
    for k in 0..400 {
        let px = picture(&mut r);
        let mut v: Vec<[u8; 4]> = px.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
        let a = to_adjust(auto_color(&px));
        if r.chance(0.5) {
            v.reverse();
        } else {
            for i in (1..v.len()).rev() {
                v.swap(i, r.below(i + 1));
            }
        }
        let b = to_adjust(auto_color(&v.concat()));
        assert_eq!(a, b, "种子 {} 第 {k} 张：换顺序前后不一样", SEED ^ 23);
        cases += 1;
    }
    eprintln!("换顺序 {cases} 张");
}
