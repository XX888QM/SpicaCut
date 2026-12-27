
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
