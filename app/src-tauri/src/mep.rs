mod files;
mod protocol;

use crate::bridge::{mep_activity, Host};
use crate::dirs::now_ms;
use crate::editor::Changed;
use crate::error::{CmdError, Res};
use crate::App;
use protocol::*;
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, MutexGuard};
use std::time::Duration;
use yunxin_core::{query::find_clip, secs, Project};
use yunxin_mcp::bridge::{random_token, Activity};

pub(crate) use files::recover;

const MAX_SEEN: usize = 4096;

struct SeenIds {
    set: HashSet<String>,
    order: VecDeque<String>,
}

impl SeenIds {
    fn new() -> Self {
        SeenIds {
            set: HashSet::new(),
            order: VecDeque::new(),
        }
    }

    fn insert(&mut self, id: String) -> bool {
        if !self.set.insert(id.clone()) {
            return false;
        }
        self.order.push_back(id);
        while self.set.len() > MAX_SEEN {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
        true
    }
}

pub(crate) struct Order {
    root: PathBuf,
    project: String,
    key: Option<String>,
    status: Value,
    seen: SeenIds,
}

fn lock(app: &App) -> MutexGuard<'_, Option<Order>> {
    app.mep.lock().unwrap_or_else(|e| e.into_inner())
}

impl Order {
    fn command(&self) -> String {
        format!("请在协作目录「{}」按我的要求剪辑。本单口令「{}」。先读 README.md，每次使用最新 project.json，遇到冲突请重新核对，勿公开口令。", self.root.display(), self.key.as_deref().unwrap_or_default())
    }

    fn revision(&self) -> &str {
        self.status["revision"].as_str().unwrap_or_default()
    }

    fn wire_revision(&self, revision: u64) -> String {
        let nonce = self.status["order"].as_str().unwrap_or_default().trim_start_matches("o-");
        format!("{nonce}{revision:016x}")
    }

    fn refresh(&mut self, app: &App) -> Res<Changed> {
        let snapshot = app.sessions.snapshot(&self.project)?;
        let revision = self.wire_revision(snapshot.revision);
        if self.revision() != revision {
            let v = mirror(&snapshot.project, &revision);
            files::write(&self.root.join("project.json"), &serde_json::to_vec(&v)?, false)?;
            self.status["revision"] = json!(revision);
        }
        Ok(snapshot)
    }

    fn heartbeat(&mut self) -> io::Result<()> {
        self.status["alive"] = json!(now_ms());
        files::write(&self.root.join("status.json"), &serde_json::to_vec(&self.status)?, false)
    }

    fn close(&mut self, state: &str) {
        let key = self.key.take();
        self.status["state"] = json!(state);
        self.status["order"] = Value::Null;
        self.status.as_object_mut().unwrap().remove("expiresAt");
        if let Some(id) = self.status["working"]["id"].as_str() {
            let _ = files::receipt(&self.root, id, &failure(id, self.revision(), issue("order_closed")));
        }
        self.status["working"] = Value::Null;
        let _ = self.heartbeat();
        files::close_pending(&self.root, self.revision(), key.as_deref());
        files::redact(&self.root);
    }

    fn check(&mut self, app: &App) -> bool {
        if app.sessions.current().as_deref() != Some(&self.project) {
            self.close("offline");
        } else if self.key.is_some() && self.status["expiresAt"].as_u64().unwrap_or(0) <= now_ms() {
            self.close("expired");
        }
        self.key.is_some()
    }

    fn refused(&mut self, id: &str, err: &Value) {
        self.status["refused"] = json!({"id":id,"code":err["code"],"message":err["message"],"at":now_ms()});
    }
}

pub(crate) fn transition<T>(app: &App, f: impl FnOnce() -> Res<T>) -> Res<T> {
    let mut active = lock(app);
    let result = f()?;
    if let Some(mut order) = active.take_if(|o| app.sessions.current().as_deref() != Some(&o.project)) {
        order.close("offline");
    }
    Ok(result)
}

pub(crate) fn shutdown(app: &App) {
    if let Some(mut order) = lock(app).take() {
        order.close("offline");
    }
}

pub(crate) fn close_for(app: &App, id: &str) {
    if let Some(mut order) = lock(app).take_if(|o| o.project == id) {
        order.close("offline");
    }
}

pub(crate) fn stop(app: &App, id: &str) {
    if let Some(order) = lock(app).as_mut().filter(|o| o.project == id && o.key.is_some()) {
        order.close("stopped");
    }
}

pub(crate) fn status(app: &App, id: &str) -> Value {
    let mut active = lock(app);
    if app.sessions.current().as_deref() != Some(id) {
        return json!({"state":"offline"});
    }
    let Some(order) = active.as_mut().filter(|o| o.project == id && o.status["state"] != "offline") else {
        return json!({"state":"stopped"});
    };
    if order.check(app) {
        json!({"state":"open","expiresAt":order.status["expiresAt"]})
    } else {
        json!({"state":order.status["state"]})
    }
}

pub(crate) fn start(app: &Arc<App>, id: &str) -> Res<String> {
    let mut active = lock(app);
    if app.sessions.current().as_deref() != Some(id) {
        return Err(CmdError::not_ready("请先打开要协作的草稿"));
    }
    if let Some(order) = active.as_mut() {
        if order.project == id && order.check(app) {
            order.refresh(app)?;
            order.heartbeat()?;
            return Ok(order.command());
        }
        order.close("offline");
    }
    let name = format!("o-{}", &random_token()?[..24]);
    let root = files::create(&app.dirs.data, &name)?;
    let mut order = Order {
        root: root.clone(),
        project: id.to_owned(),
        key: Some(random_token()?),
        seen: SeenIds::new(),
        status: json!({"mep":1,"state":"open","order":name,"expiresAt":now_ms()+IDLE,"working":null,"refused":null}),
    };
    order.refresh(app)?;
    order.heartbeat()?;
    let command = order.command();
    *active = Some(order);
    for heartbeat in [false, true] {
        let weak = Arc::downgrade(app);
        let root = root.clone();
        if std::thread::Builder::new()
            .spawn(move || loop {
                std::thread::sleep(Duration::from_millis(if heartbeat { HEARTBEAT } else { 200 }));
                let Some(app) = weak.upgrade() else { break };
                let mut active = lock(&app);
                let Some(order) = active.as_mut().filter(|o| o.root == root && o.status["state"] != "offline") else {
                    break;
                };
                if heartbeat {
                    let refresh_failed = order.key.is_some() && order.check(&app) && order.refresh(&app).is_err();
                    if refresh_failed || order.heartbeat().is_err() {
                        order.close("offline");
                        *active = None;
                        break;
                    }
                    continue;
                }
                drop(active);
                if serve(&app, &root).is_err() {
                    if let Some(order) = lock(&app).as_mut().filter(|o| o.root == root) {
                        order.close("offline");
                    }
                    break;
                }
            })
            .is_err()
        {
            active.as_mut().unwrap().close("offline");
            return Err(CmdError::not_ready("文件协作暂时不可用"));
        }
    }
    Ok(command)
}

fn serve(app: &Arc<App>, root: &Path) -> io::Result<()> {
    for id in files::ordered(&root.join("requests"))? {
        let mut active = lock(app);
        let Some(order) = active.as_mut().filter(|o| o.root == root && o.status["state"] != "offline") else {
            break;
        };
        files::check(&root.join("results"))?;
        if order.key.as_ref().is_some_and(|k| id.contains(k)) {
            let _ = files::take(root, &id);
            continue;
        }
        if !order.seen.insert(id.clone()) || root.join(format!("results/{id}.json")).symlink_metadata().is_ok() {
            let _ = files::take(root, &id);
            order.refused(&id, &issue("id_used"));
            order.heartbeat()?;
            continue;
        }
        order.status["working"] = json!({"id":id,"text":"正在处理","at":now_ms()});
        order.heartbeat()?;
        let bytes = files::take(root, &id);
        let job = prepare(app, order, &id, bytes);
        drop(active);
        let (mut active, outcome) = match job.and_then(|(snapshot, task)| run(app, root, &id, snapshot, task)) {
            Ok((active, value)) => (active, Ok(value)),
            Err(error) => (lock(app), Err(error)),
        };
        let Some(order) = active.as_mut().filter(|o| o.root == root && o.status["working"]["id"] == id) else {
            continue;
        };
        if outcome.is_ok() || order.check(app) {
            order.refresh(app).map_err(io::Error::other)?;
        }
        if order.status["working"]["id"] != id {
            continue;
        }
        let value = match outcome {
            Ok(v) => v,
            Err(e) => {
                if matches!(e["code"].as_str(), Some("unauthorized" | "order_closed")) {
                    order.refused(&id, &e);
                }
                failure(&id, order.revision(), e)
            }
        };
        files::receipt(root, &id, &value)?;
        order.status["working"] = Value::Null;
        order.heartbeat()?;
    }
    Ok(())
}

fn prepare(app: &App, order: &mut Order, id: &str, bytes: io::Result<Vec<u8>>) -> Result<(Changed, Job), Value> {
    if !order.check(app) {
        return Err(issue("order_closed"));
    }
    let snap = order.refresh(app).map_err(|_| issue("busy"))?;
    let job = parse(
        &bytes.map_err(|_| issue("bad_request"))?,
        id,
        order.key.as_deref().unwrap(),
        order.revision(),
        &snap.project,
    )?;
    if snap.unsaved {
        return Err(issue("needs_user"));
    }
    order.status["expiresAt"] = json!(now_ms() + IDLE);
    Ok((snap, job))
}

type Committed<'a> = Result<(MutexGuard<'a, Option<Order>>, Value), Value>;

fn run<'a>(app: &'a Arc<App>, root: &Path, id: &str, snap: Changed, job: Job) -> Committed<'a> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let (action, count) = match &job {
        Job::Apply(ops) => ("apply", ops.len()),
        Job::Frames(look) => ("frames", look.times.len()),
    };
    let mut event = Activity {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        action: action.into(),
        count: Some(count),
        project: Some(snap.id.clone()),
        ..Default::default()
    };
    mep_activity(app, &event);
    let result = execute(app, root, id, &snap, job, &mut event);
    event.success = Some(result.is_ok());
    mep_activity(app, &event);
    result
}

fn current<'a>(app: &'a App, root: &Path, snap: &Changed) -> Result<MutexGuard<'a, Option<Order>>, Value> {
    let mut active = lock(app);
    let order = active
        .as_mut()
        .filter(|o| o.root == root && o.project == snap.id)
        .ok_or_else(|| issue("order_closed"))?;
    if !order.check(app) {
        return Err(issue("order_closed"));
    }
    if app.sessions.snapshot(&snap.id).map_err(|_| issue("busy"))?.revision != snap.revision {
        return Err(issue("conflict"));
    }
    Ok(active)
}

fn execute<'a>(app: &'a Arc<App>, root: &Path, id: &str, snap: &Changed, job: Job, event: &mut Activity) -> Committed<'a> {
    app.ensure_not_busy(&snap.id).map_err(|_| issue("busy"))?;
    let p = &snap.project;
    let mut value = json!({"mep":1,"ok":true,"id":id,"result":{}});
    let mut rev = snap.revision;
    let active;
    match job {
        Job::Apply(ops) => {
            let done = yunxin_core::apply(p, &ops).map_err(ops_error)?;
            if done.project == *p {
                return Err(issue("bad_request"));
            }
            let created: Vec<_> = done
                .created
                .iter()
                .filter(|c| find_clip(&done.project, c).is_some())
                .map(alias)
                .collect();
            if !created.is_empty() {
                value["changes"] = json!({"created":created,"removed":[]});
            }
            active = current(app, root, snap)?;
            Host(app.clone())
                .apply_checked(&snap.id, &ops, &[], Some(rev), event)
                .map_err(|e| {
                    issue(match e.code.as_str() {
                        "stale" => "conflict",
                        "busy" => "busy",
                        _ => "interrupted",
                    })
                })?;
            rev += 1;
        }
        Job::Frames(look) => {
            let tmp = tempfile::tempdir().map_err(|_| issue("failed"))?;
            let dir = app.store.dir(&snap.id).map_err(|_| issue("not_ready"))?;
            let mut outputs = Vec::new();
            for (i, t) in look.times.iter().enumerate() {
                drop(current(app, root, snap)?);
                let filename = format!("looks/{id}-{i}.png");
                let path = tmp.path().join(format!("{i}.png"));
                render(app, p, &dir, secs(*t), look.width.unwrap_or(540), &path)?;
                outputs.push((filename, path));
            }
            active = current(app, root, snap)?;
            let mut names = Vec::new();
            for (name, path) in outputs {
                let bytes = std::fs::read(path).map_err(|_| issue("failed"))?;
                files::write(&root.join(&name), &bytes, true).map_err(|_| issue("failed"))?;
                names.push(name);
            }
            value["result"] = json!({"files":names});
        }
    }
    value["revision"] = json!(active.as_ref().unwrap().wire_revision(rev));
    value["at"] = json!(now_ms());
    Ok((active, value))
}

fn render_size(p: &Project, width: u32) -> (u32, u32) {
    let even = |v: u32| (v & !1).max(2);
    let sw = p.stage.width.max(1) as f64;
    let sh = p.stage.height.max(1) as f64;
    let w = even(width);
    let h = even(((w as f64) * sh / sw).round() as u32);
    (w, h)
}

fn render(app: &App, p: &Project, dir: &Path, at: i64, width: u32, out: &Path) -> Result<(), Value> {
    let (w, h) = render_size(p, width);
    let fonts = [crate::models::font_dir(app.models.store())];
    let warnings = yunxin_engine::cover::export(p, dir, at, &Default::default(), out, &fonts, Some((w, h)))
        .map_err(|_| issue("not_ready"))?;
    if !warnings.is_empty() {
        return Err(issue("not_ready"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use crate::dirs::Dirs;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn seen_ids_and_render_size_bounds() {
        let mut seen = SeenIds::new();
        for i in 0..MAX_SEEN {
            assert!(seen.insert(format!("r{i}")));
        }
        assert!(!seen.insert("r0".into()));
        assert_eq!(seen.set.len(), MAX_SEEN);
        assert!(seen.insert("extra".into()));
        assert_eq!(seen.set.len(), MAX_SEEN);
        assert!(seen.insert("r0".into()));

        let mut p = yunxin_core::Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        assert_eq!(render_size(&p, 181), (180, 320));
        assert_eq!(render_size(&p, 1), (2, 4));
        p.stage.width = 2000;
        p.stage.height = 1;
        let (w, h) = render_size(&p, 3);
        assert!(w >= 2 && h >= 2 && w % 2 == 0 && h % 2 == 0);
        p.stage.width = 0;
        p.stage.height = 0;
        let (w, h) = render_size(&p, 0);
        assert_eq!((w, h), (2, 2));
    }

    #[test]
    fn existing_mep_dir_enforces_0700_permissions() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().join("mep");
        fs::create_dir_all(&base).unwrap();
        fs::set_permissions(&base, fs::Permissions::from_mode(0o755)).unwrap();
        let root = files::create(t.path(), "o-2222222222222222").unwrap();
        assert_eq!(fs::metadata(&base).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&root).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn delete_and_storage_move_unbind_active_mep() {
        let t = tempfile::tempdir().unwrap();
        let dirs = Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = app.store.create(Some("删前协作"), crate::new_project).unwrap().id;
        app.sessions.open(&id).unwrap();
        start(&app, &id).unwrap();
        let root = lock(&app).as_ref().unwrap().root.clone();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(crate::projects::delete_with_chat(&app, &id)).unwrap();
        assert!(lock(&app).is_none());
        let st: Value = serde_json::from_slice(&fs::read(root.join("status.json")).unwrap()).unwrap();
        assert_eq!(st["state"], "offline");
        assert!(!root.join("project.json").exists());

        let id2 = app.store.create(Some("搬家协作"), crate::new_project).unwrap().id;
        app.sessions.open(&id2).unwrap();
        start(&app, &id2).unwrap();
        let root2 = lock(&app).as_ref().unwrap().root.clone();
        let dst = t.path().join("moved-home");
        crate::storage::move_to(&app, dst.to_str().unwrap()).unwrap();
        assert!(lock(&app).is_none());
        let st2: Value = serde_json::from_slice(&fs::read(root2.join("status.json")).unwrap()).unwrap();
        assert_eq!(st2["state"], "offline");
        assert!(!root2.join("project.json").exists());
    }

    #[test]
    fn heartbeat_stops_when_status_cannot_be_written() {
        let t = tempfile::tempdir().unwrap();
        let dirs = Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = app.store.create(Some("中断协作"), crate::new_project).unwrap().id;
        app.sessions.open(&id).unwrap();
        start(&app, &id).unwrap();
        let active = lock(&app);
        let root = active.as_ref().unwrap().root.clone();
        assert!(root.join("project.json").is_file());
        fs::remove_file(root.join("status.json")).unwrap();
        fs::create_dir(root.join("status.json")).unwrap();
        drop(active);
        let deadline = std::time::Instant::now() + Duration::from_secs(6);
        while lock(&app).is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(lock(&app).is_none());
        assert!(!root.join("project.json").exists());
    }
}
