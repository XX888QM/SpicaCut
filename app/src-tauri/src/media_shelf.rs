use crate::error::{CmdError, Res};
use crate::media::{digest, expand_folder, modified_at};
use crate::App;
use base64::Engine as _;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub added_at: u64,
    pub missing: bool,
    pub duplicate: bool,
    pub drafts: Vec<String>,
    pub used_by: Vec<String>,
}

#[derive(Default, Serialize)]
pub struct Shelf {
    pub entries: Vec<Entry>,
    pub warnings: Vec<String>,
}

fn item(entries: &mut BTreeMap<PathBuf, Entry>, path: PathBuf) -> &mut Entry {
    entries.entry(path.clone()).or_insert_with(|| {
        let file = path.metadata().ok().filter(|m| m.is_file());
        Entry {
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            path: path.display().to_string(),
            size: file.as_ref().map_or(0, |m| m.len()),
            missing: file.is_none(),
            added_at: modified_at(&path).unwrap_or(0),
            ..Entry::default()
        }
    })
}

fn usage(doc: &Value, dir: &Path, id: &str, entries: &mut BTreeMap<PathBuf, Entry>) {
    match doc {
        Value::Object(o) => {
            if let Some(path) = o.get("path").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                let full = dir.join(path);
                if crate::media::is_media(&full) {
                    let entry = item(entries, full);
                    if !entry.used_by.iter().any(|s| s == id) { entry.used_by.push(id.to_owned()); }
                    if !entry.drafts.iter().any(|s| s == id) { entry.drafts.push(id.to_owned()); }
                }
            }
            for child in o.values() { usage(child, dir, id, entries); }
        }
        Value::Array(a) => for child in a { usage(child, dir, id, entries); },
        _ => {}
    }
}

pub fn list(app: &App, paths: Vec<String>, folders: Vec<String>, duplicates: bool) -> Res<Shelf> {
    let mut entries = BTreeMap::new();
    let mut warnings = Vec::new();
    for d in app.store.list() {
        match app.media.list(&d.id) {
            Ok(media) => for m in media {
                let e = item(&mut entries, PathBuf::from(m.path));
                e.added_at = m.added_at;
                e.drafts.push(d.id.clone());
            },
            Err(e) => warnings.push(format!("{}：{}", d.name, e.message)),
        }
        match app.store.read(&d.id) {
            Ok(doc) => usage(&doc, Path::new(&d.dir), &d.id, &mut entries),
            Err(e) => warnings.push(format!("{}：{}", d.name, e.message)),
        }
    }
    for path in paths {
        let p = PathBuf::from(path);
        if !p.is_absolute() || !crate::media::is_media(&p) {
            warnings.push(format!("不支持的素材：{}", p.display()));
            continue;
        }
        item(&mut entries, p);
    }
    for folder in folders {
        let dir = Path::new(&folder);
        if !dir.is_absolute() || !dir.is_dir() {
            warnings.push(format!("找不到文件夹：{folder}"));
            continue;
        }
        let (files, warning) = expand_folder(dir);
        if let Some(w) = warning { warnings.push(format!("{folder}：{w}")); }
        for file in files { item(&mut entries, file); }
    }
    let mut entries: Vec<Entry> = entries.into_values().collect();
    if duplicates {
        let mut sizes = HashMap::new();
        let mut hashes = HashMap::new();
        for e in &entries { *sizes.entry(e.size).or_insert(0_usize) += 1; }
        for i in 0..entries.len() {
            let e = &entries[i];
            if e.missing || e.size == 0 || sizes[&e.size] < 2 { continue; }
            match digest(Path::new(&e.path)) {
                Ok(hash) => if let Some(prev) = hashes.insert(hash, i) {
                    entries[prev].duplicate = true;
                    entries[i].duplicate = true;
                },
                Err(e) => warnings.push(e.to_string()),
            }
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.added_at));
    Ok(Shelf { entries, warnings })
}

pub fn trial(app: &App, id: &str, ops: Vec<yunxin_core::Op>, at: i64) -> Res<String> {
    let mut project = yunxin_core::apply(&app.sessions.project(id)?, &ops)?.project;
    project.cover = Some(yunxin_core::Cover { at: Some(at.max(0)), ..Default::default() });
    let pv = app.preview.get().ok_or_else(|| CmdError::not_ready("预览还没准备好"))?;
    let file = tempfile::Builder::new().suffix(".png").tempfile_in(&app.dirs.cache)?;
    pv.cover(&project, &app.store.dir(id)?, file.path()).map_err(|e| CmdError::new("preview", e))?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(std::fs::read(file.path())?)))
}
