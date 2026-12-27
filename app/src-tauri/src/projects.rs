
use crate::dirs::{now_ms, write_atomic};
use crate::error::{CmdError, Res};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const PROJECT_FILE: &str = "project.yxproj";
const DELETED_MARK: &str = ".deleted_at";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
    pub id: String,
    pub name: String,
    pub dir: String,
    pub created_at: u64,
    pub modified_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashedProject {
    #[serde(flatten)]
    pub info: ProjectInfo,
    pub deleted_at: u64,
    pub size: u64,
}

#[derive(Debug)]
pub struct Store {
    roots: std::sync::RwLock<(PathBuf, PathBuf)>,
    changing: std::sync::Mutex<()>,
    pending: std::sync::Mutex<std::collections::HashMap<PathBuf, ProjectInfo>>,
}

pub fn check_id(id: &str) -> Res<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(CmdError::invalid(format!("草稿编号不对：{id}")));
    }
    Ok(())
}

fn clean_name(name: &str) -> Res<String> {
    let n: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if n.is_empty() {
        return Err(CmdError::invalid("草稿名不能是空的"));
    }
    Ok(n)
}

pub(crate) fn copy_dir(from: &Path, to: &Path) -> Res<()> {
    copy_if(from, to, &|_, _| true)
}

pub(crate) fn copy_if(from: &Path, to: &Path, include: &impl Fn(&Path, std::fs::FileType) -> bool) -> Res<()> {
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let t = e.file_type()?;
        if !include(&src, t) {
            continue;
        }
        if t.is_dir() {
            std::fs::create_dir(&dst)?;
            copy_if(&src, &dst, include)?;
        } else if t.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(&src)?, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn rename_doc(dir: &Path, doc: &mut Value, name: String) -> Res<()> {
    let file = dir.join(".yunxin/history.json");
    if !dir.join(".yunxin").is_symlink() && !file.is_symlink() && file.is_file() {
        if let Ok(mut session) = yunxin_engine::Session::open(dir, Default::default()) {
            if !session.detached_history() && serde_json::to_value(session.project())? == *doc {
                session.editor.rename_project(name);
                session.save()?;
                *doc = serde_json::to_value(session.project())?;
                return Ok(());
            }
        }
    }
    doc["name"] = Value::String(name);
    write_atomic(&dir.join(PROJECT_FILE), &serde_json::to_vec_pretty(doc)?)?;
    Ok(())
}

fn ms(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Store {
    pub fn new(root: PathBuf, trash: PathBuf) -> Store {
        Store { roots: std::sync::RwLock::new((root, trash)), changing: std::sync::Mutex::new(()), pending: Default::default() }
    }

    pub(crate) fn changing(&self) -> Res<std::sync::MutexGuard<'_, ()>> {
        self.changing.try_lock().map_err(|_| CmdError::busy("正在整理草稿，请稍后再试"))
    }

    pub fn dir(&self, id: &str) -> Res<PathBuf> {
        check_id(id)?;
        Ok(self.root().join(id))
    }

    fn existing(&self, id: &str) -> Res<PathBuf> {
        let d = self.dir(id)?;
        if !d.join(PROJECT_FILE).is_file() {
            return Err(CmdError::not_found(format!("找不到这个草稿：{id}")));
        }
        Ok(d)
    }

    pub fn read(&self, id: &str) -> Res<Value> {
        let d = self.existing(id)?;
        Ok(yunxin_core::io::read_json(std::fs::read(d.join(PROJECT_FILE))?)?)
    }

    pub fn write(&self, id: &str, doc: &Value) -> Res<()> {
        let d = self.existing(id)?;
        write_atomic(&d.join(PROJECT_FILE), &serde_json::to_vec_pretty(doc)?)?;
        Ok(())
    }

    fn info_at(dir: &Path) -> Option<ProjectInfo> {
        let file = dir.join(PROJECT_FILE);
        let meta = std::fs::metadata(&file).ok()?;
        let doc: Value = yunxin_core::io::read_json(std::fs::read(&file).ok()?).unwrap_or(Value::Null);
        let id = dir.file_name()?.to_str()?.to_string();
        let cover = doc
            .pointer("/cover/image")
            .and_then(Value::as_str)
            .map(|p| dir.join(p).display().to_string());
        Some(ProjectInfo {
            warning: None,
            temporary: false,
            name: doc
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&id)
                .to_string(),
            id,
            dir: dir.display().to_string(),
            created_at: ms(std::fs::metadata(dir).and_then(|m| m.created())),
            modified_at: ms(meta.modified()),
            width: doc.pointer("/stage/width").and_then(Value::as_u64),
            height: doc.pointer("/stage/height").and_then(Value::as_u64),
            cover,
            duration: yunxin_core::Project::from_value(doc)
                .ok()
                .map(|p| yunxin_core::duration(&p)),
        })
    }

    pub fn info(&self, id: &str) -> Res<ProjectInfo> {
        Self::info_at(&self.existing(id)?)
            .ok_or_else(|| CmdError::not_found(format!("找不到这个草稿：{id}")))
    }

    fn scan(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|r| {
                r.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.join(PROJECT_FILE).is_file())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn list(&self) -> Vec<ProjectInfo> {
        let mut v: Vec<_> = std::fs::read_dir(self.root()).into_iter().flatten().flatten()
            .filter_map(|entry| {
                let dir = entry.path();
                let info = dir.join(PROJECT_FILE).is_file().then(|| Self::info_at(&dir)).flatten();
                match info {
                    Some(ref i) if i.duration.is_some() => info,
                    _ => crate::history::recoverable(&dir).or(info),
                }
            })
            .collect();
        v.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
        v
    }

    fn default_name(&self) -> String {
        let names: Vec<String> = self.list().into_iter().map(|p| p.name).collect();
        (1..)
            .map(|n| format!("未命名草稿 {n}"))
            .find(|n| !names.contains(n))
            .unwrap_or_default()
    }

    pub(crate) fn begin(&self) -> Res<ProjectInfo> {
        let _changing = self.changing()?;
        let name = self.default_name();
        let dir = self.fresh_dir()?;
        let now = now_ms();
        let info = ProjectInfo {
            warning: None,
            temporary: true,
            id: dir.file_name().unwrap().to_string_lossy().into_owned(), name, dir: dir.display().to_string(),
            created_at: now, modified_at: now, width: Some(1080), height: Some(1920), duration: Some(0), cover: None,
        };
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(dir, info.clone());
        Ok(info)
    }

    pub(crate) fn starting(&self, dir: &Path) -> Option<ProjectInfo> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).get(dir).cloned()
    }

    pub(crate) fn has_blank(&self) -> bool {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).keys().any(|dir| !dir.join(PROJECT_FILE).is_file())
    }

    pub(crate) fn keep_started(&self, dir: &Path) -> Res<()> {
        let Some(ProjectInfo { name, .. }) = self.starting(dir) else { return Ok(()) };
        let path = dir.join(PROJECT_FILE);
        if path.is_file() { return Ok(()) }
        let mut doc = crate::new_project(&name);
        doc["name"] = Value::String(name);
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), &doc)?;
        if let Err(e) = tmp.persist_noclobber(&path) {
            if !path.is_file() { return Err(e.error.into()); }
        }
        Ok(())
    }

    pub(crate) fn finish_start(&self, dir: &Path) -> Res<bool> {
        if self.starting(dir).is_none() { return Ok(false); }
        let unused = if dir.join(PROJECT_FILE).is_file() {
            false
        } else {
            match std::fs::remove_dir(dir) {
                Ok(_) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
                Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
                    self.keep_started(dir)?;
                    false
                }
                Err(e) => return Err(e.into()),
            }
        };
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(dir);
        Ok(unused)
    }

    pub fn create(&self, name: Option<&str>, make: impl FnOnce(&str) -> Value) -> Res<ProjectInfo> {
        let _changing = self.changing()?;
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => clean_name(n)?,
            None => self.default_name(),
        };
        let dir = self.fresh_dir()?;
        let mut doc = make(&name);
        doc["name"] = Value::String(name);
        write_atomic(&dir.join(PROJECT_FILE), &serde_json::to_vec_pretty(&doc)?)?;
        Self::info_at(&dir).ok_or_else(|| CmdError::new("io", "草稿建好了却读不出来"))
    }

    pub(crate) fn fresh_dir(&self) -> Res<PathBuf> {
        std::fs::create_dir_all(self.root())?;
        let mut stamp = now_ms();
        let dir = loop {
            let d = self.root().join(format!("p{stamp}"));
            if !d.exists() && !self.trash_root().join(format!("p{stamp}")).exists() {
                break d;
            }
            stamp += 1;
        };
        std::fs::create_dir(&dir)?;
        Ok(dir)
    }

    pub fn duplicate(&self, id: &str) -> Res<ProjectInfo> {
        let _changing = self.changing()?;
        let from = self.existing(id)?;
        let mut doc = self.read(id)?;
        let old = doc.get("name").and_then(Value::as_str).unwrap_or(id).to_string();
        let to = self.fresh_dir()?;
        let done = copy_dir(&from, &to).and_then(|_| {
            rename_doc(&to, &mut doc, clean_name(&format!("{old} 副本"))?)?;
            crate::storage::rebase_draft(&to, &[(&from, &to)])
        });
        if let Err(e) = done {
            let _ = std::fs::remove_dir_all(&to);
            return Err(e);
        }
        Self::info_at(&to).ok_or_else(|| CmdError::new("io", "复制好了却读不出来"))
    }

    pub fn rename(&self, id: &str, name: &str) -> Res<(ProjectInfo, Value)> {
        let name = clean_name(name)?;
        let mut doc = self.read(id)?;
        rename_doc(&self.existing(id)?, &mut doc, name)?;
        Ok((self.info(id)?, doc))
    }

    pub fn delete(&self, id: &str) -> Res<()> {
        let _changing = self.changing()?;
        let d = self.existing(id)?;
        std::fs::create_dir_all(self.trash_root())?;
        let to = self.trash_root().join(id);
        if to.exists() {
            return Err(CmdError::new("io", "最近删除里已经有同名的草稿了"));
        }
        std::fs::write(d.join(DELETED_MARK), now_ms().to_string())?;
        std::fs::rename(&d, &to)?;
        Ok(())
    }

    pub fn trash_list(&self) -> Vec<TrashedProject> {
        let mut v: Vec<_> = Self::scan(&self.trash_root())
            .iter()
            .filter_map(|d| {
                let deleted_at = std::fs::read_to_string(d.join(DELETED_MARK))
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                Self::info_at(d).map(|info| TrashedProject { info, deleted_at, size: crate::cache::size(d) })
            })
            .collect();
        v.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        v
    }

    pub fn root(&self) -> PathBuf {
        self.roots.read().unwrap_or_else(|e| e.into_inner()).0.clone()
    }

    pub fn trash_root(&self) -> PathBuf {
        self.roots.read().unwrap_or_else(|e| e.into_inner()).1.clone()
    }

    pub fn set_roots(&self, root: PathBuf, trash: PathBuf) {
        *self.roots.write().unwrap_or_else(|e| e.into_inner()) = (root, trash);
    }

    pub fn trashed_dir(&self, id: &str) -> Res<PathBuf> {
        check_id(id)?;
        let d = self.trash_root().join(id);
        if !d.join(PROJECT_FILE).is_file() {
            return Err(CmdError::not_found("最近删除里没有这个草稿"));
        }
        Ok(d)
    }

    pub fn all_dirs(&self) -> Res<Vec<PathBuf>> {
        let mut dirs = Vec::new();
        for root in [self.root(), self.trash_root()] {
            if root.is_symlink() {
                return Err(CmdError::invalid("草稿目录不能是符号链接"));
            }
            for entry in std::fs::read_dir(root)? {
                let dir = entry?.path();
                if !dir.is_dir() { continue; }
                if dir.join(PROJECT_FILE).try_exists()? || (!dir.is_symlink() && !crate::pack::version_files(&dir)?.is_empty()) {
                    if dir.is_symlink() || dir.join(PROJECT_FILE).is_symlink() {
                        return Err(CmdError::invalid("草稿目录或草稿文件不能是符号链接"));
                    }
                    dirs.push(dir);
                }
            }
        }
        Ok(dirs)
    }

    pub fn restore(&self, id: &str) -> Res<ProjectInfo> {
        let _changing = self.changing()?;
        check_id(id)?;
        let from = self.trash_root().join(id);
        if !from.join(PROJECT_FILE).is_file() {
            return Err(CmdError::not_found("最近删除里没有这个草稿"));
        }
        let to = self.root().join(id);
        if to.exists() {
            return Err(CmdError::new("io", "草稿里已经有同名的了"));
        }
        std::fs::create_dir_all(self.root())?;
        std::fs::rename(&from, &to)?;
        let _ = std::fs::remove_file(to.join(DELETED_MARK));
        self.info(id)
    }
}

pub async fn delete_with_chat(app: &crate::App, id: &str) -> Res<()> {
    if !app.chats.stop_and_wait(id, std::time::Duration::from_secs(10)).await {
        return Err(CmdError::busy(crate::lang::tr("这个草稿上的 AI 还在收尾，等几秒再删", "The AI on this draft is still wrapping up. Try deleting again in a few seconds")));
    }
    crate::mep::close_for(app, id);
    app.sessions.close_checked(id)?;
    if let Some(pv) = app.preview.get() {
        pv.closed(id);
    }
    app.store.delete(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path().join("Projects"), t.path().join("最近删除"));
        (t, s)
    }

    #[test]
    fn deep_project_keeps_summary_snapshot_and_undo() {
        use yunxin_core::{Clip, Op, Project, Source};
        use yunxin_engine::{Config, Session};
        let (_tmp, store) = store();
        let info = store.create(Some("深层草稿"), crate::new_project).unwrap();
        let dir = Path::new(&info.dir);
        let mut session = Session::open(dir, Config::default()).unwrap();
        let mut clip = Clip::new("c".into(), Source::Image { path: "a.png".into() }, 0, 0, 1_000_000);
        for i in 0..45 {
            let mut track = yunxin_core::Track::new(format!("inner{i}").into(), yunxin_core::TrackKind::Video);
            track.clips.push(clip);
            clip = Clip::new(format!("wrap{i}").into(), Source::Compound { tracks: vec![track] }, 0, 0, 1_000_000);
        }
        let id = clip.id.clone();
        session.apply(&[Op::AddClip { track: "t1".into(), clip }], "插入").unwrap();
        session.apply(&[Op::Set { clip: id, path: "/name".into(), value: json!("新名字") }], "改名").unwrap();
        let snap = crate::history::save(dir, session.project(), "快照", true, 1700000000000).unwrap().unwrap();
        let file = crate::history::dir_of(dir).join(format!("{snap}.json"));
        assert_eq!(crate::history::load(&file).unwrap().3, *session.project());
        assert_eq!(store.info(&info.id).unwrap().duration, Some(1_000_000));
        assert_eq!(Project::from_value(store.read(&info.id).unwrap()).unwrap(), *session.project());
        assert_eq!(store.duplicate(&info.id).unwrap().duration, Some(1_000_000));
        drop(session);
        let mut session = Session::open(dir, Config::default()).unwrap();
        assert_eq!(session.undo().unwrap().as_deref(), Some("改名"));
        assert_eq!(session.project().tracks[0].clips[0].name, "");
        assert_eq!(session.redo().unwrap().as_deref(), Some("改名"));
        assert_eq!(session.project().tracks[0].clips[0].name, "新名字");
    }

    #[test]
    fn closed_rename_and_duplicate_keep_matching_undo_history() {
        use yunxin_engine::{Config, Session};
        let (_tmp, store) = store();
        let info = store.create(Some("原稿"), crate::new_project).unwrap();
        let mut s = Session::open(Path::new(&info.dir), Config::default()).unwrap();
        s.apply(&[yunxin_core::Op::SetProject { path: "/stage/width".into(), value: 720.into() }], "画布").unwrap();
        drop(s);
        store.rename(&info.id, "改过名").unwrap();
        let copy = store.duplicate(&info.id).unwrap();
        for d in [store.info(&info.id).unwrap(), copy] {
            let mut s = Session::open(Path::new(&d.dir), Config::default()).unwrap();
            assert_eq!(s.undo().unwrap().as_deref(), Some("画布"));
            assert_eq!(s.project().stage.width, 1080);
            assert_eq!(s.project().name, d.name);
        }
    }

    #[test]
    fn duplicate_rebases_owned_media_and_both_histories() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store::new(tmp.path().join("p"), tmp.path().join("t"));
        let d = s.create(Some("源"), crate::new_project).unwrap();
        let dir = Path::new(&d.dir);
        let clip = dir.join("assets/x.mp4");
        std::fs::create_dir_all(clip.parent().unwrap()).unwrap();
        std::fs::write(&clip, b"clip").unwrap();
        let files = ["media.json", ".yunxin/history.json", ".yunxin/versions/1.json"];
        for f in files {
            let path = dir.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, serde_json::to_vec(&serde_json::json!({"path":clip})).unwrap()).unwrap();
        }
        let copy = s.duplicate(&d.id).unwrap();
        s.delete(&d.id).unwrap();
        for f in files {
            let value: Value = serde_json::from_slice(&std::fs::read(Path::new(&copy.dir).join(f)).unwrap()).unwrap();
            assert_eq!(value["path"], serde_json::json!(Path::new(&copy.dir).join("assets/x.mp4")));
            assert!(Path::new(value["path"].as_str().unwrap()).is_file());
        }
    }

    #[test]
    fn create_list_rename_delete_restore() {
        let (_t, s) = store();
        let a = s
            .create(None, |_| json!({"stage": {"width": 1080, "height": 1920}}))
            .unwrap();
        assert_eq!(a.name, "未命名草稿 1");
        assert_eq!((a.width, a.height), (Some(1080), Some(1920)));
        let b = s.create(Some("  探店  "), |_| json!({})).unwrap();
        assert_eq!(b.name, "探店");
        assert_ne!(a.id, b.id);
        assert_eq!(s.create(None, |_| json!({})).unwrap().name, "未命名草稿 2");
        assert_eq!(s.list().len(), 3);

        let (info, doc) = s.rename(&a.id, "门店开业").unwrap();
        assert_eq!(info.name, "门店开业");
        assert_eq!(doc["stage"]["width"], 1080);
        assert!(s.rename(&a.id, "   ").is_err());

        s.delete(&a.id).unwrap();
        assert_eq!(s.list().len(), 2);
        assert_eq!(s.trash_list()[0].info.name, "门店开业");
        assert!(s.trash_list()[0].deleted_at > 0);
        assert_eq!(s.read(&a.id).unwrap_err().code, "not_found");

        let back = s.restore(&a.id).unwrap();
        assert_eq!(back.name, "门店开业");
        assert!(s.trash_list().is_empty());
        assert_eq!(s.list().len(), 3);
    }

    #[test]
    fn duplicate_copies_the_whole_folder() {
        let (_t, s) = store();
        let a = s.create(Some("探店"), |_| json!({"stage": {"width": 1080, "height": 1920}})).unwrap();
        let d = s.dir(&a.id).unwrap();
        std::fs::create_dir_all(d.join("assets")).unwrap();
        std::fs::write(d.join("assets/a.mp4"), b"video").unwrap();
        std::fs::create_dir_all(d.join(".yunxin")).unwrap();
        std::fs::write(d.join(".yunxin/history.json"), b"[]").unwrap();
        std::fs::write(d.join("media.json"), b"[]").unwrap();
        let b = s.duplicate(&a.id).unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(b.name, "探店 副本");
        assert_eq!(b.width, Some(1080));
        let e = s.dir(&b.id).unwrap();
        assert_eq!(std::fs::read(e.join("assets/a.mp4")).unwrap(), b"video");
        assert!(e.join(".yunxin/history.json").is_file() && e.join("media.json").is_file());
        assert_eq!(s.info(&a.id).unwrap().name, "探店");
        assert_eq!(s.list().len(), 2);
        assert_eq!(s.duplicate("没有").unwrap_err().code, "invalid");
    }

    #[test]
    fn ids_cannot_escape() {
        let (_t, s) = store();
        for bad in ["", "..", "../x", "a/b", "a b"] {
            assert_eq!(s.read(bad).unwrap_err().code, "invalid", "{bad}");
        }
    }
}
