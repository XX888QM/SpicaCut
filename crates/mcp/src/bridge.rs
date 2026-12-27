
use crate::editor::{say, Action, Editor, ExportSpec, Note, Project, Reply, Say};
use crate::Edition;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const BRIDGE_FILE: &str = "mcp-bridge.json";
const MAX_LINE: u64 = 64 << 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeInfo {
    pub version: u32,
    pub socket: PathBuf,
    pub token: String,
    pub pid: u32,
}

pub fn data_dir(edition: Edition) -> PathBuf {
    if let Some(d) = std::env::var_os("YUNXIN_DATA_DIR") {
        return PathBuf::from(d);
    }
    if cfg!(windows) {
        return PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(edition.app_id());
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    home.join("Library/Application Support").join(edition.app_id())
}


pub trait Conn: Read + Write + Send {}
impl<T: Read + Write + Send> Conn for T {}

trait Listener: Send {
    fn accept(&mut self) -> std::io::Result<Box<dyn Conn>>;
}

#[cfg(unix)]
mod sys {
    use super::{Conn, Listener};
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};

    pub fn endpoint(dir: &Path) -> PathBuf {
        let socket = dir.join("mcp.sock");
        if socket.as_os_str().len() > 100 {
            return std::env::temp_dir().join(format!("yunxin-mcp-{}.sock", std::process::id()));
        }
        socket
    }
    pub fn private_dir(dir: &Path) -> std::io::Result<()> {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
    pub fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(file)?.write_all(bytes)
    }
    struct Socket(UnixListener);
    impl Listener for Socket {
        fn accept(&mut self) -> std::io::Result<Box<dyn Conn>> {
            Ok(Box::new(self.0.accept()?.0))
        }
    }
    pub fn bind(at: &Path) -> std::io::Result<Box<dyn Listener>> {
        let _ = std::fs::remove_file(at);
        let l = UnixListener::bind(at)?;
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o600))?;
        Ok(Box::new(Socket(l)))
    }
    pub fn connect(at: &Path) -> std::io::Result<Box<dyn Conn>> {
        Ok(Box::new(UnixStream::connect(at)?))
    }
    pub fn remove(at: &Path) {
        let _ = std::fs::remove_file(at);
    }
}

#[cfg(windows)]
mod sys {
    use super::{Conn, Listener};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use tokio_util::io::SyncIoBridge;

    pub fn endpoint(_dir: &Path) -> PathBuf {
        PathBuf::from(format!(r"\\.\pipe\yunxin-mcp-{}", std::process::id()))
    }
    pub fn private_dir(_dir: &Path) -> std::io::Result<()> {
        Ok(())
    }
    pub fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::File::create(file)?.write_all(bytes)
    }
    struct Pipe {
        name: PathBuf,
        rt: tokio::runtime::Runtime,
        next: NamedPipeServer,
    }
    fn create(rt: &tokio::runtime::Runtime, name: &Path, first: bool) -> std::io::Result<NamedPipeServer> {
        let _in = rt.enter();
        ServerOptions::new().first_pipe_instance(first).create(name)
    }
    impl Listener for Pipe {
        fn accept(&mut self) -> std::io::Result<Box<dyn Conn>> {
            self.rt.block_on(self.next.connect())?;
            let fresh = create(&self.rt, &self.name, false)?;
            let conn = std::mem::replace(&mut self.next, fresh);
            Ok(Box::new(SyncIoBridge::new_with_handle(conn, self.rt.handle().clone())))
        }
    }
    pub fn bind(at: &Path) -> std::io::Result<Box<dyn Listener>> {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build()?;
        let next = create(&rt, at, true)?;
        Ok(Box::new(Pipe { name: at.into(), rt, next }))
    }
    pub fn connect(at: &Path) -> std::io::Result<Box<dyn Conn>> {
        for _ in 0..20 {
            match std::fs::OpenOptions::new().read(true).write(true).open(at) {
                Err(e) if e.raw_os_error() == Some(231) => std::thread::sleep(std::time::Duration::from_millis(50)),
                other => return Ok(Box::new(other?)),
            }
        }
        Err(std::io::Error::other("管道一直在忙"))
    }
    pub fn remove(_at: &Path) {}
}


pub struct BridgeHandle {
    info: BridgeInfo,
    file: PathBuf,
    stop: Arc<AtomicBool>,
}

impl BridgeHandle {
    pub fn info(&self) -> &BridgeInfo {
        &self.info
    }
    pub fn close(self) {}
}

impl Drop for BridgeHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::fs::remove_file(&self.file);
        let _ = sys::connect(&self.info.socket);
        sys::remove(&self.info.socket);
    }
}

pub fn serve(editor: Arc<dyn Editor>, dir: &Path) -> std::io::Result<BridgeHandle> {
    std::fs::create_dir_all(dir)?;
    sys::private_dir(dir)?;
    let socket = sys::endpoint(dir);
    let mut listener = sys::bind(&socket)?;
    let info = BridgeInfo { version: 1, socket, token: random_token()?, pid: std::process::id() };
    let file = dir.join(BRIDGE_FILE);
    let part = dir.join(format!("{BRIDGE_FILE}.{}", std::process::id()));
    sys::write_private(&part, serde_json::to_string_pretty(&info)?.as_bytes())?;
    std::fs::rename(&part, &file)?;
    let stop = Arc::new(AtomicBool::new(false));
    let (token, quit) = (info.token.clone(), stop.clone());
    std::thread::spawn(move || {
        loop {
            let conn = listener.accept();
            if quit.load(Ordering::SeqCst) {
                break;
            }
            let Ok(conn) = conn else { continue };
            let (editor, token) = (editor.clone(), token.clone());
            std::thread::spawn(move || {
                let _ = answer(&*editor, &token, conn);
            });
        }
    });
    Ok(BridgeHandle { info, file, stop })
}

pub fn random_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn answer(editor: &dyn Editor, token: &str, mut conn: Box<dyn Conn>) -> std::io::Result<()> {
    let mut line = String::new();
    BufReader::new((&mut conn).take(MAX_LINE)).read_line(&mut line)?;
    let out = Mutex::new(conn);
    let send = |v: Value| writeln!(out.lock().unwrap_or_else(|e| e.into_inner()), "{v}");
    let Ok(req) = serde_json::from_str::<Value>(&line) else { return send(json!({ "error": "请求看不懂" })) };
    if !same(req["token"].as_str().unwrap_or_default(), token) {
        return send(json!({ "error": "钥匙不对" }));
    }
    let note = Note::default();
    let done = AtomicBool::new(false);
    let result = std::thread::scope(|s| {
        let (note, done, send) = (&note, &done, &send);
        s.spawn(move || {
            let mut said = String::new();
            while !done.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(50));
                let now = note.get();
                if now != said && !done.load(Ordering::SeqCst) {
                    let _ = send(json!({ "note": crate::tools::clean(&now, &editor.secrets()) }));
                    said = now;
                }
            }
        });
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(editor, req["method"].as_str().unwrap_or_default(), &req["params"], note)))
            .unwrap_or_else(|_| say("剪辑操作未完成，请检查草稿"));
        done.store(true, Ordering::SeqCst);
        r
    });
    send(match result {
        Ok(v) => json!({ "ok": v }),
        Err(Say(e)) => json!({ "error": crate::tools::clean(&e, &editor.secrets()) }),
    })
}

fn arg<T: serde::de::DeserializeOwned>(p: &Value, k: &str) -> Result<T, Say> {
    serde_json::from_value(p.get(k).cloned().unwrap_or(Value::Null)).map_err(|e| Say(format!("参数 {k} 不对：{e}")))
}

fn to_json<T: Serialize>(v: T) -> Result<Value, Say> {
    serde_json::to_value(v).map_err(|e| Say(e.to_string()))
}

#[derive(Default)]
pub struct Activity {
    pub id: u64,
    pub action: String,
    pub project: Option<String>,
    pub count: Option<usize>,
    pub success: Option<bool>,
    pub revision: Option<u64>,
    pub expected_revision: Option<u64>,
    pub clip: Option<String>,
    pub ops: Vec<String>,
    pub feature: Option<String>,
}

thread_local! {
    static EXPECTED_REVISION: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

pub fn current_expected_revision() -> Option<u64> {
    EXPECTED_REVISION.with(|r| r.get())
}

pub fn with_expected_revision<T>(rev: Option<u64>, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<u64>);
    impl Drop for Reset {
        fn drop(&mut self) {
            EXPECTED_REVISION.with(|r| r.set(self.0));
        }
    }
    let prev = EXPECTED_REVISION.with(|r| r.replace(rev));
    let _reset = Reset(prev);
    f()
}

fn parse_expected_revision(p: &Value) -> Result<Option<u64>, Say> {
    let raw = p.get("expected_revision").or_else(|| p.get("revision"));
    match raw {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or_else(|| Say("参数 revision 不对".into())),
    }
}

fn dispatch(ed: &dyn Editor, method: &str, p: &Value, note: &Note) -> Result<Value, Say> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let list = match method {
        "import" => Some("files"),
        "apply" => Some("ops"),
        "frames" => Some("times"),
        "projects" | "create" | "open" | "brief" | "undo" | "export" | "run" => None,
        _ => return invoke(ed, method, p, note, &mut Activity::default()),
    };
    let mut event = Activity {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        action: method.into(),
        project: match method {
            "projects" | "create" => None,
            _ => p["project"].as_str().filter(|s| s.len() <= 64).map(str::to_owned),
        },
        count: list.and_then(|k| p[k].as_array()).map(Vec::len),
        ..Default::default()
    };
    ed.activity(&event);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| invoke(ed, method, p, note, &mut event)))
        .unwrap_or_else(|_| say("剪辑操作未完成，请检查草稿"));
    event.success = Some(result.is_ok());
    ed.activity(&event);
    result
}

fn invoke(ed: &dyn Editor, method: &str, p: &Value, note: &Note, event: &mut Activity) -> Result<Value, Say> {
    if !matches!(method, "ping" | "gate") {
        ed.gate()?;
    }
    let project = || arg::<String>(p, "project");
    match method {
        "ping" => Ok(json!("pong")),
        "projects" => to_json(ed.projects()?),
        "create" => {
            let created = ed.create(&arg::<String>(p, "name")?)?;
            event.project = Some(created.id.clone());
            to_json(created)
        }
        "open" => to_json(ed.open(&project()?)?),
        "import" => to_json(ed.import(&project()?, &arg::<Vec<String>>(p, "files")?)?),
        "brief" => to_json(ed.brief(&project()?)?),
        "apply" => {
            let notes = if p.get("notes").is_some_and(|n| !n.is_null()) { arg::<Vec<String>>(p, "notes")? } else { vec![] };
            let expected = parse_expected_revision(p)?;
            event.expected_revision = expected;
            let proj = project()?;
            let ops = arg::<Vec<yunxin_core::Op>>(p, "ops")?;
            to_json(with_expected_revision(expected, || ed.apply_external(&proj, &ops, &notes, event))?)
        }
        "undo" => {
            let expected = parse_expected_revision(p)?;
            let proj = project()?;
            let one_click = p["one_click"].as_bool() == Some(true);
            to_json(with_expected_revision(expected, || ed.undo(&proj, one_click))?)
        }
        "export" => to_json(ed.export(&project()?, &arg::<ExportSpec>(p, "spec")?, note)?),
        "frames" => {
            let b64 = base64::engine::general_purpose::STANDARD;
            to_json(ed.frames(&project()?, &arg::<Vec<f64>>(p, "times")?)?.iter().map(|f| b64.encode(f)).collect::<Vec<_>>())
        }
        "actions" => to_json(ed.actions()?),
        "run" => {
            let name = arg::<String>(p, "name")?;
            let reply = ed.run(&project()?, &name, &p["input"], p["confirmed"].as_bool() == Some(true), note)?;
            event.feature = Some(name);
            to_json(reply)
        }
        "gate" => to_json(ed.gate()?),
        _ => say(format!("没有这个请求：{method}")),
    }
}


pub struct BridgeEditor {
    edition: Edition,
    dir: PathBuf,
    app: Option<PathBuf>,
    token: std::sync::Mutex<String>,
}

impl BridgeEditor {
    pub fn new(edition: Edition, dir: PathBuf, app: Option<PathBuf>) -> Self {
        BridgeEditor { edition, dir, app, token: Default::default() }
    }

    fn info(&self) -> Option<BridgeInfo> {
        serde_json::from_slice(&std::fs::read(self.dir.join(BRIDGE_FILE)).ok()?).ok()
    }

    fn connect(&self) -> Result<(Box<dyn Conn>, BridgeInfo), Say> {
        let try_once = || self.info().and_then(|i| sys::connect(&i.socket).ok().map(|s| (s, i)));
        if let Some(c) = try_once() {
            return Ok(c);
        }
        let name = self.edition.app_name();
        let Some(app) = &self.app else { return say(format!("{name}没打开。请用户先打开「{name}」，再说一遍")) };
        if cfg!(target_os = "macos") {
            let _ = std::process::Command::new("/usr/bin/open").arg("-g").arg(app).status();
        } else {
            let _ = std::process::Command::new(app).spawn();
        }
        let end = Instant::now() + Duration::from_secs(40);
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(700));
            if let Some(c) = try_once() {
                return Ok(c);
            }
        }
        say(format!("{name}没打开，我试着打开也没成功。请用户先打开「{name}」，再说一遍"))
    }

    fn ask(&self, method: &str, params: Value, note: Option<&Note>) -> Result<Value, Say> {
        let name = self.edition.app_name();
        let (mut conn, info) = self.connect()?;
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) = info.token.clone();
        let lost = |e: std::io::Error| Say(format!("{name}断开了（{e}），看看它是不是关了"));
        writeln!(conn, "{}", json!({ "token": info.token, "method": method, "params": params })).map_err(lost)?;
        let mut lines = BufReader::new(conn).take(MAX_LINE);
        loop {
            let mut line = String::new();
            if lines.read_line(&mut line).map_err(lost)? == 0 {
                return say(format!("{name}没回话就断开了，看看它是不是关了"));
            }
            let v: Value = serde_json::from_str(&line).map_err(|_| Say(format!("{name}的回答看不懂")))?;
            if let Some(n) = v.get("note").and_then(Value::as_str) {
                if let Some(note) = note {
                    note.set(n);
                }
            } else if let Some(e) = v.get("error") {
                return say(e.as_str().unwrap_or("没做成"));
            } else {
                return Ok(v.get("ok").cloned().unwrap_or(Value::Null));
            }
        }
    }

    fn get<T: serde::de::DeserializeOwned>(&self, method: &str, params: Value, note: Option<&Note>) -> Result<T, Say> {
        serde_json::from_value(self.ask(method, params, note)?).map_err(|e| Say(format!("{}的回答看不懂：{e}", self.edition.app_name())))
    }
}

impl Editor for BridgeEditor {
    fn projects(&self) -> Result<Vec<Project>, Say> {
        self.get("projects", json!({}), None)
    }
    fn create(&self, name: &str) -> Result<Project, Say> {
        self.get("create", json!({ "name": name }), None)
    }
    fn open(&self, project: &str) -> Result<(), Say> {
        self.ask("open", json!({ "project": project }), None).map(|_| ())
    }
    fn import(&self, project: &str, files: &[String]) -> Result<Vec<String>, Say> {
        self.get("import", json!({ "project": project, "files": files }), None)
    }
    fn brief(&self, project: &str) -> Result<Reply, Say> {
        self.get("brief", json!({ "project": project }), None)
    }
    fn apply(&self, project: &str, ops: &[yunxin_core::Op], notes: &[String]) -> Result<Reply, Say> {
        let mut params = json!({ "project": project, "ops": ops, "notes": notes });
        if let Some(rev) = current_expected_revision() {
            params["revision"] = json!(rev);
        }
        self.get("apply", params, None)
    }
    fn undo(&self, project: &str, one_click: bool) -> Result<Reply, Say> {
        let mut params = json!({ "project": project, "one_click": one_click });
        if let Some(rev) = current_expected_revision() {
            params["revision"] = json!(rev);
        }
        self.get("undo", params, None)
    }
    fn export(&self, project: &str, spec: &ExportSpec, note: &Note) -> Result<Reply, Say> {
        self.get("export", json!({ "project": project, "spec": spec }), Some(note))
    }
    fn frames(&self, project: &str, times: &[f64]) -> Result<Vec<Vec<u8>>, Say> {
        let list: Vec<String> = self.get("frames", json!({ "project": project, "times": times }), None)?;
        let b64 = base64::engine::general_purpose::STANDARD;
        list.iter().map(|s| b64.decode(s).map_err(|_| Say("画面数据坏了".into()))).collect()
    }
    fn actions(&self) -> Result<Vec<Action>, Say> {
        self.get("actions", json!({}), None)
    }
    fn run(&self, project: &str, name: &str, input: &Value, confirmed: bool, note: &Note) -> Result<Reply, Say> {
        self.get("run", json!({ "project": project, "name": name, "input": input, "confirmed": confirmed }), Some(note))
    }
    fn gate(&self) -> Result<(), Say> {
        self.ask("gate", json!({}), None).map(|_| ())
    }
    fn secrets(&self) -> Vec<String> {
        vec![self.token.lock().unwrap_or_else(|e| e.into_inner()).clone()]
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct GateAndRev {
        allowed: AtomicBool,
        gate_hits: AtomicUsize,
        seen_apply_rev: Mutex<Option<Option<u64>>>,
        seen_undo_rev: Mutex<Option<Option<u64>>>,
    }

    impl GateAndRev {
        fn new(allowed: bool) -> Arc<Self> {
            Arc::new(Self {
                allowed: AtomicBool::new(allowed),
                gate_hits: AtomicUsize::new(0),
                seen_apply_rev: Mutex::new(None),
                seen_undo_rev: Mutex::new(None),
            })
        }
    }

    impl Editor for GateAndRev {
        fn projects(&self) -> Result<Vec<Project>, Say> { Ok(vec![]) }
        fn create(&self, name: &str) -> Result<Project, Say> {
            Ok(Project { id: "p1".into(), name: name.into(), path: "/p".into(), opened_at: 1, duration: None })
        }
        fn open(&self, _: &str) -> Result<(), Say> { Ok(()) }
        fn import(&self, _: &str, _: &[String]) -> Result<Vec<String>, Say> { Ok(vec![]) }
        fn brief(&self, _: &str) -> Result<Reply, Say> { Ok(Reply::default()) }
        fn apply(&self, _: &str, _: &[yunxin_core::Op], _: &[String]) -> Result<Reply, Say> {
            *self.seen_apply_rev.lock().unwrap() = Some(current_expected_revision());
            Ok(Reply::default())
        }
        fn apply_external(&self, project: &str, ops: &[yunxin_core::Op], notes: &[String], event: &mut Activity) -> Result<Reply, Say> {
            assert_eq!(event.expected_revision, current_expected_revision());
            self.apply(project, ops, notes)
        }
        fn undo(&self, _: &str, _: bool) -> Result<Reply, Say> {
            *self.seen_undo_rev.lock().unwrap() = Some(current_expected_revision());
            Ok(Reply::default())
        }
        fn export(&self, _: &str, _: &ExportSpec, _: &Note) -> Result<Reply, Say> { Ok(Reply::default()) }
        fn frames(&self, _: &str, _: &[f64]) -> Result<Vec<Vec<u8>>, Say> { Ok(vec![]) }
        fn actions(&self) -> Result<Vec<Action>, Say> { Ok(vec![]) }
        fn run(&self, _: &str, _: &str, _: &Value, _: bool, _: &Note) -> Result<Reply, Say> { Ok(Reply::default()) }
        fn gate(&self) -> Result<(), Say> {
            self.gate_hits.fetch_add(1, Ordering::SeqCst);
            if self.allowed.load(Ordering::SeqCst) { Ok(()) } else { say("编辑器已拒绝访问") }
        }
    }

    fn raw_call(info: &BridgeInfo, req: Value) -> Value {
        let mut s = std::os::unix::net::UnixStream::connect(&info.socket).unwrap();
        writeln!(s, "{req}").unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    #[test]
    fn server_enforces_gate_and_forwards_expected_revision() {
        let dir = PathBuf::from(format!("/tmp/yx-mcp-gate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ed = GateAndRev::new(false);
        let handle = serve(ed.clone(), &dir).unwrap();
        let info = handle.info().clone();
        let ping = raw_call(&info, json!({ "token": info.token, "method": "ping", "params": {} }));
        assert_eq!(ping, json!({ "ok": "pong" }));
        assert_eq!(ed.gate_hits.load(Ordering::SeqCst), 0);
        for (method, params) in [
            ("projects", json!({})),
            ("brief", json!({ "project": "p1" })),
            ("apply", json!({ "project": "p1", "ops": [] })),
            ("undo", json!({ "project": "p1" })),
            ("run", json!({ "project": "p1", "name": "yunxin.duck", "input": {} })),
        ] {
            let res = raw_call(&info, json!({ "token": info.token, "method": method, "params": params }));
            assert_eq!(res["error"], json!("编辑器已拒绝访问"), "{method}: {res}");
        }
        ed.allowed.store(true, Ordering::SeqCst);
        let ok = raw_call(&info, json!({ "token": info.token, "method": "apply", "params": { "project": "p1", "ops": [], "revision": 7 } }));
        assert!(ok.get("ok").is_some(), "{ok}");
        assert_eq!(*ed.seen_apply_rev.lock().unwrap(), Some(Some(7)));
        let ok = raw_call(&info, json!({ "token": info.token, "method": "undo", "params": { "project": "p1", "expected_revision": 8 } }));
        assert!(ok.get("ok").is_some(), "{ok}");
        assert_eq!(*ed.seen_undo_rev.lock().unwrap(), Some(Some(8)));
        let bad = raw_call(&info, json!({ "token": info.token, "method": "undo", "params": { "project": "p1", "revision": "bad" } }));
        assert!(bad.get("error").is_some(), "{bad}");
        drop(handle);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
