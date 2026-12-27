use crate::editor::{Changed, TaskBase};
use crate::error::{CmdError, Res};
use crate::App;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::Notify;
use tokio::time::{Duration, Instant};
use yunxin_ai::{CancellationToken, Editor, ToolOutput, ToolSpec};

#[derive(Clone, Copy, Serialize)]
struct Summary {
    revision: u64,
    tracks: usize,
    clips: usize,
    cues: usize,
    duration: i64,
}

impl From<&Changed> for Summary {
    fn from(change: &Changed) -> Self {
        let tracks = &change.project.tracks;
        let count = |caption| tracks.iter()
            .filter(|t| (t.kind == yunxin_core::TrackKind::Caption) == caption)
            .map(|t| t.clips.len()).sum();
        Self {
            revision: change.revision,
            tracks: tracks.len(),
            clips: count(false),
            cues: count(true),
            duration: yunxin_core::duration(&change.project),
        }
    }
}

#[derive(Clone, Serialize)]
struct Step {
    name: String,
    state: &'static str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    id: String,
    task: u64,
    seq: u64,
    step: usize,
    phase: &'static str,
    paused: bool,
    stale: bool,
    undone: bool,
    can_undo: bool,
    before: Summary,
    after: Summary,
    steps: Vec<Step>,
}

impl Snapshot {
    fn active(&self) -> bool {
        matches!(self.phase, "planning" | "waiting" | "running")
    }

    fn send(&self, app: &App) {
        (app.emit)("ai:task", serde_json::to_value(self).unwrap_or_default());
    }
}

struct Task {
    view: Snapshot,
    base: Option<TaskBase>,
    undoable: bool,
    position: Option<usize>,
    revision: u64,
    token: CancellationToken,
    notify: Arc<Notify>,
    skip: bool,
    proceed: bool,
}

impl Task {
    fn publish(&mut self) -> Snapshot {
        self.view.seq += 1;
        self.view.clone()
    }
}

#[derive(Default)]
pub(crate) struct Tasks(Mutex<HashMap<String, Task>>);

#[derive(Clone)]
pub(crate) struct Permit {
    tasks: Arc<Tasks>,
    draft: String,
    task: u64,
}

impl Permit {
    pub(crate) fn new(tasks: Arc<Tasks>, id: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { tasks, draft: id.to_owned(), task: NEXT.fetch_add(1, Ordering::Relaxed) }
    }
}

tokio::task_local! {
    static WRITE: (Permit, usize, u64);
}

pub(crate) fn scoped<T>(permit: Option<&Permit>, work: impl FnOnce() -> T) -> T {
    let Some(permit) = permit else { return work() };
    let (step, revision) = permit.tasks.lock().get(&permit.draft)
        .map(|r| (r.view.step, r.revision)).unwrap_or_default();
    WRITE.sync_scope((permit.clone(), step, revision), work)
}

pub(crate) fn check_locked(id: &str, revision: u64, current: impl FnOnce(&TaskBase) -> bool) -> Res<()> {
    WRITE.try_with(|(permit, step, expected)| {
        let tasks = permit.tasks.lock();
        let run = tasks.get(id).ok_or_else(stale)?;
        if permit.draft != id || permit.task != run.view.task || run.view.phase != "running"
            || run.view.step != *step || run.view.stale || run.token.is_cancelled()
            || *expected != revision || run.revision != revision || !run.base.as_ref().is_some_and(current)
        {
            return Err(stale());
        }
        Ok(())
    }).unwrap_or_else(|_| if cfg!(test) { Ok(()) } else { Err(stale()) })
}

impl Tasks {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Task>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn snapshot(&self, id: &str) -> Option<Snapshot> {
        self.lock().get(id).map(|task| task.view.clone())
    }

    pub(crate) fn clear(&self, id: &str) {
        let mut tasks = self.lock();
        if tasks.get(id).is_some_and(|task| !task.view.active()) {
            tasks.remove(id);
        }
    }

    pub(crate) fn changed(&self, payload: &Value) {
        let Some(id) = payload["id"].as_str() else { return };
        let mut tasks = self.lock();
        let Some(task) = tasks.get_mut(id) else { return };
        if task.view.undone || task.view.stale { return; }
        if task.view.phase == "running" && payload["by"] == "ai"
            && payload["revision"].as_u64() == Some(task.revision + 1)
        {
            task.revision += 1;
            if payload["undoStep"] != true || payload["unsaved"] == true {
                task.undoable = false;
            }
        } else {
            task.view.stale = true;
            task.view.can_undo = false;
            task.view.seq += 1;
            if task.view.active() { task.token.cancel(); }
        }
    }
}

pub(crate) fn stale() -> CmdError {
    CmdError::new("stale", crate::lang::tr("任务或草稿已变化，请查看当前步骤", "The task or draft changed. Check the current step."))
}

pub(crate) fn control(app: &App, id: &str, task: u64, step: usize, action: &str) -> Res<Option<Changed>> {
    let (base, revision, position) = {
        let mut tasks = app.assistant.lock();
        let run = tasks.get_mut(id).filter(|t| t.view.task == task && t.view.step == step && !t.view.stale).ok_or_else(stale)?;
        let view = &mut run.view;
        if action != "undo" {
            if !view.active() || run.token.is_cancelled() || run.skip || run.proceed {
                return Err(stale());
            }
            match action {
                "pause" => view.paused = true,
                "resume" if view.paused || view.phase == "waiting" => {
                    view.paused = false;
                    run.proceed = view.phase == "waiting";
                }
                "skip" if view.phase == "waiting" => run.skip = true,
                _ => return Err(stale()),
            }
            let next = run.publish();
            run.notify.notify_one();
            drop(tasks);
            next.send(app);
            return Ok(None);
        }
        if view.active() || !view.can_undo || view.undone { return Err(stale()); }
        (run.base.clone().ok_or_else(stale)?, run.revision, run.position.ok_or_else(stale)?)
    };
    app.ensure_not_busy(id)?;
    let result = app.sessions.undo_task(id, &base, revision, position, || {
        app.assistant.lock().get(id).is_some_and(|r| r.view.task == task && r.view.can_undo)
    })?;
    let mut tasks = app.assistant.lock();
    if let Some(run) = tasks.get_mut(id).filter(|r| r.view.task == task) {
        run.view.undone = true;
        run.view.can_undo = false;
        run.view.stale = false;
        let next = run.publish();
        drop(tasks);
        next.send(app);
    }
    Ok(Some(result))
}

pub(crate) struct Steps<E> {
    app: Arc<App>,
    initial: Changed,
    tools: E,
    token: CancellationToken,
    notify: Arc<Notify>,
    task: u64,
    finished: bool,
}

impl<E> Steps<E> {
    pub(crate) fn begin(app: Arc<App>, initial: Changed, token: CancellationToken, tools: E, permit: Permit) -> Self {
        let task = permit.task;
        let notify = Arc::new(Notify::new());
        let id = initial.id.clone();
        let base = app.sessions.task_base(&id, initial.revision).ok();
        let before = Summary::from(&initial);
        let view = Snapshot {
            id: id.clone(), task, seq: 1, step: 0, phase: "planning", paused: false,
            stale: base.is_none() || permit.draft != id || !Arc::ptr_eq(&permit.tasks, &app.assistant),
            undone: false, can_undo: false, before, after: before, steps: vec![],
        };
        if view.stale { token.cancel(); }
        app.assistant.lock().insert(id, Task {
            view: view.clone(), base, undoable: true, revision: initial.revision, position: None, token: token.clone(),
            notify: notify.clone(), skip: false, proceed: false,
        });
        view.send(&app);
        Self { app, initial, tools, token, notify, task, finished: false }
    }

    fn update(&self, change: impl FnOnce(&mut Task)) {
        let mut tasks = self.app.assistant.lock();
        if let Some(run) = tasks.get_mut(&self.initial.id).filter(|r| r.view.task == self.task) {
            change(run);
            let next = run.publish();
            drop(tasks);
            next.send(&self.app);
        }
    }

    pub(crate) fn finish(&mut self, ok: bool) {
        self.finished = true;
        let id = &self.initial.id;
        let end = self.app.assistant.lock().get(id)
            .filter(|r| r.view.task == self.task && r.undoable && !r.view.stale)
            .and_then(|r| Some((r.base.clone()?, r.revision)));
        let position = end.and_then(|(base, rev)| {
            if rev == self.initial.revision { return None; }
            self.app.sessions.task_undo_position(id, &base, rev, &self.initial.project).ok()
        });
        self.update(|run| {
            let view = &mut run.view;
            run.position = position;
            view.can_undo = position.is_some() && !view.stale;
            view.paused = false;
            view.phase = if self.token.is_cancelled() { "stopped" } else if ok { "finished" } else { "failed" };
            if let Some(step) = view.steps.last_mut().filter(|s| matches!(s.state, "waiting" | "running")) {
                step.state = if ok { "stopped" } else { "failed" };
            }
        });
    }

    async fn wait(&mut self, name: &str) -> &'static str {
        let delay = if matches!(name, "jianji_brief" | "jianji_actions" | "jianji_look" | "jianji_projects" | "jianji_job") {
            Duration::ZERO
        } else {
            Duration::from_secs(3)
        };
        let until = Instant::now() + delay;
        loop {
            let paused = {
                let mut tasks = self.app.assistant.lock();
                let Some(run) = tasks.get_mut(&self.initial.id).filter(|r| r.view.task == self.task) else { return "stopped" };
                let state = if self.token.is_cancelled() || run.view.stale { "stopped" }
                    else if run.skip { "skipped" }
                    else if run.proceed || (!run.view.paused && Instant::now() >= until) { "running" }
                    else { "waiting" };
                if state != "waiting" {
                    run.skip = false;
                    run.proceed = false;
                    run.view.phase = if state == "running" { "running" } else { "planning" };
                    if let Some(step) = run.view.steps.last_mut() { step.state = state; }
                    let next = run.publish();
                    drop(tasks);
                    next.send(&self.app);
                    return state;
                }
                run.view.paused
            };
            tokio::select! {
                _ = self.token.cancelled() => {},
                _ = self.notify.notified() => {},
                _ = tokio::time::sleep_until(until), if !paused => {},
            }
        }
    }
}

impl<E> Drop for Steps<E> {
    fn drop(&mut self) {
        if !self.finished { self.finish(false); }
    }
}

impl<E: Editor> Editor for Steps<E> {
    fn tools(&self) -> Vec<ToolSpec> { self.tools.tools() }

    fn rejected(&mut self, name: &str, dispatched: bool) {
        self.update(|run| {
            if dispatched {
                if let Some(last) = run.view.steps.last_mut().filter(|s| s.name == name && s.state == "done") {
                    last.state = "failed";
                }
            } else {
                run.view.step += 1;
                run.view.steps.push(Step { name: name.to_owned(), state: "failed" });
            }
        });
    }

    async fn call(&mut self, name: &str, args: Value) -> ToolOutput {
        self.update(|run| {
            run.view.phase = "waiting";
            run.view.step += 1;
            run.view.steps.push(Step { name: name.to_owned(), state: "waiting" });
        });
        match self.wait(name).await {
            "skipped" => return ToolOutput::fail(crate::lang::tr("用户跳过了这一步。不要重试。", "The user skipped this step. Do not retry.")),
            "running" => (),
            _ => return ToolOutput::fail(crate::lang::tr("任务已停止，未执行。", "Task stopped. No action taken.")),
        }
        let id = &self.initial.id;
        let current = self.app.assistant.lock().get(id).filter(|r| r.view.task == self.task).map(|r| r.revision);
        let before = self.app.sessions.snapshot(id);
        if self.token.is_cancelled() || !before.is_ok_and(|c| Some(c.revision) == current && !c.unsaved) {
            self.token.cancel();
            return ToolOutput::fail(stale().message);
        }
        let result = self.tools.call(name, args).await;
        let after = self.app.sessions.snapshot(id).ok();
        self.update(|run| {
            if let Some(change) = after.filter(|c| !run.view.stale && c.revision == run.revision) {
                run.view.after = Summary::from(&change);
            }
            if let Some(step) = run.view.steps.last_mut() {
                step.state = if result.ok { "done" } else if self.token.is_cancelled() { "stopped" } else { "failed" };
            }
            run.view.phase = "planning";
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::By;
    use serde_json::json;

    struct Edit(Arc<App>, String, Permit);

    fn set(name: &str) -> Vec<yunxin_core::Op> {
        serde_json::from_value(json!([{"op":"set_project","path":"/name","value":name}])).unwrap()
    }

    impl Editor for Edit {
        fn tools(&self) -> Vec<ToolSpec> { vec![] }
        async fn call(&mut self, tool: &str, args: Value) -> ToolOutput {
            if tool == "jianji_look" { return ToolOutput::ok("ok", Value::Null); }
            let name = args["name"].as_str().unwrap();
            let applied = scoped(Some(&self.2), || {
                if name == "late" {
                    self.0.sessions.apply(&self.1, &set("manual-two"), By::Ui).unwrap();
                }
                self.0.sessions.apply(&self.1, &set(name), By::Ai)
            });
            if let Err(e) = applied {
                assert_eq!(e.code, "stale");
                return ToolOutput::fail(e.message);
            }
            ToolOutput::ok("ok", Value::Null)
        }
    }

    fn setup() -> (tempfile::TempDir, Arc<App>, String, Steps<Edit>) {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_, _| {})).unwrap());
        let id = app.store.create(Some("original"), crate::new_project).unwrap().id;
        let initial = app.sessions.apply(&id, &set("manual"), By::Ui).unwrap();
        let permit = Permit::new(app.assistant.clone(), &id);
        let edit = Edit(app.clone(), id.clone(), permit.clone());
        let steps = Steps::begin(app.clone(), initial, CancellationToken::new(), edit, permit);
        (t, app, id, steps)
    }

    async fn decide(steps: &mut Steps<Edit>, action: &str, name: &str) -> bool {
        let app = steps.app.clone();
        let id = steps.initial.id.clone();
        let task = steps.task;
        let (out, ()) = tokio::join!(biased;
            steps.call("jianji_timeline", json!({"name": name})),
            async {
                let view = app.assistant.snapshot(&id).unwrap();
                assert_eq!(view.phase, "waiting");
                assert!(control(&app, &id, task, view.step - 1, action).is_err());
                control(&app, &id, task, view.step, action).unwrap();
            }
        );
        out.ok
    }

    #[tokio::test]
    async fn skip_resume_undo_and_redo_only_the_current_task() {
        let (_t, app, id, mut steps) = setup();
        control(&app, &id, steps.task, 0, "pause").unwrap();
        assert!(!decide(&mut steps, "skip", "skipped").await);
        let waiting = app.assistant.snapshot(&id).unwrap();
        assert!(waiting.paused);
        assert_eq!(waiting.steps[0].state, "skipped");
        assert_eq!(app.sessions.snapshot(&id).unwrap().project.name, "manual");
        assert!(decide(&mut steps, "resume", "first").await);
        assert!(decide(&mut steps, "resume", "second").await);
        steps.finish(true);
        let done = app.assistant.snapshot(&id).unwrap();
        assert!(done.can_undo);
        assert_eq!(done.after.revision, done.before.revision + 2);
        assert!(control(&app, &id, steps.task + 1, done.step, "undo").is_err());
        let changed = control(&app, &id, steps.task, done.step, "undo").unwrap().unwrap();
        assert_eq!(changed.project.name, "manual");
        assert!(control(&app, &id, steps.task, done.step, "undo").is_err());
        assert_eq!(app.sessions.redo(&id, By::Redo).unwrap().project.name, "second");
        assert_eq!(app.sessions.undo(&id, By::Undo).unwrap().project.name, "manual");
        assert_eq!(app.sessions.undo(&id, By::Undo).unwrap().project.name, "original");
    }

    #[tokio::test]
    async fn rejected_steps_do_not_shift_later_controls_or_claim_edits() {
        let (_t, app, id, mut steps) = setup();
        steps.rejected("jianji_look", false);
        assert!(steps.call("jianji_look", json!({})).await.ok);
        steps.rejected("jianji_look", true);
        steps.rejected("jianji_timeline", false);
        assert_eq!(app.sessions.snapshot(&id).unwrap().project.name, "manual");
        assert!(!decide(&mut steps, "skip", "skip").await);
        assert!(decide(&mut steps, "resume", "last").await);
        steps.finish(true);
        let view = app.assistant.snapshot(&id).unwrap();
        assert_eq!(view.step, 5);
        assert_eq!(view.steps.iter().map(|s| s.state).collect::<Vec<_>>(), ["failed", "failed", "failed", "skipped", "done"]);
        assert_eq!(view.after.revision, view.before.revision + 1);
        assert_eq!(app.sessions.snapshot(&id).unwrap().project.name, "last");
        assert_eq!(control(&app, &id, view.task, view.step, "undo").unwrap().unwrap().project.name, "manual");
    }

    #[tokio::test]
    async fn pending_timeline_edits_cannot_overwrite_a_newer_manual_revision() {
        let (_t, app, id, mut steps) = setup();
        assert!(!decide(&mut steps, "resume", "late").await);
        steps.finish(true);
        let view = app.assistant.snapshot(&id).unwrap();
        assert!(view.stale && !view.can_undo);
        assert_eq!(app.sessions.snapshot(&id).unwrap().project.name, "manual-two");
    }

    #[test]
    fn locked_writes_require_the_active_draft_task_step_and_session() {
        let (_t, app, id, steps) = setup();
        let permit = &steps.tools.2;
        let other = app.store.create(Some("other"), crate::new_project).unwrap().id;
        let second = Permit::new(app.assistant.clone(), &other);
        let peer = Steps::begin(app.clone(), app.sessions.open(&other).unwrap(), CancellationToken::new(), (), second.clone());
        let write = |key: &str| app.sessions.with_brain(key, By::Ai, |s| {
            s.apply(&set("unexpected"), "edit")?;
            Ok(())
        });
        let run = |r: &mut Task| {
            r.view.phase = "running";
            r.view.step += 1;
        };
        scoped(Some(permit), || assert_eq!(write(&id).unwrap_err().code, "stale"));
        steps.update(run);
        peer.update(run);
        scoped(Some(permit), || {
            assert_eq!(write(&other).unwrap_err().code, "stale");
            steps.update(run);
            assert_eq!(write(&id).unwrap_err().code, "stale");
        });
        let old = Permit::new(app.assistant.clone(), &id);
        scoped(Some(&old), || assert_eq!(write(&id).unwrap_err().code, "stale"));
        scoped(Some(&second), || {
            app.sessions.close_checked(&other).unwrap();
            assert_eq!(app.sessions.open(&other).unwrap().revision, 0);
            assert_eq!(write(&other).unwrap_err().code, "stale");
        });
        scoped(Some(permit), || {
            app.sessions.apply(&id, &set("latest"), By::Ui).unwrap();
            assert_eq!(app.sessions.undo_checked(&id, By::Ai, None).unwrap_err().code, "stale");
            assert_eq!(write(&id).unwrap_err().code, "stale");
        });
        assert_eq!(app.sessions.snapshot(&id).unwrap().project.name, "latest");
        assert_eq!(app.sessions.snapshot(&other).unwrap().project.name, "other");
    }

    #[tokio::test]
    async fn stale_manual_edits_and_noops_never_become_task_undo() {
        let (_t, app, id, mut steps) = setup();
        assert!(decide(&mut steps, "resume", "manual").await);
        steps.finish(true);
        assert!(!app.assistant.snapshot(&id).unwrap().can_undo);
        let permit = Permit::new(app.assistant.clone(), &id);
        let mut next = Steps::begin(app.clone(), app.sessions.open(&id).unwrap(), CancellationToken::new(), Edit(app.clone(), id.clone(), permit.clone()), permit);
        assert!(decide(&mut next, "resume", "assistant").await);
        control(&app, &id, next.task, 1, "pause").unwrap();
        let (out, ()) = tokio::join!(biased;
            next.call("jianji_timeline", json!("late")),
            async { app.sessions.apply(&id, &set("manual-two"), By::Ui).unwrap(); }
        );
        assert!(!out.ok);
        next.finish(true);
        let view = app.assistant.snapshot(&id).unwrap();
        assert!(view.stale && !view.can_undo);
        assert!(control(&app, &id, next.task, view.step, "undo").is_err());
        assert_eq!(app.sessions.snapshot(&id).unwrap().project.name, "manual-two");
    }
}
