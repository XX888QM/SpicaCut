
use crate::editor::By;
use crate::error::{CmdError, Res};
use crate::pack::{location, packed_media, packed_resources, version_files, FOREIGN};
use crate::App;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use yunxin_core::{Op, Patch, Project};

const DEPTH: usize = 6;
const MAX_FILES: usize = 20_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    pub path: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Relinked {
    pub found: Vec<Found>,
    pub still: Vec<String>,
}

fn file_name(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn paths_in(v: &mut Value, dir: &Path, archived: bool, out: &mut BTreeMap<String, Missing>, used: &mut HashSet<PathBuf>) {
    packed_resources(v, "", &mut |s| {
        if !packed_media(Path::new(s)) {
            return None;
        }
        let path = location(dir, s);
        if (archived && !Path::new(s).starts_with(FOREIGN)) || dir.join(s).is_file() {
            used.insert(path);
        } else {
            let path = path.to_string_lossy().into_owned();
            out.entry(path.clone()).or_insert_with(|| Missing { name: file_name(s), size: 0, path });
        }
        None
    });
}

fn archived_paths(dir: &Path, all: bool, mut visit: impl FnMut(&mut Value) -> bool) -> Res<()> {
    for (file, _) in version_files(dir)? {
        let text = match std::fs::read_to_string(&file) {
            Ok(text) if all || text.contains(FOREIGN) => text,
            _ => continue,
        };
        let Ok(mut snapshot) = yunxin_core::io::read_json::<Value>(text) else { continue };
        let Some(doc) = snapshot.get_mut("project") else { continue };
        if visit(doc) {
            Project::from_json(&doc.to_string())?;
            crate::dirs::write_atomic(&file, &serde_json::to_vec(&snapshot)?)?;
        }
    }
    Ok(())
}

pub fn missing(app: &App, id: &str) -> Res<Vec<Missing>> {
    Ok(inventory(app, id, false)?.0)
}

fn inventory(app: &App, id: &str, all: bool) -> Res<(Vec<Missing>, HashSet<PathBuf>)> {
    let dir = app.store.dir(id)?;
    let mut out: BTreeMap<String, Missing> = BTreeMap::new();
    let mut used = HashSet::new();
    for m in app.media.list(id)? {
        let path = location(&dir, &m.path);
        if dir.join(&m.path).is_file() {
            used.insert(path);
        } else {
            let path = path.to_string_lossy().into_owned();
            out.insert(path.clone(), Missing { name: m.name, size: m.size, path });
        }
    }
    paths_in(&mut serde_json::to_value(app.sessions.project(id)?)?, &dir, false, &mut out, &mut used);
    archived_paths(&dir, all, |v| {
        paths_in(v, &dir, true, &mut out, &mut used);
        false
    })?;
    Ok((out.into_values().collect(), used))
}

fn index(folder: &Path) -> HashMap<String, Vec<(PathBuf, u64)>> {
    fn walk(d: &Path, depth: usize, n: &mut usize, out: &mut HashMap<String, Vec<(PathBuf, u64)>>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut es: Vec<_> = rd.flatten().collect();
        es.sort_by_key(|e| e.file_name());
        for e in es {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || *n >= MAX_FILES {
                continue;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && depth < DEPTH {
                walk(&e.path(), depth + 1, n, out);
            } else if t.is_file() {
                *n += 1;
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                out.entry(name).or_default().push((e.path(), size));
            }
        }
    }
    let mut out = HashMap::new();
    walk(folder, 1, &mut 0, &mut out);
    out
}

fn swap(v: &mut Value, dir: &Path, map: &HashMap<PathBuf, String>, archived: bool) -> bool {
    let mut changed = false;
    packed_resources(v, "", &mut |s| {
        if archived && !Path::new(s).starts_with(FOREIGN) {
            return None;
        }
        map.get(&location(dir, s)).cloned().inspect(|_| changed = true)
    });
    changed
}

pub fn relink(app: &App, id: &str, folder: &str) -> Res<Relinked> {
    let root = Path::new(folder);
    if !root.is_absolute() || !root.is_dir() {
        return Err(CmdError::invalid("要选一个文件夹"));
    }
    let _changing = app.store.changing()?;
    let (want, used) = inventory(app, id, true)?;
    if want.is_empty() {
        return Ok(Relinked::default());
    }
    let files = index(root);
    let dir = app.store.dir(id)?;
    let foreign = dir.join(FOREIGN);
    let mut map = HashMap::new();
    let mut out = Relinked::default();
    let mut counts = HashMap::new();
    for m in &want {
        *counts.entry((&m.name, m.size)).or_insert(0) += 1;
    }
    for m in &want {
        let mut ambiguous = false;
        let hit = files.get(&m.name).and_then(|c| {
            let mut matches = c.iter().filter(|(p, size)| if m.size == 0 {
                (!Path::new(&m.path).starts_with(&foreign) || !used.contains(p))
                    && (*size == 0 || !counts.contains_key(&(&m.name, *size)))
            } else {
                *size == m.size
            });
            let hit = matches.next()?;
            let single = counts[&(&m.name, m.size)] == 1;
            let extra = matches.next().is_some();
            ambiguous = single && extra;
            (single && !extra).then_some(hit)
        });
        match hit {
            Some((p, _)) => {
                map.insert(PathBuf::from(&m.path), p.display().to_string());
                out.found.push(Found { from: m.path.clone(), to: p.display().to_string() });
            }
            None if ambiguous => out.still.push(format!(
                "{}{}",
                m.name,
                crate::lang::tr("（找到多份同名文件，请选一个更具体的文件夹）", " (several files with this name; pick a more specific folder)")
            )),
            None => out.still.push(m.name.clone()),
        }
    }
    if map.is_empty() {
        return Ok(out);
    }
    app.sessions.with(id, By::Ui, |s| {
        let cur = s.project().clone();
        let mut v = serde_json::to_value(&cur)?;
        let mut active = HashSet::new();
        paths_in(&mut v, &dir, false, &mut BTreeMap::new(), &mut active);
        let resolved = |p: PathBuf| p.canonicalize().unwrap_or(p);
        let active: HashSet<_> = active.into_iter().map(resolved).collect();
        out.found.retain(|found| {
            if !active.contains(&resolved(PathBuf::from(&found.to))) {
                return true;
            }
            map.remove(Path::new(&found.from));
            out.still.push(format!("{}{}", file_name(&found.from), crate::lang::tr(
                "（同名文件已被时间线上的其他素材使用，请选择原文件所在的文件夹）",
                " (already used on the timeline, select the folder containing the original file)",
            )));
            false
        });
        if map.is_empty() { return Ok(()); }
        swap(&mut v, &dir, &map, false);
        let target = Project::from_value(v)?;
        let patch = Patch::diff(&cur, &target);
        if !patch.is_empty() {
            let note = format!("找回 {} 个素材", out.found.len());
            s.apply_noted(&[Op::Patch(patch)], &[note], "找回素材")?;
        }
        if map.keys().any(|p| p.starts_with(&foreign)) {
            archived_paths(&dir, false, |v| swap(v, &dir, &map, true))?;
        }
        Ok(())
    })?;
    if map.is_empty() { return Ok(out); }
    let _g = app.media.lock();
    let mut bin = app.media.list(id)?;
    let mut changed = false;
    let destinations: HashSet<_> = map.values().collect();
    let mut imported = Vec::new();
    bin.retain_mut(|m| {
        if let Some(to) = map.get(&location(&dir, &m.path)) {
            m.path = to.clone();
            changed = true;
        } else if destinations.contains(&m.path) {
            imported.push(m.clone());
            return false;
        }
        true
    });
    if changed {
        crate::media::Media::merge_items(&mut bin, imported);
        app.media.save(id, &bin)?;
    }
    Ok(out)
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
        std::fs::write(p, vec![3u8; n]).unwrap();
    }

    #[test]
    fn relinks_by_name_and_size_across_timelines() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("找回"), crate::new_project).unwrap().id;
        let usb = t.path().join("U盘");
        let (v1, v2, gone) = (usb.join("镜头1.mp4"), usb.join("子/镜头2.mov"), usb.join("没备份.mp4"));
        put(&v1, 100);
        put(&v2, 200);
        put(&gone, 50);
        let here = t.path().join("本机/留着.mp4");
        put(&here, 10);
        let item = |p: &Path, size: u64| json!({ "path": p, "name": p.file_name().unwrap().to_str(), "kind": "video", "hasAudio": false, "size": size, "addedAt": 1 });
        std::fs::write(a.store.dir(&id).unwrap().join("media.json"), serde_json::to_vec(&json!([item(&v1, 100), item(&gone, 50), item(&here, 10)])).unwrap()).unwrap();
        let clip = |cid: &str, p: &Path| json!({ "op": "add_clip", "track": "t1", "clip": { "id": cid, "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "video", "path": p, "duration": 5_000_000 } } });
        let ops: Vec<Op> = serde_json::from_value(json!([clip("c1", &v1)])).unwrap();
        a.sessions.apply(&id, &ops, By::Ui).unwrap();
        let add_tl: Vec<Op> = serde_json::from_value(json!([{ "op": "add_timeline", "name": "第二条" }])).unwrap();
        a.sessions.apply(&id, &add_tl, By::Ui).unwrap();
        let p = a.sessions.project(&id).unwrap();
        let tl2 = p.timelines.iter().find(|x| x.name == "第二条").unwrap().id.clone();
        let sw: Vec<Op> = serde_json::from_value(json!([{ "op": "switch_timeline", "timeline": tl2 }])).unwrap();
        a.sessions.apply(&id, &sw, By::Ui).unwrap();
        let track = a.sessions.project(&id).unwrap().tracks[0].id.clone();
        let mut c2 = clip("c9", &v2);
        c2["track"] = json!(track);
        let ops: Vec<Op> = serde_json::from_value(json!([c2])).unwrap();
        a.sessions.apply(&id, &ops, By::Ui).unwrap();
        assert!(missing(&a, &id).unwrap().is_empty());

        std::fs::remove_dir_all(&usb).unwrap();
        let miss = missing(&a, &id).unwrap();
        let names: Vec<&str> = miss.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(names.contains(&"镜头1.mp4") && names.contains(&"镜头2.mov") && names.contains(&"没备份.mp4"));
        assert!(a.media.list(&id).unwrap().iter().any(|m| m.missing && m.name == "镜头1.mp4"));

        let disk = t.path().join("新盘");
        put(&disk.join("A/镜头1.mp4"), 99);
        put(&disk.join("B/镜头1.mp4"), 100);
        put(&disk.join("B/C/镜头2.mov"), 200);
        assert_eq!(relink(&a, &id, "相对").unwrap_err().code, "invalid");
        let r = relink(&a, &id, disk.to_str().unwrap()).unwrap();
        assert_eq!(r.still, vec!["没备份.mp4".to_string()]);
        let to: BTreeMap<String, String> = r.found.iter().map(|f| (file_name(&f.from), f.to.clone())).collect();
        assert_eq!(to["镜头1.mp4"], disk.join("B/镜头1.mp4").display().to_string());
        assert_eq!(to["镜头2.mov"], disk.join("B/C/镜头2.mov").display().to_string());

        let doc = serde_json::to_string(&a.sessions.project(&id).unwrap()).unwrap();
        assert!(doc.contains("新盘/B/C/镜头2.mov") && doc.contains("新盘/B/镜头1.mp4") && !doc.contains("U盘/镜头1"), "{doc}");
        let bin = a.media.list(&id).unwrap();
        assert!(bin.iter().any(|m| m.path.ends_with("新盘/B/镜头1.mp4") && !m.missing));
        assert_eq!(missing(&a, &id).unwrap().len(), 1);
        a.sessions.undo(&id, By::Ui).unwrap();
        assert!(serde_json::to_string(&a.sessions.project(&id).unwrap()).unwrap().contains("U盘/镜头1.mp4"));
        assert_eq!(relink(&a, &id, disk.join("B").to_str().unwrap()).unwrap().found.len(), 2);
    }

    #[test]
    fn duplicate_copies_are_reported_as_ambiguous_not_just_missing() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("重名"), crate::new_project).unwrap().id;
        let usb = t.path().join("U盘");
        let item = |name: &str, size: u64| json!({ "path": usb.join(name), "name": name, "kind": "video", "hasAudio": false, "size": size, "addedAt": 1 });
        std::fs::write(a.store.dir(&id).unwrap().join("media.json"), serde_json::to_vec(&json!([item("两份.mp4", 10), item("一份.mp4", 20), item("没有.mp4", 30)])).unwrap()).unwrap();
        let disk = t.path().join("新盘");
        put(&disk.join("原件/两份.mp4"), 10);
        put(&disk.join("备份/两份.mp4"), 10);
        put(&disk.join("原件/一份.mp4"), 20);
        for (en, why) in [(false, "两份.mp4（找到多份同名文件，请选一个更具体的文件夹）"), (true, "两份.mp4 (several files with this name; pick a more specific folder)")] {
            let _lang = crate::lang::force(en);
            let r = relink(&a, &id, disk.to_str().unwrap()).unwrap();
            let mut still = r.still.clone();
            still.sort();
            assert_eq!(still, vec![why.to_string(), "没有.mp4".to_string()]);
        }
        assert_eq!(missing(&a, &id).unwrap().len(), 2);
    }

    #[test]
    fn relink_does_not_merge_a_missing_clip_into_another_timeline_source() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("同名镜头"), crate::new_project).unwrap().id;
        let dir = a.store.dir(&id).unwrap();
        let disk = t.path().join("新盘");
        let old = t.path().join("旧盘/镜头.mp4");
        let other = disk.join("镜头.mp4");
        put(&other, 100);
        let media = json!([{ "path": old, "name": "镜头.mp4", "kind": "video", "hasAudio": false, "size": 100, "addedAt": 1 }]);
        std::fs::write(dir.join("media.json"), media.to_string()).unwrap();
        let clip = |cid: &str, start: i64, path: &Path| json!({"op":"add_clip","track":"t1","clip":{
            "id":cid,"start":start,"src_in":0,"src_out":1_000_000,"source":{"type":"video","path":path,"duration":5_000_000}
        }});
        let ops: Vec<Op> = serde_json::from_value(json!([clip("c1", 0, &old), clip("c2", 1_000_000, &other), {"op":"add_timeline","name":"新时间线"}])).unwrap();
        let before = a.sessions.apply(&id, &ops, By::Ui).unwrap();
        let result = relink(&a, &id, disk.to_str().unwrap()).unwrap();
        assert!(result.found.is_empty());
        assert_eq!(result.still.len(), 1);
        assert!(result.still[0].contains("镜头.mp4"));
        assert_eq!(a.sessions.project(&id).unwrap(), before.project);
        assert_eq!(std::fs::read_to_string(dir.join("media.json")).unwrap(), media.to_string());
        assert_eq!(missing(&a, &id).unwrap().len(), 1);
    }

    #[test]
    fn relink_after_manual_import_keeps_one_entry_and_its_marks() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("重连"), crate::new_project).unwrap().id;
        let src = t.path().join("录音.wav");
        assert!(std::process::Command::new(&a.media.tools().unwrap().ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"]).arg(&src).status().unwrap().success());
        let path = src.display().to_string();
        a.media.import(&id, std::slice::from_ref(&path)).unwrap();
        a.media.set_marks(&id, &path, Some(20_000), Some(300_000)).unwrap();
        let ops = serde_json::from_value::<Vec<Op>>(json!([
            {"op":"add_track","id":"audio","kind":"audio"},
            {"op":"add_clip","track":"audio","clip":{"id":"c1","start":0,"src_in":0,"src_out":1000000,
                "source":{"type":"audio","path": path,"duration":1000000}}}
        ])).unwrap();
        a.sessions.apply(&id, &ops, By::Ui).unwrap();
        let disk = t.path().join("备份");
        std::fs::create_dir(&disk).unwrap();
        let new = disk.join("录音.wav");
        std::fs::rename(&src, &new).unwrap();
        a.media.import(&id, &[new.display().to_string()]).unwrap();
        assert_eq!(a.media.list(&id).unwrap().len(), 2);
        assert_eq!(relink(&a, &id, disk.to_str().unwrap()).unwrap().found.len(), 1);
        let bin = a.media.list(&id).unwrap();
        assert_eq!(bin.len(), 1);
        assert_eq!((bin[0].mark_in, bin[0].mark_out), (Some(20_000), Some(300_000)));
        assert!(missing(&a, &id).unwrap().is_empty());
    }

    #[test]
    fn copy_on_import_keeps_media_with_the_draft() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let Ok(tools) = a.media.tools().cloned() else { return };
        let id = a.store.create(Some("拷"), crate::new_project).unwrap().id;
        let src = t.path().join("SD卡/录音.m4a");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        assert!(std::process::Command::new(&tools.ffmpeg).args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"]).arg(&src).status().unwrap().success());
        let s = vec![src.display().to_string()];
        let (got, _) = a.media.import_with(&id, &s, true).unwrap();
        let dir = a.store.dir(&id).unwrap();
        assert!(Path::new(&got[0].path).starts_with(dir.join("assets")), "{:?}", got[0].path);
        assert_eq!(got[0].from.as_deref(), Some(s[0].as_str()));
        let (again, _) = a.media.import_with(&id, &s, true).unwrap();
        assert_eq!(again[0].path, got[0].path, "同一个文件不重复拷");
        let (inside, _) = a.media.import_with(&id, std::slice::from_ref(&got[0].path), true).unwrap();
        assert_eq!(inside[0].path, got[0].path);
        assert_eq!(std::fs::read_dir(dir.join("assets")).unwrap().count(), 1);
        assert!(std::process::Command::new(&tools.ffmpeg).args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=duration=0.6"]).arg(&src).status().unwrap().success());
        let (changed, _) = a.media.import_with(&id, &s, true).unwrap();
        assert_ne!(changed[0].path, got[0].path, "同路径内容变了不能复用旧副本");
        assert_eq!(std::fs::read(&changed[0].path).unwrap(), std::fs::read(&src).unwrap());
        std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
        let bin = a.media.list(&id).unwrap();
        assert_eq!(bin.len(), 2);
        assert!(!bin[0].missing, "拔了 SD 卡，拷进来的还在");
        let other = t.path().join("别处.m4a");
        std::fs::copy(&got[0].path, &other).unwrap();
        let (linked, _) = a.media.import_with(&id, &[other.display().to_string()], false).unwrap();
        assert_eq!((linked[0].path.as_str(), linked[0].from.as_deref()), (other.to_str().unwrap(), None));
    }
}
