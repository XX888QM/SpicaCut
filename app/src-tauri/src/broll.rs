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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn only_existing_shelf_files_can_be_probed() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let dirs = crate::dirs::Dirs::new(root.join("data"), root.join("cache"), &root.join("movies"));
        let app = App::new(dirs, root.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let folder = root.join("linked");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("shop.png");
        let other = root.join("private.mp4");
        std::fs::write(&file, b"image").unwrap();
        std::fs::write(&other, b"video").unwrap();
        let first = file.display().to_string();
        let second = folder.join("map.jpg");
        std::fs::write(&second, b"map").unwrap();
        let batch = vec![first.clone(), second.display().to_string()];
        assert!(check_paths(&app, &batch).is_err());
        app.settings.set(&serde_json::json!({"ui":{"mediaShelf":{"folders":[folder]}}})).unwrap();
        assert!(check_paths(&app, &batch).is_ok());
        assert!(probe(&app, &[]).is_err());
        assert!(probe(&app, &vec![first.clone(); MAX_PROBES + 1]).is_err());
        assert!(probe(&app, &[first.clone(), first.clone()]).is_err());
        assert!(probe(&app, &[first.clone(), other.display().to_string()]).is_err());
        assert!(probe(&app, &["relative.mp4".into()]).is_err());
        assert!(probe(&app, &[folder.join("../private.mp4").display().to_string()]).is_err());
        std::fs::remove_file(&second).unwrap();
        assert!(probe(&app, &batch).is_err());
        #[cfg(unix)]
        {
            let link = folder.join("spoof.mp4");
            std::os::unix::fs::symlink(&other, &link).unwrap();
            app.settings.set(&serde_json::json!({"ui":{"mediaShelf":{"paths":[link]}}})).unwrap();
            assert!(probe(&app, &[first, link.display().to_string()]).is_err());
        }
    }

    #[test]
    fn one_undo_removes_the_overlay_and_all_muted_shots_after_reopen() {
        use crate::editor::By;
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let dirs = crate::dirs::Dirs::new(root.join("data"), root.join("cache"), &root.join("movies"));
        let app = App::new(dirs, root.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let id = app.store.create(Some("B-roll"), crate::new_project).unwrap().id;
        let sessions = &app.sessions;
        let before = sessions.snapshot(&id).unwrap();
        let ops: Vec<yunxin_core::Op> = serde_json::from_value(serde_json::json!([
            {"op":"add_track","kind":"video","at":1,"id":"roll","name":"B-roll"},
            {"op":"add_clip","track":"roll","clip":{"name":"shop","start":400000,"src_in":0,"src_out":1200000,
                "source":{"type":"video","path":"shop.mp4","duration":3000000},"audio":{"muted":true}}},
            {"op":"add_clip","track":"roll","clip":{"name":"map","start":2600000,"src_in":0,"src_out":1000000,
                "source":{"type":"image","path":"map.png"},"audio":{"muted":true}}}
        ])).unwrap();
        let changed = sessions.apply_checked(&id, &ops, &[], None, By::Ui, Some(before.revision)).unwrap();
        let track = &changed.project.tracks[1];
        assert!(!track.main && track.clips.len() == 2 && track.clips.iter().all(|c| c.audio.muted));
        assert_eq!(changed.project.tracks[0], before.project.tracks[0]);
        sessions.close(&id);
        let undo = sessions.undo(&id, By::Undo).unwrap();
        assert_eq!(undo.project.tracks, before.project.tracks);
        assert_eq!(sessions.redo(&id, By::Redo).unwrap().project.tracks, changed.project.tracks);
    }
}
