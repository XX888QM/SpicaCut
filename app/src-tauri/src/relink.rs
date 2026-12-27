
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
