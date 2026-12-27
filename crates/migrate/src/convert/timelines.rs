
use super::{convert_one, Cx, Imported, MediaInfo, Options};
use crate::report::Level;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use yunxin_core::model::{Id, Source, Track};

pub(super) const TAG: &str = "film:";
const DIR: &str = "timelines";

fn root_of(dir: &Path) -> PathBuf {
    match (dir.parent(), dir.parent().and_then(Path::parent)) {
        (Some(up), Some(root)) if up.file_name().is_some_and(|n| n == DIR) && root.join("film.html").is_file() => root.to_path_buf(),
        _ => dir.to_path_buf(),
    }
}

impl Cx<'_> {
    pub(super) fn nested_timeline(&self, src: &str) -> Option<String> {
        let dir = super::lexical(&super::real_dir(&self.opts.draft_dir));
        let root = root_of(&dir);
        let at = super::lexical(&dir.join(src));
        let key = at.strip_prefix(&root).ok()?.to_string_lossy().replace('\\', "/");
        let parts: Vec<&str> = key.split('/').collect();
        (matches!(parts[..], ["film.html"] | [DIR, _, "film.html"])).then_some(key)
    }
}

fn index(root: &Path) -> (Option<String>, HashMap<String, String>, Vec<String>) {
    let v: serde_json::Value = std::fs::read_to_string(root.join(".openfilm/timelines.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let names = v["names"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
    let order = v["order"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    (v["main"].as_str().map(String::from), names, order)
}

pub(super) fn carry(imp: &mut Imported, opts: &Options, probe: &mut (dyn FnMut(&Path) -> Option<MediaInfo> + '_)) {
    let root = opts.draft_dir.clone();
    let mut folders: Vec<String> = std::fs::read_dir(root.join(DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("film.html").is_file() && !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| format!("{DIR}/{}", e.file_name().to_string_lossy()))
        .collect();
    folders.sort();
    let (main_name, names, order) = index(&root);
    let mut tabs: Vec<String> = order.into_iter().filter(|f| f.is_empty() || folders.contains(f)).collect();
    if !tabs.contains(&String::new()) {
        tabs.insert(0, String::new());
    }
    let mut rest: Vec<&String> = folders.iter().filter(|f| !tabs.contains(f)).collect();
    rest.sort_by_key(|f| names.get(*f).cloned().unwrap_or_else(|| f.to_string()));
    tabs.extend(rest.into_iter().cloned());
    let mut files: HashMap<String, Id> = HashMap::new();
    let p = &mut imp.project;
    if tabs.len() > 1 {
        for folder in tabs.iter().filter(|f| !f.is_empty()) {
            let name = names.get(folder).cloned().unwrap_or_else(|| folder.trim_start_matches(&format!("{DIR}/")).to_string());
            let who = format!("时间线「{name}」");
            let dir = root.join(folder);
            let Ok(html) = std::fs::read_to_string(dir.join("film.html")) else {
                imp.report.add(Level::丢失, &who, "film.html 读不了，这条时间线没带过来");
                continue;
            };
            let film = crate::film::parse_film(&html);
            let sub = convert_one(&film, &Options { draft_dir: dir, ..opts.clone() }, &mut *probe);
            for i in sub.report.items {
                imp.report.add(i.level, &if i.who.is_empty() { who.clone() } else { format!("{who}{}", i.who) }, i.msg);
            }
            (imp.report.tracks, imp.report.clips) = (imp.report.tracks + sub.report.tracks, imp.report.clips + sub.report.clips);
            match p.push_timeline(&name, sub.project) {
                Ok(id) => {
                    files.insert(format!("{folder}/film.html"), id);
                }
                Err(e) => imp.report.add(Level::丢失, &who, format!("这条时间线没带过来：{}", e.message)),
            }
        }
        if let Some(a) = p.active_timeline() {
            p.timelines[a].name = main_name.as_deref().and_then(|n| yunxin_core::timelines::timeline_name(n).ok()).unwrap_or_else(|| "时间线01".into());
            files.insert("film.html".into(), p.timelines[a].id.clone());
            let want = tabs.iter().filter(|f| f.is_empty() || files.contains_key(&format!("{f}/film.html"))).position(String::is_empty).unwrap_or(0);
            let t = p.timelines.remove(a);
            p.timelines.insert(want.min(p.timelines.len()), t);
        }
    }
    let mut lost = Vec::new();
    let mut fix = |tracks: &mut Vec<Track>| {
        for t in tracks.iter_mut() {
            t.clips.retain_mut(|c| match c.timeline.as_ref().and_then(|x| x.0.strip_prefix(TAG)) {
                None => true,
                Some(key) => match files.get(key) {
                    Some(id) => {
                        c.timeline = Some(id.clone());
                        true
                    }
                    None => {
                        lost.push(format!("放进来的时间线『{key}』（第 {:.1} 秒起）", yunxin_core::to_secs(c.start)));
                        false
                    }
                },
            });
        }
    };
    fix(&mut p.tracks);
    for b in p.timelines.iter_mut().filter_map(|t| t.body.as_mut()) {
        fix(&mut b.tracks);
    }
    for l in lost {
        imp.report.add(Level::丢失, "", format!("没带过来：{l}"));
    }
    let ids: Vec<Id> = p.timelines.iter().map(|t| t.id.clone()).collect();
    for _ in 0..ids.len() {
        for id in &ids {
            p.refresh_nested(id);
        }
    }
    if !p.timelines.is_empty() {
        imp.report.add(Level::说明, "", format!("带过来 {} 条时间线，打开的是「{}」", p.timelines.len(), p.active_timeline().map(|a| p.timelines[a].name.clone()).unwrap_or_default()));
        if p.timelines.iter().any(|t| t.body.as_ref().is_some_and(|b| has_nested(&b.tracks))) || has_nested(&p.tracks) {
            imp.report.add(Level::近似, "", "放进时间线里的时间线：导出时里面那条的声音还没有（复合片段不出声）");
        }
    }
}

fn has_nested(tracks: &[Track]) -> bool {
    tracks.iter().flat_map(|t| &t.clips).any(|c| c.timeline.is_some() || matches!(&c.source, Source::Compound { tracks } if has_nested(tracks)))
}
