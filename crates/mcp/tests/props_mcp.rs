#![cfg(unix)]

mod fake;

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yunxin_mcp::editor::say;
use yunxin_mcp::tools::{check_file, check_file_in, clean, declared_files, media, op_files, op_names, project_named, tool_list, tool_list_with, FileUse, Tools};
use yunxin_mcp::{Action, Edition, Editor, ExportSpec, Note, Project, Reply, Say};

const ME: Edition = Edition { customer: false };


#[derive(Clone)]
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<T: Clone>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len())].clone()
    }
    fn coin(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("yx").tempdir().unwrap()
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap()
}

const MEDIA_EXT: &[&str] = &["mp4", "mov", "m4v", "webm", "mkv", "avi", "png", "jpg", "jpeg", "webp", "gif", "heic", "mp3", "wav", "m4a", "aac", "flac", "ogg"];
const READ_EXT: &[&str] = &["cube", "clf", "ctf", "pdf", "pptx", "ppt", "srt", "vtt", "ttf", "otf", "ttc", "otc", "woff", "woff2"];

fn ext_in(p: &Path, lists: &[&[&str]]) -> bool {
    p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).is_some_and(|e| lists.iter().any(|l| l.contains(&e.as_str())))
}


const REC_SECRET: &str = "sk-rec-0123456789abcdef";

struct Rec {
    dir: PathBuf,
    slow_note: Mutex<Option<(String, Duration)>>,
    hold: AtomicBool,
    work: AtomicUsize,
    applied: AtomicUsize,
    notes: Mutex<Vec<Vec<String>>>,
    ran: Mutex<Vec<String>>,
    actions: Vec<Action>,
    gate_hits: AtomicUsize,
    gate_script: Mutex<VecDeque<bool>>,
    gate_ok: AtomicBool,
}

fn engine_actions() -> Vec<Action> {
    let all: Value = serde_json::from_str(include_str!("../../engine/inputs.json")).unwrap();
    all.as_object().unwrap().iter().map(|(id, input)| Action { id: id.clone(), title: id.clone(), description: String::new(), input: input.clone(), effects: "write".into() }).collect()
}

impl Rec {
    fn new(dir: &Path) -> Self {
        Self::with_actions(dir, engine_actions())
    }
    fn with_actions(dir: &Path, actions: Vec<Action>) -> Self {
        Rec {
            dir: dir.to_path_buf(),
            slow_note: Mutex::new(None),
            hold: AtomicBool::new(false),
            work: AtomicUsize::new(0),
            applied: AtomicUsize::new(0),
            notes: Mutex::new(vec![]),
            ran: Mutex::new(vec![]),
            actions,
            gate_hits: AtomicUsize::new(0),
            gate_script: Mutex::new(VecDeque::new()),
            gate_ok: AtomicBool::new(true),
        }
    }
    fn touch(&self) {
        self.work.fetch_add(1, SeqCst);
    }
    fn project(&self) -> Project {
        Project { id: "p1".into(), name: "草稿".into(), path: self.dir.display().to_string(), opened_at: 1, duration: None }
    }
}

impl Editor for Rec {
    fn projects(&self) -> Result<Vec<Project>, Say> {
        self.touch();
        Ok(vec![self.project()])
    }
    fn create(&self, name: &str) -> Result<Project, Say> {
        self.touch();
        Ok(Project { id: "p2".into(), name: name.into(), ..self.project() })
    }
    fn open(&self, _: &str) -> Result<(), Say> {
        self.touch();
        Ok(())
    }
    fn import(&self, _: &str, files: &[String]) -> Result<Vec<String>, Say> {
        self.touch();
        Ok(files.to_vec())
    }
    fn brief(&self, _: &str) -> Result<Reply, Say> {
        self.touch();
        Ok(Reply::lines(["简报"]))
    }
    fn apply(&self, _: &str, _: &[yunxin_core::Op], notes: &[String]) -> Result<Reply, Say> {
        self.touch();
        self.applied.fetch_add(1, SeqCst);
        self.notes.lock().unwrap().push(notes.to_vec());
        Ok(Reply::lines(["改好了"]))
    }
    fn undo(&self, _: &str, _: bool) -> Result<Reply, Say> {
        self.touch();
        Ok(Reply::lines(["撤掉了"]))
    }
    fn export(&self, _: &str, _: &ExportSpec, note: &Note) -> Result<Reply, Say> {
        self.touch();
        let slow = self.slow_note.lock().unwrap().clone();
        if let Some((n, long)) = slow {
            note.set(n);
            std::thread::sleep(long);
            while self.hold.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(Reply::default())
    }
    fn frames(&self, _: &str, _: &[f64]) -> Result<Vec<Vec<u8>>, Say> {
        self.touch();
        Ok(vec![])
    }
    fn actions(&self) -> Result<Vec<Action>, Say> {
        self.touch();
        Ok(self.actions.clone())
    }
    fn run(&self, _: &str, name: &str, _: &Value, _: bool, _: &Note) -> Result<Reply, Say> {
        self.touch();
        self.ran.lock().unwrap().push(name.into());
        Ok(Reply::lines(["好了"]))
    }
    fn gate(&self) -> Result<(), Say> {
        self.gate_hits.fetch_add(1, SeqCst);
        let ok = self.gate_script.lock().unwrap().pop_front().unwrap_or(self.gate_ok.load(SeqCst));
        if ok {
            Ok(())
        } else {
            say("编辑器已拒绝访问")
        }
    }
    fn secrets(&self) -> Vec<String> {
        vec![REC_SECRET.into()]
    }
}

fn call(rt: &tokio::runtime::Runtime, t: &Tools, name: &str, args: Value) -> (bool, String) {
    let r = rt.block_on(t.call(name, args, |_| {})).unwrap_or_else(|| panic!("没有工具 {name}"));
    (r.is_error == Some(true), r.content.iter().filter_map(|c| c.as_text().map(|x| x.text.clone())).collect::<Vec<_>>().join("\n"))
}

struct Release(Arc<Rec>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.hold.store(false, SeqCst);
    }
}

fn file_check_said(text: &str) -> bool {
    ["出了草稿文件夹", "隐藏文件夹", "只能用视频", "找不到这个文件", "贴纸只能填", "写到哪不能由"].iter().any(|w| text.contains(w))
}


fn op_heads(desc: &str) -> Vec<String> {
    let mut out = vec![];
    for (i, _) in desc.match_indices(" {") {
        let before = &desc[..i];
        let start = before.rfind(|c: char| !(c.is_ascii_lowercase() || c == '_')).map_or(0, |k| k + before[k..].chars().next().unwrap().len_utf8());
        if start < i {
            out.push(before[start..].to_string());
        }
    }
    for (i, _) in desc.match_indices("jianji_timeline 的 ") {
        let w: String = desc[i + "jianji_timeline 的 ".len()..].chars().take_while(|c| c.is_ascii_lowercase() || *c == '_').collect();
        if !w.is_empty() {
            out.push(w);
        }
    }
    out
}

fn neighbors(w: &str) -> Vec<String> {
    let alpha: Vec<char> = "abcdefghijklmnopqrstuvwxyz_".chars().collect();
    let cs: Vec<char> = w.chars().collect();
    let mut out = vec![];
    for i in 0..cs.len() {
        let mut d = cs.clone();
        d.remove(i);
        out.push(d.iter().collect());
        for &a in &alpha {
            let mut s = cs.clone();
            s[i] = a;
            out.push(s.iter().collect());
        }
        if i + 1 < cs.len() {
            let mut t = cs.clone();
            t.swap(i, i + 1);
            out.push(t.iter().collect());
        }
    }
    for i in 0..=cs.len() {
        for &a in &alpha {
            let mut s = cs.clone();
            s.insert(i, a);
            out.push(s.iter().collect());
        }
    }
    out
}

#[test]
fn prop_b036_descriptions_name_only_real_ops() {
    let ops = op_names();
    let set: std::collections::BTreeSet<&str> = ops.iter().map(String::as_str).collect();
    let manifest: Value = serde_json::from_str(include_str!("../../core/ops.json")).unwrap();
    let internal: Vec<&str> = manifest["internal"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    let declared: std::collections::BTreeSet<&str> = manifest["ops"].as_object().unwrap().keys().map(String::as_str).filter(|k| !internal.contains(k)).collect();
    assert_eq!(set, declared, "op_names() 跟 core/ops.json 不一样");

    let d = tmp();
    let home = Tools::at_home(Arc::new(Rec::new(d.path())), ME, Duration::from_secs(5), "p1", || None);
    let outside = Tools::new(Arc::new(Rec::new(d.path())), ME);
    let lists = [("tool_list", tool_list()), ("at_home", home.list()), ("engine_actions", outside.list()), ("tool_list_with", tool_list_with(&engine_actions()))];
    let mut seen = 0;
    for (which, list) in &lists {
        for t in list {
            let desc = t.description.clone().unwrap_or_default().to_string();
            for h in op_heads(&desc) {
                assert!(set.contains(h.as_str()), "{which} 的 {} 说明里点名了 core 没有的操作 {h}", t.name);
                seen += 1;
            }
        }
        let timeline = list.iter().find(|t| t.name == "jianji_timeline").unwrap().description.clone().unwrap().to_string();
        let heads = op_heads(&timeline);
        for op in &ops {
            assert!(heads.contains(op), "{which} 的 jianji_timeline 说明漏写了 {op}");
        }
    }
    assert!(seen > 4 * ops.len(), "只查到 {seen} 处，查法坏了");

    let said = |name: &str| serde_json::from_value::<yunxin_core::Op>(json!({ "op": name })).err().map(|e| e.to_string()).unwrap_or_default();
    let mut tried = 0;
    for op in &ops {
        assert!(!said(op).contains("unknown variant"), "op_names() 里的 {op} serde 不认");
        for n in neighbors(op) {
            if set.contains(n.as_str()) || n == "patch" {
                continue;
            }
            assert!(said(&n).contains("unknown variant"), "{n}（{op} 的邻居）不在 op_names() 里，serde 却认得");
            tried += 1;
        }
    }
    assert!(tried > 20_000, "邻居只试了 {tried} 个");
}

#[test]
fn prop_b036_actions_description_names_exactly_the_real_features() {
    const INNER: [&str; 3] = ["yunxin.auto-begin", "yunxin.auto-save", "yunxin.auto-read"];
    let seed = 0xB036_0002;
    let mut rng = Rng::new(seed);
    let d = tmp();
    let mut k = 0usize;
    for case in 0..1500 {
        let (mut table, mut shown, mut hidden) = (vec![], vec![], vec!["分屏".to_string(), "卡点".to_string(), "调色风格".to_string()]);
        for i in 0..rng.below(12) {
            k += 1;
            let inner = rng.coin(25);
            let id = if inner { rng.pick(&INNER).to_string() } else { format!("yunxin.f{i}") };
            let title = if rng.coin(10) { String::new() } else { format!("【T{k:05}】") };
            if !title.is_empty() {
                if inner { &mut hidden } else { &mut shown }.push(title.clone());
            }
            table.push(Action { id, title, description: String::new(), input: json!({ "type": "object" }), effects: rng.pick(&["read", "write", "spend", "send"]).into() });
        }
        let by_list = tool_list_with(&table).into_iter().find(|t| t.name == "jianji_actions").unwrap().description.unwrap().to_string();
        let tools = Tools::new(Arc::new(Rec::with_actions(d.path(), table.clone())), ME);
        let by_tools = tools.list().into_iter().find(|t| t.name == "jianji_actions").unwrap().description.unwrap().to_string();
        for desc in [&by_list, &by_tools] {
            for s in &shown {
                assert!(desc.contains(s.as_str()), "种子 {seed:#x} 第 {case} 组：{s} 是对外的功能却没点名：{desc}\n表：{table:?}");
            }
            for h in &hidden {
                assert!(!desc.contains(h.as_str()), "种子 {seed:#x} 第 {case} 组：{h} 不该出现：{desc}\n表：{table:?}");
            }
            if shown.is_empty() {
                assert!(desc.contains("以列出来的为准"), "种子 {seed:#x} 第 {case} 组：没有能点名的就不点名：{desc}");
            }
        }
        assert_eq!(by_list, by_tools, "种子 {seed:#x} 第 {case} 组：两种取法不一样");
    }
}


const FILE_PTRS: [(&str, &str); 10] = [
    ("clip", "/source/path"),
    ("clip", "/visual/lut"),
    ("clip", "/matte/*/file"),
    ("clip", "/face_points"),
    ("clip", "/source/name"),
    ("project", "/cover/image"),
    ("project", "/stage/background/path"),
    ("project", "/fonts/*/file"),
    ("project", "/cover/designs/*/background/path"),
    ("project", "/cover/designs/*/layers/*/subject"),
];
const FILE_SUBTREES: [(&str, &str); 3] = [("clip", "/source/params"), ("clip", "/source/tracks"), ("project", "/cover/designs/*/layers/*/source")];

fn segs(p: &str) -> Vec<&str> {
    p.split('/').filter(|s| !s.is_empty()).collect()
}

fn file_related(scope: &str, path: &str) -> bool {
    let ss = segs(path);
    let eq = |a: &&str, b: &&str| *a == "*" || *b == "*" || a == b;
    FILE_PTRS.iter().filter(|(s, _)| *s == scope).any(|(_, p)| {
        let ps = segs(p);
        ss.len() <= ps.len() && ss.iter().zip(&ps).all(|(a, b)| eq(a, b))
    }) || FILE_SUBTREES.iter().filter(|(s, _)| *s == scope).any(|(_, p)| segs(p).iter().zip(&ss).all(|(a, b)| eq(a, b)))
}

fn sneaky_values() -> Vec<Value> {
    vec![
        json!("/etc/hosts"),
        json!("../../a.mp4"),
        json!("~/.ssh/id_rsa"),
        json!("file:///etc/passwd"),
        json!("C:\\x.png"),
        json!(".git/a.mp4"),
        json!("/visual/opacity"),
        json!(0.5),
        json!(true),
        json!(null),
        json!(["/etc/hosts", { "path": "/etc/hosts" }]),
        json!({ "path": "/etc/hosts", "file": "../a.png", "lut": "/etc/hosts", "image": "/etc/hosts", "subject": "/x.png", "name": "../evil",
            "params": { "fill": { "media": ["/etc/hosts"] } }, "tracks": [{ "clips": [{ "source": { "type": "video", "path": "/etc/hosts" } }] }] }),
    ]
}

#[test]
fn prop_b067_attribute_paths_are_never_files() {
    let fields: Value = serde_json::from_str(include_str!("../../core/fields.json")).unwrap();
    let d = tmp();
    let rec = Arc::new(Rec::new(d.path()));
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
    let rt = rt();
    let values = sneaky_values();
    let (mut tried, mut paths) = (0, 0);
    for (scope, op) in [("clip", "set"), ("track", "set_track"), ("project", "set_project")] {
        for e in fields[scope].as_array().unwrap() {
            let path = e["path"].as_str().unwrap().replace('*', "0");
            if file_related(scope, &path) {
                continue;
            }
            paths += 1;
            for (vi, value) in values.iter().enumerate() {
                let mut o = json!({ "op": op, "path": path, "value": value });
                match scope {
                    "clip" => o["clip"] = json!("c1"),
                    "track" => o["track"] = json!("t1"),
                    _ => {}
                }
                let got = op_files(std::slice::from_ref(&o));
                assert!(got.is_empty(), "{op} {path} = {value} 被当成了文件：{got:?}");
                if vi % 4 == 0 {
                    let before = rec.applied.load(SeqCst);
                    let (bad, text) = call(&rt, &tools, "jianji_timeline", json!({ "ops": [o] }));
                    assert!(!bad && rec.applied.load(SeqCst) == before + 1, "{op} {path} = {value} 被 MCP 拦下：{text}");
                }
                tried += 1;
            }
        }
    }
    assert!(paths > 300 && tried == paths * values.len(), "只试了 {paths} 条属性");

    let seed = 0xB067_0002;
    let mut rng = Rng::new(seed);
    let pool = [
        "visual", "audio", "source", "text", "style", "size", "adjust", "exposure", "transform", "x", "lut", "path", "file", "matte", "0", "1", "cover", "image", "stage",
        "background", "fonts", "designs", "layers", "subject", "params", "fill", "media", "tracks", "clips", "name", "face_points", "settings", "meta", "caption_style",
    ];
    let mut random = 0;
    for case in 0..20_000 {
        let (scope, op) = rng.pick(&[("clip", "set"), ("track", "set_track"), ("project", "set_project")]);
        let n = 1 + rng.below(5);
        let path = (0..n).map(|_| format!("/{}", rng.pick(&pool))).collect::<String>();
        if file_related(scope, &path) {
            continue;
        }
        let value = rng.pick(&values);
        let o = json!({ "op": op, "clip": "c1", "track": "t1", "path": path, "value": value });
        let got = op_files(std::slice::from_ref(&o));
        assert!(got.is_empty(), "种子 {seed:#x} 第 {case} 条：{op} {path} = {value} 被当成文件 {got:?}");
        random += 1;
    }
    assert!(random > 10_000, "随机的只试了 {random} 条");
}


#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    File,
    DraftOnly,
    Sticker,
}

struct Spot {
    v: Value,
    at: Vec<String>,
    kind: Kind,
    multiline: bool,
}

fn ptr(p: &str) -> Vec<String> {
    segs(p).into_iter().map(String::from).collect()
}

fn base_clip(source: Value) -> Value {
    json!({ "id": "n1", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": source })
}

fn video(p: &str) -> Value {
    json!({ "type": "video", "path": p })
}

fn template_params(rng: &mut Rng, s: &str) -> (Value, Vec<String>, bool) {
    let two = format!("assets/a.png\n{s}");
    match rng.below(19) {
        0 => (json!({ "fill": { "media": ["assets/a.png", s] } }), ptr("/fill/media/1"), false),
        1 => (json!({ "fill": { "media": [{ "path": s }] } }), ptr("/fill/media/0/path"), false),
        2 => (json!({ "fill": { "photos": two } }), ptr("/fill/photos"), true),
        3 => (json!({ "fill": { "photos": [s] } }), ptr("/fill/photos/0"), false),
        4 => (json!({ "fill": { "photos": [{ "path": s }] } }), ptr("/fill/photos/0/path"), false),
        5 => (json!({ "fill": { "logo": s } }), ptr("/fill/logo"), false),
        6 => (json!({ "fill": { "logo": { "path": s } } }), ptr("/fill/logo/path"), false),
        7 => (json!({ "make": { "set": "product", "input": { "photos": [{ "path": s }] } } }), ptr("/make/input/photos/0/path"), false),
        8 => (json!({ "make": { "input": { "photos": two } } }), ptr("/make/input/photos"), true),
        9 => (json!({ "make": { "input": { "logo": s } } }), ptr("/make/input/logo"), false),
        10 => (json!({ "media": [s] }), ptr("/media/0"), false),
        11 => (json!({ "photos": two }), ptr("/photos"), true),
        12 => (json!({ "logo": { "path": s } }), ptr("/logo/path"), false),
        13 => (json!({ "make": { "input": { "photos": ["assets/a.png", s] } } }), ptr("/make/input/photos/1"), false),
        14 => (json!({ "make": { "input": { "logo": { "path": s } } } }), ptr("/make/input/logo/path"), false),
        15 => (json!({ "media": [{ "path": s }] }), ptr("/media/0/path"), false),
        16 => (json!({ "photos": [s] }), ptr("/photos/0"), false),
        17 => (json!({ "photos": [{ "path": s }] }), ptr("/photos/0/path"), false),
        _ => (json!({ "logo": s }), ptr("/logo"), false),
    }
}

fn leaf_clip(rng: &mut Rng, s: &str, sticker: bool, source_only: bool) -> Spot {
    if sticker {
        return Spot { v: base_clip(json!({ "type": "sticker", "name": s })), at: ptr("/source/name"), kind: Kind::Sticker, multiline: false };
    }
    let pick = if source_only { rng.pick(&[0, 1, 2, 3, 7]) } else { rng.below(8) };
    let (v, at, kind, multiline) = match pick {
        0 => (base_clip(video(s)), ptr("/source/path"), Kind::File, false),
        1 => (base_clip(json!({ "type": "image", "path": s })), ptr("/source/path"), Kind::File, false),
        2 => (base_clip(json!({ "type": "audio", "path": s })), ptr("/source/path"), Kind::File, false),
        3 => (base_clip(json!({ "type": "freeze", "path": s, "at": 0 })), ptr("/source/path"), Kind::File, false),
        4 => {
            let mut c = base_clip(video("assets/a.mp4"));
            c["visual"] = json!({ "lut": s });
            (c, ptr("/visual/lut"), Kind::File, false)
        }
        5 => {
            let mut c = base_clip(video("assets/a.mp4"));
            c["matte"] = json!([{ "from": 0, "to": 1_000_000, "file": ".yunxin/matte/k/0-1000000.mp4" }, { "from": 1_000_000, "to": 2_000_000, "file": s }]);
            (c, ptr("/matte/1/file"), Kind::DraftOnly, false)
        }
        6 => {
            let mut c = base_clip(video("assets/a.mp4"));
            c["face_points"] = json!(s);
            (c, ptr("/face_points"), Kind::DraftOnly, false)
        }
        _ => {
            let (params, inner, multiline) = template_params(rng, s);
            let mut at = ptr("/source/params");
            at.extend(inner);
            (base_clip(json!({ "type": "template", "template": "x", "params": params })), at, Kind::DraftOnly, multiline)
        }
    };
    Spot { v, at, kind, multiline }
}

fn nest(spot: Spot, depth: usize) -> Spot {
    let Spot { mut v, mut at, kind, multiline } = spot;
    for i in 0..depth {
        v = json!({ "id": format!("k{i}"), "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "compound", "tracks": [{ "id": format!("t{i}"), "kind": "video", "clips": [v] }] } });
        let mut p = ptr("/source/tracks/0/clips/0");
        p.extend(at);
        at = p;
    }
    Spot { v, at, kind, multiline }
}

fn pointer_of(at: &[String], upto: usize) -> String {
    at[..upto].iter().map(|s| format!("/{s}")).collect()
}

fn clip_op(rng: &mut Rng, spot: &Spot) -> Value {
    let c = spot.v.clone();
    let mut how = rng.below(7);
    if how == 4 && spot.at[0] != "source" {
        how = 5;
    }
    match how {
        0 => json!({ "op": "add_clip", "track": "t1", "clip": c }),
        1 => json!({ "op": "insert_clip", "track": "t1", "at": 0, "clip": c }),
        2 => json!({ "op": "overwrite_clip", "track": "t1", "at": 0, "clip": c }),
        3 => json!({ "op": "paste", "track": "t1", "at": 0, "clips": [base_clip(video("assets/ok.mp4")), c] }),
        4 => json!({ "op": "replace_source", "clip": "c1", "source": c["source"] }),
        _ => {
            let cut = rng.below(spot.at.len() + 1);
            let path = pointer_of(&spot.at, cut);
            let value = if path.is_empty() { c.clone() } else { c.pointer(&path).unwrap().clone() };
            json!({ "op": "set", "clip": "c1", "path": path, "value": value })
        }
    }
}

fn project_op(rng: &mut Rng, s: &str, sticker: bool, max_depth: usize) -> (Value, Kind, bool) {
    let design = |bg: Value, layers: Value| json!({ "width": 1080, "height": 1920, "background": bg, "layers": layers });
    let frame = json!({ "type": "frame", "at": 0 });
    let (obj, at, kind, multiline) = if sticker {
        (json!({ "cover": { "designs": [design(frame, json!([{ "source": { "type": "sticker", "name": s } }]))] } }), ptr("/cover/designs/0/layers/0/source/name"), Kind::Sticker, false)
    } else {
        match rng.below(6) {
            0 => (json!({ "cover": { "image": s } }), ptr("/cover/image"), Kind::File, false),
            1 => (json!({ "stage": { "background": { "type": "image", "path": s } } }), ptr("/stage/background/path"), Kind::File, false),
            2 => (json!({ "fonts": [{ "family": "A", "file": "fonts/a.ttf" }, { "family": "F", "file": s }] }), ptr("/fonts/1/file"), Kind::DraftOnly, false),
            3 => (json!({ "cover": { "designs": [design(json!({ "type": "image", "path": s }), json!([]))] } }), ptr("/cover/designs/0/background/path"), Kind::DraftOnly, false),
            4 => (json!({ "cover": { "designs": [design(frame, json!([{ "subject": s }]))] } }), ptr("/cover/designs/0/layers/0/subject"), Kind::DraftOnly, false),
            _ => {
                let depth = rng.below(max_depth + 1);
                let inner = nest(leaf_clip(rng, s, false, depth == 0), depth);
                let mut at = ptr("/cover/designs/0/layers/0/source");
                at.extend(inner.at[1..].iter().cloned());
                (json!({ "cover": { "designs": [design(frame, json!([{ "source": inner.v["source"] }]))] } }), at, Kind::DraftOnly, inner.multiline)
            }
        }
    };
    let cut = rng.below(at.len() + 1);
    let path = pointer_of(&at, cut);
    let value = if path.is_empty() { obj.clone() } else { obj.pointer(&path).unwrap().clone() };
    (json!({ "op": "set_project", "path": path, "value": value }), kind, multiline)
}

struct World {
    _base: tempfile::TempDir,
    draft: PathBuf,
    outside: PathBuf,
}

fn world() -> World {
    let base = tmp();
    let draft = base.path().join("draft");
    let outside = base.path().join("outside");
    for d in [draft.join("assets"), outside.join(".secret")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(outside.join("ok.png"), b"png").unwrap();
    std::fs::write(outside.join("notes.txt"), b"txt").unwrap();
    std::fs::write(outside.join(".secret/a.png"), b"png").unwrap();
    std::fs::write(draft.join("assets/real.mp4"), b"mp4").unwrap();
    std::os::unix::fs::symlink(outside.join("notes.txt"), outside.join("link.png")).unwrap();
    std::os::unix::fs::symlink(outside.join("ok.png"), draft.join("偷链.png")).unwrap();
    std::os::unix::fs::symlink(&outside, draft.join("外链目录")).unwrap();
    std::os::unix::fs::symlink(outside.join("nope.mp4"), draft.join("悬空.mp4")).unwrap();
    World { _base: base, draft, outside }
}

impl World {
    fn bad_any(&self) -> Vec<String> {
        let o = |f: &str| self.outside.join(f).display().to_string();
        let mut v: Vec<String> = [
            "../a.mp4", "assets/../../b.png", "~/a.png", "file:///etc/hosts.png", "FILE:a.png", "C:\\a.png", "c:/a.png", "\\\\srv\\share\\a.png", "/etc/hosts",
            "/no/such/dir/a.mp4", "a.txt", "assets/a", ".git/a.mp4", "assets/.cache/a.png", ".yunxin/history.json", ".yunxin/faces/../../a.json", "faces/a.json",
            "a\u{0}.png", "a\n.png", "偷链.png", "外链目录/ok.png", "外链目录/新.mp4", "悬空.mp4", "...png/a.png",
        ]
        .map(String::from)
        .to_vec();
        v.extend([o(".secret/a.png"), o("notes.txt"), o("link.png"), o("nope.png")]);
        v
    }
    fn bad_draft_only(&self) -> Vec<String> {
        vec![self.outside.join("ok.png").display().to_string(), self.draft.join("assets/real.mp4").display().to_string()]
    }
    fn good_any(&self) -> Vec<String> {
        ["assets/a.mp4", "a.png", "./b.jpg", "子/目录/c.webm", "luts/look.cube", "fonts/f.ttf", ".yunxin/matte/k1/0-1000000.mp4", ".yunxin/faces/a-b.json", "assets/real.mp4", "A.PNG"]
            .map(String::from)
            .to_vec()
    }
}

const BAD_STICKER: [&str; 9] = ["../evil", "a/b", "a\\b", ".hidden", "/abs", "~x", "file:x", "c:x", "a\nb"];
const GOOD_STICKER: [&str; 4] = ["star", "s_01", "爱心", "a.b"];

#[test]
fn prop_b105_every_place_a_file_can_hide_is_checked() {
    let w = world();
    let rec = Arc::new(Rec::new(&w.draft));
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
    let rt = rt();
    let seed = 0xB105_0001;
    let mut rng = Rng::new(seed);
    let (bad_any, bad_draft, good_any) = (w.bad_any(), w.bad_draft_only(), w.good_any());
    let outside_ok = w.outside.join("ok.png").display().to_string();
    let (mut blocked, mut passed, mut deep) = (0, 0, 0);
    for case in 0..4000 {
        let sticker = rng.coin(10);
        let want_bad = rng.coin(60);
        let through_tool = !want_bad || case % 3 == 0;
        let max_depth = if through_tool { 3 } else { 30 };
        let on_project = rng.coin(35);
        let place_seed = rng.next();
        let build = |s: &str| -> (Value, Kind, bool) {
            let mut r = Rng::new(place_seed);
            if on_project {
                project_op(&mut r, s, sticker, max_depth)
            } else {
                let depth = r.below(max_depth + 1);
                let spot = nest(leaf_clip(&mut r, s, sticker, false), depth);
                (clip_op(&mut r, &spot), spot.kind, spot.multiline)
            }
        };
        let kind = build("assets/占位.mp4").1;
        let s = match (kind, want_bad) {
            (Kind::Sticker, true) => rng.pick(&BAD_STICKER).to_string(),
            (Kind::Sticker, false) => rng.pick(&GOOD_STICKER).to_string(),
            (Kind::File, true) => rng.pick(&bad_any),
            (Kind::DraftOnly, true) if rng.coin(25) => rng.pick(&bad_draft),
            (Kind::DraftOnly, true) => rng.pick(&bad_any),
            (Kind::File, false) if rng.coin(15) => outside_ok.clone(),
            (_, false) => rng.pick(&good_any),
        };
        let (op, _, multiline) = build(&s);
        let found = op_files(std::slice::from_ref(&op));
        let expect: Vec<String> = if multiline { s.lines().map(String::from).collect() } else { vec![s.clone()] };
        let show = || format!("种子 {seed:#x} 第 {case} 组（{kind:?}）值 {s:?}\n操作 {op}");
        if want_bad {
            for e in &expect {
                assert!(found.contains(e), "{}\nop_files 没挑出 {e:?}：{found:?}", show());
            }
            if !through_tool && op.to_string().matches("compound").count() > 10 {
                deep += 1;
            }
        }
        if through_tool {
            let before = rec.applied.load(SeqCst);
            let (bad, text) = call(&rt, &tools, "jianji_timeline", json!({ "ops": [op.clone()] }));
            let applied = rec.applied.load(SeqCst) - before;
            if want_bad {
                assert!(bad && applied == 0 && file_check_said(&text), "{}\n该拦没拦（或不是文件校验拦的）：{text}", show());
                blocked += 1;
            } else {
                assert!(!bad && applied == 1, "{}\n不该拦：{text}", show());
                passed += 1;
            }
        }
    }
    assert!(blocked > 500 && passed > 800 && deep > 300, "拦 {blocked} 放 {passed} 深层 {deep}，生成器覆盖不够");
}

#[test]
fn prop_b215_own_data_folder_passes_other_hidden_folders_fail() {
    let empty = tmp();
    let firsts = [".yunxin", ".Yunxin", ".yunxin2", ".git", "assets", "..yunxin", "."];
    let seconds = ["matte", "faces", ".yunxin", ".hidden", "k1", ""];
    let files = ["a.mp4", "a.PNG", "a.json", "f.JSON", ".a.png", "a.txt", "a"];
    let mut n = 0;
    for prefix in ["", "./"] {
        for sep in ["/", "\\"] {
            for s1 in firsts {
                for s2 in seconds {
                    for f in files {
                        let p = format!("{prefix}{s1}{sep}{s2}{sep}{f}");
                        let parts: Vec<&str> = p.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".").collect();
                        let hidden = parts.iter().enumerate().any(|(i, s)| s.starts_with('.') && !(i == 0 && *s == ".yunxin"));
                        let face = parts.len() >= 3 && parts[0] == ".yunxin" && parts[1] == "faces" && parts.last().unwrap().to_ascii_lowercase().ends_with(".json");
                        let want = !hidden && (ext_in(Path::new(&p), &[MEDIA_EXT, READ_EXT]) || face);
                        assert_eq!(check_file(&p, FileUse::Read).is_ok(), want, "check_file({p:?})");
                        assert_eq!(check_file_in(Some(empty.path()), &p, FileUse::Read).is_ok(), want, "check_file_in(空草稿, {p:?})");
                        n += 1;
                    }
                }
            }
        }
    }
    assert_eq!(n, 1176);
}

fn draft_tree(rng: &mut Rng, base: &Path) -> (PathBuf, Vec<String>) {
    let draft = base.join("draft");
    let outside = base.join("outside");
    for d in ["assets", ".yunxin/matte/k1", ".yunxin/faces"] {
        std::fs::create_dir_all(draft.join(d)).unwrap();
    }
    std::fs::create_dir_all(outside.join("out_dir")).unwrap();
    std::fs::create_dir_all(draft.join("夹.mp4")).unwrap();
    for f in ["assets/a.mp4", "assets/b.png", ".yunxin/matte/k1/still.png", ".yunxin/faces/f.json", "notes.txt", "assets/别.json"] {
        std::fs::write(draft.join(f), b"x").unwrap();
    }
    for f in ["out.png", "out_dir/in.mp4", "out_dir/notes.txt"] {
        std::fs::write(outside.join(f), b"x").unwrap();
    }
    let mut made = vec![];
    if rng.coin(50) {
        std::fs::create_dir_all(draft.join(".git")).unwrap();
        std::fs::write(draft.join(".git/c.mp4"), b"x").unwrap();
        made.push(".git".into());
    }
    if rng.coin(50) {
        std::fs::create_dir_all(draft.join("assets/.hidden")).unwrap();
        std::fs::write(draft.join("assets/.hidden/h.png"), b"x").unwrap();
        made.push("assets/.hidden".into());
    }
    let links: [(&str, PathBuf); 14] = [
        ("偷链.png", outside.join("out.png")),
        ("外链目录", outside.join("out_dir")),
        ("内链目录", draft.join("assets")),
        ("内链.png", draft.join("assets/b.png")),
        ("悬空.mp4", outside.join("nope.mp4")),
        ("悬空目录", outside.join("nope_dir")),
        ("assets/上级", base.to_path_buf()),
        (".yunxin/matte/k1/偷.png", outside.join("out.png")),
        ("assets/环.png", draft.join("assets/环.png")),
        ("内链隐藏", draft.join(".git")),
        ("yx链", draft.join(".yunxin")),
        ("伪装.png", draft.join("notes.txt")),
        ("目录链.mp4", draft.join("assets")),
        (".yunxin/faces/骗.json", draft.join("assets/别.json")),
    ];
    for (name, to) in links {
        if rng.coin(50) {
            std::os::unix::fs::symlink(&to, draft.join(name)).unwrap();
            made.push(format!("{name} -> {}", to.display()));
        }
    }
    (draft, made)
}

const TREE_SEGS: [&str; 38] = [
    "assets", "子目录", ".yunxin", "matte", "k1", "faces", "外链目录", "内链目录", "悬空目录", "上级", "outside", "draft", "out_dir", "..", ".", "", "x.mp4", "y.png", "f.json",
    "still.png", "偷.png", "偷链.png", "内链.png", "悬空.mp4", "notes.txt", "a.mp4", "b.png", ".git", ".hidden", "c.mp4", "新.mov", "环.png", "内链隐藏", "yx链",
    "夹.mp4", "伪装.png", "目录链.mp4", "骗.json",
];

const TREE_PATHS: [&str; 26] = [
    "偷链.png", "外链目录/in.mp4", "外链目录/新.mp4", "内链目录/b.png", "内链.png", "悬空.mp4", "悬空目录/x.mp4", "assets/上级/draft/assets/a.mp4", "assets/上级/outside/out.png",
    ".yunxin/matte/k1/偷.png", "assets/环.png", "内链隐藏/c.mp4", "yx链/faces/f.json", "yx链/matte/k1/still.png", "夹.mp4", "夹.mp4/x.mp4", "伪装.png", "目录链.mp4", "目录链.mp4/a.mp4",
    ".yunxin/faces/骗.json", ".yunxin/faces/f.json", ".yunxin/faces/新.json", "notes.txt", ".git/c.mp4", "assets/.hidden/h.png", "assets/别.json",
];

#[test]
fn prop_b105_relative_paths_resolve_inside_the_draft() {
    let seed = 0xB105_0002;
    let mut rng = Rng::new(seed);
    let (mut ok, mut checked, mut plain) = (0, 0, 0);
    for tree in 0..40 {
        let base = tmp();
        let (draft, made) = draft_tree(&mut rng, base.path());
        let canon = draft.canonicalize().unwrap();
        for case in 0..160 + TREE_PATHS.len() {
            let mut p = match TREE_PATHS.get(case.wrapping_sub(160)) {
                Some(named) => named.to_string(),
                None => (0..1 + rng.below(4)).map(|_| rng.pick(&TREE_SEGS)).collect::<Vec<_>>().join("/"),
            };
            if rng.coin(10) {
                p = format!("./{p}");
            }
            if rng.coin(5) {
                p.push('/');
            }
            checked += 1;
            if check_file_in(Some(&draft), &p, FileUse::Read).is_err() || p.trim().is_empty() {
                continue;
            }
            ok += 1;
            let show = || format!("种子 {seed:#x} 树 {tree} 第 {case} 条：{p:?}\n树里有：{made:?}");
            let full = draft.join(&p);
            let comps: Vec<_> = full.strip_prefix(&draft).unwrap().components().collect();
            let (mut cur, mut deepest) = (draft.clone(), None);
            for (i, c) in comps.iter().enumerate() {
                cur.push(c.as_os_str());
                let link = std::fs::symlink_metadata(&cur).is_ok();
                let real = std::fs::metadata(&cur).is_ok();
                assert!(!(link && !real), "{}\n放行了，但 {} 是悬空软链（软件一建文件就落到别处）", show(), cur.display());
                if real {
                    deepest = Some((cur.clone(), i + 1));
                }
            }
            let landed = match &deepest {
                Some((d, used)) => {
                    let mut l = d.canonicalize().unwrap();
                    comps[*used..].iter().for_each(|c| l.push(c.as_os_str()));
                    l
                }
                None => canon.join(full.strip_prefix(&draft).unwrap()),
            };
            assert!(landed.starts_with(&canon), "{}\n放行了，但真落在 {}（草稿是 {}）", show(), landed.display(), canon.display());
            let rel: Vec<String> = landed.strip_prefix(&canon).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            assert!(!rel.iter().enumerate().any(|(i, s)| s.starts_with('.') && !(i == 0 && s == ".yunxin")), "{}\n放行了，但落点 {rel:?} 在隐藏文件夹里", show());
            if let Ok(m) = std::fs::metadata(&full) {
                let face = rel.len() >= 3 && rel[0] == ".yunxin" && rel[1] == "faces" && rel.last().unwrap().to_ascii_lowercase().ends_with(".json");
                assert!(m.is_file() && (ext_in(&landed, &[MEDIA_EXT, READ_EXT]) || face), "{}\n放行了，但落点 {} 不是白名单文件", show(), landed.display());
            }
        }
        for p in ["assets/a.mp4", "assets/b.png", "assets/新.mov", "子目录/新.mov", "新.mp4", ".yunxin/matte/k1/still.png", ".yunxin/matte/k1/算.mp4", ".yunxin/faces/f.json", "./assets/a.mp4"] {
            assert!(check_file_in(Some(&draft), p, FileUse::Read).is_ok(), "种子 {seed:#x} 树 {tree}：{p} 不该拦\n树里有：{made:?}");
            plain += 1;
        }
    }
    assert!(ok > 400 && checked == 40 * (160 + TREE_PATHS.len()), "放行 {ok} / 共 {checked}，生成器覆盖不够");
    assert_eq!(plain, 40 * 9);

    let base = tmp();
    let (dangling, missing) = (base.path().join("悬空草稿"), base.path().join("没有的草稿"));
    std::os::unix::fs::symlink(base.path().join("没了"), &dangling).unwrap();
    for p in ["assets/a.mp4", "a.png", ".yunxin/faces/f.json", "子/目录/c.webm"] {
        assert!(check_file_in(Some(&dangling), p, FileUse::Read).is_err(), "草稿目录是悬空软链，{p} 不该放行");
        assert!(check_file_in(Some(&missing), p, FileUse::Read).is_ok(), "草稿目录还没建，{p} 按字面是好的，不该拦");
    }
}

#[test]
fn prop_absolute_paths_and_media_only_reach_visible_whitelisted_files() {
    let base = tmp();
    let root = base.path().canonicalize().unwrap();
    let names = ["a.mp4", "b.MOV", "c.png", "d.txt", "e.cube", "f.srt", "g", "h.JSON", "i.ttf"];
    let mut targets = vec![];
    for d in ["", ".hid/", "sub/"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
        for n in names {
            let f = root.join(format!("{d}{n}"));
            std::fs::write(&f, b"x").unwrap();
            targets.push(f);
        }
    }
    std::fs::create_dir_all(root.join("dir.mp4")).unwrap();
    std::fs::create_dir_all(root.join("links/.hid")).unwrap();
    let mut paths: Vec<PathBuf> = targets.clone();
    for (i, t) in targets.iter().enumerate() {
        for (j, ln) in ["l.mp4", "l.txt", ".hid/l.png", "l.cube"].iter().enumerate() {
            let link = root.join("links").join(ln.replace("l.", &format!("{i}-{j}.")));
            std::os::unix::fs::symlink(t, &link).unwrap();
            paths.push(link);
        }
    }
    std::os::unix::fs::symlink(root.join("nope.mp4"), root.join("links/悬空.mp4")).unwrap();
    std::os::unix::fs::symlink(root.join("dir.mp4"), root.join("links/目录.mp4")).unwrap();
    paths.extend([root.join("links/悬空.mp4"), root.join("links/目录.mp4"), root.join("dir.mp4"), root.join("nope.mp4"), root.join("sub/../c.png"), root.join("./sub/a.mp4")]);
    let mut n = 0;
    for p in &paths {
        let s = p.display().to_string();
        let checks: [(&str, Result<(), Say>, &[&[&str]]); 2] = [("media", media(&json!(s)).map(|_| ()), &[MEDIA_EXT]), ("check_file", check_file(&s, FileUse::Read), &[MEDIA_EXT, READ_EXT])];
        for (who, got, lists) in checks {
            if got.is_err() {
                continue;
            }
            let real = std::fs::canonicalize(p).unwrap_or_else(|_| panic!("{who} 放行了不存在的 {s}"));
            assert!(real.is_file(), "{who} 放行了不是文件的 {s}");
            assert!(ext_in(&real, lists) && ext_in(p, lists), "{who} 放行了扩展名不对的 {s} → {}", real.display());
            assert!(!real.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')), "{who} 放行了隐藏文件夹里的 {s} → {}", real.display());
            n += 1;
        }
        assert!(media(&json!(p.strip_prefix(&root).unwrap().display().to_string())).is_err(), "相对路径不能当素材：{s}");
        let climbing = format!("{}{}", "../".repeat(64), s.trim_start_matches('/'));
        assert!(Path::new(&climbing).exists() == p.exists() && media(&json!(climbing)).is_err(), "相对路径不能当素材：{climbing}");
    }
    for v in [json!(null), json!(3), json!(true), json!([root.join("a.mp4").display().to_string()]), json!({ "path": root.join("a.mp4").display().to_string() })] {
        assert!(media(&v).is_err(), "不是字的不能当素材：{v}");
    }
    for f in ["sub/a.mp4", "sub/b.MOV", "sub/c.png", "a.mp4", "links/2-0.mp4"] {
        let s = root.join(f).display().to_string();
        assert!(media(&json!(s)).is_ok() && check_file(&s, FileUse::Read).is_ok(), "{s} 不该拦");
    }
    for f in ["sub/e.cube", "sub/f.srt", "i.ttf"] {
        assert!(check_file(&root.join(f).display().to_string(), FileUse::Read).is_ok(), "{f} 不该拦");
    }
    assert!(n > 20, "只放行了 {n} 个");
}

#[test]
fn prop_write_targets_are_never_accepted() {
    let d = tmp();
    let seed = 0x0057_0001;
    let mut rng = Rng::new(seed);
    for s in ["out.mp4", "导出/成片.mp4", "a/b/c.mov", " out.mp4 ", "x.srt", ".yunxin/faces/a.json", "../x.mp4", "/tmp/x.mp4"] {
        assert!(check_file(s, FileUse::Write).is_err(), "写 {s:?} 该拦");
        assert!(check_file_in(Some(d.path()), s, FileUse::Write).is_err(), "写 {s:?} 该拦（有草稿）");
    }
    for s in ["out.mp4", "导出/成片.mp4", "a/b/c.mov"] {
        assert!(check_file(s, FileUse::Read).is_ok(), "读 {s:?} 本来该过");
    }
    let chars: Vec<char> = "ab/.\\~:导出 \t\n-_x1".chars().collect();
    for case in 0..5000 {
        let s: String = (0..rng.below(8)).map(|_| rng.pick(&chars)).collect();
        let want_ok = s.trim().is_empty();
        assert_eq!(check_file(&s, FileUse::Write).is_ok(), want_ok, "种子 {seed:#x} 第 {case} 条 {s:?}");
        assert_eq!(check_file_in(Some(d.path()), &s, FileUse::Write).is_ok(), want_ok, "种子 {seed:#x} 第 {case} 条 {s:?}");
    }
}


fn place(schema_path: &[String], leaf: Value) -> Value {
    match schema_path.split_first() {
        None => leaf,
        Some((h, rest)) if h == "properties" => json!({ rest[0].clone(): place(&rest[1..], leaf) }),
        Some((h, rest)) if h == "items" => json!([place(rest, leaf)]),
        Some((h, _)) => panic!("没见过的输入写法 {h}"),
    }
}

fn x_files(schema: &Value, at: Vec<String>, out: &mut Vec<(Vec<String>, String)>) {
    if let Some(how) = schema["x-file"].as_str() {
        out.push((at.clone(), how.to_string()));
    }
    for (k, s) in schema["properties"].as_object().into_iter().flatten() {
        let mut a = at.clone();
        a.extend(["properties".to_string(), k.clone()]);
        x_files(s, a, out);
    }
    if schema["items"].is_object() {
        let mut a = at;
        a.push("items".into());
        x_files(&schema["items"], a, out);
    }
}

#[test]
fn prop_every_declared_engine_file_input_is_checked() {
    let w = world();
    let rec = Arc::new(Rec::new(&w.draft));
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
    let rt = rt();
    let mut marks = vec![];
    for a in engine_actions() {
        let mut here = vec![];
        x_files(&a.input, vec![], &mut here);
        marks.extend(here.into_iter().map(|(p, how)| (a.id.clone(), p, how)));
    }
    assert_eq!(marks.len(), 16, "inputs.json 里 x-file 的数目变了：{marks:?}");
    let bad = w.bad_any();
    let mut n = 0;
    for (id, at, how) in &marks {
        let vals: Vec<String> = if how == "write" { vec!["导出/a.mp4".into(), "a.xml".into(), w.outside.join("a.mp4").display().to_string()] } else { bad.clone() };
        for v in vals {
            let input = place(at, json!(v));
            let before = rec.ran.lock().unwrap().len();
            let (failed, text) = call(&rt, &tools, "jianji_run", json!({ "name": id, "input": input }));
            assert!(failed && file_check_said(&text) && rec.ran.lock().unwrap().len() == before, "{id} {at:?}（{how}）放了 {v:?} 该拦没拦：{text}");
            n += 1;
        }
    }
    assert!(n > 250, "只试了 {n} 个");

    for effects in ["spend", "send"] {
        let table: Vec<Action> = engine_actions().into_iter().map(|a| Action { effects: effects.into(), ..a }).collect();
        let rec = Arc::new(Rec::with_actions(&w.draft, table));
        let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
        for (id, at, how) in &marks {
            let v = if how == "write" { "导出/a.mp4" } else { "../a.mp4" };
            let (failed, text) = call(&rt, &tools, "jianji_run", json!({ "name": id, "input": place(at, json!(v)) }));
            assert!(failed && file_check_said(&text) && !text.contains("_confirmed") && rec.ran.lock().unwrap().is_empty(), "{id} {at:?}（{effects}，没确认）放了 {v:?}：该先说路径不行：{text}");
            let (failed, text) = call(&rt, &tools, "jianji_run", json!({ "name": id, "input": place(at, json!("")) }));
            assert!(failed && text.contains("_confirmed") && rec.ran.lock().unwrap().is_empty(), "{id}（{effects}，没确认）路径没问题时该先问用户：{text}");
        }
    }
}

#[test]
fn prop_declared_files_collects_exactly_marked_strings() {
    fn schema(rng: &mut Rng, depth: usize) -> Value {
        let mut s = match if depth >= 3 { 0 } else { rng.below(3) } {
            0 => json!({ "type": "string" }),
            1 => {
                let props: serde_json::Map<String, Value> = (0..rng.below(4)).map(|i| (format!("k{i}"), schema(rng, depth + 1))).collect();
                json!({ "type": "object", "properties": props })
            }
            _ => json!({ "type": "array", "items": schema(rng, depth + 1) }),
        };
        match rng.below(4) {
            0 => s["x-file"] = json!("read"),
            1 => s["x-file"] = json!("write"),
            _ => {}
        }
        s
    }
    fn value(rng: &mut Rng, s: &Value, want: &mut Vec<(String, FileUse)>) -> Value {
        let how = match s["x-file"].as_str() {
            Some("read") => Some(FileUse::Read),
            Some("write") => Some(FileUse::Write),
            _ => None,
        };
        let strings = ["a.png", "/etc/hosts", "x\ny.mp4", "", "多\r\n行\n", "../a"];
        let v = if s["type"] == "string" || rng.coin(15) {
            match rng.below(6) {
                0 => json!(3),
                1 => json!(null),
                _ => json!(rng.pick(&strings)),
            }
        } else if s["type"] == "object" {
            let mut m = serde_json::Map::new();
            for (k, sub) in s["properties"].as_object().unwrap() {
                if rng.coin(80) {
                    m.insert(k.clone(), value(rng, sub, want));
                }
            }
            if rng.coin(30) {
                m.insert("extra".into(), json!("/etc/passwd"));
            }
            Value::Object(m)
        } else {
            Value::Array((0..rng.below(3)).map(|_| value(rng, &s["items"], want)).collect())
        };
        if let (Some(how), Value::String(t)) = (how, &v) {
            want.extend(t.lines().map(|l| (l.to_string(), how)));
        }
        v
    }
    let seed = 0xDEC1_0001;
    let mut rng = Rng::new(seed);
    for case in 0..5000 {
        let s = schema(&mut rng, 0);
        let mut want = vec![];
        let v = value(&mut rng, &s, &mut want);
        let mut got = vec![];
        declared_files(&s, &v, &mut got);
        let key = |x: &(String, FileUse)| (x.0.clone(), x.1 == FileUse::Write);
        let (mut a, mut b): (Vec<_>, Vec<_>) = (got.iter().map(key).collect(), want.iter().map(key).collect());
        a.sort();
        b.sort();
        assert_eq!(a, b, "种子 {seed:#x} 第 {case} 组\n写法 {s}\n值 {v}");
    }
}

fn args_for(tool: &str) -> Vec<Value> {
    match tool {
        "jianji_timeline" => vec![json!({ "ops": [{ "op": "split", "clip": "c1", "at": 1 }] }), json!({ "ops": [{ "op": "set", "clip": "c1", "path": "/visual/opacity", "value": 0.5 }] })],
        "jianji_open" => vec![json!({}), json!({ "new_name": "新" })],
        "jianji_run" => vec![json!({ "name": "yunxin.beats", "input": {} }), json!({ "name": "yunxin.duck" })],
        "jianji_job" => vec![json!({ "id": "j1" }), json!({ "id": "j999" })],
        "jianji_look" => vec![json!({ "times": [1] }), json!({})],
        "jianji_voice" => vec![json!({ "text": "你好" }), json!({})],
        _ => vec![json!({}), json!({ "project": "草稿" })],
    }
}

#[test]
fn prop_b109_refused_gate_blocks_every_tool() {
    let d = tmp();
    let rec = Arc::new(Rec::new(d.path()));
    rec.gate_ok.store(false, SeqCst);
    let tools = Tools::with_wait(rec.clone(), Edition { customer: true }, Duration::from_secs(10));
    let rt = rt();
    let mut n = 0;
    for t in tool_list() {
        for args in args_for(&t.name) {
            let (failed, text) = call(&rt, &tools, &t.name, args.clone());
            let ok_text = text.contains("编辑器已拒绝访问") || (t.name == "jianji_job" && text.contains("这个号"));
            assert!(failed && ok_text, "{} {args} 该拦没拦：{text}", t.name);
            assert_eq!(rec.work.load(SeqCst), 0, "{} {args} 被拦了还叫了软件", t.name);
            n += 1;
        }
    }
    assert_eq!(n, 32);
    assert_eq!(rec.gate_hits.load(SeqCst), 30, "每个要干活的调用都该问一次能不能用");
}

#[test]
fn prop_b109_gate_sequence_matches_model() {
    let seed = 0xB109_0002;
    let mut rng = Rng::new(seed);
    let d = tmp();
    let rt = rt();
    let names: Vec<String> = tool_list().into_iter().map(|t| t.name.to_string()).filter(|n| n != "jianji_job").collect();
    for case in 0..300 {
        let rec = Arc::new(Rec::new(d.path()));
        let tools = Tools::with_wait(rec.clone(), Edition { customer: true }, Duration::from_secs(10));
        let (mut open, mut hits) = (false, 0);
        let mut log = vec![];
        for _ in 0..1 + rng.below(8) {
            let name = rng.pick(&names);
            let args = rng.pick(&args_for(&name));
            let says_ok = rng.coin(40);
            rec.gate_script.lock().unwrap().push_back(says_ok);
            let work0 = rec.work.load(SeqCst);
            let (failed, text) = call(&rt, &tools, &name, args);
            let worked = rec.work.load(SeqCst) > work0;
            log.push(format!("{name} 软件说{}", if says_ok { "行" } else { "不行" }));
            let show = || format!("种子 {seed:#x} 第 {case} 组：{log:?}");
            if open {
                rec.gate_script.lock().unwrap().pop_back();
                assert!(worked && !text.contains("编辑器已拒绝访问"), "{}\n已经问出能用，一分钟内不该再拦：{text}", show());
            } else {
                hits += 1;
                if says_ok {
                    open = true;
                    assert!(worked, "{}\n软件说行了却没干活：{text}", show());
                } else {
                    assert!(failed && text.contains("编辑器已拒绝访问") && !worked, "{}\n软件说不行却放过去了：{text}", show());
                }
            }
            assert_eq!(rec.gate_hits.load(SeqCst), hits, "{}\n问软件的次数不对", show());
        }
    }
}


#[test]
fn prop_clean_never_leaks_a_long_secret() {
    let seed = 0xC1EA_0001;
    let mut rng = Rng::new(seed);
    let key_chars: Vec<char> = "abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ0123456789-_.".chars().collect();
    let text_chars: Vec<char> = "ab 1&?=/\"'<>\n\t云鑫😀é-key".chars().collect();
    for case in 0..20_000 {
        let mut secrets: Vec<String> = (0..1 + rng.below(4)).map(|_| (0..rng.pick(&[3usize, 7, 8, 9, 16, 32, 64])).map(|_| rng.pick(&key_chars)).collect()).collect();
        let first: Vec<char> = secrets[0].chars().collect();
        if rng.coin(30) && first.len() > 10 {
            let a = rng.below(first.len() - 9);
            secrets.push(first[a..a + 8 + rng.below(first.len() - a - 8)].iter().collect());
        }
        if rng.coin(10) {
            secrets.push(secrets[0].clone());
        }
        if rng.coin(50) {
            secrets.reverse();
        }
        let mut text = String::new();
        for _ in 0..rng.below(6) {
            let filler: String = (0..rng.below(10)).map(|_| rng.pick(&text_chars)).collect();
            text.push_str(&filler);
            match rng.below(4) {
                0 => text.push_str(&rng.pick(&secrets)),
                1 => text.push_str(&format!("{}key={}", rng.pick(&["?", "&", ""]), rng.pick(&secrets))),
                _ => {}
            }
        }
        let out = clean(&text, &secrets);
        for s in secrets.iter().filter(|s| s.chars().count() >= 8) {
            assert!(!out.contains(s.as_str()), "种子 {seed:#x} 第 {case} 组：钥匙 {s:?} 没打掉\n原文 {text:?}\n钥匙 {secrets:?}\n结果 {out:?}");
        }
        assert_eq!(clean(&out, &secrets), out, "种子 {seed:#x} 第 {case} 组：打两遍不一样\n原文 {text:?}");
    }
}

#[test]
fn prop_clean_masks_key_query_values() {
    let seed = 0xC1EA_0002;
    let mut rng = Rng::new(seed);
    let val_chars: Vec<char> = "ABCxyz0189-_.%~+/:".chars().collect();
    for case in 0..5000 {
        let v: String = std::iter::once('Q').chain((0..6 + rng.below(20)).map(|_| rng.pick(&val_chars))).chain(std::iter::once('Z')).collect();
        let lead = rng.pick(&["https://a.cn/x", "看这里 https://b.cn/v1/m", "", "\"url\":\"https://c.cn/p"]);
        let sep = rng.pick(&["?", "&"]);
        let tail = rng.pick(&["", "&b=1", " 后面的字", "\"", "<br>", "\n下一行"]);
        let text = format!("{lead}{sep}key={v}{tail}");
        let out = clean(&text, &[]);
        assert!(!out.contains(&v) && out.contains(&format!("{sep}key=***")), "种子 {seed:#x} 第 {case} 组：{text:?} → {out:?}");
        assert_eq!(out, format!("{lead}{sep}key=***{tail}"), "种子 {seed:#x} 第 {case} 组：只该打掉值，前后的字原样：{text:?}");
        let empty = format!("{lead}{sep}key={tail}");
        assert_eq!(clean(&empty, &[]), empty, "种子 {seed:#x} 第 {case} 组：值是空的没什么可打");
        let plain = format!("{lead}?monkey={v}{tail}");
        assert_eq!(clean(&plain, &[]), plain, "种子 {seed:#x} 第 {case} 组：不是 key 参数的不该动");
    }
}

fn mask_keys_model(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let stop = |c: char| c == '&' || c.is_whitespace() || "\"'<>".contains(c);
    let (mut out, mut i) = (String::new(), 0);
    while i < cs.len() {
        if !(cs[i..].starts_with(&['k', 'e', 'y', '=']) && i > 0 && matches!(cs[i - 1], '?' | '&')) {
            out.push(cs[i]);
            i += 1;
            continue;
        }
        out.push_str("key=");
        i += 4;
        let end = (i..cs.len()).find(|j| stop(cs[*j])).unwrap_or(cs.len());
        if end > i {
            out.push_str("***");
        }
        i = end;
    }
    out
}

#[test]
fn prop_clean_matches_reference_model() {
    let seed = 0xC1EA_0003;
    let mut rng = Rng::new(seed);
    let tokens = ["?", "&", "key=", "key=", "key", "=", "monkey=", "api_key=", "KEY=", " ", "\"", "'", "<", ">", "\n", "\t", "abc", "云鑫", "😀", "%2F", "k", "e", "y", "*"];
    let key_chars: Vec<char> = "abcXYZ019-_云".chars().collect();
    let (mut masked, mut same, mut short_kept) = (0, 0, 0);
    for case in 0..20_000 {
        let secrets: Vec<String> = (0..rng.below(4)).map(|_| (0..rng.pick(&[1usize, 3, 7, 8, 9, 20])).map(|_| rng.pick(&key_chars)).collect()).collect();
        let mut text = String::new();
        for _ in 0..rng.below(12) {
            if !secrets.is_empty() && rng.coin(20) {
                text.push_str(&rng.pick(&secrets));
            } else {
                text.push_str(rng.pick(&tokens));
            }
        }
        let mut want = mask_keys_model(&text);
        for s in secrets.iter().filter(|s| s.chars().count() >= 8) {
            want = want.replace(s.as_str(), "***");
        }
        let got = clean(&text, &secrets);
        assert_eq!(got, want, "种子 {seed:#x} 第 {case} 组\n原文 {text:?}\n钥匙 {secrets:?}");
        if got == text {
            same += 1;
            short_kept += usize::from(secrets.iter().any(|s| s.chars().count() < 8 && s.chars().count() > 1 && text.contains(s.as_str())));
        } else {
            masked += 1;
        }
    }
    assert!(masked > 3000 && same > 3000 && short_kept > 500, "打了 {masked}、没动 {same}、短钥匙留着 {short_kept}，生成器覆盖不够");
}


#[test]
fn prop_project_named_never_guesses() {
    let seed = 0x9A3E_0001;
    let mut rng = Rng::new(seed);
    let names = ["春节活动", "春节", "活动", "Spring Sale", "spring", "新草稿", "新草稿", "p3", "口播 1", "口播 12"];
    for case in 0..20_000 {
        let list: Vec<Project> = (0..rng.below(6)).map(|i| Project { id: format!("p{i}"), name: rng.pick(&names).into(), path: "/x".into(), opened_at: i as i64, duration: None }).collect();
        let raw = match rng.below(4) {
            0 => format!("p{}", rng.below(7)),
            1 => rng.pick(&names).to_string(),
            2 => rng.pick(&["节", "SPRING", "口播", "草稿", "没有的"]).to_string(),
            _ => format!("  {}  ", rng.pick(&names)),
        };
        let q = raw.trim();
        let exact: Vec<&Project> = list.iter().filter(|p| p.id == q || p.name == q).collect();
        let near: Vec<&Project> = list.iter().filter(|p| p.name.to_lowercase().contains(&q.to_lowercase())).collect();
        let show = || format!("种子 {seed:#x} 第 {case} 组：找 {raw:?}\n列表 {list:?}");
        match (&exact[..], project_named(&list, &raw)) {
            ([first, ..], Ok(p)) => assert_eq!(p.id, first.id, "{}\n有一字不差的，该取排在前面的那个", show()),
            ([], Ok(p)) => assert!(near.len() == 1 && p.id == near[0].id, "{}\n没有一字不差的，却挑了 {}", show(), p.id),
            ([_, ..], Err(e)) => panic!("{}\n有一字不差的却报错：{e}", show()),
            ([], Err(_)) => assert!(near.len() != 1, "{}\n只有一个像的却报错", show()),
        }
    }
}


#[test]
fn prop_notes_are_trimmed_to_20_chars_and_match_ops() {
    let seed = 0x0A7E_0001;
    let mut rng = Rng::new(seed);
    let d = tmp();
    let rec = Arc::new(Rec::new(d.path()));
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
    let rt = rt();
    let chars: Vec<char> = " 口误重说停顿太长ab😀\t\n".chars().collect();
    for case in 0..800 {
        let n_ops = 1 + rng.below(4);
        let ops: Vec<Value> = (0..n_ops).map(|i| json!({ "op": "split", "clip": "c1", "at": 1000 * (i + 1) })).collect();
        let n_notes = match rng.below(4) {
            0 => None,
            1 => Some(rng.below(6)),
            _ => Some(n_ops),
        };
        let notes: Option<Vec<String>> = n_notes.map(|k| (0..k).map(|_| (0..rng.below(40)).map(|_| rng.pick(&chars)).collect()).collect());
        let mut args = json!({ "ops": ops });
        if let Some(ns) = &notes {
            args["notes"] = json!(ns);
        }
        let before = rec.applied.load(SeqCst);
        let (failed, text) = call(&rt, &tools, "jianji_timeline", args);
        let show = || format!("种子 {seed:#x} 第 {case} 组：{n_ops} 步，理由 {notes:?}");
        match &notes {
            Some(ns) if ns.len() != n_ops => assert!(failed && rec.applied.load(SeqCst) == before, "{}\n理由数不对该拦：{text}", show()),
            _ => {
                assert!(!failed, "{}\n{text}", show());
                let got = rec.notes.lock().unwrap().last().unwrap().clone();
                let want: Vec<String> = notes.clone().unwrap_or_default().iter().map(|t| t.trim().chars().take(20).collect()).collect();
                assert_eq!(got, want, "{}", show());
            }
        }
    }
}

#[test]
fn prop_job_table_keeps_the_newest_30() {
    let d = tmp();
    let rt = rt();
    for n in [1usize, 29, 30, 31, 45, 80] {
        let rec = Arc::new(Rec::new(d.path()));
        let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
        for _ in 0..n {
            assert!(!call(&rt, &tools, "jianji_brief", json!({})).0);
        }
        for k in 1..=n {
            let (failed, text) = call(&rt, &tools, "jianji_job", json!({ "id": format!("j{k}") }));
            let kept = k + 30 > n;
            assert_eq!(!failed, kept, "做了 {n} 件，第 j{k} 号 {}：{text}", if kept { "该在" } else { "该没了" });
        }
    }
    let rec = Arc::new(Rec::new(d.path()));
    *rec.slow_note.lock().unwrap() = Some(("慢慢画".into(), Duration::ZERO));
    rec.hold.store(true, SeqCst);
    let _release = Release(rec.clone());
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_millis(5));
    for k in 1..=35 {
        let (failed, text) = call(&rt, &tools, "jianji_export", json!({}));
        assert!(!failed && text.contains("还在做") && text.contains(&format!("id 是 j{k}，")), "第 {k} 件：{text}");
    }
    for k in 1..=35 {
        let (failed, text) = call(&rt, &tools, "jianji_job", json!({ "id": format!("j{k}") }));
        assert!(!failed && text.contains("还在做"), "35 件都卡着没做完，j{k} 该还认得、还在做：{text}");
    }
}

#[test]
fn prop_still_working_reply_masks_the_progress_note() {
    let d = tmp();
    let rt = rt();
    let url_key = "Q1w2e3r4t5Z";
    for wrap in ["{s}", "连 https://a.cn/v1?key={k} 没连上", "用 {s} 配音，网址 https://b.cn/x?a=1&key={k}", "{s}{s}"] {
        let rec = Arc::new(Rec::new(d.path()));
        let note = wrap.replace("{s}", REC_SECRET).replace("{k}", url_key);
        *rec.slow_note.lock().unwrap() = Some((note.clone(), Duration::from_millis(1000)));
        let tools = Tools::with_wait(rec.clone(), ME, Duration::from_millis(350));
        let (failed, mut text) = call(&rt, &tools, "jianji_export", json!({}));
        assert!(!failed && text.contains("还在做") && text.contains("j1"), "进度 {note:?}\n回话 {text}");
        let mut masked = 0;
        for _ in 0..100 {
            assert!(!text.contains(REC_SECRET) && !text.contains(url_key), "进度里的钥匙漏出去了：进度 {note:?}\n回话 {text}");
            if !text.contains("还在做") {
                break;
            }
            masked += usize::from(text.contains("***"));
            text = call(&rt, &tools, "jianji_job", json!({ "id": "j1" })).1;
        }
        assert!(text.contains("导出好了") && masked > 0, "接着等没等到结果，或者没有一次回话带着打过码的进度（{masked} 次）：{text}");
    }
}


#[test]
fn counterexample_deep_compound_set_path_skips_the_file_check() {
    for k in 0..=40 {
        let path = format!("{}/source/path", "/source/tracks/0/clips/0".repeat(k));
        let got = op_files(&[json!({ "op": "set", "clip": "c1", "path": path, "value": "/etc/hosts" })]);
        assert!(got.contains(&"/etc/hosts".to_string()), "套 {k} 层复合片段的 set 没挑出文件：{got:?}");
    }
}

#[test]
fn counterexample_template_apply_media_object_form_is_not_checked() {
    let w = world();
    let rec = Arc::new(Rec::new(&w.draft));
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
    let rt = rt();
    let schema = engine_actions().into_iter().find(|a| a.id == "yunxin.template-apply").unwrap().input;
    for bad in w.bad_any() {
        let input = json!({ "template": "x", "fill": { "media": [{ "path": bad }] } });
        let mut found = vec![];
        declared_files(&schema, &input, &mut found);
        let (failed, text) = call(&rt, &tools, "jianji_run", json!({ "name": "yunxin.template-apply", "input": input }));
        assert!(failed && !found.is_empty(), "fill.media [{{path: {bad:?}}}] 没拦（声明里挑出 {found:?}）：{text}");
    }
    let input = json!({ "template": "x", "fill": { "media": ["a.jpg", { "path": "b.mp4", "video": true, "secs": 1 }] } });
    let mut found = vec![];
    declared_files(&schema, &input, &mut found);
    assert_eq!(found, [("a.jpg".into(), FileUse::Read), ("b.mp4".into(), FileUse::Read)]);
    let (failed, text) = call(&rt, &tools, "jianji_run", json!({ "name": "template-apply", "input": input }));
    assert!(!failed, "{text}");
}

#[test]
fn action_file_names_follow_the_engine() {
    let w = world();
    let rec = Arc::new(Rec::new(&w.draft));
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(10));
    let rt = rt();
    for (name, input) in [
        ("caption-import", json!({ "path": "a.srt\nb.srt" })),
        ("template-apply", json!({ "fill": { "media": [{ "path": "a.png\nb.png" }] } })),
        ("make-film", json!({ "photos": [" ../b.png"] })),
        ("make-film", json!({ "photos": [{ "path": " 偷链.png" }] })),
        ("make-film", json!({ "logo": " 外链目录/ok.png" })),
    ] {
        let (failed, text) = call(&rt, &tools, "jianji_run", json!({ "name": name, "input": input }));
        assert!(failed && rec.ran.lock().unwrap().is_empty(), "{name}: {text}");
    }
    let (failed, text) = call(&rt, &tools, "jianji_run", json!({ "name": "make-film", "input": { "photos": " a.png \n b.png " } }));
    assert!(!failed, "{text}");
}

#[test]
fn counterexample_checked_name_differs_from_the_name_the_app_opens() {
    let w = world();
    let mut leaked = vec![];
    for name in ["a\\b.png", " x.png", "x.png ", "   ", "\t"] {
        let link = w.draft.join(name);
        std::os::unix::fs::symlink(w.outside.join("ok.png"), &link).unwrap();
        let opened = std::fs::canonicalize(&link).unwrap();
        let ok = check_file_in(Some(&w.draft), name, FileUse::Read).is_ok();
        std::fs::remove_file(&link).unwrap();
        if ok {
            leaked.push(format!("{name:?} → {}", opened.display()));
        }
    }
    assert!(leaked.is_empty(), "这几个名字放行了，软件实际打开的是草稿外的文件：{leaked:#?}");
}

#[test]
fn counterexample_deep_compound_set_crashes_the_editor() {
    let d = tmp();
    let fake = Arc::new(fake::Fake::new(d.path().to_path_buf()));
    let tools = Tools::with_wait(fake.clone(), ME, Duration::from_secs(30));
    let rt = rt();
    let depth: usize = std::env::var("YUNXIN_PROPS_DEPTH").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    let mut cur = "c1".to_string();
    for i in 0..depth {
        let id = format!("k{i}");
        let (failed, text) = call(&rt, &tools, "jianji_timeline", json!({ "ops": [{ "op": "make_compound", "clips": [cur], "id": id }] }));
        assert!(!failed, "{text}");
        cur = id;
    }
    let path = format!("{}/name", "/source/tracks/0/clips/0".repeat(depth));
    let (failed, text) = call(&rt, &tools, "jianji_timeline", json!({ "ops": [{ "op": "set", "clip": cur, "path": path, "value": "最里面" }] }));
    assert!(!failed, "{text}");
}

#[test]
fn counterexample_progress_text_is_not_masked() {
    let d = tmp();
    let rec = Arc::new(Rec::new(d.path()));
    *rec.slow_note.lock().unwrap() = Some((format!("连 https://a.cn/v1?key=Q1w2e3r4t5 没连上，用的 {REC_SECRET}"), Duration::from_millis(5600)));
    let tools = Tools::with_wait(rec.clone(), ME, Duration::from_secs(20));
    let said = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = said.clone();
    let r = rt().block_on(tools.call("jianji_export", json!({}), move |t| sink.lock().unwrap().push(t))).unwrap();
    assert!(r.is_error != Some(true));
    let said = said.lock().unwrap().clone();
    assert!(!said.is_empty(), "5 秒多了一次进度都没报");
    for t in &said {
        assert!(!t.contains(REC_SECRET) && !t.contains("Q1w2e3r4t5"), "报出去的进度里有钥匙：{t}");
    }
}

#[test]
fn counterexample_deep_compound_draft_saves_but_cannot_be_reopened() {
    let d = tmp();
    let fake = Arc::new(fake::Fake::new(d.path().to_path_buf()));
    let tools = Tools::with_wait(fake.clone(), ME, Duration::from_secs(30));
    let rt = rt();
    let mut cur = "c1".to_string();
    for depth in 1..=28 {
        let id = format!("k{depth}");
        let (failed, text) = call(&rt, &tools, "jianji_timeline", json!({ "ops": [{ "op": "make_compound", "clips": [cur], "id": id }] }));
        assert!(!failed, "{text}");
        cur = id;
        let saved = fake.draft.lock().unwrap().project.to_json();
        let size = saved.len();
        let reopened = std::thread::Builder::new().stack_size(256 << 20).spawn(move || yunxin_core::Project::from_json(&saved).map(|_| ()).map_err(|e| e.message)).unwrap().join().unwrap();
        assert!(reopened.is_ok(), "套了 {depth} 层复合片段的草稿存得下（{size} 字节），再读就读不回来了：{}", reopened.unwrap_err());
    }
}
