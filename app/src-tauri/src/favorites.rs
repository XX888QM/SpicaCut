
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    fn app(t: &Path) -> App {
        let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
    }

    #[test]
    fn star_list_unstar_survive_restart() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let clip = t.path().join("门头.mp4");
        std::fs::write(&clip, b"x").unwrap();
        let sticker = a.library.list("sticker").unwrap().into_iter().next().expect("素材库里有贴纸");
        let st = serde_json::to_value(&sticker).unwrap();
        set(&a, "media", json!({ "path": clip.display().to_string(), "name": "门头.mp4", "kind": "video" }), true).unwrap();
        set(&a, "sticker", st.clone(), true).unwrap();
        let got = set(&a, "sticker", json!({ "id": "没有这个", "kind": "sticker", "name": "旧贴纸" }), true).unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].item["name"], "旧贴纸");
        assert!(got[0].missing, "素材库里没有的要标找不到");
        assert!(!got[1].missing && !got[2].missing);

        let again = app(t.path());
        std::fs::remove_file(&clip).unwrap();
        let l = list(&again);
        assert_eq!(l.len(), 3);
        assert!(l.iter().find(|f| f.kind == "media").unwrap().missing, "文件删了要标找不到");
        assert_eq!(l.iter().find(|f| f.kind == "sticker" && !f.missing).unwrap().item["id"], sticker.id);

        let l = set(&again, "sticker", json!({ "id": sticker.id, "kind": "sticker" }), false).unwrap();
        assert_eq!(l.len(), 2);
        assert!(t.path().join("data/favorites.json").is_file());
    }

    #[test]
    fn bad_input_is_refused() {
        assert_eq!(key_of("project", &json!({ "id": "x" })).unwrap_err().code, "invalid");
        assert_eq!(key_of("media", &json!({ "path": "相对/路径.mp4" })).unwrap_err().code, "invalid");
        assert_eq!(key_of("sticker", &json!({ "id": "a", "kind": "effect" })).unwrap_err().code, "invalid");
        assert_eq!(key_of("sticker", &json!("字")).unwrap_err().code, "invalid");
        assert_eq!(key_of("sticker", &json!({ "id": "a", "kind": "sticker", "x": "y".repeat(70_000) })).unwrap_err().code, "invalid");
        assert_eq!(key_of("effect", &json!({ "id": "a", "kind": "effect" })).unwrap(), "effect:a");
    }
}
