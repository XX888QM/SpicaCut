
use crate::error::{CmdError, Res};
use crate::projects::Store;
use crate::Emit;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use yunxin_core::{Op, Project};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Open,
    Ui,
    Ai,
    Mcp,
    Undo,
    Redo,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_warning: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unsaved: bool,
    pub id: String,
    pub revision: u64,
    #[serde(serialize_with = "with_len")]
    pub project: Project,
    pub created: Vec<String>,
    pub can_undo: bool,
    pub undo_step: bool,
    pub can_redo: bool,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub by: By,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ops: Option<Vec<Op>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<String>>,
}

fn add_len(tracks: &[yunxin_core::Track], v: &mut Value) {
    for (t, tv) in tracks.iter().zip(v.as_array_mut().into_iter().flatten()) {
        for (c, cv) in t
            .clips
            .iter()
            .zip(tv["clips"].as_array_mut().into_iter().flatten())
        {
            cv["len"] = c.len().into();
            if let yunxin_core::Source::Compound { tracks } = &c.source {
                add_len(tracks, &mut cv["source"]["tracks"]);
            }
        }
    }
}

fn with_len<S: serde::Serializer>(p: &Project, ser: S) -> Result<S::Ok, S::Error> {
    let mut v = serde_json::to_value(p).map_err(serde::ser::Error::custom)?;
    add_len(&p.tracks, &mut v["tracks"]);
    for (index, timeline) in p.timelines.iter().enumerate() {
        if let Some(body) = &timeline.body {
            add_len(&body.tracks, &mut v["timelines"][index]["body"]["tracks"]);
        }
    }
    v.serialize(ser)
}

#[derive(Default)]
struct Live {
    revision: AtomicU64,
    by: Mutex<Option<By>>,
    created: Mutex<Vec<String>>,
    dirty: AtomicBool,
}

struct Slot {
    s: yunxin_engine::Session,
    live: Arc<Live>,
}

#[derive(Clone)]
pub(crate) struct TaskBase {
    live: std::sync::Weak<Live>,
    position: usize,
}

pub type BrainMaker =
    Box<dyn Fn() -> Option<Box<dyn yunxin_engine::Brain + Send + Sync>> + Send + Sync>;
pub type SpeakerMaker = Box<dyn Fn() -> Box<dyn yunxin_engine::Speaker> + Send + Sync>;
pub type Watcher = Box<dyn Fn(&str, &Project) + Send + Sync>;

pub struct Sessions {
    store: Arc<Store>,
    config: Mutex<yunxin_engine::Config>,
    open: Mutex<HashMap<String, Arc<Mutex<Slot>>>>,
    last: Mutex<Option<String>>,
    emit: Emit,
    brain: Mutex<Option<BrainMaker>>,
    speaker: Mutex<Option<SpeakerMaker>>,
    watch: Arc<Mutex<Option<Watcher>>>,
    groups: Mutex<HashMap<String, (String, usize, usize, u64)>>,
    snaps: Arc<Mutex<HashMap<String, Changed>>>,
    config_gen: Arc<AtomicU64>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sessions {
    pub fn new(store: Arc<Store>, emit: Emit, config: yunxin_engine::Config) -> Sessions {
        Sessions {
            store,
            config: Mutex::new(config),
            open: Mutex::default(),
            last: Mutex::default(),
            emit,
            brain: Mutex::default(),
            speaker: Mutex::default(),
            watch: Arc::default(),
            groups: Mutex::default(),
            snaps: Arc::default(),
            config_gen: Arc::default(),
        }
    }

    pub fn set_brain(&self, b: BrainMaker) {
        *lock(&self.brain) = Some(b);
    }

    pub fn set_speaker(&self, s: SpeakerMaker) {
        *lock(&self.speaker) = Some(s);
    }

    pub fn speaker_now(&self) -> Option<Box<dyn yunxin_engine::Speaker>> {
        lock(&self.speaker).as_ref().map(|m| m())
    }

    pub fn set_watcher(&self, w: Watcher) {
        *lock(&self.watch) = Some(w);
    }

    pub fn add_watcher(&self, w: Watcher) {
        let mut g = lock(&self.watch);
        let old = g.take();
        *g = Some(Box::new(move |id: &str, p: &Project| {
            if let Some(o) = &old {
                o(id, p);
            }
            w(id, p);
        }));
    }

    pub fn refresh_config(&self, config: yunxin_engine::Config) {
        *lock(&self.config) = config.clone();
        let gen = self.config_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let slots: Vec<_> = lock(&self.open).values().cloned().collect();
        for slot in slots {
            let busy = match slot.try_lock() {
                Ok(mut sl) => {
                    sl.s.config = config.clone();
                    false
                }
                Err(std::sync::TryLockError::Poisoned(p)) => {
                    p.into_inner().s.config = config.clone();
                    false
                }
                Err(std::sync::TryLockError::WouldBlock) => true,
            };
            if busy {
                let (c, now) = (config.clone(), self.config_gen.clone());
                std::thread::spawn(move || {
                    let mut sl = lock(&slot);
                    if now.load(Ordering::SeqCst) == gen {
                        sl.s.config = c;
                    }
                });
            }
        }
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    fn changed(id: &str, slot: &Slot, created: Vec<String>, by: By) -> Changed {
        let ed = &slot.s.editor;
        Changed {
            history_warning: (by == By::Open && slot.s.detached_history()).then(|| crate::lang::tr(
                "无法确认旧撤销记录与草稿一致，已保留原记录，本次不加载。",
                "The saved undo history could not be verified. It has been kept but was not loaded.",
            )),
            unsaved: slot.s.needs_save(),
            id: id.into(),
            revision: slot.live.revision.load(Ordering::SeqCst),
            project: ed.project.clone(),
            created,
            can_undo: ed.can_undo(),
            undo_step: false,
            can_redo: ed.can_redo(),
            undo_label: ed.undo_label().map(str::to_string),
            redo_label: ed.redo_label().map(str::to_string),
            by,
            ops: None,
            notes: None,
        }
    }

    fn slot(&self, id: &str) -> Res<Arc<Mutex<Slot>>> {
        let mut open = lock(&self.open);
        if let Some(s) = open.get(id) {
            return Ok(s.clone());
        }
        let dir = self.store.dir(id)?;
        let config = lock(&self.config).clone();
        let mut s = if dir.join(yunxin_engine::FILE).is_file() {
            yunxin_engine::Session::open(&dir, config)?
        } else if let Some(start) = self.store.starting(&dir).filter(|_| dir.is_dir()) {
            yunxin_engine::Session::blank(&dir, &start.name, config)
        } else {
            return Err(CmdError::not_found(format!("找不到这个草稿：{id}")));
        };
        let live = Arc::new(Live::default());
        let (l2, emit, watch, sid, snaps) = (
            live.clone(),
            self.emit.clone(),
            self.watch.clone(),
            id.to_string(),
            self.snaps.clone(),
        );
        s.on_change = Some(Box::new(move |c: &yunxin_engine::Change| {
            if c.ops.is_empty() {
                l2.dirty.store(true, Ordering::SeqCst);
                return;
            }
            let created: Vec<String> = c.created.iter().map(|i| i.0.clone()).collect();
            lock(&l2.created).extend(created.iter().cloned());
            let ch = Changed {
                history_warning: None,
                unsaved: c.unsaved,
                id: sid.clone(),
                revision: l2.revision.fetch_add(1, Ordering::SeqCst) + 1,
                project: c.project.clone(),
                created,
                can_undo: c.can_undo,
                undo_step: c.can_undo,
                can_redo: false,
                undo_label: c.can_undo.then(|| c.label.to_string()),
                redo_label: None,
                by: lock(&l2.by).unwrap_or(By::Ui),
                ops: Some(c.ops.to_vec()),
                notes: Some(c.notes.to_vec()),
            };
            emit(
                "project:changed",
                serde_json::to_value(&ch).unwrap_or(Value::Null),
            );
            if let Some(w) = &*lock(&watch) {
                w(&sid, c.project);
            }
            lock(&snaps).insert(sid.clone(), ch);
        }));
        let slot = Slot { s, live };
        lock(&self.snaps).insert(id.to_string(), Self::changed(id, &slot, Vec::new(), By::Open));
        let slot = Arc::new(Mutex::new(slot));
        open.insert(id.to_string(), slot.clone());
        Ok(slot)
    }

    pub fn with<T>(
        &self,
        id: &str,
        by: By,
        f: impl FnOnce(&mut yunxin_engine::Session) -> Res<T>,
    ) -> Res<(T, Changed)> {
        self.with_revision(id, by, None, f)
    }

    pub(crate) fn with_revision<T>(
        &self, id: &str, by: By, expected: Option<u64>,
        f: impl FnOnce(&mut yunxin_engine::Session) -> Res<T>,
    ) -> Res<(T, Changed)> {
        self.with_revision_slot(id, by, expected, |s, _| f(s))
    }

    fn with_revision_slot<T>(
        &self, id: &str, by: By, expected: Option<u64>,
        f: impl FnOnce(&mut yunxin_engine::Session, &Live) -> Res<T>,
    ) -> Res<(T, Changed)> {
        let speaker = lock(&self.speaker).as_ref().map(|m| m());
        let slot = self.slot(id)?;
        let mut sl = lock(&slot);
        let revision = sl.live.revision.load(Ordering::SeqCst);
        if by == By::Ai {
            crate::assistant::check_locked(id, revision, |base| !sl.s.needs_save() && std::ptr::eq(base.live.as_ptr(), &*sl.live))?;
        }
        if expected.is_some_and(|v| v != revision) {
            return Err(CmdError::new("stale", "草稿已更改，请刷新预览后再应用"));
        }
        if by != By::Ui && by != By::Open {
            lock(&self.groups).remove(id);
        }
        *lock(&sl.live.by) = Some(by);
        lock(&sl.live.created).clear();
        sl.live.dirty.store(false, Ordering::SeqCst);
        sl.s.speaker = speaker;
        let slot_ref = &mut *sl;
        let res = f(&mut slot_ref.s, &slot_ref.live);
        if sl.live.dirty.swap(false, Ordering::SeqCst) {
            sl.live.revision.fetch_add(1, Ordering::SeqCst);
            let c = Self::changed(id, &sl, Vec::new(), by);
            (self.emit)(
                "project:changed",
                serde_json::to_value(&c).unwrap_or(Value::Null),
            );
            if let Some(w) = &*lock(&self.watch) {
                w(id, &c.project);
            }
            lock(&self.snaps).insert(id.to_string(), c);
        }
        let created = std::mem::take(&mut *lock(&sl.live.created));
        let c = Self::changed(id, &sl, created, by);
        res.map(|t| (t, c))
    }

    pub fn with_brain<T>(
        &self,
        id: &str,
        by: By,
        f: impl FnOnce(&mut yunxin_engine::Session) -> Res<T>,
    ) -> Res<(T, Changed)> {
        let brain = lock(&self.brain).as_ref().and_then(|b| b());
        self.with(id, by, move |s| {
            s.brain = brain;
            let r = f(s);
            s.brain = None;
            r
        })
    }

    pub fn open(&self, id: &str) -> Res<Changed> {
        let (_, c) = self.with(id, By::Open, |_| Ok(()))?;
        *lock(&self.last) = Some(id.to_string());
        Ok(c)
    }

    pub fn open_now(&self, id: &str) -> Res<(Changed, bool)> {
        let result = self.read_now(id)?;
        *lock(&self.last) = Some(id.to_string());
        Ok(result)
    }

    pub fn snapshot(&self, id: &str) -> Res<Changed> {
        self.read_now(id).map(|(changed, _)| changed)
    }

    fn read_now(&self, id: &str) -> Res<(Changed, bool)> {
        let slot = self.slot(id)?;
        let now = match slot.try_lock() {
            Ok(sl) => Some(Self::changed(id, &sl, Vec::new(), By::Open)),
            Err(std::sync::TryLockError::Poisoned(p)) => Some(Self::changed(id, &p.into_inner(), Vec::new(), By::Open)),
            Err(std::sync::TryLockError::WouldBlock) => None,
        };
        if let Some(c) = now {
            return Ok((c, false));
        }
        let mut c = lock(&self.snaps)
            .get(id)
            .cloned()
            .ok_or_else(|| CmdError::busy("这个草稿正忙，等一下再开"))?;
        c.by = By::Open;
        c.undo_step = false;
        c.created.clear();
        c.ops = None;
        c.notes = None;
        Ok((c, true))
    }

    pub(crate) fn hold_start(&self, id: &str) -> Res<impl Send + 'static> {
        self.store.starting(&self.store.dir(id)?).map(|_| self.slot(id)).transpose()
    }

    pub(crate) async fn finish_when_idle(&self, id: &str) -> Res<bool> {
        loop {
            match self.finish_start(id) {
                Err(e) if e.code == "busy" => tokio::time::sleep(std::time::Duration::from_millis(160)).await,
                done => return done,
            }
        }
    }

    pub(crate) fn finish_start(&self, id: &str) -> Res<bool> {
        let dir = self.store.dir(id)?;
        let mut open = lock(&self.open);
        if let Some(slot) = open.get(id) {
            Self::flush(slot)?;
        }
        if !self.store.finish_start(&dir)? { return Ok(false); }
        open.remove(id);
        lock(&self.snaps).remove(id);
        lock(&self.groups).remove(id);
        let mut last = lock(&self.last);
        if last.as_deref() == Some(id) { *last = None; }
        Ok(true)
    }

    fn flush(slot: &Arc<Mutex<Slot>>) -> Res<()> {
        if Arc::strong_count(slot) > 1 {
            return Err(CmdError::busy("正在处理这个草稿，请稍后再试"));
        }
        let current = lock(slot);
        if current.s.needs_save() {
            current.s.save()?;
        }
        Ok(())
    }

    pub(crate) fn flush_all(&self) -> Res<()> {
        for slot in lock(&self.open).values() {
            Self::flush(slot)?;
        }
        Ok(())
    }

    pub(crate) fn retry_save(&self, id: &str) -> Res<()> {
        let open = lock(&self.open);
        let slot = open.get(id).ok_or_else(|| CmdError::not_found("请先打开这个草稿"))?;
        Self::flush(slot)
    }

    pub(crate) fn close_checked(&self, id: &str) -> Res<()> {
        let mut open = lock(&self.open);
        if let Some(slot) = open.get(id) { Self::flush(slot)?; }
        open.remove(id);
        lock(&self.snaps).remove(id);
        lock(&self.groups).remove(id);
        let mut last = lock(&self.last);
        if last.as_deref() == Some(id) { *last = None; }
        Ok(())
    }

    #[cfg(test)]
    pub fn close(&self, id: &str) {
        self.close_checked(id).unwrap();
    }

    pub(crate) fn pause_for_move(&self) -> Res<impl Drop + '_> {
        let mut open = lock(&self.open);
        if self.store.has_blank() {
            return Err(CmdError::busy("请先关闭正在编辑的草稿，再更换草稿位置"));
        }
        for slot in open.values() { Self::flush(slot)?; }
        open.clear();
        lock(&self.last).take();
        lock(&self.snaps).clear();
        lock(&self.groups).clear();
        Ok(open)
    }

    pub fn current(&self) -> Option<String> {
        lock(&self.last).clone()
    }

    pub fn project(&self, id: &str) -> Res<Project> {
        let slot = self.slot(id)?;
        let p = lock(&slot).s.project().clone();
        Ok(p)
    }

    pub fn apply(&self, id: &str, ops: &[Op], by: By) -> Res<Changed> {
        self.apply_noted(id, ops, &[], by)
    }

    pub fn apply_noted(&self, id: &str, ops: &[Op], notes: &[String], by: By) -> Res<Changed> {
        self.apply_group(id, ops, notes, None, by)
    }

    pub fn apply_group(&self, id: &str, ops: &[Op], notes: &[String], group: Option<&str>, by: By) -> Res<Changed> {
        self.apply_checked(id, ops, notes, group, by, None)
    }

    pub fn apply_checked(
        &self, id: &str, ops: &[Op], notes: &[String], group: Option<&str>, by: By, expected: Option<u64>,
    ) -> Res<Changed> {
        let notes: Vec<String> = notes.iter().take(ops.len()).cloned().collect();
        let ((created, rev_before), mut c) = self.with_revision_slot(id, by, expected, |s, live| {
            let label = crate::steps::label_of(s.project(), ops);
            let rev_before = live.revision.load(Ordering::SeqCst);
            let before = s.editor.depth();
            let ids = s.apply_noted(ops, &notes, &label)?;
            let rev_after = live.revision.load(Ordering::SeqCst);
            let after = s.editor.depth();
            let mut groups = lock(&self.groups);
            let Some(g) = group.filter(|_| by == By::Ui) else {
                groups.remove(id);
                return Ok((ids, rev_before));
            };
            match groups.get_mut(id) {
                Some((g0, start, last, last_rev))
                    if g0 == g && *last == before && *last_rev == rev_before =>
                {
                    if rev_after > rev_before && after == before + 1 {
                        if s.editor.squash(*start, label.clone()) && s.autosave {
                            s.save()?;
                        }
                        *last = *start + 1;
                        *last_rev = rev_after;
                    } else if after == before {
                        *last_rev = rev_after;
                    }
                }
                _ => {
                    if rev_after > rev_before && after == before + 1 {
                        groups.insert(id.to_string(), (g.to_string(), before, after, rev_after));
                    } else {
                        groups.remove(id);
                    }
                }
            }
            Ok((ids, rev_before))
        })?;
        if c.revision == rev_before {
            return Ok(c);
        }
        c.undo_step = c.can_undo;
        c.created = created.into_iter().map(|i| i.0).collect();
        c.ops = Some(ops.to_vec());
        c.notes = Some(
            (0..ops.len())
                .map(|i| notes.get(i).cloned().unwrap_or_default())
                .collect(),
        );
        Ok(c)
    }

    pub fn snap_points(&self, id: &str, exclude: &[String]) -> Res<Vec<i64>> {
        let ex: Vec<yunxin_core::Id> = exclude.iter().map(|e| yunxin_core::Id(e.clone())).collect();
        Ok(yunxin_core::query::snap_points(&self.project(id)?, &ex))
    }

    pub fn undo(&self, id: &str, by: By) -> Res<Changed> {
        self.undo_checked(id, by, None)
    }

    pub fn undo_checked(&self, id: &str, by: By, expected: Option<u64>) -> Res<Changed> {
        Ok(self.with_revision(id, by, expected, |s| Ok(s.undo()?))?.1)
    }

    pub(crate) fn task_base(&self, id: &str, revision: u64) -> Res<TaskBase> {
        let slot = self.slot(id)?;
        let sl = lock(&slot);
        if sl.live.revision.load(Ordering::SeqCst) != revision || sl.s.needs_save() {
            return Err(crate::assistant::stale());
        }
        Ok(TaskBase { live: Arc::downgrade(&sl.live), position: sl.s.editor.history_position() })
    }

    pub(crate) fn task_undo_position(&self, id: &str, base: &TaskBase, revision: u64, original: &Project) -> Res<usize> {
        let slot = self.slot(id)?;
        let sl = lock(&slot);
        let ed = &sl.s.editor;
        let position = ed.history_position();
        let count = position.saturating_sub(base.position);
        if count == 0 || count > ed.depth() || !std::ptr::eq(base.live.as_ptr(), &*sl.live)
            || sl.live.revision.load(Ordering::SeqCst) != revision || sl.s.needs_save() {
            return Err(crate::assistant::stale());
        }
        let ops: Vec<_> = ed.history().0.iter().rev().take(count).flat_map(|s| s.ops.iter().cloned()).collect();
        let mut restored = yunxin_core::apply(&ed.project, &ops)?.project;
        restored.next_id = original.next_id;
        if &restored != original {
            return Err(crate::assistant::stale());
        }
        Ok(position)
    }

    pub(crate) fn undo_task(&self, id: &str, base: &TaskBase, revision: u64, position: usize, current: impl FnOnce() -> bool) -> Res<Changed> {
        Ok(self.with_revision_slot(id, By::Undo, Some(revision), |s, live| {
            let count = position.saturating_sub(base.position);
            if !std::ptr::eq(base.live.as_ptr(), live) || s.needs_save() || position != s.editor.history_position()
                || count == 0 || count > s.editor.depth() || !current() {
                return Err(crate::assistant::stale());
            }
            let from = s.editor.depth() - count;
            s.editor.squash(from, crate::lang::tr("对话剪辑", "Edit by chat"));
            s.undo()?;
            Ok(())
        })?.1)
    }

    pub fn redo(&self, id: &str, by: By) -> Res<Changed> {
        Ok(self.with(id, by, |s| Ok(s.redo()?))?.1)
    }

    pub fn rename(&self, id: &str, name: &str) -> Res<crate::projects::ProjectInfo> {
        let slot = lock(&self.open).get(id).cloned();
        match slot {
            Some(slot) => {
                let name: String = name
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect();
                if name.is_empty() {
                    return Err(CmdError::invalid("草稿名不能是空的"));
                }
                let mut sl = lock(&slot);
                if name != sl.s.editor.project.name {
                    sl.s.editor.rename_project(name);
                    sl.live.revision.fetch_add(1, Ordering::SeqCst);
                    lock(&self.snaps).insert(id.to_owned(), Self::changed(id, &sl, Vec::new(), By::Ui));
                }
                let saved = sl.s.save();
                let changed = Self::changed(id, &sl, Vec::new(), By::Ui);
                lock(&self.snaps).insert(id.to_owned(), changed.clone());
                drop(sl);
                (self.emit)("project:changed", serde_json::to_value(changed)?);
                saved?;
                self.store.info(id)
            }
            None => Ok(self.store.rename(id, name)?.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn setup() -> (tempfile::TempDir, Sessions, String, Arc<Mutex<Vec<String>>>) {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let info = store.create(Some("测试"), crate::new_project).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let emit: Emit = Arc::new(move |name: &str, v: Value| {
            s2.lock()
                .unwrap()
                .push(format!("{name}:{}:{}", v["by"], v["revision"]))
        });
        (
            t,
            Sessions::new(store, emit, yunxin_engine::Config::default()),
            info.id,
            seen,
        )
    }

    fn ops(v: Value) -> Vec<Op> {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn no_change_preserves_history_and_only_a_new_edit_gets_an_undo_step() {
        let (_t, s, id, seen) = setup();
        let set = |name: &str| ops(json!([{"op":"set_project","path":"/name","value":name}]));
        let manual = s.apply(&id, &set("手动"), By::Ui).unwrap();
        assert!(manual.undo_step && manual.can_undo);
        for by in [By::Ui, By::Ai, By::Mcp] {
            let same = s.apply_checked(&id, &set("手动"), &[], None, by, Some(manual.revision)).unwrap();
            assert_eq!(same.revision, manual.revision);
            assert!(same.can_undo && !same.undo_step && same.ops.is_none() && same.notes.is_none());
            assert_eq!(same.undo_label, manual.undo_label);
        }
        assert_eq!(lock(&seen).len(), 1);
        let undone = s.undo(&id, By::Undo).unwrap();
        assert_eq!(undone.project.name, "测试");
        let same = s.apply(&id, &set("测试"), By::Ai).unwrap();
        assert_eq!(same.revision, undone.revision);
        assert!(same.can_redo && !same.undo_step && !same.can_undo);
        assert_eq!(lock(&seen).len(), 2);
        s.close_checked(&id).unwrap();
        let reopened = s.open(&id).unwrap();
        assert!(!reopened.undo_step && reopened.can_redo);
        assert_eq!(s.redo(&id, By::Redo).unwrap().project.name, "手动");
    }

    #[test]
    fn undo_step_is_correct_at_the_history_limit_and_when_disabled() {
        let (_t, s, id, seen) = setup();
        let set = |n: usize| ops(json!([{"op":"set_project","path":"/name","value":n.to_string()}]));
        s.with(&id, By::Ui, |e| {
            for n in 1..=300 {
                e.editor.apply(&set(n), "改名")?;
            }
            assert_eq!((e.editor.depth(), e.editor.push_count()), (300, 300));
            Ok(())
        }).unwrap();
        let next = s.apply(&id, &set(301), By::Ai).unwrap();
        assert!(next.undo_step && next.can_undo);
        assert!(!s.apply(&id, &set(301), By::Ai).unwrap().undo_step);
        assert_eq!(lock(&seen).len(), 1);
        s.with(&id, By::Ui, |e| {
            assert_eq!((e.editor.depth(), e.editor.push_count()), (300, 301));
            assert!(!s.snapshot(&id)?.undo_step);
            Ok(())
        }).unwrap();
        assert_eq!(s.undo_checked(&id, By::Undo, Some(next.revision)).unwrap().project.name, "300");
        let empty = s.store.create(Some("不留历史"), crate::new_project).unwrap().id;
        s.with(&empty, By::Ui, |e| { e.editor.limit = 0; Ok(()) }).unwrap();
        let changed = s.apply(&empty, &set(1), By::Mcp).unwrap();
        assert_eq!(changed.project.name, "1");
        assert!(!changed.can_undo && !changed.undo_step);
    }

    #[test]
    fn paste_accepts_only_computed_lengths_from_clipboard_snapshots() {
        let (_t, s, id, _) = setup();
        let actions = ops(json!([
            {"op":"add_clip","track":"t1","clip":{"id":"a","start":0,"src_out":100,"source":{"type":"image","path":"a.png"}}},
            {"op":"add_clip","track":"t1","clip":{"id":"b","start":100,"src_out":200,"source":{"type":"template","template":"x","params":{"len":17}}}},
            {"op":"make_compound","clips":["b"],"id":"c"}
        ]));
        let view = serde_json::to_value(s.apply(&id, &actions, By::Ui).unwrap()).unwrap();
        let mut paste = json!({"op":"paste","track":"t1","at":300,"clips":view["project"]["tracks"][0]["clips"]});
        assert_eq!(paste["clips"][0]["len"], 100);
        let inner = "/clips/1/source/tracks/0/clips/0";
        assert_eq!(paste.pointer(inner).unwrap()["len"], 200);
        let op: Op = serde_json::from_value(paste.clone()).unwrap();
        let stored = serde_json::to_value(&op).unwrap();
        assert!(stored["clips"][0].get("len").is_none());
        assert!(stored.pointer(inner).unwrap().get("len").is_none());
        assert_eq!(stored.pointer(inner).unwrap()["source"]["params"]["len"], 17);
        assert_eq!(s.apply(&id, &[op], By::Ui).unwrap().project.tracks[0].clips.len(), 4);
        let mut clip = paste["clips"][1].clone();
        clip.as_object_mut().unwrap().remove("len");
        for name in ["add_clip", "insert_clip", "overwrite_clip"] {
            let mut request = json!({"op":name,"track":"t1","clip":clip});
            if name != "add_clip" {
                request["at"] = json!(0);
            }
            assert!(serde_json::from_value::<Op>(request.clone()).is_ok());
            request["clip"]["source"]["tracks"][0]["clips"][0]["leng"] = json!(200);
            assert!(serde_json::from_value::<Op>(request).is_err());
        }
        paste.pointer_mut(inner).unwrap()["leng"] = json!(200);
        assert!(serde_json::from_value::<Op>(paste.clone()).is_err());
        paste.pointer_mut(inner).unwrap().as_object_mut().unwrap().remove("leng");
        paste["clips"][0]["len"] = json!(999);
        assert!(serde_json::from_value::<Op>(paste).is_err());
    }

    #[test]
    fn failed_first_save_keeps_edits_until_retry() {
        let (_t, s, _, seen) = setup();
        let id = s.store.begin().unwrap().id;
        let dir = s.store.dir(&id).unwrap();
        let file = dir.join(yunxin_engine::FILE);
        let preview = s.open(&id).unwrap().revision;
        let blocked = dir.with_extension("blocked");
        std::fs::rename(&dir, &blocked).unwrap();
        let actions = ops(json!([{"op":"add_track","kind":"audio"}]));
        let err = s.apply(&id, &actions, By::Ui).unwrap_err();
        assert!(err.message.contains("草稿未保存"));
        assert!(!file.exists());
        let edited = s.snapshot(&id).unwrap();
        assert_eq!((edited.revision, edited.project.tracks.len()), (preview + 1, 2));
        assert!(edited.unsaved);
        assert!(s.finish_start(&id).is_err());
        assert!(s.flush_all().is_err());
        assert!(s.retry_save(&id).is_err());
        assert!(s.close_checked(&id).is_err());
        assert_eq!(s.snapshot(&id).unwrap().project, edited.project);
        assert_eq!(s.undo_checked(&id, By::Undo, Some(preview)).unwrap_err().code, "stale");
        assert_eq!(lock(&seen).len(), 1);
        std::fs::rename(&blocked, &dir).unwrap();
        assert!(!s.finish_start(&id).unwrap());
        assert!(!s.snapshot(&id).unwrap().unsaved);
        s.close_checked(&id).unwrap();
        let mut reopened = yunxin_engine::Session::open(&dir, Default::default()).unwrap();
        assert_eq!(reopened.project(), &edited.project);
        reopened.undo().unwrap();
        assert_eq!(reopened.project().tracks.len(), 1);
    }

    #[test]
    fn save_errors_still_invalidate_previews_and_undo() {
        let (_t, s, id, seen) = setup();
        let dir = s.store.dir(&id).unwrap();
        let history = dir.join(".yunxin");
        std::fs::write(&history, b"blocked").unwrap();
        let actions = ops(json!([{"op":"add_track","kind":"audio"}]));
        let preview = s.snapshot(&id).unwrap().revision;
        let apply = || s.apply_checked(&id, &actions, &[], None, By::Ui, Some(preview));
        let err = apply().unwrap_err();
        assert_eq!(err.code, "io");
        assert!(err.message.contains("草稿已保存，撤销记录未保存"));
        assert!(!lock(&s.slot(&id).unwrap()).s.needs_save());
        let edited = s.snapshot(&id).unwrap();
        assert_eq!(edited.revision, preview + 1);
        assert_eq!(Project::load(dir.join(yunxin_engine::FILE)).unwrap().tracks.len(), 2);
        assert_eq!(apply().unwrap_err().code, "stale");
        assert_eq!(s.undo_checked(&id, By::Undo, Some(preview)).unwrap_err().code, "stale");
        assert_eq!(s.undo_checked(&id, By::Undo, Some(edited.revision)).unwrap_err().code, "io");
        let undone = s.snapshot(&id).unwrap();
        assert_eq!((undone.revision, undone.can_redo), (edited.revision + 1, true));
        assert_eq!(s.redo(&id, By::Redo).unwrap_err().code, "io");
        assert_eq!(s.snapshot(&id).unwrap().revision, undone.revision + 1);
        assert_eq!(lock(&seen).len(), 3);
        std::fs::remove_file(history).unwrap();
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.tracks.len(), 1);
        assert!(yunxin_engine::Session::open(&dir, Default::default()).unwrap().editor.can_redo());
    }

    #[test]
    fn snapshot_does_not_switch_drafts_and_stale_apply_is_rejected() {
        let (_t, s, id, seen) = setup();
        let other = s.store.create(Some("另一份"), crate::new_project).unwrap().id;
        s.open(&other).unwrap();
        let preview = s.snapshot(&id).unwrap();
        assert_eq!(s.current().as_deref(), Some(other.as_str()));
        let actions = ops(json!([{"op":"add_track","kind":"audio"}]));
        let apply = || s.apply_checked(&id, &actions, &[], None, By::Ui, Some(preview.revision));
        assert_eq!(apply().unwrap().project.tracks.len(), 2);
        assert_eq!(apply().unwrap_err().code, "stale");
        assert_eq!(s.snapshot(&id).unwrap().project.tracks.len(), 2);
        assert_eq!(lock(&seen).len(), 1);
        let before_other_edit = s.snapshot(&id).unwrap().revision;
        s.apply(&id, &actions, By::Mcp).unwrap();
        assert_eq!(s.undo_checked(&id, By::Undo, Some(before_other_edit)).unwrap_err().code, "stale");
        assert_eq!(s.snapshot(&id).unwrap().project.tracks.len(), 3);
    }

    #[tokio::test]
    async fn leave_during_first_import_or_read_waits_for_the_last_user() {
        let (t, s, _, _) = setup();
        let media = crate::media::Media::new(s.store.clone(), t.path().join("cache"), None);
        for import in [false, true] {
            let draft = s.store.begin().unwrap();
            let id = &draft.id;
            let guard = s.hold_start(id).unwrap();
            assert_eq!(s.finish_start(id).unwrap_err().code, "busy");
            let (released, ()) = tokio::join!(s.finish_when_idle(id), async {
                assert!(s.pause_for_move().is_err());
                if import {
                    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/icon.png");
                    let (items, _) = media.import(id, &[path.display().to_string()]).unwrap();
                    assert_eq!(items.len(), 1);
                }
                drop(guard);
            });
            assert_eq!(released.unwrap(), !import);
            assert!(!s.store.has_blank());
            assert_eq!(s.store.info(id).is_ok(), import);
            assert!(s.pause_for_move().is_ok());
        }
    }

    #[test]
    fn blank_window_creates_no_draft_and_never_removes_existing_data() {
        let (_t, s, old, _) = setup();
        let blank = s.store.begin().unwrap();
        let dir = s.store.dir(&blank.id).unwrap();
        assert_eq!(s.open(&blank.id).unwrap().project.name, blank.name);
        assert_eq!(s.store.list().len(), 1);
        assert!(!dir.join(yunxin_engine::FILE).exists());
        assert!(s.finish_start(&blank.id).unwrap());
        assert!(!dir.exists());
        assert!(s.store.trash_list().is_empty());
        assert!(!s.finish_start(&old).unwrap());
        assert!(s.store.info(&old).is_ok());
        let edited = s.store.begin().unwrap();
        s.apply(&edited.id, &ops(json!([{"op":"add_track","kind":"audio"}])), By::Ui).unwrap();
        assert!(!s.finish_start(&edited.id).unwrap());
        s.close(&edited.id);
        assert_eq!(s.open(&edited.id).unwrap().project.tracks.len(), 2);
        let named = s.store.begin().unwrap();
        s.open(&named.id).unwrap();
        s.rename(&named.id, "保留我的名字").unwrap();
        assert!(!s.finish_start(&named.id).unwrap());
        assert_eq!(s.store.info(&named.id).unwrap().name, "保留我的名字");
        let extra = s.store.begin().unwrap();
        let keep = s.store.dir(&extra.id).unwrap().join("笔记.txt");
        std::fs::write(&keep, "未保存的想法").unwrap();
        assert!(!s.finish_start(&extra.id).unwrap());
        assert_eq!(std::fs::read_to_string(keep).unwrap(), "未保存的想法");
        assert!(s.store.info(&extra.id).is_ok());
    }

    #[test]
    fn apply_undo_redo_saves_and_emits() {
        let (_t, s, id, seen) = setup();
        let c = s.open(&id).unwrap();
        assert_eq!((c.revision, c.can_undo), (0, false));
        assert_eq!(s.current().as_deref(), Some(id.as_str()));

        let c = s
            .apply(
                &id,
                &ops(json!([{"op": "add_track", "kind": "audio"}])),
                By::Ui,
            )
            .unwrap();
        assert_eq!((c.revision, c.can_undo, c.created.len()), (1, true, 1));
        assert_eq!(c.undo_label.as_deref(), Some("add_track"));
        assert_eq!(c.project.tracks.len(), 2);
        s.close(&id);
        assert_eq!(s.open(&id).unwrap().project.tracks.len(), 2);

        let err = s
            .apply(
                &id,
                &ops(json!([{"op": "remove_track", "track": "nope"}])),
                By::Mcp,
            )
            .unwrap_err();
        assert_eq!(err.code, "not_found");

        let c = s
            .apply(
                &id,
                &ops(json!([{"op": "set_project", "path": "/name", "value": "改过"}])),
                By::Ai,
            )
            .unwrap();
        assert_eq!(c.project.name, "改过");
        let c = s.undo(&id, By::Undo).unwrap();
        assert_eq!((c.project.name.as_str(), c.can_redo), ("测试", true));
        let c = s.redo(&id, By::Redo).unwrap();
        assert_eq!(c.project.name, "改过");

        let log = seen.lock().unwrap().clone();
        assert_eq!(
            log,
            vec![
                "project:changed:\"ui\":1",
                "project:changed:\"ai\":1",
                "project:changed:\"undo\":2",
                "project:changed:\"redo\":3"
            ]
        );
    }

    #[test]
    fn grouped_applies_are_one_undo_step() {
        let (_t, s, id, _) = setup();
        s.open(&id).unwrap();
        let name = |v: &str| ops(json!([{"op": "set_project", "path": "/name", "value": v}]));
        let put = |v: &str, g: Option<&str>| s.apply_group(&id, &name(v), &[], g, By::Ui).unwrap();
        for v in ["一", "一", "二", "三"] {
            put(v, Some("拖A"));
        }
        let c = s.undo(&id, By::Undo).unwrap();
        assert_eq!((c.project.name.as_str(), c.can_undo), ("测试", false), "三次并成一步");
        s.redo(&id, By::Redo).unwrap();
        s.close(&id);
        assert_eq!(s.open(&id).unwrap().project.name, "三");
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "测试");
        put("四", Some("拖B"));
        put("五", None);
        put("六", Some("拖B"));
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "五");
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "四");
        put("七", Some("拖C"));
        put("八", Some("拖D"));
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "七");
        put("九", Some("拖E"));
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "七");
        s.apply(&id, &name("外部改"), By::Mcp).unwrap();
        put("十", Some("拖E"));
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "外部改");
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "七");
    }

    #[test]
    fn inactive_timeline_keeps_curve_duration_in_editor_snapshot() {
        let (_tmp, sessions, id, _) = setup();
        let changed = sessions.apply(&id, &ops(json!([
            {"op":"add_clip", "track":"t1", "clip":{"id":"slow", "start":0, "src_out":4000000,
                "speed":{"curve":[[0,0.5],[0.5,0.25],[1,0.5]]}, "source":{"type":"video","path":"a.mp4"}}},
            {"op":"add_timeline", "name":"第二条"}
        ])), By::Ui).unwrap();
        let body = changed.project.timelines[0].body.as_ref().unwrap();
        let expected = body.tracks[0].clips[0].len();
        assert!(expected > 4_000_000);
        let v = serde_json::to_value(changed).unwrap();
        assert_eq!(v["project"]["timelines"][0]["body"]["tracks"][0]["clips"][0]["len"], expected);
        assert!(v["project"]["timelines"][1].get("body").is_none());
    }

    #[test]
    fn view_has_len_ops_notes_and_snaps() {
        let (_t, s, id, seen) = setup();
        let clip = json!({"op": "add_clip", "track": "t1", "clip": {"id": "c9", "start": 0, "src_in": 0, "src_out": 4_000_000,
            "speed": {"constant": 2.0}, "source": {"type": "video", "path": "a.mp4", "duration": 10_000_000}}});
        let c = s
            .apply_noted(
                &id,
                &ops(json!([clip])),
                &["口误".into(), "多余".into()],
                By::Ai,
            )
            .unwrap();
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["project"]["tracks"][0]["clips"][0]["len"], 2_000_000);
        assert_eq!(v["ops"][0]["op"], "add_clip");
        assert_eq!(v["notes"], json!(["口误"]));
        let undo = serde_json::to_value(s.undo(&id, By::Undo).unwrap()).unwrap();
        assert!(undo.get("ops").is_none());
        s.redo(&id, By::Redo).unwrap();
        assert_eq!(s.snap_points(&id, &[]).unwrap(), vec![0, 2_000_000]);
        assert_eq!(s.snap_points(&id, &["c9".into()]).unwrap(), vec![0]);
        assert!(seen.lock().unwrap()[0].starts_with("project:changed:\"ai\""));
    }

    #[test]
    fn each_engine_step_is_its_own_event() {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let id = store.create(Some("多步"), crate::new_project).unwrap().id;
        let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
        let s2 = seen.clone();
        let s = Sessions::new(
            store,
            Arc::new(move |_: &str, v: Value| s2.lock().unwrap().push(v)),
            yunxin_engine::Config::default(),
        );
        let (_, c) = s
            .with(&id, By::Ai, |e| {
                e.apply_noted(
                    &ops(json!([{"op": "add_track", "kind": "audio"}])),
                    &["配乐轨".into()],
                    "第一步",
                )?;
                e.apply_noted(
                    &ops(json!([{"op": "add_track", "kind": "text"}])),
                    &["标题轨".into()],
                    "第二步",
                )?;
                Ok(())
            })
            .unwrap();
        let ev = seen.lock().unwrap().clone();
        assert_eq!(ev.len(), 2);
        assert_eq!(
            (ev[0]["revision"].as_u64(), ev[1]["revision"].as_u64()),
            (Some(1), Some(2))
        );
        assert_eq!(ev[0]["project"]["tracks"].as_array().unwrap().len(), 2);
        assert_eq!(ev[1]["project"]["tracks"].as_array().unwrap().len(), 3);
        assert_eq!(ev[0]["notes"], json!(["配乐轨"]));
        assert_eq!(ev[1]["by"], "ai");
        assert_eq!((c.revision, c.created.len()), (2, 2));
        s.undo(&id, By::Undo).unwrap();
        let last = seen.lock().unwrap().last().cloned().unwrap();
        assert_eq!(
            (last["revision"].as_u64(), last["canRedo"].as_bool()),
            (Some(3), Some(true))
        );
        assert!(last.get("ops").is_none());

        let lib = std::path::PathBuf::from("/新的/配乐库");
        s.refresh_config(yunxin_engine::Config {
            library_dir: Some(lib.clone()),
            ..Default::default()
        });
        let got = s
            .with(&id, By::Ui, |e| Ok(e.config.library_dir.clone()))
            .unwrap()
            .0;
        assert_eq!(got, Some(lib));
    }

    #[test]
    fn rename_reaches_open_copy() {
        let (_t, s, id, _) = setup();
        s.open(&id).unwrap();
        let set = ops(json!([{"op":"set_project","path":"/stage/width","value":720}]));
        s.apply(&id, &set, By::Ui).unwrap();
        s.rename(&id, "新名字").unwrap();
        assert_eq!(s.project(&id).unwrap().name, "新名字");
        assert_eq!(s.undo(&id, By::Undo).unwrap().project.name, "新名字");
        s.rename(&id, "最终名").unwrap();
        assert_eq!(s.redo(&id, By::Redo).unwrap().project.name, "最终名");
    }

    #[test]
    fn opening_a_draft_with_unverified_history_warns_without_using_it() {
        let (_t, s, id, _) = setup();
        let dir = s.store.dir(&id).unwrap().join(".yunxin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("history.json"), br#"{"undo":[],"redo":[]}"#).unwrap();
        let opened = s.open(&id).unwrap();
        assert!(opened.history_warning.is_some());
        assert!(!opened.can_undo && !opened.can_redo);
    }
}
