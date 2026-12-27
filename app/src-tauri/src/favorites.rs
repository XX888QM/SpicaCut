
use crate::dirs::{now_ms, write_atomic};
use crate::error::{CmdError, Res};
use crate::App;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

pub const KINDS: &[&str] = &["media", "audio", "text", "sticker", "effect", "transition", "filter", "animation", "template"];
const MAX: usize = 500;
const MAX_ITEM: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fav {
    pub key: String,
    pub kind: String,
    pub item: Value,
    #[serde(default)]
    pub missing: bool,
    pub added_at: u64,
}

static WRITING: Mutex<()> = Mutex::new(());

fn file(app: &App) -> std::path::PathBuf {
    app.dirs.data.join("favorites.json")
}

fn load(path: &Path) -> Vec<Fav> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn key_of(kind: &str, item: &Value) -> Res<String> {
    if !KINDS.contains(&kind) {
        return Err(CmdError::invalid(format!("不能收藏这种东西：{kind}")));
    }
    if !item.is_object() || item.to_string().len() > MAX_ITEM {
        return Err(CmdError::invalid("收藏的东西不对"));
    }
    let s = |k: &str| item.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    if kind == "media" {
        match s("path") {
            Some(p) if Path::new(p).is_absolute() => Ok(format!("media:{p}")),
            _ => Err(CmdError::invalid("素材要有完整路径")),
        }
    } else if s("kind") != Some(kind) {
        Err(CmdError::invalid("收藏的东西跟种类对不上"))
    } else {
        s("id").map(|id| format!("{kind}:{id}")).ok_or_else(|| CmdError::invalid("素材库的东西要有编号"))
    }
}

pub fn list(app: &App) -> Vec<Fav> {
    let mut lib: HashMap<String, Vec<crate::library::LibraryItem>> = HashMap::new();
    load(&file(app))
        .into_iter()
        .map(|mut f| {
            if f.kind == "media" {
                f.missing = !f.item["path"].as_str().is_some_and(|p| Path::new(p).is_file());
                return f;
            }
            let items = lib.entry(f.kind.clone()).or_insert_with(|| app.library.list(&f.kind).unwrap_or_default());
            let id = f.item["id"].as_str().unwrap_or_default();
            match items.iter().find(|i| i.id == id) {
                Some(now) => {
                    f.missing = now.kind == "audio" && !Path::new(&now.reference).is_file();
                    f.item = serde_json::to_value(now).unwrap_or(f.item);
                }
                None => f.missing = true,
            }
            f
        })
        .collect()
}

pub fn set(app: &App, kind: &str, item: Value, on: bool) -> Res<Vec<Fav>> {
    let key = key_of(kind, &item)?;
    {
        let _w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let path = file(app);
        let mut all = load(&path);
        all.retain(|f| f.key != key);
        if on {
            all.insert(0, Fav { key, kind: kind.into(), item, missing: false, added_at: now_ms() });
            all.truncate(MAX);
        }
        std::fs::create_dir_all(&app.dirs.data)?;
        write_atomic(&path, &serde_json::to_vec_pretty(&all)?)?;
    }
    Ok(list(app))
}
