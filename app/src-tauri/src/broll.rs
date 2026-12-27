use crate::error::{CmdError, Res};
use crate::media::{is_media, MediaItem};
use crate::App;
use std::collections::HashSet;
use std::path::{Component, Path};

const MAX_PROBES: usize = 128;

fn check_paths(app: &App, paths: &[String]) -> Res<()> {
    let unavailable = || CmdError::invalid("请重新选择个人素材库中的视频或图片");
    if paths.is_empty() || paths.len() > MAX_PROBES {
        return Err(CmdError::invalid("每次检查 1 至 128 个素材"));
    }
    let mut pending = HashSet::new();
    for path in paths {
        let file = Path::new(path);
        if path.len() > 4096 || !file.is_absolute() || file.components().any(|c| c == Component::ParentDir)
            || !is_media(file) || !pending.insert(path.as_str()) {
            return Err(unavailable());
        }
    }
    let settings = app.settings.load();
    let links = |key: &str| {
        settings.ui.get("mediaShelf").and_then(|s| s.get(key)).and_then(|v| v.as_array())
            .into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
    };
    let shelf = crate::media_shelf::list(app, links("paths"), links("folders"), false)?;
    for entry in shelf.entries {
        if !entry.missing { pending.remove(entry.path.as_str()); }
    }
    if !pending.is_empty() || paths.iter().any(|p| Path::new(p).is_symlink() || !Path::new(p).is_file()) {
        return Err(unavailable());
    }
    Ok(())
}

pub fn probe(app: &App, paths: &[String]) -> Res<Vec<MediaItem>> {
    check_paths(app, paths)?;
    let mut items = Vec::new();
    for path in paths {
        let file = Path::new(path);
        if file.is_symlink() || !file.is_file() { continue; }
        let modified = crate::media::modified_at(file);
        let Ok(item) = app.media.probe(file) else { continue };
        if modified == item.modified_at && !file.is_symlink() && file.is_file()
            && (item.kind == "image" || (item.kind == "video" && item.duration.is_some_and(|us| us > 0))) {
            items.push(item);
        }
    }
    Ok(items)
}
