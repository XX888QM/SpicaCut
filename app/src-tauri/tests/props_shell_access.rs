
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use yunxin_app::bridge::Host;
use yunxin_app::editor::By;
use yunxin_app::{App, Job};
use yunxin_mcp::Editor as _;


struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng((seed ^ 0x9E37_79B9_7F4A_7C15) | 1)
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
        (self.next() % n as u64) as usize
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.next() % n == 0
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("yx").tempdir().unwrap()
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap()
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

fn app_in(t: &Path) -> Arc<App> {
    let dirs = yunxin_app::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
    Arc::new(App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap())
}

fn new_draft(a: &App, name: &str) -> (String, PathBuf) {
    let d = a.store.create(Some(name), yunxin_app::new_project).unwrap();
    (d.id, canon(Path::new(&d.dir)))
}

fn main_track(a: &App, id: &str) -> String {
    a.sessions.project(id).unwrap().tracks.iter().find(|t| t.main).unwrap().id.0.clone()
}

fn project_json(a: &App, id: &str) -> Value {
    serde_json::to_value(a.sessions.project(id).unwrap()).unwrap()
}

fn ops(v: Value) -> Vec<yunxin_core::Op> {
    serde_json::from_value(v).unwrap()
}

fn within<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| panic!("{what}：卡住没回来"))
}

struct Mcp {
    tools: yunxin_mcp::tools::Tools,
    rt: tokio::runtime::Runtime,
}

impl Mcp {
    fn new(a: &Arc<App>) -> Mcp {
        Mcp {
            tools: yunxin_mcp::tools::Tools::new(Arc::new(Host(a.clone())), yunxin_mcp::Edition { customer: false }),
            rt: tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap(),
        }
    }
    fn call(&self, name: &str, args: Value) -> (bool, String) {
        let r = self.rt.block_on(self.tools.call(name, args, |_| {})).unwrap();
        let text = r.content.iter().filter_map(|c| c.as_text().map(|x| x.text.clone())).collect::<Vec<_>>().join("\n");
        (r.is_error != Some(true), text)
    }
}

const ASK_USER: &str = "AI 能用的文件夹";


fn rfc7396(target: &mut Value, patch: &Value) {
    match patch {
        Value::Object(p) => {
            if !target.is_object() {
                *target = json!({});
            }
            let t = target.as_object_mut().unwrap();
            for (k, v) in p {
                if v.is_null() {
                    t.remove(k);
                } else {
                    rfc7396(t.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
        _ => *target = patch.clone(),
    }
}

const LOCAL_SOURCES: [&str; 7] = ["'self'", "ipc:", "http://ipc.localhost", "asset:", "http://asset.localhost", "data:", "blob:"];

fn lockdown_problems(cfg: &Value, inline_script: bool) -> Vec<String> {
    let mut bad = Vec::new();
    if cfg.pointer("/app/withGlobalTauri") != Some(&json!(false)) {
        bad.push(format!("withGlobalTauri 不是 false：{:?}", cfg.pointer("/app/withGlobalTauri")));
    }
    let csp = cfg.pointer("/app/security/csp").and_then(Value::as_str).unwrap_or("");
    let mut dirs: Vec<(String, Vec<String>)> = Vec::new();
    for d in csp.split(';') {
        let mut it = d.split_whitespace();
        if let Some(name) = it.next() {
            dirs.push((name.to_ascii_lowercase(), it.map(str::to_string).collect()));
        }
    }
    let get = |n: &str| dirs.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
    match get("default-src") {
        None => bad.push(format!("CSP 没有 default-src：{csp:?}")),
        Some(d) if !d.iter().any(|x| x == "'self'") => bad.push("default-src 没有 'self'".into()),
        _ => {}
    }
    for (name, srcs) in &dirs {
        for src in srcs {
            let ok = LOCAL_SOURCES.contains(&src.as_str())
                || (name == "style-src" && src == "'unsafe-inline'")
                || (name == "object-src" && src == "'none'");
            if !ok {
                bad.push(format!("{name} 放行了 {src}"));
            }
        }
    }
    match get("object-src") {
        Some(v) if v == ["'none'"] => {}
        other => bad.push(format!("object-src 不是 'none'：{other:?}")),
    }
    let script = match get("script-src") {
        Some(v) => v,
        None if inline_script => vec!["'self'".into()],
        None => get("default-src").unwrap_or_default(),
    };
    if get("script-src").is_none() {
        bad.push("CSP 没有显式 script-src".into());
    }
    for src in script.iter().filter(|x| *x != "'self'") {
        bad.push(format!("能跑的脚本放行了 {src}"));
    }
    let scope = &cfg["app"]["security"]["assetProtocol"]["scope"];
    match scope["allow"].as_array() {
        None => bad.push("asset scope 不是 allow / deny 写法".into()),
        Some(allow) => {
            for a in allow {
                let a = a.as_str().unwrap_or("");
                if a.contains(['*', '?', '[', '{']) || a.starts_with("$HOME") || a.starts_with("/Volumes") || a == "/" {
                    bad.push(format!("asset allow 放开得太大：{a}"));
                }
            }
        }
    }
    if scope["requireLiteralLeadingDot"] != json!(true) {
        bad.push("requireLiteralLeadingDot 不是 true".into());
    }
    let deny: Vec<&str> = scope["deny"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let id = cfg["identifier"].as_str().unwrap_or("");
    for must in [
        "$APPDATA/secrets.json".to_string(),
        "$APPDATA/mcp-bridge.json".into(),
        "$APPDATA/ai-folders.json".into(),
        "$APPDATA/mep/**".into(),
        format!("$HOME/Library/Application Support/{id}/secrets.json"),
        format!("$HOME/Library/Application Support/{id}/mcp-bridge.json"),
        format!("$HOME/Library/Application Support/{id}/ai-folders.json"),
        format!("$HOME/Library/Application Support/{id}/mep/**"),
        "$HOME/Library/Keychains/**".into(),
        "$HOME/.ssh/**".into(),
    ] {
        if !deny.contains(&must.as_str()) {
            bad.push(format!("deny 里少了 {must}"));
        }
    }
    bad
}

fn build_commands(app_dir: &Path) -> Vec<(String, Vec<String>)> {
    let cmd = regex::Regex::new(r#"(?i)tauri"?\s+build\b(.*)"#).unwrap();
    let cfg = regex::Regex::new(r"--config\s+(\S+)").unwrap();
    let mut out = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(app_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "sh" || e == "md"))
        .collect();
    files.sort();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap().replace("\\\n", " ");
        for (n, line) in text.lines().enumerate() {
            if let Some(c) = cmd.captures(line) {
                let configs = cfg
                    .captures_iter(&c[1])
                    .map(|m| m[1].trim_matches(['"', '\'', ')']).rsplit('/').next().unwrap_or("").to_string())
                    .collect();
                out.push((format!("{}:{}", f.file_name().unwrap().to_string_lossy(), n + 1), configs));
            }
        }
    }
    out
}

#[test]
fn every_packaged_config_locks_the_page_down() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |f: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(dir.join(f)).unwrap()).unwrap() };
    let base = read("tauri.conf.json");
    let html = std::fs::read_to_string(dir.join("../ui/index.html")).unwrap();
    let inline_script = html.split("<script").skip(1).any(|t| !t.split('>').next().unwrap_or("").contains("src="));
    let mut chains: Vec<(String, Vec<String>)> = ["tauri.self.conf.json"]
        .iter()
        .map(|f| (format!("单独合 {f}"), vec![f.to_string()]))
        .collect();
    let cmds = build_commands(dir.parent().unwrap());
    for source in ["打包-自用版.sh:", "打包.md:"] {
        assert!(cmds.iter().any(|(from, _)| from.starts_with(source)), "缺少 {source} 的打包命令：{cmds:?}");
    }
    chains.extend(cmds);
    for (from, configs) in &chains {
        assert!(!configs.is_empty(), "{from}：打正式包没带 --config（会用开发期配置：withGlobalTauri 开着、没有 CSP）");
        let mut merged = base.clone();
        for c in configs {
            rfc7396(&mut merged, &read(c));
        }
        let bad = lockdown_problems(&merged, inline_script);
        assert!(bad.is_empty(), "{from}（{configs:?}）：{bad:?}");
    }
    assert!(!lockdown_problems(&base, inline_script).is_empty());
}

#[test]
fn merge_patch_is_rfc7396() {
    fn gen(r: &mut Rng, depth: u32) -> Value {
        match if depth == 0 { r.below(4) } else { r.below(7) } {
            0 => Value::Null,
            1 => json!(r.below(3)),
            2 => json!(["x", "y"][r.below(2)]),
            3 => json!(r.one_in(2)),
            4 => json!([gen(r, depth - 1)]),
            _ => {
                let mut m = serde_json::Map::new();
                for _ in 0..r.below(4) {
                    m.insert(["a", "b", "c"][r.below(3)].into(), gen(r, depth - 1));
                }
                Value::Object(m)
            }
        }
    }
    let mut r = Rng::new(7396);
    for case in 0..20_000 {
        let (t, p) = (gen(&mut r, 3), gen(&mut r, 3));
        let (mut a, mut b) = (t.clone(), t.clone());
        yunxin_app::settings::merge_patch(&mut a, &p);
        rfc7396(&mut b, &p);
        assert_eq!(a, b, "第 {case} 组（种子 7396）：target={t} patch={p}");
    }
}


#[test]
fn draft_ids_never_lead_out_of_the_drafts_root() {
    let t = tmp();
    let a = app_in(t.path());
    let root = a.store.root();
    let legal = |id: &str| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let check = |id: &str| match a.store.dir(id) {
        Ok(d) => {
            assert!(legal(id), "不该认的编号认了：{id:?} → {}", d.display());
            assert_eq!(d.parent(), Some(root.as_path()), "{id:?}");
            assert_eq!(d.file_name().and_then(|x| x.to_str()), Some(id), "{id:?}");
            assert!(!d.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)), "{id:?}");
        }
        Err(_) => assert!(!legal(id), "该认的编号没认：{id:?}"),
    };
    let mut n = 0usize;
    check("");
    for a1 in 0u8..128 {
        check(&(a1 as char).to_string());
        for a2 in 0u8..128 {
            check(&format!("{}{}", a1 as char, a2 as char));
            n += 1;
        }
    }
    let parts = ["a", "Z", "0", "-", "_", ".", "..", "/", "\\", "~", "草稿", " ", "\0", "\n", "%2e", "é", "😀", ":", "*", "p-1"];
    let mut r = Rng::new(64);
    for _ in 0..20_000 {
        let id: String = (0..r.below(40)).map(|_| *r.pick(&parts)).collect();
        check(&id);
    }
    check(&"a".repeat(64));
    check(&"a".repeat(65));
    assert!(n > 16_000);
}

struct World {
    _t: tempfile::TempDir,
    a: Arc<App>,
    id: String,
    draft: PathBuf,
    base: PathBuf,
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
    granted: Vec<PathBuf>,
    used: BTreeSet<PathBuf>,
    keys: Vec<PathBuf>,
}

const NAMES: [&str; 22] = [
    "拍的", "外接盘", "外接盘2", "a b", "it's", "x#y%z&", "表情😀", "é", "UP", "-x", "~t", "semi;c", "q?m", "star*", "[br]", "{c}",
    "$HOME", "..x", "x..", "x.", "营业执照", "长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长",
];
const EXTS: [&str; 10] = ["jpg", "PNG", "mp4", "Mov", "srt", "pdf", "txt", "json", "", "jpeg"];

fn is_media_name(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["mp4", "mov", "jpg", "jpeg", "png"].contains(&e.to_ascii_lowercase().as_str())
    })
}

fn world(seed: u64) -> World {
    let mut r = Rng::new(seed);
    let t = tmp();
    let base = canon(t.path());
    let a = app_in(&base.join("app"));
    let (id, draft) = new_draft(&a, "草稿");
    let root = base.join("w");
    for d in ["外接盘", "外接盘2"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
        std::fs::write(root.join(d).join("门头.jpg"), b"x").unwrap();
    }
    let mut dirs = vec![root.clone(), draft.join("assets"), root.join("外接盘"), root.join("外接盘2")];
    std::fs::create_dir_all(draft.join("assets")).unwrap();
    for _ in 0..4 + r.below(10) {
        let parent = r.pick(&dirs).clone();
        let name = if r.one_in(6) { format!(".{}", r.pick(&NAMES)) } else { r.pick(&NAMES).to_string() };
        let d = parent.join(name);
        if std::fs::create_dir(&d).is_ok() {
            dirs.push(d);
        }
    }
    let mut files = vec![root.join("外接盘/门头.jpg"), root.join("外接盘2/门头.jpg")];
    for _ in 0..10 + r.below(10) {
        let d = r.pick(&dirs).clone();
        let ext = r.pick(&EXTS);
        let stem = r.pick(&NAMES);
        let f = if ext.is_empty() { d.join(stem) } else { d.join(format!("{stem}.{ext}")) };
        if !f.exists() && std::fs::write(&f, b"x").is_ok() {
            files.push(f);
        }
    }
    let mut links = Vec::new();
    #[cfg(unix)]
    for _ in 0..r.below(5) {
        let d = r.pick(&dirs).clone();
        let target = if r.one_in(3) { r.pick(&dirs).clone() } else if files.is_empty() { root.clone() } else { r.pick(&files).clone() };
        let l = d.join(format!("链{}.{}", r.below(100), ["jpg", "mp4", "png"][r.below(3)]));
        if std::os::unix::fs::symlink(&target, &l).is_ok() {
            links.push(l);
        }
    }
    let keys = vec![a.settings.secrets_file().to_path_buf(), a.dirs.data.join("mcp-bridge.json")];
    for k in &keys {
        if !k.exists() {
            std::fs::write(k, b"{}").unwrap();
        }
    }
    let mut all: Vec<PathBuf> = files.iter().chain(links.iter()).cloned().collect();
    all.sort();
    let media: Vec<PathBuf> = all.iter().filter(|p| is_media_name(p)).cloned().collect();
    let mut used = BTreeSet::new();
    let mut doc = a.store.read(&id).unwrap();
    let mut clips = Vec::new();
    let mut other = Vec::new();
    for (i, f) in media.iter().enumerate() {
        if !r.one_in(3) {
            continue;
        }
        let c = json!({ "id": format!("c{i}"), "start": i as i64 * 1_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": f } });
        if r.one_in(2) { clips.push(c) } else { other.push(c) }
        used.extend(f.canonicalize().ok());
    }
    doc["tracks"][0]["clips"] = json!(clips);
    doc["timelines"] = json!([{ "id": "tl1", "name": "主" }, { "id": "tl2", "name": "备用", "body": { "stage": doc["stage"].clone(), "tracks": [{ "id": "v9", "kind": "video", "main": true, "clips": other }] } }]);
    if let Some(f) = media.first().filter(|_| r.one_in(2)) {
        doc["cover"] = json!({ "image": f });
        used.extend(f.canonicalize().ok());
    }
    a.store.write(&id, &doc).unwrap();
    let mut bin = Vec::new();
    for f in &all {
        if r.one_in(4) {
            let from = r.pick(&all).clone();
            bin.push(json!({ "path": f, "from": from, "name": "x", "kind": "image", "hasAudio": false, "size": 1, "addedAt": 1 }));
            used.extend(f.canonicalize().ok());
            used.extend(from.canonicalize().ok());
        }
    }
    std::fs::write(draft.join("media.json"), serde_json::to_vec(&bin).unwrap()).unwrap();
    let mut granted = Vec::new();
    if seed % 2 == 1 {
        yunxin_app::access::add_ai_folder(&a, &root.join("外接盘")).unwrap();
        granted.push(root.join("外接盘"));
    }
    for d in &dirs {
        if r.one_in(4) && !granted.contains(d) {
            if let Ok(list) = yunxin_app::access::add_ai_folder(&a, d) {
                let c = canon(d);
                assert_eq!(list.last(), Some(&s(&c)), "种子 {seed}：授权单子最后一个该是刚加的真实路径");
                granted.push(c);
            }
        }
    }
    let mut all_dirs = dirs.clone();
    all_dirs.extend(links.iter().filter(|l| l.is_dir()).cloned());
    World { _t: t, a, id, draft, base, dirs: all_dirs, files: all, granted, used, keys }
}

impl World {
    fn expect(&self, q: &str) -> bool {
        let p = Path::new(q.trim());
        if !p.is_absolute() {
            return true;
        }
        let Ok(real) = p.canonicalize() else { return false };
        real.starts_with(&self.draft) || self.granted.iter().any(|g| real.starts_with(g)) || self.used.contains(&real)
    }

    fn queries(&self, r: &mut Rng) -> Vec<String> {
        let mut q = Vec::new();
        for p in self.files.iter().chain(self.dirs.iter()).chain(self.keys.iter()) {
            let (dir, name) = (p.parent().unwrap(), p.file_name().unwrap().to_string_lossy().to_string());
            q.push(s(p));
            q.push(format!("{}/./{name}", s(dir)));
            if let Some(dn) = dir.file_name() {
                q.push(format!("{}/../{}/{name}", s(dir), dn.to_string_lossy()));
            }
            q.push(format!("{}//{name}", s(dir)));
            q.push(format!("  {}\n", s(p)));
            q.push(format!("{}/", s(p)));
            q.push(s(&dir.join(format!("没有{}.jpg", r.below(9)))));
        }
        q.extend(["assets/x.jpg", "../../x.jpg", "~/x.jpg", "file:///etc/hosts", ""].map(String::from));
        q
    }

    fn check_all(&self, seed: u64, r: &mut Rng, stage: &str) -> usize {
        let mut n = 0;
        for q in self.queries(r) {
            let got = yunxin_app::access::ai_may_read(&self.a, &self.id, &q);
            let want = self.expect(&q);
            assert_eq!(got.is_ok(), want, "种子 {seed}（{stage}）：{q:?} 该{}给，实得 {got:?}；授权 {:?}", if want { "" } else { "不" }, self.granted);
            let p = Path::new(q.trim());
            if let (Ok(()), true) = (&got, p.is_absolute()) {
                let real = canon(p);
                assert!(real.starts_with(&self.base), "种子 {seed}：放出了这个世界以外的文件 {q:?}");
                assert!(!real.starts_with(&self.a.dirs.data), "种子 {seed}：放出了数据目录（钥匙）里的 {q:?}");
            }
            if let Err(e) = &got {
                assert!(e.contains(ASK_USER) && e.contains("导入素材栏"), "拒绝时要说清去哪授权：{e}");
            }
            n += 1;
        }
        n
    }
}

#[test]
fn ai_reads_exactly_what_the_user_put_in_or_allowed() {
    let mut total = 0;
    for seed in 1..=24u64 {
        let mut w = world(seed);
        let mut r = Rng::new(seed * 31);
        total += w.check_all(seed, &mut r, "授权后");
        if !w.granted.is_empty() {
            let gone = w.granted.remove(r.below(w.granted.len()));
            let left = yunxin_app::access::remove_ai_folder(&w.a, &s(&gone)).unwrap();
            assert_eq!(left, w.granted.iter().map(|g| s(g)).collect::<Vec<_>>(), "种子 {seed}");
            total += w.check_all(seed, &mut r, "撤掉一个以后");
        }
    }
    assert!(total > 3_000, "{total}");
}

fn isolated_home(test: &str) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("YUNXIN_GRANTS_TEST_ROOT") {
        let root = PathBuf::from(root);
        assert_eq!(std::env::var_os("HOME").unwrap(), root.join("Users/me"));
        return Some(root);
    }
    let t = tmp();
    let root = canon(t.path());
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env("HOME", root.join("Users/me"))
        .env("YUNXIN_GRANTS_TEST_ROOT", &root)
        .status()
        .unwrap();
    assert!(child.success());
    None
}

#[test]
fn ai_folder_grants_never_cover_the_keys() {
    let Some(root) = isolated_home("ai_folder_grants_never_cover_the_keys") else { return };
    let home = root.join("Users/me");
    let data = home.join("Library/Application Support/com.yunxinzc.jianji.rs");
    let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    for d in [&data, &icloud.join("拍的"), &home.join("Library/Preferences"), &home.join("Movies/素材/2024"), &home.join("Desktop/客户"), &home.join(".ssh"), &home.join("Documents")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let dirs = yunxin_app::dirs::Dirs::new(data.clone(), home.join("Library/Caches/com.yunxinzc.jianji.rs"), &home.join("Movies/云鑫剪辑RS"));
    let a = Arc::new(App::new(dirs, root.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
    let (id, _) = new_draft(&a, "草稿");
    let keys = [a.settings.secrets_file().to_path_buf(), data.join("mcp-bridge.json")];
    for k in &keys {
        if !k.exists() {
            std::fs::write(k, b"{}").unwrap();
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&home, home.join("Movies/指向主目录")).unwrap();
        std::os::unix::fs::symlink(&data, home.join("Desktop/指向钥匙")).unwrap();
    }
    std::fs::write(home.join("Movies/素材/不是文件夹.mp4"), b"x").unwrap();
    let file = data.join("ai-folders.json");
    let mut cands: Vec<PathBuf> = data.ancestors().map(PathBuf::from).collect();
    cands.extend([
        icloud.clone(), icloud.join("拍的"), icloud.parent().unwrap().to_path_buf(), home.join("Library/Preferences"), home.join("Movies"),
        home.join("Movies/素材"), home.join("Movies/素材/2024"), home.join("Desktop/客户"), home.join("Documents"), home.join(".ssh"),
        home.join("Movies/指向主目录"), home.join("Desktop/指向钥匙"), home.join("Movies/素材/不是文件夹.mp4"), home.join("没有这个"),
        PathBuf::from("Movies"), home.join("Movies/../Movies"), home.join("Movies/素材/./2024"), PathBuf::from(format!("{}/\n", s(&home))),
        PathBuf::from(format!("/{}", "长".repeat(1500))), PathBuf::from("/System"), PathBuf::from("/System/Volumes/Data"),
        Path::new("/System/Volumes/Data").join(home.strip_prefix("/").unwrap()), PathBuf::from("/system/library"),
    ]);
    if let Ok(rest) = home.strip_prefix("/private/var") {
        cands.push(Path::new("/var").join(rest));
        cands.push(Path::new("/var").join(rest).join("Movies"));
    }
    let library = canon(&home.join("Library"));
    let icloud_c = canon(&icloud);
    let check = |c: &Path, model: &mut Vec<String>| {
        let before = std::fs::read(&file).ok();
        match yunxin_app::access::add_ai_folder(&a, c) {
            Ok(list) => {
                let real = canon(c);
                assert!(real.is_dir(), "{} 不是文件夹也收了", c.display());
                assert!(!c.components().any(|x| x.as_os_str().to_string_lossy().starts_with('.')), "{} 带点开头的段也收了", c.display());
                assert!(!data.starts_with(&real) && !keys.iter().any(|k| k.starts_with(&real)), "{} 罩住了钥匙", c.display());
                assert!(!home.starts_with(&real), "{} 是主目录或它的上级", c.display());
                assert!(!real.starts_with(&library) || real.starts_with(&icloud_c), "{} 在 ~/Library 里", c.display());
                assert!(!real.starts_with("/System"), "{}", c.display());
                let mut cur = PathBuf::new();
                for comp in c.components() {
                    cur.push(comp);
                    let link = std::fs::symlink_metadata(&cur).map(|m| m.is_symlink()).unwrap_or(false);
                    assert!(!link || cur == Path::new("/var") || cur == Path::new("/tmp"), "{} 经过软链 {}", c.display(), cur.display());
                }
                if !model.contains(&s(&real)) {
                    model.push(s(&real));
                }
                assert_eq!(&list, model, "{}", c.display());
            }
            Err(_) => assert_eq!(std::fs::read(&file).ok(), before, "{} 加不上，单子却变了", c.display()),
        }
        for k in &keys {
            assert!(yunxin_app::access::ai_may_read(&a, &id, &s(k)).is_err(), "授权 {:?} 以后钥匙 {} 能拿了", model, k.display());
        }
        assert_eq!(&yunxin_app::access::ai_folders(&a), model);
    };
    let mut model: Vec<String> = Vec::new();
    for c in &cands {
        check(c, &mut model);
    }
    for good in [icloud.join("拍的"), home.join("Movies/素材"), home.join("Documents")] {
        assert!(model.contains(&s(&canon(&good))), "{} 该收：{model:?}", good.display());
    }
    let mut r = Rng::new(0xA1);
    for _ in 0..400 {
        if r.one_in(3) && !model.is_empty() {
            let i = r.below(model.len());
            let spelled = if r.one_in(4) { format!("{}/", model[i]) } else { model[i].clone() };
            let list = yunxin_app::access::remove_ai_folder(&a, &spelled).unwrap();
            if spelled == model[i] {
                model.remove(i);
            }
            assert_eq!(list, model, "撤 {spelled:?}");
        } else {
            let c = r.pick(&cands).clone();
            check(&c, &mut model);
        }
    }
}

const CLIP_SPOTS: [(&str, &str); 16] = [
    ("/source/path", "jpg"),
    ("/visual/lut", "cube"),
    ("/matte/0/file", "jpg"),
    ("/face_points", "jpg"),
    ("/source/params/fill/photos/0", "jpg"),
    ("/source/params/fill/photos/0/path", "jpg"),
    ("/source/params/fill/logo", "jpg"),
    ("/source/params/fill/logo/path", "jpg"),
    ("/source/params/fill/media/0", "jpg"),
    ("/source/params/fill/media/0/path", "jpg"),
    ("/source/params/make/input/photos/0/path", "jpg"),
    ("/source/params/make/input/logo", "jpg"),
    ("/source/params/media/0/path", "jpg"),
    ("/source/params/photos/0", "jpg"),
    ("/source/params/logo/path", "jpg"),
    ("/source/tracks/0/clips/0/source/path", "jpg"),
];
const PROJECT_SPOTS: [(&str, &str); 5] = [
    ("/cover/image", "jpg"),
    ("/stage/background/path", "jpg"),
    ("/fonts/0/file", "ttf"),
    ("/cover/designs/0/background/path", "jpg"),
    ("/cover/designs/0/layers/0/subject", "jpg"),
];

fn put(v: &mut Value, segs: &[&str], x: Value) {
    let Some((&h, rest)) = segs.split_first() else {
        *v = x;
        return;
    };
    if let Ok(i) = h.parse::<usize>() {
        if !v.is_array() {
            *v = json!([]);
        }
        let a = v.as_array_mut().unwrap();
        while a.len() <= i {
            a.push(json!({}));
        }
        put(&mut a[i], rest, x);
    } else {
        if !v.is_object() {
            *v = json!({});
        }
        put(v.as_object_mut().unwrap().entry(h).or_insert(Value::Null), rest, x);
    }
}

fn segs(p: &str) -> Vec<&str> {
    p.split('/').filter(|s| !s.is_empty()).collect()
}

fn clip_with(spot: &str, x: &str, id: &str, start: i64) -> Value {
    let mut c = json!({ "id": id, "start": start, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "a.jpg" } });
    if spot.starts_with("/source/params") {
        c["source"] = json!({ "type": "template", "template": "product", "params": {} });
    }
    if spot.starts_with("/source/tracks") {
        c["source"] = json!({ "type": "compound", "tracks": [{ "id": format!("{id}t"), "kind": "video", "clips": [
            { "id": format!("{id}i"), "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "a.jpg" } }] }] });
    }
    put(&mut c, &segs(spot), json!(x));
    c
}

fn op_templates(main: &str) -> Vec<(String, Box<dyn Fn(&str, usize) -> Value>)> {
    let mut out: Vec<(String, Box<dyn Fn(&str, usize) -> Value>)> = Vec::new();
    for (spot, _) in CLIP_SPOTS {
        let m = main.to_string();
        for kind in ["add_clip", "insert_clip", "overwrite_clip", "paste"] {
            let m = m.clone();
            out.push((format!("{kind} {spot}"), Box::new(move |x: &str, n: usize| {
                let c = clip_with(spot, x, &format!("k{n}"), (n as i64 + 10) * 2_000_000);
                let at = c["start"].clone();
                match kind {
                    "paste" => json!({ "op": "paste", "track": m.as_str(), "at": at, "clips": [c] }),
                    "add_clip" => json!({ "op": "add_clip", "track": m.as_str(), "clip": c }),
                    _ => json!({ "op": kind, "track": m.as_str(), "at": at, "clip": c }),
                }
            })));
        }
        if spot.starts_with("/source") {
            out.push((format!("replace_source {spot}"), Box::new(move |x: &str, _: usize| json!({ "op": "replace_source", "clip": "base", "source": clip_with(spot, x, "r", 0)["source"].clone() }))));
        }
        let ss = segs(spot);
        for k in 0..ss.len() {
            for spelled in [format!("/{}", ss[..k].join("/")), format!("{}//", ss[..k].join("//"))] {
                let rest: Vec<String> = ss[k..].iter().map(|x| x.to_string()).collect();
                out.push((format!("set {spelled:?} ← {spot}"), Box::new(move |x: &str, _: usize| {
                    let mut v = Value::Null;
                    put(&mut v, &rest.iter().map(String::as_str).collect::<Vec<_>>(), json!(x));
                    json!({ "op": "set", "clip": "base", "path": spelled.as_str(), "value": v })
                })));
            }
        }
    }
    for (spot, _) in PROJECT_SPOTS {
        let ss = segs(spot);
        for k in 0..ss.len() {
            for spelled in [format!("/{}", ss[..k].join("/")), format!("{}//", ss[..k].join("//"))] {
                let rest: Vec<String> = ss[k..].iter().map(|x| x.to_string()).collect();
                out.push((format!("set_project {spelled:?} ← {spot}"), Box::new(move |x: &str, _: usize| {
                    let mut v = Value::Null;
                    put(&mut v, &rest.iter().map(String::as_str).collect::<Vec<_>>(), json!(x));
                    json!({ "op": "set_project", "path": spelled.as_str(), "value": v })
                })));
            }
        }
    }
    out
}

fn smuggle_world() -> (tempfile::TempDir, Arc<App>, String, String, PathBuf, PathBuf) {
    let t = tmp();
    let base = canon(t.path());
    let a = app_in(&base.join("app"));
    let (id, _) = new_draft(&a, "草稿");
    let (outside, allowed) = (base.join("公司证照"), base.join("拍的"));
    for d in [&outside, &allowed] {
        std::fs::create_dir_all(d).unwrap();
        for e in ["jpg", "ttf", "cube"] {
            std::fs::write(d.join(format!("文件.{e}")), b"x").unwrap();
        }
    }
    yunxin_app::access::add_ai_folder(&a, &allowed).unwrap();
    let main = main_track(&a, &id);
    a.sessions
        .apply(&id, &ops(json!([{ "op": "add_clip", "track": main, "clip": { "id": "base", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "a.jpg" } } }])), By::Ui)
        .unwrap();
    (t, a, id, main, outside, allowed)
}

fn ext_of(name: &str) -> &'static str {
    CLIP_SPOTS.iter().chain(PROJECT_SPOTS.iter()).find(|(s, _)| name.ends_with(s)).map(|(_, e)| *e).unwrap_or("jpg")
}

#[test]
fn timeline_ops_cannot_smuggle_outside_files_in() {
    let (_t, a, id, main, outside, allowed) = smuggle_world();
    let mcp = Mcp::new(&a);
    let templates = op_templates(&main);
    let (mut n, mut control_ok) = (0usize, 0usize);
    for (i, (name, make)) in templates.iter().enumerate() {
        let ext = ext_of(name.split(" ← ").last().unwrap_or(name));
        let p = s(&outside.join(format!("文件.{ext}")));
        let q = s(&allowed.join(format!("文件.{ext}")));
        let (ok, text) = mcp.call("jianji_timeline", json!({ "project": id, "ops": [make(&p, 2 * i)] }));
        let leaked = yunxin_app::access::ai_may_read(&a, &id, &p);
        assert!(leaked.is_err(), "{name}：外面的文件写进了草稿、变成能拿的了（这一步 {}：{text}）", if ok { "成了" } else { "没成" });
        if let Ok(op) = serde_json::from_value::<yunxin_core::Op>(make(&p, 2 * i + 1)) {
            let _ = Host(a.clone()).apply(&id, &[op], &[]);
            assert!(yunxin_app::access::ai_may_read(&a, &id, &p).is_err(), "{name}：经 Host::apply 把外面的文件写进了草稿");
        }
        let (ok_q, _) = mcp.call("jianji_timeline", json!({ "project": id, "ops": [make(&q, 2 * i + 1000)] }));
        control_ok += ok_q as usize;
        n += 1;
    }
    let (ok, text) = mcp.call("jianji_timeline", json!({ "project": id, "ops": [{ "op": "patch", "head": project_json(&a, &id) }] }));
    assert!(!ok && text.contains("patch"), "手写 patch 该拒：{text}");
    assert!(n > 150 && control_ok >= 10, "位置 × 操作 {n} 个，写授权文件成了 {control_ok} 个");
    eprintln!("位置 × 操作 {n} 个；同样的操作写授权文件成了 {control_ok} 个");
}

#[test]
fn host_apply_patch_cannot_smuggle_outside_files_in() {
    let (_t, a, id, _, outside, _) = smuggle_world();
    let p = s(&outside.join("文件.jpg"));
    let mut head = project_json(&a, &id);
    head["cover"] = json!({ "image": p });
    let op: yunxin_core::Op = serde_json::from_value(json!({ "op": "patch", "head": head })).unwrap();
    let before = project_json(&a, &id);
    let got = Host(a.clone()).apply(&id, &[op], &[]);
    assert!(got.as_ref().unwrap_err().0.contains("patch"));
    assert_eq!(project_json(&a, &id), before);
    assert!(
        yunxin_app::access::ai_may_read(&a, &id, &p).is_err(),
        "patch 把 {p} 写进了封面（apply 回 {got:?}），之后 AI 能拿它了"
    );
}

#[test]
fn host_run_checks_files_whatever_the_name_spelling() {
    let (_t, a, id, _, outside, _) = smuggle_world();
    let srt = outside.join("合同.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\n合同金额一百万\n").unwrap();
    let host = Host(a.clone());
    let note = yunxin_mcp::Note::default();
    let before = project_json(&a, &id);
    for name in ["yunxin.caption-import", "caption-import"] {
        let got = host.run(&id, name, &json!({ "path": srt }), false, &note);
        let text = match &got { Ok(r) => r.lines.join(" "), Err(e) => e.0.clone() };
        assert!(got.is_err() && text.contains(ASK_USER), "「{name}」读了没授权的 {}：{text}", srt.display());
        assert_eq!(project_json(&a, &id), before);
    }
    yunxin_app::access::add_ai_folder(&a, &outside).unwrap();
    host.run(&id, "caption-import", &json!({ "path": srt }), false, &note).unwrap();
    assert_ne!(project_json(&a, &id), before);
}

#[test]
fn ai_import_brings_in_the_exact_file() {
    import_rounds(false);
}

#[test]
fn ai_import_brings_in_the_exact_file_even_with_same_name_and_size() {
    import_rounds(true);
}

fn import_rounds(same_size: bool) {
    let names = ["DSC_0001.JPG", "录音.wav", "a b.png"];
    for seed in 1..=6u64 {
        let mut r = Rng::new(seed);
        let t = tmp();
        let base = canon(t.path());
        let a = app_in(&base.join("app"));
        let (id, draft) = new_draft(&a, "导入");
        let shoot = base.join("卡");
        let mut files = Vec::new();
        for i in 0..8 {
            let d = shoot.join(format!("{i}"));
            std::fs::create_dir_all(&d).unwrap();
            let name = *r.pick(&names);
            let len = if same_size { 64 } else { 64 + 2 * i };
            let mut bytes: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
            if name.ends_with(".wav") {
                let mut h = Vec::new();
                h.extend(b"RIFF");
                h.extend(((36 + len) as u32).to_le_bytes());
                h.extend(b"WAVEfmt ");
                h.extend(16u32.to_le_bytes());
                h.extend(1u16.to_le_bytes());
                h.extend(1u16.to_le_bytes());
                h.extend(8000u32.to_le_bytes());
                h.extend(16000u32.to_le_bytes());
                h.extend(2u16.to_le_bytes());
                h.extend(16u16.to_le_bytes());
                h.extend(b"data");
                h.extend((len as u32).to_le_bytes());
                h.extend(bytes);
                bytes = h;
            }
            std::fs::write(d.join(name), &bytes).unwrap();
            files.push(d.join(name));
        }
        yunxin_app::access::add_ai_folder(&a, &shoot).unwrap();
        let host = Host(a.clone());
        for f in &files {
            let rel = host.import(&id, &[s(f)]).unwrap_or_else(|e| panic!("种子 {seed}：导入 {} 没成：{}", f.display(), e.0));
            let got = std::fs::read(draft.join(&rel[0])).unwrap();
            assert_eq!(got, std::fs::read(f).unwrap(), "种子 {seed}：导入 {} 回的 {} 内容不一样", f.display(), rel[0]);
        }
    }
}


fn masked_clip(id: &str, name: &str, masked: bool) -> Value {
    let mut c = json!({ "id": id, "name": name, "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "video", "path": "/没有/街拍.mp4" } });
    if masked {
        c["face_mask"] = json!({ "from": 0, "fps": 30.0, "cell": 0.05, "frames": [[]], "ok": true, "faces": true });
    }
    c
}

fn masked_doc(place: usize) -> Value {
    let mut doc = yunxin_app::new_project("x");
    let main_clip = match place {
        1 => masked_clip("c1", "街拍", true),
        2 => {
            let mut c = masked_clip("c1", "合成", false);
            c["source"] = json!({ "type": "compound", "tracks": [{ "id": "ct", "kind": "video", "clips": [masked_clip("ci", "里面的人", true)] }] });
            c
        }
        _ => masked_clip("c1", "风景", false),
    };
    doc["tracks"][0]["clips"] = json!([main_clip]);
    doc["timelines"] = json!([{ "id": "tl1", "name": "主" }, { "id": "tl2", "name": "备用", "body": { "stage": doc["stage"].clone(),
        "tracks": [{ "id": "v9", "kind": "video", "main": true, "clips": [masked_clip("h", "路人", place == 3)] }] } }]);
    doc
}

#[test]
fn send_gate_is_exact_over_all_inputs() {
    let names = ["yunxin.export-jianying", "export-jianying", "yunxin.export-premiere", "export-premiere", "yunxin.export-fcpxml", "yunxin.export-otio", "export-otio", "yunxin.caption-import", "yunxin.export-premiereX", ""];
    let timelines = [None, Some(json!(true)), Some(json!(false)), Some(json!("true")), Some(json!(1)), Some(Value::Null)];
    let masks = [None, Some(json!(true)), Some(json!(false)), Some(json!("yes"))];
    let mut n = 0;
    for place in 0..4 {
        let p = yunxin_core::Project::from_json(&masked_doc(place).to_string()).unwrap();
        for name in names {
            let short = name.strip_prefix("yunxin.").unwrap_or(name);
            let export = ["export-jianying", "export-premiere", "export-fcpxml", "export-otio"].contains(&short);
            for tl in &timelines {
                for mk in &masks {
                    for shape in 0..3 {
                        let input = match shape {
                            0 => {
                                let mut o = json!({ "keep": 1 });
                                if let Some(v) = tl { o["timelines"] = v.clone(); }
                                if let Some(v) = mk { o["masks_ok"] = v.clone(); }
                                o
                            }
                            1 => Value::Null,
                            _ => json!([1]),
                        };
                        let all = shape == 0 && tl.as_ref() == Some(&json!(true));
                        let in_scope = place == 1 || place == 2 || (place == 3 && all);
                        for confirmed in [false, true] {
                            n += 1;
                            let got = yunxin_engine::glue::confirmed_input(&p, name, &input, confirmed);
                            let case = format!("{name} 打码位置 {place} timelines={tl:?} masks_ok={mk:?} 形状 {shape} 点头={confirmed}");
                            if !export {
                                assert_eq!(got.as_ref().ok(), Some(&input), "{case}");
                                continue;
                            }
                            if in_scope && !confirmed {
                                let e = got.expect_err(&case).0;
                                assert!(e.contains("_confirmed") && !e.contains("masks_ok"), "{case}：{e}");
                                let who = match place { 1 => "街拍", 2 => "里面的人", _ => "路人" };
                                assert!(e.contains(who), "{case}：没点名 {who}：{e}");
                                continue;
                            }
                            let out = got.unwrap_or_else(|e| panic!("{case}：不该拒：{}", e.0));
                            let mut want = input.clone();
                            if let Some(o) = want.as_object_mut() {
                                o.remove("masks_ok");
                                if in_scope && confirmed {
                                    o.insert("masks_ok".into(), json!(true));
                                }
                            }
                            assert_eq!(out, want, "{case}");
                            assert!(out.get("masks_ok").is_none() || (in_scope && confirmed), "{case}：AI 自己写的 masks_ok 带过去了");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(n, 5_760);
}

#[test]
fn masked_exports_need_the_users_ok_end_to_end() {
    let t = tmp();
    let a = app_in(t.path());
    let host = Host(a.clone());
    let note = yunxin_mcp::Note::default();
    let formats = ["yunxin.export-premiere", "yunxin.export-fcpxml", "yunxin.export-otio"];
    let mut n = 0;
    for place in 0..4 {
        let (id, dir) = new_draft(&a, &format!("打码{place}"));
        let mut doc = masked_doc(place);
        doc["name"] = json!(format!("打码{place}"));
        a.store.write(&id, &doc).unwrap();
        let out_dir = dir.join("导出");
        let count = || std::fs::read_dir(&out_dir).map(|d| d.count()).unwrap_or(0);
        {
            for tl in [None, Some(true), Some(false)] {
                for ai_ok in [false, true] {
                    for confirmed in [false, true] {
                        if ai_ok && confirmed {
                            continue;
                        }
                        let name = formats[n % 3];
                        n += 1;
                        let mut input = json!({});
                        if let Some(v) = tl { input["timelines"] = json!(v); }
                        if ai_ok { input["masks_ok"] = json!(true); }
                        let before = count();
                        let got = host.run(&id, name, &input, confirmed, &note);
                        let case = format!("{name} 打码位置 {place} timelines={tl:?} AI 写 masks_ok={ai_ok} 点头={confirmed}：{:?}", got.as_ref().map(|r| &r.lines).map_err(|e| &e.0));
                        let in_scope = place == 1 || place == 2 || (place == 3 && tl == Some(true));
                        match &got {
                            Ok(_) => {
                                assert!(!in_scope || confirmed, "没点头就把有打码的导出去了：{case}");
                                assert!(count() > before, "说成了却没文件：{case}");
                            }
                            Err(_) => assert_eq!(count(), before, "没成却留了文件：{case}"),
                        }
                        if in_scope && !confirmed {
                            assert!(got.is_err(), "{case}");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(n, 36);
}

#[test]
fn spend_and_send_actions_need_the_users_ok() {
    let t = tmp();
    let a = app_in(t.path());
    let (id, _) = new_draft(&a, "花钱");
    let host = Host(a.clone());
    let all = host.actions().unwrap();
    assert!(all.len() >= 50, "{}", all.len());
    assert!(all.iter().all(|x| ["read", "write", "spend", "send"].contains(&x.effects.as_str())), "有不认识的 effects");
    for x in all.iter().filter(|x| x.effects == "spend" || x.effects == "send") {
        let e = host.run(&id, &x.id, &json!({}), false, &yunxin_mcp::Note::default()).unwrap_err();
        assert!(e.0.contains("_confirmed"), "{}：{}", x.id, e.0);
    }
    eprintln!("spend / send 功能：{} 个", all.iter().filter(|x| x.effects == "spend" || x.effects == "send").count());
}


#[derive(Clone, Copy, Debug, PartialEq)]
enum St {
    Free,
    OldUi,
    OldMcp,
    Young,
}

fn set_jobs(a: &App, ids: &[String], st: &[St]) {
    let mut run = a.running.lock().unwrap();
    run.clear();
    for (i, s) in st.iter().enumerate() {
        let (ago, by) = match s {
            St::Free => continue,
            St::OldUi => (yunxin_app::QUICK + Duration::from_secs(1), By::Ui),
            St::OldMcp => (yunxin_app::QUICK + Duration::from_secs(1), By::Mcp),
            St::Young => (Duration::ZERO, By::Ui),
        };
        run.insert(ids[i].clone(), Job { stop: yunxin_core::Reporter::silent(), name: "yunxin.talk-listen".into(), since: Instant::now() - ago, by });
    }
}

fn job_table(a: &App) -> Vec<(String, String, Instant, By)> {
    let mut v: Vec<_> = a.running.lock().unwrap().iter().map(|(k, j)| (k.clone(), j.name.clone(), j.since, j.by)).collect();
    v.sort_by(|x, y| x.0.cmp(&y.0));
    v
}

#[test]
fn busy_answers_follow_the_job_table() {
    let t = tmp();
    let a = app_in(t.path());
    let mut ids: Vec<String> = (0..3).map(|i| new_draft(&a, &format!("草稿{i}")).0).collect();
    ids.push("no-such-draft".into());
    let states = [St::Free, St::OldUi, St::OldMcp, St::Young];
    let mut n = 0;
    for layout in 0..64usize {
        let st: Vec<St> = (0..3).map(|i| states[(layout >> (2 * i)) & 3]).collect();
        for q in 0..4 {
            let want = if q < 3 { st[q] } else { St::Free };
            if want == St::Young {
                continue;
            }
            set_jobs(&a, &ids, &st);
            let t0 = Instant::now();
            let got = a.ensure_not_busy(&ids[q]);
            let took = t0.elapsed();
            let case = format!("摆法 {st:?} 问 {}", ids[q]);
            match want {
                St::OldUi | St::OldMcp => {
                    let e = got.expect_err(&case);
                    assert_eq!(e.code, "busy", "{case}");
                    assert!(e.message.contains("听口播"), "{case}：{}", e.message);
                    assert_eq!(e.message.contains("外面的 AI"), want == St::OldMcp, "{case}：{}", e.message);
                }
                _ => assert!(got.is_ok(), "{case}：{got:?}"),
            }
            assert!(took < Duration::from_millis(1500), "{case}：等了别的草稿上的短活 {took:?}");
            assert_eq!(a.running_job(&ids[q]).is_some(), want != St::Free, "{case}");
            n += 1;
        }
    }
    a.running.lock().unwrap().clear();
    assert_eq!(n, 64 * 4 - 3 * 16);
}

#[test]
fn running_a_feature_never_touches_other_jobs() {
    let t = tmp();
    let a = app_in(t.path());
    let ids: Vec<String> = (0..3).map(|i| new_draft(&a, &format!("草稿{i}")).0).collect();
    let states = [St::Free, St::OldUi, St::OldMcp];
    for layout in 0..27usize {
        let st: Vec<St> = (0..3).map(|i| states[(layout / 3usize.pow(i as u32)) % 3]).collect();
        for q in 0..3 {
            set_jobs(&a, &ids, &st);
            let before = job_table(&a);
            let got = a.run_feature(&ids[q], "yunxin.no-such-feature", &json!({}));
            let case = format!("摆法 {st:?} 在 {} 上跑", ids[q]);
            let e = got.expect_err(&case);
            assert_eq!(e.code == "busy", st[q] != St::Free, "{case}：{} {}", e.code, e.message);
            assert_eq!(job_table(&a), before, "{case}：表变了");
        }
    }
    a.running.lock().unwrap().clear();
}

#[test]
fn host_calls_on_a_busy_draft_change_nothing() {
    let t = tmp();
    let a = app_in(t.path());
    let (id, dir) = new_draft(&a, "忙");
    let (other, _) = new_draft(&a, "别的");
    let pic = dir.join("assets/门头.png");
    std::fs::create_dir_all(pic.parent().unwrap()).unwrap();
    std::fs::write(&pic, b"png").unwrap();
    let main = main_track(&a, &id);
    a.sessions.apply(&id, &ops(json!([{ "op": "add_track", "kind": "audio" }])), By::Ui).unwrap();
    type Call = Box<dyn Fn(&Host) -> Result<String, String> + Send + Sync>;
    let calls: Vec<(&str, Call)> = {
        let (i, p, m) = (id.clone(), s(&pic), main.clone());
        let r = |x: Result<yunxin_mcp::Reply, yunxin_mcp::Say>| x.map(|r| r.lines.join(" ")).map_err(|e| e.0);
        vec![
            ("brief", Box::new({ let i = i.clone(); move |h: &Host| r(h.brief(&i)) })),
            ("apply", Box::new({ let (i, m) = (i.clone(), m.clone()); move |h: &Host| r(h.apply(&i, &ops(json!([{ "op": "add_clip", "track": m, "clip": { "id": "x", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "a.jpg" } } }])), &[])) })),
            ("undo", Box::new({ let i = i.clone(); move |h: &Host| r(h.undo(&i, false)) })),
            ("frames", Box::new({ let i = i.clone(); move |h: &Host| h.frames(&i, &[0.0]).map(|f| format!("{} 张", f.len())).map_err(|e| e.0) })),
            ("import", Box::new({ let (i, p) = (i.clone(), p.clone()); move |h: &Host| h.import(&i, &[p.clone()]).map(|v| v.join(" ")).map_err(|e| e.0) })),
            ("run", Box::new({ let i = i.clone(); move |h: &Host| r(h.run(&i, "yunxin.talk-read", &json!({}), false, &yunxin_mcp::Note::default())) })),
            ("export", Box::new({ let i = i.clone(); move |h: &Host| r(h.export(&i, &yunxin_mcp::ExportSpec::default(), &yunxin_mcp::Note::default())) })),
        ]
    };
    let calls = Arc::new(calls);
    for k in 0..calls.len() {
        for by in [St::OldUi, St::OldMcp] {
            set_jobs(&a, &[id.clone()], &[by]);
            let (before, jobs, files) = (project_json(&a, &id), job_table(&a), std::fs::read_dir(&dir).unwrap().count());
            let (a2, c2) = (a.clone(), calls.clone());
            let got = within(calls[k].0, move || (c2[k].1)(&Host(a2)));
            let name = calls[k].0;
            let e = got.expect_err(&format!("{name} 在忙时成了"));
            assert!(e.contains("正在「") && e.contains("听口播"), "{name}（{by:?}）：{e}");
            assert_eq!(project_json(&a, &id), before, "{name}：草稿变了");
            assert_eq!(job_table(&a), jobs, "{name}：登记变了");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), files, "{name}：草稿文件夹里多了东西");
        }
    }
    set_jobs(&a, &[id.clone()], &[St::OldMcp]);
    let a2 = a.clone();
    let i2 = id.clone();
    within("open", move || Host(a2).open(&i2)).unwrap();
    assert_eq!(a.sessions.current().as_deref(), Some(id.as_str()));
    let _ = other;
    a.running.lock().unwrap().clear();
}

#[test]
fn current_draft_moves_only_on_open() {
    let mut n = 0;
    for start in [None, Some(0usize), Some(1)] {
        for call in ["open", "open_now", "snapshot"] {
            for target in 0..3usize {
                let t = tmp();
                let a = app_in(t.path());
                let ids = [new_draft(&a, "A").0, new_draft(&a, "B").0, "no-such-draft".to_string()];
                a.sessions.apply(&ids[1], &ops(json!([{ "op": "add_track", "kind": "audio" }])), By::Ui).unwrap();
                if let Some(s0) = start {
                    a.sessions.open(&ids[s0]).unwrap();
                }
                let was = a.sessions.current();
                let x = &ids[target];
                let got = match call {
                    "open" => a.sessions.open(x).map(|c| c.project),
                    "open_now" => a.sessions.open_now(x).map(|(c, busy)| { assert!(!busy); c.project }),
                    _ => a.sessions.snapshot(x).map(|c| c.project),
                };
                let case = format!("从 {was:?} {call}({x})");
                if target == 2 {
                    assert!(got.is_err(), "{case}");
                    assert_eq!(a.sessions.current(), was, "{case}");
                } else {
                    let p = got.unwrap_or_else(|e| panic!("{case}：{e:?}"));
                    assert_eq!(serde_json::to_value(&p).unwrap(), project_json(&a, x), "{case}：快路给的跟拿锁读的不一样");
                    let want = if call == "snapshot" { was } else { Some(x.clone()) };
                    assert_eq!(a.sessions.current(), want, "{case}");
                }
                n += 1;
            }
        }
    }
    assert_eq!(n, 27);
}

#[test]
fn reads_during_a_long_job_see_whole_steps() {
    let t = tmp();
    let a = app_in(t.path());
    let (id, _) = new_draft(&a, "长活");
    let (other, _) = new_draft(&a, "别的");
    let main = main_track(&a, &id);
    let clips = |p: &yunxin_core::Project| p.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let mut r = Rng::new(99);
    let mut next = 0i64;
    for round in 0..10 {
        let steps = 1 + r.below(6);
        let base = clips(&a.sessions.project(&id).unwrap());
        a.sessions.open(&other).unwrap();
        let (step_tx, step_rx) = mpsc::channel::<usize>();
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let (a2, i2, m2) = (a.clone(), id.clone(), main.clone());
        let start = next;
        next += steps as i64 + 1;
        let worker = std::thread::spawn(move || {
            a2.sessions
                .with(&i2, By::Ui, move |s| {
                    for k in 0..steps {
                        step_tx.send(k).unwrap();
                        go_rx.recv().unwrap();
                        let at = (start + k as i64) * 2_000_000;
                        s.apply(&ops(json!([{ "op": "add_clip", "track": m2, "clip": { "id": format!("s{}", start + k as i64), "start": at, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "a.jpg" } } }])), "加一段")?;
                    }
                    step_tx.send(steps).unwrap();
                    go_rx.recv().unwrap();
                    Ok(())
                })
                .unwrap();
        });
        for k in 0..=steps {
            assert_eq!(step_rx.recv().unwrap(), k);
            let (a3, i3) = (a.clone(), id.clone());
            let snap = within("snapshot", move || a3.sessions.snapshot(&i3)).unwrap();
            assert_eq!(clips(&snap.project), base + k, "第 {round} 轮做完 {k} 步时 snapshot 不对");
            assert_eq!(a.sessions.current().as_deref(), Some(other.as_str()), "snapshot 换了当前草稿");
            let (a4, i4) = (a.clone(), id.clone());
            let (now, busy) = within("open_now", move || a4.sessions.open_now(&i4)).unwrap();
            assert!(busy, "第 {round} 轮：拿着锁却说不忙");
            assert_eq!(clips(&now.project), base + k);
            assert_eq!(a.sessions.current().as_deref(), Some(id.as_str()));
            a.sessions.open_now(&other).unwrap();
            go_tx.send(()).unwrap();
        }
        worker.join().unwrap();
        let snap = a.sessions.snapshot(&id).unwrap();
        assert_eq!(serde_json::to_value(&snap.project).unwrap(), project_json(&a, &id));
        assert_eq!(clips(&snap.project), base + steps);
    }
}


#[cfg(unix)]
#[test]
fn launcher_passes_paths_through_untouched() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp();
    let base = canon(t.path());
    let parts = ["'", "\"", "$HOME", "`id`", "\\", " ", "\n", "草稿", "😀", ";", "&&", "*", "~", "$(echo x)", "a", "'\\''"];
    let mut r = Rng::new(31);
    let name = |r: &mut Rng| -> String { (0..1 + r.below(6)).map(|_| *r.pick(&parts)).collect() };
    for case in 0..60 {
        let data = base.join(format!("d{case}")).join(name(&mut r));
        let app = if r.one_in(3) { None } else { Some(base.join(format!("a{case}")).join(name(&mut r))) };
        let dir = base.join(format!("m{case}")).join(name(&mut r));
        std::fs::create_dir_all(&dir).unwrap();
        let mcp = dir.join("yunxin-mcp");
        std::fs::write(&mcp, "#!/bin/sh\nprintf '%s\\0' \"$YUNXIN_DATA_DIR\" \"$YUNXIN_APP\" \"$YUNXIN_EDITION\" \"$@\"\n").unwrap();
        std::fs::set_permissions(&mcp, std::fs::Permissions::from_mode(0o755)).unwrap();
        let launcher = base.join(format!("l{case}.sh"));
        std::fs::write(&launcher, yunxin_app::bridge::launcher_text(&mcp, &data, app.as_deref())).unwrap();
        let args = [name(&mut r), name(&mut r)];
        let out = std::process::Command::new("/bin/sh").arg(&launcher).args(&args).current_dir(&base).env_clear().env("PATH", "/usr/bin:/bin").output().unwrap();
        let mut want = Vec::new();
        for v in [s(&data), app.as_deref().map(s).unwrap_or_default(), String::new(), args[0].clone(), args[1].clone()] {
            want.extend(v.into_bytes());
            want.push(0);
        }
        assert!(out.status.success() && out.stderr.is_empty(), "第 {case} 组：{:?} {}", out.status, String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&want), "第 {case} 组（种子 31）：数据目录 {data:?} .app {app:?} 参数 {args:?}");
        assert!(!base.join("x").exists(), "第 {case} 组：路径里的字被 sh 执行了");
    }
}
