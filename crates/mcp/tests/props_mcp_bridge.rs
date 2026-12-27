#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yunxin_mcp::bridge::{self, BridgeEditor, BridgeInfo, BRIDGE_FILE};
use yunxin_mcp::editor::say;
use yunxin_mcp::tools::Tools;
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
}

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("yx").tempdir().unwrap()
}

#[derive(Default)]
struct Echo {
    hits: AtomicUsize,
    echo: Mutex<String>,
    hold: AtomicBool,
    exporting: AtomicUsize,
}

impl Editor for Echo {
    fn secrets(&self) -> Vec<String> {
        vec!["进度里不显示这一段".into()]
    }
    fn projects(&self) -> Result<Vec<Project>, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(vec![Project { id: "p1".into(), name: format!("工程 {}", self.echo.lock().unwrap()), path: "/x".into(), opened_at: 1, duration: None }])
    }
    fn create(&self, name: &str) -> Result<Project, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(Project { id: "p2".into(), name: name.into(), path: "/x".into(), opened_at: 2, duration: None })
    }
    fn open(&self, _: &str) -> Result<(), Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(())
    }
    fn import(&self, _: &str, f: &[String]) -> Result<Vec<String>, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(f.to_vec())
    }
    fn brief(&self, project: &str) -> Result<Reply, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(Reply::lines([format!("工程 {project}"), self.echo.lock().unwrap().clone()]))
    }
    fn apply(&self, _: &str, _: &[yunxin_core::Op], _: &[String]) -> Result<Reply, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(Reply::default())
    }
    fn undo(&self, _: &str, _: bool) -> Result<Reply, Say> {
        self.hits.fetch_add(1, SeqCst);
        say(format!("撤不了：{}", self.echo.lock().unwrap()))
    }
    fn export(&self, project: &str, _: &ExportSpec, note: &Note) -> Result<Reply, Say> {
        self.hits.fetch_add(1, SeqCst);
        self.exporting.fetch_add(1, SeqCst);
        let mut i = 0;
        while i < 3 || self.hold.load(SeqCst) {
            note.set(format!("{project} 画到第 {i} 帧"));
            std::thread::sleep(Duration::from_millis(70));
            i += 1;
        }
        self.exporting.fetch_sub(1, SeqCst);
        Ok(Reply::lines([format!("导出好了 {project}")]))
    }
    fn frames(&self, _: &str, t: &[f64]) -> Result<Vec<Vec<u8>>, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(vec![vec![1, 2, 3]; t.len()])
    }
    fn actions(&self) -> Result<Vec<Action>, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(vec![])
    }
    fn run(&self, _: &str, _: &str, _: &Value, _: bool, _: &Note) -> Result<Reply, Say> {
        self.hits.fetch_add(1, SeqCst);
        Ok(Reply::default())
    }
}

fn ask_raw(info: &BridgeInfo, line: &str) -> Vec<String> {
    let mut s = std::os::unix::net::UnixStream::connect(&info.socket).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(line.as_bytes()).unwrap();
    s.write_all(b"\n").unwrap();
    BufReader::new(s).lines().map(|l| l.unwrap()).collect()
}

#[test]
fn prop_bridge_ignores_every_wrong_key() {
    let d = tmp();
    let ed = Arc::new(Echo::default());
    let handle = bridge::serve(ed.clone(), &d.path().join("data")).unwrap();
    let info = handle.info().clone();
    let token = info.token.clone();
    let mut guesses: Vec<Value> = vec![];
    let hex = "0123456789abcdef";
    for i in 0..token.len() {
        for c in hex.chars().filter(|c| *c != token.as_bytes()[i] as char) {
            let mut t = token.clone().into_bytes();
            t[i] = c as u8;
            guesses.push(json!(String::from_utf8(t).unwrap()));
        }
    }
    for len in 0..token.len() {
        guesses.push(json!(&token[..len]));
    }
    for c in hex.chars() {
        guesses.push(json!(format!("{token}{c}")));
    }
    guesses.extend([json!(token.to_uppercase()), json!(format!(" {token}")), json!(format!("{token} ")), json!(null), json!(1), json!([token.clone()]), json!({ "token": token.clone() })]);
    let mut n = 0;
    for g in &guesses {
        let lines = ask_raw(&info, &json!({ "token": g, "method": "projects", "params": {} }).to_string());
        assert_eq!(lines.len(), 1, "钥匙 {g}：{lines:?}");
        assert_eq!(serde_json::from_str::<Value>(&lines[0]).unwrap(), json!({ "error": "钥匙不对" }), "钥匙 {g}");
        n += 1;
    }
    for raw in [json!({ "method": "projects" }).to_string(), json!({ "key": token.clone(), "method": "projects" }).to_string(), "[1]".into(), "\"x\"".into(), "null".into()] {
        let lines = ask_raw(&info, &raw);
        assert_eq!(lines, [json!({ "error": "钥匙不对" }).to_string()], "{raw}");
        n += 1;
    }
    for raw in ["不是 JSON", "{", ""] {
        let lines = ask_raw(&info, raw);
        assert_eq!(lines, [json!({ "error": "请求看不懂" }).to_string()], "{raw:?}");
        n += 1;
    }
    assert_eq!(ed.hits.load(SeqCst), 0, "钥匙不对还让软件干了活");
    let ok = ask_raw(&info, &json!({ "token": token, "method": "projects", "params": {} }).to_string());
    assert!(ok.len() == 1 && ok[0].starts_with("{\"ok\":"), "{ok:?}");
    assert_eq!(ed.hits.load(SeqCst), 1);
    assert!(n > 64 * 15 + 64, "只试了 {n} 种");
}

fn expected(method: &str, p: &Value) -> (bool, usize) {
    fn has<T: serde::de::DeserializeOwned>(p: &Value, k: &str) -> bool {
        p.get(k).is_some_and(|v| serde_json::from_value::<T>(v.clone()).is_ok())
    }
    let project = has::<String>(p, "project");
    let notes_ok = p.get("notes").is_none_or(|n| n.is_null()) || has::<Vec<String>>(p, "notes");
    let (ok, reaches) = match method {
        "ping" | "gate" => (true, false),
        "projects" | "actions" => (true, true),
        "create" => (has::<String>(p, "name"), has::<String>(p, "name")),
        "open" | "brief" => (project, project),
        "undo" => (false, project),
        "import" => (project && has::<Vec<String>>(p, "files"), project && has::<Vec<String>>(p, "files")),
        "apply" => (project && notes_ok && has::<Vec<yunxin_core::Op>>(p, "ops"), project && notes_ok && has::<Vec<yunxin_core::Op>>(p, "ops")),
        "export" => (project && has::<ExportSpec>(p, "spec"), project && has::<ExportSpec>(p, "spec")),
        "frames" => (project && has::<Vec<f64>>(p, "times"), project && has::<Vec<f64>>(p, "times")),
        "run" => (project && has::<String>(p, "name"), project && has::<String>(p, "name")),
        _ => (false, false),
    };
    (ok, usize::from(reaches))
}

#[test]
fn prop_bridge_reply_framing() {
    let d = tmp();
    let ed = Arc::new(Echo::default());
    let handle = bridge::serve(ed.clone(), &d.path().join("data")).unwrap();
    let info = handle.info().clone();
    let seed = 0xB41D_0002;
    let mut rng = Rng::new(seed);
    let methods = ["ping", "projects", "create", "open", "import", "brief", "apply", "undo", "export", "frames", "actions", "run", "gate", "没有这个", "", "Ping", "projects "];
    let split = json!([{ "op": "split", "clip": "c1", "at": 1 }]);
    let params = [
        json!({}),
        json!({ "project": "p1" }),
        json!({ "project": 3 }),
        json!({ "name": "新" }),
        json!({ "project": "p1", "files": ["a"] }),
        json!({ "project": "p1", "files": "a" }),
        json!({ "project": "p1", "files": [1] }),
        json!({ "project": "p1", "ops": split, "notes": ["x"] }),
        json!({ "project": "p1", "ops": split, "notes": null }),
        json!({ "project": "p1", "ops": split }),
        json!({ "project": "p1", "ops": split, "notes": "x" }),
        json!({ "project": "p1", "ops": split, "notes": [1] }),
        json!({ "ops": split }),
        json!({ "project": "p1", "ops": [{ "op": "不存在" }] }),
        json!({ "project": "p1", "ops": { "op": "split" } }),
        json!({ "project": "p1", "spec": {} }),
        json!({ "project": "p1", "spec": { "from": 1.0, "to": 2.5, "fps": 30, "uhd": true } }),
        json!({ "project": "p1", "spec": { "fps": "x" } }),
        json!({ "project": "p1", "spec": null }),
        json!({ "spec": {} }),
        json!({ "project": "p1", "times": [1.0, 2.0] }),
        json!({ "project": "p1", "times": ["x"] }),
        json!({ "project": "p1", "times": 1 }),
        json!({ "project": "p1", "name": "yunxin.x", "input": {} }),
        json!({ "project": "p1", "name": 7 }),
        json!({ "project": ["p1"], "name": "yunxin.x" }),
        json!(null),
        json!([1]),
        json!("p1"),
    ];
    let (mut notes, mut errors, mut oks, mut seen) = (0, 0, 0, std::collections::BTreeSet::new());
    for case in 0..500 {
        let (m, p) = if case < methods.len() * params.len() { (methods[case % methods.len()], params[case / methods.len()].clone()) } else { (rng.pick(&methods), rng.pick(&params)) };
        let (want_ok, want_hits) = expected(m, &p);
        let hits0 = ed.hits.load(SeqCst);
        let lines = ask_raw(&info, &json!({ "token": info.token, "method": m, "params": p }).to_string());
        let show = format!("种子 {seed:#x} 第 {case} 组：{m} {p}\n回话 {lines:?}");
        assert!(!lines.is_empty(), "{show}");
        for (i, l) in lines.iter().enumerate() {
            let v: Value = serde_json::from_str(l).unwrap_or_else(|_| panic!("{show}\n第 {i} 行不是 JSON"));
            let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
            assert_eq!(keys.len(), 1, "{show}");
            let last = i + 1 == lines.len();
            match keys[0].as_str() {
                "note" if !last && v["note"].is_string() => notes += 1,
                "ok" if last => oks += 1,
                "error" if last && v["error"].is_string() => errors += 1,
                k => panic!("{show}\n第 {i} 行是 {k}，位置或写法不对"),
            }
        }
        let last: Value = serde_json::from_str(lines.last().unwrap()).unwrap();
        assert_eq!(last.get("ok").is_some(), want_ok, "{show}\n照协议该{}", if want_ok { "成" } else { "报错" });
        assert_eq!(ed.hits.load(SeqCst) - hits0, want_hits, "{show}\n软件那头被叫的次数不对");
        if m == "ping" {
            assert_eq!(last, json!({ "ok": "pong" }), "{show}");
        }
        if !methods[..13].contains(&m) {
            assert!(last["error"].as_str().is_some_and(|e| e.contains("没有这个请求")), "{show}");
        }
        seen.insert((m, want_ok));
    }
    assert!(notes > 0 && oks > 60 && errors > 200 && seen.len() == 12 + 9 + 4, "进度 {notes} 成 {oks} 错 {errors}，{seen:?}，覆盖不够");
}

#[test]
fn prop_bridge_keys_are_fresh_and_private() {
    let d = tmp();
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..40 {
        let data = d.path().join(format!("d{i}"));
        let h = bridge::serve(Arc::new(Echo::default()), &data).unwrap();
        let info = h.info().clone();
        assert!(info.token.len() == 64 && info.token.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{}", info.token);
        assert!(seen.insert(info.token.clone()), "钥匙重复了");
        let file = data.join(BRIDGE_FILE);
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(&info.socket).unwrap().permissions().mode() & 0o777, 0o600);
        let mut names: Vec<String> = std::fs::read_dir(&data).unwrap().map(|x| x.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, [BRIDGE_FILE, "mcp.sock"], "数据目录里除了桥文件和通道还留了别的（半截临时文件？）");
        let on_disk: BridgeInfo = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!((on_disk.token, on_disk.socket.clone(), on_disk.pid, on_disk.version), (info.token.clone(), info.socket.clone(), std::process::id(), 1));
        h.close();
        assert!(!file.exists() && !info.socket.exists(), "关桥以后还留着东西");
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0, "关桥以后数据目录里还留着东西");
    }
}

#[test]
fn prop_bridge_key_never_reaches_tool_output() {
    let d = tmp();
    let data = d.path().join("data");
    let ed = Arc::new(Echo::default());
    let handle = bridge::serve(ed.clone(), &data).unwrap();
    let token = handle.info().token.clone();
    let tools = Tools::with_wait(Arc::new(BridgeEditor::new(ME, data, None)), ME, Duration::from_secs(10));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let seed = 0xB41D_0004;
    let mut rng = Rng::new(seed);
    for case in 0..60 {
        let wrap = rng.pick(&["{t}", "钥匙是{t}。", "abc{t}def", "{t}{t}", "x\n{t}\ny", "https://a.cn?token={t}&b=1"]);
        *ed.echo.lock().unwrap() = wrap.replace("{t}", &token);
        let tool = rng.pick(&["jianji_brief", "jianji_projects", "jianji_undo"]);
        let r = rt.block_on(tools.call(tool, json!({ "project": "p1" }), |_| {})).unwrap();
        let text: String = r.content.iter().filter_map(|c| c.as_text().map(|t| t.text.clone())).collect::<Vec<_>>().join("\n");
        assert!(!text.contains(&token), "种子 {seed:#x} 第 {case} 组：{tool} 回话里有钥匙：{text}");
        assert!(text.contains("***"), "种子 {seed:#x} 第 {case} 组：{tool} 回话里该有打码：{text}");
    }
}

#[test]
fn bridge_masks_host_progress_before_forwarding() {
    let d = tmp();
    let data = d.path().join("data");
    let handle = bridge::serve(Arc::new(Echo::default()), &data).unwrap();
    let note = Note::default();
    let client = BridgeEditor::new(ME, data, None);
    let text = "进度里不显示这一段 ?key=示意值";
    client.export(text, &ExportSpec::default(), &note).unwrap();
    assert!(note.get().starts_with("*** ?key=*** 画到第"));
    drop(handle);
}

#[test]
fn prop_bridge_parallel_requests_get_their_own_answers() {
    let d = tmp();
    let data = d.path().join("data");
    let ed = Arc::new(Echo::default());
    ed.hold.store(true, SeqCst);
    let handle = bridge::serve(ed.clone(), &data).unwrap();
    let info = handle.info().clone();
    let slow: Vec<_> = (0..4)
        .map(|t| {
            let info = info.clone();
            std::thread::spawn(move || {
                let mut s = std::os::unix::net::UnixStream::connect(&info.socket).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
                writeln!(s, "{}", json!({ "token": info.token, "method": "export", "params": { "project": format!("慢{t}"), "spec": {} } })).unwrap();
                BufReader::new(s).lines().map(|l| l.unwrap()).collect::<Vec<String>>()
            })
        })
        .collect();
    let t0 = std::time::Instant::now();
    while ed.exporting.load(SeqCst) < 4 && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let all_in = ed.exporting.load(SeqCst);
    let (tx, rx) = std::sync::mpsc::channel();
    for t in 0..8 {
        let (data, tx) = (data.clone(), tx.clone());
        std::thread::spawn(move || {
            let ed = BridgeEditor::new(ME, data, None);
            let wrong: Vec<String> = (0..25).filter_map(|k| {
                let id = format!("p{t}-{k}");
                let got = ed.brief(&id).map(|r| r.lines.first().cloned().unwrap_or_default());
                (got != Ok(format!("工程 {id}"))).then(|| format!("线程 {t} 问 {id} 拿到 {got:?}"))
            }).collect();
            let _ = tx.send(wrong);
        });
    }
    drop(tx);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let fast: Vec<Option<Vec<String>>> = (0..8).map(|_| rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).ok()).collect();
    let still_exporting = ed.exporting.load(SeqCst);
    ed.hold.store(false, SeqCst);
    assert_eq!(all_in, 4, "4 个导出同时发出去，5 秒了只有 {all_in} 个进了软件：连接被一个个串着伺候了");
    for (i, f) in fast.iter().enumerate() {
        let wrong = f.as_ref().unwrap_or_else(|| panic!("导出卡着的时候，第 {i} 组简报 10 秒没回来：做得久的把别的连接挡住了"));
        assert!(wrong.is_empty(), "拿到了别人的回话：{wrong:?}");
    }
    assert_eq!(still_exporting, 4, "简报都回来了，导出该还卡着");
    for (t, th) in slow.into_iter().enumerate() {
        let lines = th.join().unwrap();
        let id = format!("慢{t}");
        let (last, before) = lines.split_last().unwrap_or_else(|| panic!("{id} 什么都没收到"));
        assert_eq!(serde_json::from_str::<Value>(last).unwrap()["ok"]["lines"], json!([format!("导出好了 {id}")]), "{id} 的结果不对：{lines:?}");
        assert!(!before.is_empty(), "{id} 卡了这么久一句进度都没收到");
        for l in before {
            let v: Value = serde_json::from_str(l).unwrap();
            assert!(v["note"].as_str().is_some_and(|n| n.starts_with(&format!("{id} 画到第 "))), "{id} 的连接里收到了不是自己的进度：{l}");
        }
    }
}
