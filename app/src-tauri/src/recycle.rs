
use crate::dirs::now_ms;
use crate::error::Res;
use crate::projects::PROJECT_FILE;
use crate::App;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const KEEP_DAYS: u64 = 30;
const DAY_MS: u64 = 86_400_000;

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Purged {
    pub freed: u64,
    pub deleted: Vec<String>,
    pub kept: Vec<Kept>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub id: String,
    pub name: String,
    pub used_by: Vec<String>,
}

fn strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

fn resolved(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        if c == std::path::Component::ParentDir {
            out.pop();
        } else {
            out.push(c);
            if let Ok(target) = std::fs::read_link(&out) {
                out.pop();
                out.push(target);
                if let Ok(real) = out.canonicalize() { out = real; }
            }
        }
    }
    out
}

fn paths_in(dir: &Path, candidates: &BTreeSet<PathBuf>) -> Res<Vec<PathBuf>> {
    let mut out = BTreeSet::new();
    let mut files = vec![dir.join("media.json"), dir.join(".yunxin/history.json")];
    let main = dir.join(PROJECT_FILE);
    if main.try_exists()? || crate::pack::version_files(dir)?.is_empty() {
        files.push(main);
    }
    let backups = dir.join(".yunxin/history-backups");
    if backups.try_exists()? {
        if backups.is_symlink() || dir.join(".yunxin").is_symlink() {
            return Err(crate::error::CmdError::invalid("撤销备份目录不能是符号链接"));
        }
        for entry in std::fs::read_dir(&backups)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && entry.path().extension().is_some_and(|ext| ext == "bak") {
                files.push(entry.path());
            }
        }
    }
    let versions = dir.join(crate::history::DIR);
    if versions.try_exists()? {
        for entry in std::fs::read_dir(versions)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "json") { files.push(path); }
        }
    }
    for file in files {
        if !file.try_exists()? && file.file_name().is_some_and(|f| f != PROJECT_FILE) { continue; }
        let bytes = std::fs::read(&file)?;
        let v: Value = match yunxin_core::io::read_json(&bytes) {
            Ok(v) => v,
            Err(e) if e.code == yunxin_core::ErrorCode::Parse && file.parent() == Some(backups.as_path()) => {
                if serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).is_ok() {
                    return Err(crate::error::CmdError::invalid(format!("无法核对「{}」的撤销备份，请先检查 .yunxin/history-backups 下的文件", name_of(dir))));
                }
                let text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
                for draft in candidates {
                    if draft.file_name().and_then(|n| n.to_str()).is_some_and(|id| text.contains(&id.to_ascii_lowercase())) {
                        out.insert(draft.clone());
                    }
                }
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let mut values = Vec::new();
        strings(&v, &mut values);
        for value in values.into_iter().filter(|s| s.contains('/')) {
            out.insert(dir.join(value));
        }
    }
    Ok(out.iter().map(|p| resolved(p)).collect())
}

fn name_of(dir: &Path) -> String {
    std::fs::read(dir.join(PROJECT_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string))
        .or_else(|| crate::history::recoverable(dir).map(|p| p.name))
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

pub fn delete_forever(app: &App, ids: &[String]) -> Res<Purged> {
    let store = &app.store;
    if ids.is_empty() { return Ok(Purged::default()); }
    let _changing = store.changing()?;
    let mut going: BTreeSet<PathBuf> = ids.iter().map(|id| store.trashed_dir(id)).collect::<Res<_>>()?;
    let mut others = Vec::new();
    for d in store.all_dirs()? {
        if !going.contains(&d) {
            others.push((name_of(&d), paths_in(&d, &going)?));
        }
    }
    let mut out = Purged::default();
    loop {
        let mut kept = Vec::new();
        for dir in &going {
            let id = dir.file_name().unwrap().to_string_lossy().into_owned();
            let home = resolved(&store.root().join(&id));
            let deleted = resolved(dir);
            let used_by: Vec<_> = others.iter()
                .filter(|(_, ps)| ps.iter().any(|p| p.starts_with(&deleted) || p.starts_with(&home)))
                .map(|(name, _)| name.clone()).collect();
            if !used_by.is_empty() {
                kept.push(dir.clone());
                out.kept.push(Kept { id, name: name_of(dir), used_by });
            }
        }
        if kept.is_empty() { break; }
        for dir in kept {
            going.remove(&dir);
            others.push((name_of(&dir), paths_in(&dir, &going)?));
        }
    }
    for dir in going {
        let name = name_of(&dir);
        let id = dir.file_name().unwrap().to_string_lossy();
        let size = crate::cache::size(&dir);
        std::fs::remove_dir_all(&dir)?;
        let _ = std::fs::remove_dir_all(crate::history::posters(app, &id));
        out.freed += size;
        out.deleted.push(name);
    }
    Ok(out)
}

pub fn empty(app: &App) -> Res<Purged> {
    let ids: Vec<String> = app.store.trash_list().into_iter().map(|t| t.info.id).collect();
    delete_forever(app, &ids)
}

pub fn auto_purge(app: &App, now: u64) -> Res<Purged> {
    if !app.settings.load().storage.auto_empty_bin {
        return Ok(Purged::default());
    }
    let old: Vec<String> = app
        .store
        .trash_list()
        .into_iter()
        .filter(|t| t.deleted_at > 0 && now.saturating_sub(t.deleted_at) > KEEP_DAYS * DAY_MS)
        .map(|t| t.info.id)
        .collect();
    if old.is_empty() {
        return Ok(Purged::default());
    }
    let r = delete_forever(app, &old)?;
    if !r.deleted.is_empty() {
        crate::diag::line("回收站", &format!("放满 {KEEP_DAYS} 天自动删了 {} 个草稿，腾出 {} 字节", r.deleted.len(), r.freed));
    }
    Ok(r)
}

pub fn start_auto_purge(app: std::sync::Arc<App>) {
    std::thread::spawn(move || loop {
        if let Err(e) = auto_purge(&app, now_ms()) {
            crate::diag::line("出错", &format!("回收站自动清理没做成：{}", e.message));
        }
        std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    fn app(t: &Path) -> App {
        let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
    }

    fn put(p: &Path, n: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![7u8; n]).unwrap();
    }

    fn uses(a: &App, id: &str, path: &Path) {
        let dir = a.store.dir(id).unwrap();
        let mut doc = a.store.read(id).unwrap();
        doc["tracks"][0]["clips"] = json!([{ "id": "c1", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "video", "path": path } }]);
        a.store.write(id, &doc).unwrap();
        std::fs::write(dir.join("media.json"), serde_json::to_vec(&json!([{ "path": path }])).unwrap()).unwrap();
    }

    #[test]
    fn delete_forever_only_removes_the_drafts_own_folder() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let outside = t.path().join("外接盘/素材.mp4");
        put(&outside, 500);
        let linked = t.path().join("外接盘/整个文件夹");
        put(&linked.join("别的.mp4"), 300);
        let d = a.store.create(Some("探店"), crate::new_project).unwrap();
        let dir = PathBuf::from(&d.dir);
        uses(&a, &d.id, &outside);
        put(&dir.join("assets/配音.wav"), 1000);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&linked, dir.join("assets/链过去的")).unwrap();
        let thumbs = crate::history::posters(&a, &d.id);
        put(&thumbs.join("1.jpg"), 10);
        a.store.delete(&d.id).unwrap();
        let listed = a.store.trash_list();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].size >= 1000, "大小要算上文件夹里的：{}", listed[0].size);
        let size = listed[0].size;

        assert_eq!(delete_forever(&a, &["p404".into()]).unwrap_err().code, "not_found");
        assert_eq!(delete_forever(&a, &["../x".into()]).unwrap_err().code, "invalid");
        let r = delete_forever(&a, std::slice::from_ref(&d.id)).unwrap();
        assert_eq!((r.deleted.clone(), r.freed, r.kept.len()), (vec!["探店".to_string()], size, 0));
        assert!(!a.store.trash_root().join(&d.id).exists() && !dir.exists());
        assert!(!thumbs.exists());
        assert_eq!(std::fs::read(&outside).unwrap().len(), 500, "外面的素材不能动");
        assert_eq!(std::fs::read(linked.join("别的.mp4")).unwrap().len(), 300, "符号链接指着的不能动");
        assert!(a.store.trash_list().is_empty());
    }

    #[test]
    fn files_used_by_another_draft_are_kept() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let gone = a.store.create(Some("旧片"), crate::new_project).unwrap();
        let voice = PathBuf::from(&gone.dir).join("assets/配音.wav");
        put(&voice, 800);
        let user = a.store.create(Some("新片"), crate::new_project).unwrap();
        uses(&a, &user.id, &voice);
        a.store.delete(&gone.id).unwrap();

        let r = delete_forever(&a, std::slice::from_ref(&gone.id)).unwrap();
        assert!(r.deleted.is_empty() && r.freed == 0, "{r:?}");
        assert_eq!((r.kept[0].name.as_str(), r.kept[0].used_by.clone()), ("旧片", vec!["新片".to_string()]));
        assert!(a.store.trash_root().join(&gone.id).join("assets/配音.wav").is_file());

        let third = a.store.create(Some("第三个"), crate::new_project).unwrap();
        uses(&a, &third.id, &a.store.trash_root().join(&gone.id).join("assets/配音.wav"));
        a.store.delete(&user.id).unwrap();
        let r = delete_forever(&a, &[gone.id.clone(), user.id.clone()]).unwrap();
        assert_eq!(r.kept.len(), 1, "第三个还在用：{r:?}");
        assert_eq!(r.kept[0].used_by, vec!["第三个".to_string()]);
        assert_eq!(r.deleted, vec!["新片".to_string()]);

        uses(&a, &third.id, &t.path().join("别处.mp4"));
        let r = empty(&a).unwrap();
        assert_eq!((r.deleted.clone(), r.kept.len()), (vec!["旧片".to_string()], 0));
        assert!(r.freed >= 800);
        assert!(a.store.trash_list().is_empty() && a.store.list().len() == 1);
    }

    #[test]
    fn purge_respects_snapshot_only_drafts_and_archived_undo() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let held = a.store.create(Some("素材"), crate::new_project).unwrap();
        let user = a.store.create(Some("仅有快照"), crate::new_project).unwrap();
        let dir = Path::new(&user.dir);
        let main = dir.join(PROJECT_FILE);
        let mut p = yunxin_core::Project::load(&main).unwrap();
        let path = format!("../{}/assets/镜头.mp4", held.id);
        p.meta.insert("path".into(), path.clone());
        crate::history::save(dir, &p, "手动存的", true, 1_700_000_000_000).unwrap();
        std::fs::remove_file(&main).unwrap();
        a.store.delete(&held.id).unwrap();
        let kept = empty(&a).unwrap().kept;
        assert_eq!(kept[0].used_by, vec!["仅有快照"]);
        p.meta.clear();
        p.save(main).unwrap();
        std::fs::remove_dir_all(crate::history::dir_of(dir)).unwrap();
        let backups = dir.join(".yunxin/history-backups");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("history-1.bak"), json!({"path": path}).to_string()).unwrap();
        assert_eq!(empty(&a).unwrap().kept.len(), 1);
    }

    #[test]
    fn damaged_undo_backup_does_not_block_unrelated_purges_or_lose_recognizable_references() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let user = a.store.create(Some("保留归档"), crate::new_project).unwrap();
        let dir = Path::new(&user.dir);
        let trash = |name: &str| {
            let d = a.store.create(Some(name), crate::new_project).unwrap();
            a.store.delete(&d.id).unwrap();
            d.id
        };
        let held = trash("归档提到的素材");
        let history = dir.join(".yunxin/history.json");
        std::fs::create_dir_all(history.parent().unwrap()).unwrap();
        let damaged = format!(r#"{{"undo":[{{"path":"../{held}/assets/镜头.mp4""#);
        std::fs::write(&history, &damaged).unwrap();
        let single = trash("单删");
        assert!(delete_forever(&a, std::slice::from_ref(&single)).is_err());
        let session = yunxin_engine::Session::open(dir, Default::default()).unwrap();
        assert!(session.detached_history());
        session.save().unwrap();
        let backup = dir.join(".yunxin/history-backups/history-1.bak");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), damaged);
        assert_eq!(delete_forever(&a, &[single]).unwrap().deleted, ["单删"]);
        trash("清空");
        let result = empty(&a).unwrap();
        assert_eq!(result.deleted, ["清空"]);
        assert_eq!(result.kept[0].id, held);
        trash("定期清理");
        a.settings.set(&json!({"storage":{"autoEmptyBin":true}})).unwrap();
        let result = auto_purge(&a, now_ms() + 31 * DAY_MS).unwrap();
        assert_eq!(result.deleted, ["定期清理"]);
        assert_eq!(result.kept[0].id, held);
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), damaged);
        assert!(a.store.trashed_dir(&held).is_ok());
    }

    #[test]
    fn purge_checks_undo_and_versions_with_relative_and_aliased_paths() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let held = a.store.create(Some("素材"), crate::new_project).unwrap();
        let user = a.store.create(Some("用户"), crate::new_project).unwrap();
        let dir = Path::new(&user.dir).join(".yunxin");
        std::fs::create_dir_all(dir.join("versions")).unwrap();
        let undo = dir.join("history.json");
        std::fs::write(&undo, serde_json::to_vec(&json!({"path":format!("../{}/a.mp4",held.id)})).unwrap()).unwrap();
        a.store.delete(&held.id).unwrap();
        assert_eq!(empty(&a).unwrap().kept.len(), 1);
        std::fs::remove_file(&undo).unwrap();
        #[cfg(unix)]
        {
            let alias = t.path().join("alias");
            std::os::unix::fs::symlink(a.store.root(), &alias).unwrap();
            std::fs::write(dir.join("versions/1.json"), serde_json::to_vec(&json!({"path":alias.join(&held.id).join("x.mp4")})).unwrap()).unwrap();
            assert_eq!(empty(&a).unwrap().kept.len(), 1);
        }
    }

    #[test]
    fn purge_keeps_transitive_dependencies_and_stops_on_unreadable_references() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let mk = |name| a.store.create(Some(name), crate::new_project).unwrap();
        let (a1, b, c) = (mk("首页"), mk("中间"), mk("素材"));
        uses(&a, &a1.id, &Path::new(&b.dir).join("b.mp4"));
        uses(&a, &b.id, &Path::new(&c.dir).join("c.mp4"));
        a.store.delete(&b.id).unwrap();
        a.store.delete(&c.id).unwrap();
        let r = empty(&a).unwrap();
        assert!(r.deleted.is_empty());
        assert_eq!(r.kept.len(), 2);
        std::fs::write(Path::new(&a1.dir).join("media.json"), b"{").unwrap();
        assert!(empty(&a).is_err());
        assert_eq!(a.store.trash_list().len(), 2);
    }

    #[test]
    fn auto_purge_after_thirty_days() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let mk = |name: &str, days_ago: Option<u64>| {
            let d = a.store.create(Some(name), crate::new_project).unwrap();
            a.store.delete(&d.id).unwrap();
            let mark = a.store.trash_root().join(&d.id).join(".deleted_at");
            match days_ago {
                Some(n) => std::fs::write(mark, (now_ms() - n * DAY_MS).to_string()).unwrap(),
                None => std::fs::remove_file(mark).unwrap(),
            }
        };
        mk("老的", Some(31));
        mk("新的", Some(29));
        mk("不知道", None);
        assert!(!a.settings.load().storage.auto_empty_bin);
        assert!(auto_purge(&a, now_ms()).unwrap().deleted.is_empty());
        a.settings.set(&json!({ "storage": { "autoEmptyBin": false } })).unwrap();
        assert!(auto_purge(&a, now_ms()).unwrap().deleted.is_empty());
        assert_eq!(a.store.trash_list().len(), 3);
        a.settings.set(&json!({ "storage": { "autoEmptyBin": true } })).unwrap();
        assert_eq!(auto_purge(&a, now_ms()).unwrap().deleted, vec!["老的".to_string()]);
        let left: BTreeSet<String> = a.store.trash_list().into_iter().map(|x| x.info.name).collect();
        assert_eq!(left, ["新的", "不知道"].map(String::from).into());
    }
}
