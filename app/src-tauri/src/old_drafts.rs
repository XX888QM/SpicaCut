
use crate::error::{CmdError, Res};
use crate::App;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OldDraft {
    pub path: String,
    pub name: String,
    pub modified_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<i64>,
}

pub fn roots(home: &Path) -> Vec<PathBuf> {
    let chosen = std::fs::read(home.join(".yunxin-jianji/prefs.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("projectsFolder")?.as_str().map(PathBuf::from))
        .filter(|p| p.is_absolute());
    let mut out: Vec<PathBuf> = chosen.into_iter().collect();
    let default = home.join("Movies/云鑫剪辑/Projects");
    if !out.contains(&default) {
        out.push(default);
    }
    out
}

fn duration_of(html: &str) -> Option<i64> {
    let film = yunxin_migrate::film::parse_film(html);
    let mut end = 0.0f64;
    for c in film.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.disabled) {
        let out = c.t_out?;
        end = end.max(c.at + (out - c.t_in).max(0.0) / c.speed.max(0.01));
    }
    (end > 0.0).then(|| (end * 1e6).round() as i64)
}

pub fn list(roots: &[PathBuf]) -> Vec<OldDraft> {
    let mut v: Vec<OldDraft> = roots
        .iter()
        .flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            let dir = e.path();
            let film = dir.join("film.html");
            let modified = std::fs::metadata(&film).ok()?.modified().ok()?;
            Some(OldDraft {
                name: e.file_name().to_string_lossy().into_owned(),
                modified_at: modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                duration: std::fs::read_to_string(&film)
                    .ok()
                    .and_then(|h| duration_of(&h)),
                path: dir.display().to_string(),
            })
        })
        .collect();
    v.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
    v
}

fn media_of(p: &yunxin_core::Project) -> Vec<String> {
    let others = p.timelines.iter().filter_map(|t| t.body.as_ref()).flat_map(|b| &b.tracks);
    let mut out: Vec<String> = p
        .tracks
        .iter()
        .chain(others)
        .flat_map(|t| &t.clips)
        .filter_map(|c| match &c.source {
            yunxin_core::Source::Video { path, .. }
            | yunxin_core::Source::Audio { path, .. }
            | yunxin_core::Source::Image { path } => Some(path.clone()),
            _ => None,
        })
        .filter(|p| Path::new(p).is_absolute())
        .collect();
    out.sort();
    out.dedup();
    out
}

impl App {
    pub fn import_old_draft(&self, path: &str) -> Res<Value> {
        let src = PathBuf::from(path);
        if !src.is_absolute() || !src.join("film.html").is_file() {
            return Err(CmdError::invalid("这不是现版的草稿文件夹（里面没有 film.html）"));
        }
        let html = std::fs::read_to_string(src.join("film.html"))?;
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let info = self.store.create(Some(&name), crate::new_project)?;
        let dir = self.store.dir(&info.id)?;
        let tools = self.media.tools().ok().cloned();
        let mut probe = |p: &Path| {
            let i = yunxin_media::probe(tools.as_ref()?, p).ok()?;
            Some(yunxin_migrate::convert::MediaInfo {
                duration: Some(i.duration).filter(|d| *d > 0.0),
                size: i.video.map(|v| {
                    let (w, h) = v.display_size();
                    (w as f64, h as f64)
                }),
            })
        };
        let opts = yunxin_migrate::convert::Options {
            draft_dir: src,
            out_dir: dir.clone(),
            absolute: true,
        };
        let film = yunxin_migrate::film::parse_film(&html);
        let imp = yunxin_migrate::convert::convert(&film, &opts, &mut probe);
        let mut project = imp.project;
        project.name = info.name.clone();
        let saved = serde_json::to_value(&project)
            .map_err(CmdError::from)
            .and_then(|v| self.store.write(&info.id, &v));
        if let Err(e) = saved {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        let report = imp.report.to_text(&info.name);
        std::fs::write(dir.join("导入报告.txt"), &report)?;
        if self.media.tools().is_ok() {
            let _ = self.import_media(&info.id, &media_of(&project));
        }
        use yunxin_migrate::report::Level;
        let lines = |lv: Level| -> Vec<String> {
            imp.report
                .items
                .iter()
                .filter(|i| i.level == lv)
                .map(|i| {
                    if i.who.is_empty() {
                        i.msg.clone()
                    } else {
                        format!("{}：{}", i.who, i.msg)
                    }
                })
                .collect()
        };
        Ok(json!({
            "id": info.id, "name": info.name,
            "notCarried": lines(Level::丢失), "changed": lines(Level::近似), "report": report,
        }))
    }
}
