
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
