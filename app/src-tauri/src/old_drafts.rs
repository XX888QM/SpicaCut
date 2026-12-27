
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/migrate/tests/fixtures/make/talk");

    #[test]
    fn list_and_import_leave_the_old_draft_alone() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("Movies/云鑫剪辑/Projects");
        let old = root.join("验收口播");
        std::fs::create_dir_all(&old).unwrap();
        crate::projects::copy_dir(Path::new(FIXTURE), &old).unwrap();
        std::fs::create_dir_all(root.join("空的")).unwrap();
        std::fs::create_dir_all(t.path().join(".yunxin-jianji")).unwrap();
        std::fs::write(
            t.path().join(".yunxin-jianji/prefs.json"),
            r#"{"projectsFolder":"/没有/这个"}"#,
        )
        .unwrap();
        let r = roots(t.path());
        assert_eq!(r, [PathBuf::from("/没有/这个"), root.clone()]);
        let got = list(&r);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].name, "验收口播");
        assert_eq!(got[0].duration, Some(33_800_000));

        let snapshot = |d: &Path| -> Vec<(PathBuf, u64)> {
            let mut v: Vec<_> = std::fs::read_dir(d)
                .unwrap()
                .flatten()
                .map(|e| (e.path(), e.metadata().unwrap().len()))
                .collect();
            v.sort();
            v
        };
        let before = snapshot(&old);
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let out = app.import_old_draft(&got[0].path).unwrap();
        assert_eq!(snapshot(&old), before, "旧草稿文件夹被动过了");
        let id = out["id"].as_str().unwrap();
        assert_eq!(out["name"], "验收口播");
        assert!(out["notCarried"].is_array() && out["report"].as_str().unwrap().contains("导入报告"));
        let dir = app.store.dir(id).unwrap();
        assert!(dir.join("导入报告.txt").is_file());
        let opened = app.sessions.open(id).unwrap();
        assert!(!opened.project.tracks.is_empty());
        assert!(app.import_old_draft(t.path().to_str().unwrap()).is_err());
        assert!(app.import_old_draft("相对/路径").is_err());
    }

    #[test]
    fn media_of_every_timeline() {
        let run = |p: &yunxin_core::Project, v: serde_json::Value| yunxin_core::apply(p, &serde_json::from_value::<Vec<yunxin_core::Op>>(v).unwrap()).unwrap().project;
        let clip = |id: &str, track: &str, source: serde_json::Value| serde_json::json!([{"op": "add_clip", "track": track, "clip": {"id": id, "start": 0, "src_in": 0, "src_out": 1_000_000, "source": source}}]);
        let p = yunxin_core::Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        let p = run(&p, clip("c1", "t1", serde_json::json!({"type": "video", "path": "/素材/a.mp4", "duration": 5_000_000})));
        let p = run(&p, serde_json::json!([{"op": "add_timeline", "name": "竖版"}]));
        let main = p.tracks.iter().find(|t| t.main).unwrap().id.0.clone();
        let p = run(&p, clip("c2", &main, serde_json::json!({"type": "image", "path": "/素材/b.png"})));
        assert_eq!(media_of(&p), ["/素材/a.mp4", "/素材/b.png"]);
    }

    #[test]
    fn duration_needs_every_out_point() {
        assert_eq!(duration_of("<film></film>"), None);
    }
}
