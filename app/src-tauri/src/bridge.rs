
use crate::editor::By;
use crate::error::{CmdError, Res};
use crate::export::ExportOptions;
use crate::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_mcp::bridge::Activity;
use yunxin_mcp::{Action, ExportSpec, Note, Project, Reply, Say};

pub fn server_name() -> &'static str {
    "yunxin-jianji-rs"
}

fn say(e: CmdError) -> Say {
    crate::diag::line("MCP 出错", &e.code);
    Say(e.message)
}

fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn launcher_text(mcp: &Path, data: &Path, app: Option<&Path>) -> String {
    let mut env = format!("YUNXIN_DATA_DIR={} ", sq(&data.display().to_string()));
    if let Some(a) = app {
        env += &format!("YUNXIN_APP={} ", sq(&a.display().to_string()));
    }
    let m = sq(&mcp.display().to_string());
    format!("#!/bin/sh\n[ -x {m} ] || {{ echo '找不到帧穗 SpicaCut：把软件重新打开一次就好' >&2; exit 1; }}\n{env}exec {m} \"$@\"\n")
}

#[cfg(unix)]
pub fn write_launcher(app: &App) -> Res<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let bin = app.dirs.data.join("bin");
    std::fs::create_dir_all(&bin)?;
    let file = bin.join(format!("{}-mcp", server_name()));
    let mcp = app.exe_dir.join("yunxin-mcp");
    let bundle = app
        .exe_dir
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"));
    let text = launcher_text(&mcp, &app.dirs.data, bundle);
    if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
        crate::dirs::write_atomic(&file, text.as_bytes())?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    }
    let link = bin.join("yunxin-mcp");
    if std::fs::read_link(&link).ok().as_deref() != Some(mcp.as_path()) {
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&mcp, &link)?;
    }
    Ok(file)
}

#[cfg(not(unix))]
pub fn write_launcher(_app: &App) -> Res<PathBuf> {
    Err(CmdError::not_ready(
        "这个系统上还不能连接 AI（见 app/Windows待办.md）",
    ))
}

pub fn clients_list(app: &App) -> Res<Value> {
    let launcher = write_launcher(app)?.display().to_string();
    let server = server_name();
    let list = yunxin_mcp::clients::list(server, &launcher);
    Ok(
        json!({ "server": server, "launcher": launcher, "ready": app.exe_dir.join("yunxin-mcp").is_file(), "clients": list }),
    )
}

pub fn clients_connect(_app: &App, _id: &str, _on: bool) -> Res<Value> {
    Err(CmdError::new("denied", "请在外部客户端中手动管理连接"))
}

pub struct Host(pub Arc<App>);

impl Host {
    pub(crate) fn apply_checked(
        &self,
        project: &str,
        ops: &[yunxin_core::Op],
        notes: &[String],
        expected: Option<u64>,
        event: &mut Activity,
    ) -> Res<Reply> {
        event.project = Some(project.to_owned());
        event.revision = None;
        event.clip = None;
        event.ops.clear();
        self.0.ensure_not_busy(project)?;
        let values = ops.iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>()?;
        let outside = op_paths(&self.0, project, &values)?;
        crate::history::before_ai(&self.0, project);
        self.0.ensure_not_busy(project)?;
        let ((done, pushed), changed) = self.0.sessions.with_revision(project, by(), expected, |s| {
            let before = s.editor.push_count();
            let reply = yunxin_engine::glue::apply(s, ops, notes).map_err(|e| CmdError::new("invalid", e.0))?;
            Ok((reply, s.editor.push_count() != before))
        })?;
        if pushed {
            self.0
                .external_revs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(project.to_owned(), changed.revision);
        }
        if event.id != 0 {
            event.ops = values.iter().take(16).filter_map(|v| v["op"].as_str().map(str::to_owned)).collect();
            if pushed && changed.can_undo {
                event.revision = Some(changed.revision);
                let targets = values.iter().filter_map(|v| v["clip"].as_str().or_else(|| v["clip"]["id"].as_str()));
                event.clip = targets.chain(changed.created.iter().map(String::as_str)).find(|id| {
                    crate::projects::check_id(id).is_ok() && changed.project.tracks.iter().any(|t| t.clips.iter().any(|c| c.id.as_str() == *id))
                }).map(str::to_owned);
            }
        }
        crate::access::allow(&outside);
        Ok(done)
    }

    fn glue<T>(
        &self,
        project: &str,
        f: impl FnOnce(&mut yunxin_engine::Session) -> Result<T, Say>,
    ) -> Result<T, Say> {
        self.0.ensure_not_busy(project).map_err(say)?;
        self.0
            .sessions
            .with(project, by(), |s| {
                f(s).map_err(|e| CmdError::new("invalid", e.0))
            })
            .map(|(t, _)| t)
            .map_err(say)
    }
}

fn may_read<'a>(app: &App, project: &str, files: impl IntoIterator<Item = &'a str>) -> Result<(), Say> {
    for f in files {
        crate::access::ai_may_read(app, project, f).map_err(Say)?;
    }
    Ok(())
}

fn op_paths(app: &App, project: &str, ops: &[Value]) -> Res<Vec<String>> {
    let dir = app.store.dir(project)?;
    let outside = yunxin_mcp::tools::check_ops_files(Some(&dir), ops).map_err(|e| CmdError::invalid(e.0))?;
    may_read(app, project, outside.iter().map(String::as_str)).map_err(|e| CmdError::new("denied", e.0))?;
    Ok(outside)
}

fn listed(p: crate::projects::ProjectInfo, current: Option<&str>) -> Project {
    Project {
        opened_at: if current == Some(p.id.as_str()) {
            i64::MAX
        } else {
            p.modified_at as i64
        },
        id: p.id,
        name: p.name,
        path: p.dir,
        duration: None,
    }
}

pub(crate) fn unsaved(sessions: &crate::editor::Sessions, id: &str) -> Option<Project> {
    let store = sessions.store();
    let dir = store.dir(id).ok().filter(|d| d.is_dir())?;
    store
        .starting(&dir)
        .map(|p| listed(p, sessions.current().as_deref()))
}

pub(crate) fn mep_activity(app: &App, event: &Activity) {
    record_activity(app, "mep", event);
}

fn record_activity(app: &App, source: &str, event: &Activity) {
    let project = event.project.as_ref().filter(|id| {
        app.store.dir(id).is_ok_and(|dir| {
            dir.join(crate::projects::PROJECT_FILE).is_file() || (dir.is_dir() && app.store.starting(&dir).is_some())
        })
    });
    let state = match event.success {
        None => "running",
        Some(true) => "done",
        Some(false) => "failed",
    };
    let mut item = json!({
        "id": format!("{source}-{}", event.id),
        "project": project,
        "action": event.action,
        "state": state,
    });
    if source == "mep" {
        item["source"] = json!(source);
    }
    if let Some(count) = event.count {
        let overview = source == "mcp" && event.action == "frames" && count == 0;
        item["count"] = json!(if overview { 12 } else { count });
    }
    if project.is_some() && event.success == Some(true) {
        if let Some(revision) = event.revision {
            item["revision"] = json!(revision);
            if let Some(clip) = &event.clip {
                item["clip"] = json!(clip);
            }
        }
        if !event.ops.is_empty() {
            item["ops"] = json!(event.ops);
        }
        if let Some(name) = &event.feature {
            if let Some(action) = yunxin_engine::glue::actions_for(true).into_iter().find(|a| a.matches(name)) {
                item["feature"] = json!(action.id);
            }
        }
    }
    {
        let mut entries = app.mcp_activity.lock().unwrap_or_else(|e| e.into_inner());
        item["at"] = json!(crate::dirs::now_ms());
        entries.retain(|v| v["id"] != item["id"]);
        if entries.len() >= 100 {
            entries.remove(0);
        }
        entries.push(item.clone());
    }
    (app.emit)("mcp:activity", item);
}

fn by() -> By {
    if crate::chat::is_chat_call() { By::Ai } else { By::Mcp }
}

impl yunxin_mcp::Editor for Host {
    fn activity(&self, event: &Activity) {
        record_activity(&self.0, "mcp", event);
    }

    fn projects(&self) -> Result<Vec<Project>, Say> {
        let current = self.0.sessions.current();
        Ok(self
            .0
            .store
            .list()
            .into_iter()
            .map(|p| listed(p, current.as_deref()))
            .collect())
    }

    fn create(&self, name: &str) -> Result<Project, Say> {
        let p = self
            .0
            .store
            .create(Some(name), crate::new_project)
            .map_err(say)?;
        Ok(Project {
            id: p.id,
            name: p.name,
            path: p.dir,
            opened_at: p.modified_at as i64,
            duration: None,
        })
    }

    fn open(&self, project: &str) -> Result<(), Say> {
        crate::mep::transition(&self.0, || self.0.sessions.open_now(project)).map_err(say)?;
        (self.0.emit)("project:focus", json!({ "id": project }));
        Ok(())
    }

    fn import(&self, project: &str, files: &[String]) -> Result<Vec<String>, Say> {
        self.0.ensure_not_busy(project).map_err(say)?;
        for file in files {
            yunxin_mcp::tools::media(&json!(file))?;
        }
        may_read(&self.0, project, files.iter().map(String::as_str))?;
        let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let (rel, changed) = self
            .0
            .sessions
            .with(project, by(), |s| Ok(s.import(&paths, true)?))
            .map_err(say)?;
        self.0
            .external_revs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(project.to_owned(), changed.revision);
        let dir = self.0.store.dir(project).map_err(say)?;
        let abs: Vec<String> = rel
            .iter()
            .map(|r| dir.join(r).display().to_string())
            .collect();
        let (_, skipped) = self.0.media.import(project, &abs).map_err(say)?;
        if !skipped.is_empty() {
            (self.0.emit)("media:skipped", json!({ "id": project, "items": skipped }));
        }
        Ok(rel)
    }

    fn brief(&self, project: &str) -> Result<Reply, Say> {
        self.0.ensure_not_busy(project).map_err(say)?;
        let (mut reply, changed) = self
            .0
            .sessions
            .with(project, by(), |s| Ok(yunxin_engine::glue::brief(s)))
            .map_err(say)?;
        match &mut reply.data {
            Value::Object(map) => {
                map.insert("revision".into(), json!(changed.revision));
            }
            Value::Null => {
                reply.data = json!({ "revision": changed.revision });
            }
            _ => {}
        }
        let brand = crate::brand::lines(&self.0.settings);
        if !brand.is_empty() {
            reply.lines.push("品牌库（用户设置的，只读，写文案时照用）：".into());
            reply.lines.extend(brand.into_iter().map(|l| format!("  {l}")));
        }
        Ok(reply)
    }

    fn apply(
        &self,
        project: &str,
        ops: &[yunxin_core::Op],
        notes: &[String],
    ) -> Result<Reply, Say> {
        let expected = yunxin_mcp::bridge::current_expected_revision();
        self.apply_checked(project, ops, notes, expected, &mut Activity::default()).map_err(say)
    }

    fn apply_external(&self, project: &str, ops: &[yunxin_core::Op], notes: &[String], event: &mut Activity) -> Result<Reply, Say> {
        let expected = event
            .expected_revision
            .or_else(yunxin_mcp::bridge::current_expected_revision);
        self.apply_checked(project, ops, notes, expected, event).map_err(say)
    }

    fn undo(&self, project: &str, one_click: bool) -> Result<Reply, Say> {
        self.0.ensure_not_busy(project).map_err(say)?;
        let expected = yunxin_mcp::bridge::current_expected_revision();
        let target_rev = match expected {
            Some(rev) => Some(rev),
            None => {
                let snap = self.0.sessions.snapshot(project).map_err(say)?;
                let ext_rev = self
                    .0
                    .external_revs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(project)
                    .copied();
                let last_by = self
                    .0
                    .last_change_by
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(project)
                    .cloned();
                let modified_by_user = ext_rev.is_some_and(|r| r != snap.revision)
                    || last_by.is_some_and(|(r, b)| r == snap.revision && b == "ui");
                if modified_by_user {
                    return Err(Say(
                        "草稿在你上次操作后已被用户手动修改，为避免误撤用户的修改，请先看简报并在撤销时带上最新 revision".into(),
                    ));
                }
                Some(snap.revision)
            }
        };
        let (reply, changed) = self
            .0
            .sessions
            .with_revision(project, by(), target_rev, |s| {
                yunxin_engine::glue::undo(s, one_click).map_err(|e| CmdError::new("invalid", e.0))
            })
            .map_err(say)?;
        self.0
            .external_revs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(project.to_owned(), changed.revision);
        Ok(reply)
    }

    fn export(&self, project: &str, spec: &ExportSpec, note: &Note) -> Result<Reply, Say> {
        self.0.ensure_not_busy(project).map_err(say)?;
        let p = self.0.sessions.snapshot(project).map_err(say)?.project;
        let dir = self.0.store.dir(project).map_err(say)?.join("导出");
        let output = crate::export::out_path(None, &["mp4"], &dir, if p.name.is_empty() { "成片" } else { &p.name }).map_err(say)?;
        let us = |s: f64| (s * 1_000_000.0).round() as i64;
        let range = match (spec.from, spec.to) {
            (None, None) => None,
            (f, t) => Some((
                us(f.unwrap_or(0.0)),
                t.map(us).unwrap_or_else(|| yunxin_core::duration(&p)),
            )),
        };
        let long = p.stage.width.max(p.stage.height);
        let scale = if spec.uhd && long > 0 {
            3840.0 / long as f64
        } else {
            1.0
        };
        let options = ExportOptions {
            output: Some(output.display().to_string()),
            width: Some((p.stage.width as f64 * scale) as u32 & !1),
            height: Some((p.stage.height as f64 * scale) as u32 & !1),
            fps: spec.fps,
            range,
            ..Default::default()
        };
        let job = self.0.export(project, options).map_err(say)?;
        crate::chat::track_export(&self.0, &job.job);
        loop {
            let j = self
                .0
                .exports
                .jobs()
                .into_iter()
                .find(|j| j.job == job.job)
                .ok_or_else(|| Say("导出任务不见了".into()))?;
            match j.state {
                "running" => note.set(format!("导出 {:.0}%", j.progress * 100.0)),
                "done" => {
                    return Ok(Reply {
                        lines: vec![format!("导出好了：{}", j.output)],
                        data: json!({ "file": j.output }),
                    })
                }
                "cancelled" => return Err(Say("用户停止了导出".into())),
                _ => return Err(Say(j.error.unwrap_or_else(|| "导出没成".into()))),
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }

    fn frames(&self, project: &str, times: &[f64]) -> Result<Vec<Vec<u8>>, Say> {
        self.glue(project, |s| yunxin_engine::glue::frames(s, times))
    }

    fn actions(&self) -> Result<Vec<Action>, Say> {
        Ok(yunxin_engine::glue::actions_for(true))
    }

    fn run(
        &self,
        project: &str,
        name: &str,
        input: &Value,
        confirmed: bool,
        note: &Note,
    ) -> Result<Reply, Say> {
        let action = self.actions()?.into_iter().find(|a| a.matches(name)).ok_or_else(|| Say("没有这个功能".into()))?;
        let name = action.id.as_str();
        let files = yunxin_mcp::tools::action_files(&action, input);
        let dir = self.0.store.dir(project).map_err(say)?;
        for (file, how) in files {
            yunxin_mcp::tools::check_file_in(Some(&dir), &file, how)?;
            if how == yunxin_mcp::tools::FileUse::Read {
                crate::access::ai_may_read(&self.0, project, &file).map_err(Say)?;
            }
        }
        if !confirmed && matches!(action.effects.as_str(), "spend" | "send") {
            return Err(Say(format!(
                "「{name}」要花钱或往外发东西：先问用户，用户同意了带上 _confirmed: true 再调"
            )));
        }
        self.0.ensure_not_busy(project).map_err(say)?;
        let before_snap = self.0.sessions.snapshot(project).map_err(say)?;
        let input = &yunxin_engine::glue::confirmed_input(&before_snap.project, name, input, confirmed)?;
        let say_to_ai = yunxin_engine::glue::noted(note);
        let r = self
            .0
            .run_job(project, name, input, by(), move |p| {
                say_to_ai.report(&p.task, p.done, p.total, &p.message)
            })
            .map_err(say)?;
        if let Ok(after_snap) = self.0.sessions.snapshot(project) {
            if after_snap.revision != before_snap.revision {
                let by_ui = self
                    .0
                    .last_change_by
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(project)
                    .is_some_and(|(r, b)| *r == after_snap.revision && b == "ui");
                if !by_ui {
                    self.0
                        .external_revs
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(project.to_owned(), after_snap.revision);
                }
            }
        }
        Ok(Reply { lines: r.lines, data: r.data })
    }

    fn secrets(&self) -> Vec<String> {
        self.0.secret_values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_pins_our_dirs() {
        let t = launcher_text(
            Path::new("/A/帧穗 SpicaCut.app/Contents/MacOS/yunxin-mcp"),
            Path::new("/D/it's"),
            Some(Path::new("/A/帧穗 SpicaCut.app")),
        );
        assert!(t.contains("YUNXIN_DATA_DIR='/D/it'\\''s' YUNXIN_APP='/A/帧穗 SpicaCut.app' exec '/A/帧穗 SpicaCut.app/Contents/MacOS/yunxin-mcp' \"$@\""));
        assert!(!t.contains("YUNXIN_EDITION"));
        assert_eq!(server_name(), "yunxin-jianji-rs");
    }

    #[test]
    fn connections_are_configured_by_the_user() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        for on in [true, false] {
            assert_eq!(clients_connect(&app, "stdio", on).unwrap_err().code, "denied");
        }
        assert!(!app.dirs.data.join("bin").exists());
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;

    #[test]
    fn ai_needs_the_user_to_allow_outside_files() {
        let t = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = app.store.create(Some("草稿"), crate::new_project).unwrap().id;
        let main = app.sessions.project(&id).unwrap().tracks.iter().find(|t| t.main).unwrap().id.0.clone();
        let shoot = t.path().join("拍的");
        let papers = t.path().join("公司");
        std::fs::create_dir_all(&shoot).unwrap();
        std::fs::create_dir_all(&papers).unwrap();
        let pic = shoot.join("门头.png");
        std::fs::write(&pic, b"png").unwrap();
        let srt = papers.join("字幕.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\n你好\n").unwrap();
        let tools = yunxin_mcp::tools::Tools::new(Arc::new(Host(app.clone())), yunxin_mcp::Edition { customer: false });
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let call = |name: &str, args: Value| {
            let r = rt.block_on(tools.call(name, args, |_| {})).unwrap();
            let text = r.content.iter().filter_map(|c| c.as_text().map(|x| x.text.clone())).collect::<Vec<_>>().join("\n");
            (r.is_error != Some(true), text)
        };
        let put = |clip: &str| json!({ "project": id, "ops": [{ "op": "add_clip", "track": main, "clip": { "id": clip, "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": pic } } }] });

        for (name, args) in [
            ("jianji_timeline", put("c1")),
            ("jianji_open", json!({ "project": id, "files": [pic] })),
            ("jianji_run", json!({ "project": id, "name": "yunxin.caption-import", "input": { "path": srt } })),
        ] {
            let (ok, text) = call(name, args);
            assert!(!ok && text.contains("AI 能用的文件夹") && text.contains("导入素材栏"), "{name} 该拦没拦：{text}");
        }
        assert!(app.sessions.project(&id).unwrap().tracks.iter().all(|t| t.clips.is_empty()), "拦住的没改草稿");

        crate::access::add_ai_folder(&app, &shoot).unwrap();
        let (ok, text) = call("jianji_timeline", put("c1"));
        assert!(ok, "授权了的文件夹能用：{text}");
        crate::access::remove_ai_folder(&app, &shoot.canonicalize().unwrap().display().to_string()).unwrap();
        assert!(crate::access::ai_folders(&app).is_empty());
        let (ok, text) = call("jianji_timeline", json!({ "project": id, "ops": [{ "op": "add_clip", "track": main, "clip": { "id": "c2", "start": 2_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": pic } } }] }));
        assert!(ok, "草稿里已经在用的照常能用：{text}");
        let (ok, text) = call("jianji_run", json!({ "project": id, "name": "yunxin.caption-import", "input": { "path": srt } }));
        assert!(!ok && text.contains("AI 能用的文件夹"), "没授权的照拦：{text}");
    }
}

#[cfg(test)]
mod bridge_tests {
    use super::*;
    use yunxin_mcp::Editor as _;

    #[test]
    fn external_edit_tracks_real_undo_steps_when_full() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_, _| {})).unwrap());
        let host = Host(app.clone());
        let id = host.create("原始").unwrap().id;
        let name = |value: &str| -> Vec<yunxin_core::Op> {
            serde_json::from_value(json!([{ "op": "set_project", "path": "/name", "value": value }])).unwrap()
        };
        app.sessions.with(&id, By::Ui, |s| {
            for i in 0..299 {
                s.editor.apply(&name(&format!("草稿{i}")), "改名")?;
            }
            Ok(())
        }).unwrap();
        let manual = app.sessions.apply(&id, &name("手动"), By::Ui).unwrap();
        assert_eq!(app.sessions.with(&id, By::Ui, |s| Ok(s.editor.depth())).unwrap().0, 300);
        let mut event = Activity { id: 1, action: "apply".into(), ..Default::default() };
        host.apply_external(&id, &name("手动"), &[], &mut event).unwrap();
        assert_eq!(event.revision, None);
        assert_eq!(app.sessions.project(&id).unwrap().name, "手动");
        let previous = app.sessions.snapshot(&id).unwrap().revision;
        assert_eq!(previous, manual.revision);
        host.apply_checked(&id, &name("外部修改"), &[], Some(previous), &mut event).unwrap();
        assert_eq!(event.revision, Some(previous + 1));
        assert_eq!(app.sessions.with(&id, By::Ui, |s| Ok(s.editor.depth())).unwrap().0, 300);
        app.sessions.undo_checked(&id, By::Undo, event.revision).unwrap();
        assert_eq!(app.sessions.project(&id).unwrap().name, "手动");
        let revision = app.sessions.snapshot(&id).unwrap().revision;
        host.apply_checked(&id, &name("手动"), &[], Some(revision), &mut event).unwrap();
        assert_eq!(event.revision, None);
        let after = app.sessions.snapshot(&id).unwrap();
        assert_eq!(after.revision, revision);
        assert!(after.can_redo);
        host.apply_external(&id, &name("新修改"), &[], &mut event).unwrap();
        assert_eq!(event.revision, Some(revision + 1));
        assert!(!app.sessions.snapshot(&id).unwrap().can_redo);
    }

    #[test]
    fn mcp_round_trip_over_socket() {
        let t = tempfile::tempdir().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let s2 = seen.clone();
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let capture = events.clone();
        let emit: crate::Emit = Arc::new(move |n: &str, v: Value| {
            if n == "mcp:activity" {
                capture.lock().unwrap().push(v.clone());
            }
            s2.lock().unwrap().push(format!(
                "{n}:{}{}",
                v["by"],
                v.get("notes").map(|x| x.to_string()).unwrap_or_default()
            ))
        });
        let dirs = crate::dirs::Dirs::new(
            t.path().join("data"),
            t.path().join("cache"),
            &t.path().join("movies"),
        );
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, emit).unwrap());
        let bridge_dir = PathBuf::from(format!("/tmp/yxa17-{}", std::process::id()));
        let handle = yunxin_mcp::bridge::serve(Arc::new(Host(app.clone())), &bridge_dir).unwrap();
        let mcp = yunxin_mcp::bridge::BridgeEditor::new(
            yunxin_mcp::Edition { customer: false },
            bridge_dir.clone(),
            None,
        );

        let p = mcp.create("MCP 建的").unwrap();
        assert_eq!(mcp.projects().unwrap().len(), 1);
        mcp.open(&p.id).unwrap();
        let ops: Vec<yunxin_core::Op> =
            serde_json::from_value(json!([{ "op": "add_track", "kind": "audio" }])).unwrap();
        let r = mcp.apply(&p.id, &ops, &["加一条音频轨".into()]).unwrap();
        assert!(r.lines[0].contains("改好了"));
        assert_eq!(app.sessions.project(&p.id).unwrap().tracks.len(), 2);
        assert!(mcp
            .brief(&p.id)
            .unwrap()
            .lines
            .iter()
            .any(|l| l.contains("t1")));
        mcp.undo(&p.id, false).unwrap();
        assert_eq!(app.sessions.project(&p.id).unwrap().tracks.len(), 1);
        assert!(mcp.apply("p-没有", &ops, &[]).is_err());
        let captured = events.lock().unwrap().clone();
        assert_eq!(captured.len(), 14);
        let history = app.mcp_activity.lock().unwrap().clone();
        assert_eq!(history.len(), 7);
        for (pair, item) in captured.chunks_exact(2).zip(&history) {
            assert_eq!(pair[0]["id"], item["id"]);
            assert_eq!(pair[0]["state"], "running");
            assert_eq!(pair[1], *item);
            assert!(pair[0]["at"].as_u64() <= item["at"].as_u64());
        }
        assert_eq!(history[0]["project"], p.id);
        assert_eq!(history[3]["action"], "apply");
        assert_eq!(history[3]["state"], "done");
        assert_eq!(history[3]["revision"], 1);
        assert_eq!(history[3]["count"], 1);
        assert_eq!(history[3]["ops"], json!(["add_track"]));
        assert_eq!(history[6]["state"], "failed");
        assert!(history[6]["project"].is_null());
        let payload = json!(captured).to_string();
        for private in ["加一条音频轨", "p-没有", "MCP 建的", &p.path] {
            assert!(!payload.contains(private));
        }
        Host(app.clone()).brief(&p.id).unwrap();
        assert_eq!(app.mcp_activity.lock().unwrap().len(), history.len());
        assert!(mcp.frames(&p.id, &[]).is_err());
        assert_eq!(app.mcp_activity.lock().unwrap().last().unwrap()["count"], 12);
        let mut checked = Activity { id: 1, action: "apply".into(), ..Default::default() };
        let host = Host(app.clone());
        let revision = app.sessions.snapshot(&p.id).unwrap().revision;
        host.apply_checked(&p.id, &ops, &[], Some(revision), &mut checked).unwrap();
        assert_eq!(checked.project.as_ref(), Some(&p.id));
        assert_eq!(checked.revision, Some(revision + 1));
        assert_eq!(host.apply_checked(&p.id, &ops, &[], Some(revision), &mut checked).unwrap_err().code, "stale");
        assert!(checked.revision.is_none() && checked.ops.is_empty());
        assert_eq!(app.sessions.project(&p.id).unwrap().tracks.len(), 2);
        for id in 1..=101 {
            mep_activity(&app, &Activity { id, action: "brief".into(), project: Some(p.id.clone()), ..Default::default() });
        }
        let cached = app.mcp_activity.lock().unwrap().clone();
        assert_eq!(cached.len(), 100);
        assert_eq!(cached[0]["id"], "mep-2");
        assert_eq!(cached[99]["source"], "mep");
        let log = seen.lock().unwrap().clone();
        assert!(
            log.contains(&"project:changed:\"mcp\"[\"加一条音频轨\"]".to_string()),
            "{log:?}"
        );
        assert!(log.iter().any(|l| l.starts_with("project:focus")));
        let list = clients_list(&app).unwrap();
        let ids: Vec<&str> = list["clients"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["id"].as_str())
            .collect();
        assert!(
            ids == ["stdio"],
            "{ids:?}"
        );
        assert_eq!(list["server"], "yunxin-jianji-rs");
        drop(handle);
        let _ = std::fs::remove_dir_all(&bridge_dir);
    }
}

#[cfg(test)]
mod mask_send_tests {
    use super::*;
    use yunxin_mcp::Editor as _;

    #[test]
    fn masked_project_export_needs_the_users_ok() {
        let t = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = app.store.create(Some("打码"), crate::new_project).unwrap().id;
        let mut doc = app.store.read(&id).unwrap();
        doc["tracks"][0]["clips"] = json!([{
            "id": "c1", "name": "街拍", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "video", "path": "/没有/街拍.mp4" },
            "face_mask": { "from": 0, "fps": 30.0, "cell": 0.05, "frames": [[]], "ok": true, "faces": true },
        }]);
        app.store.write(&id, &doc).unwrap();
        let host = Host(app.clone());
        let note = yunxin_mcp::Note::default();
        let e = host.run(&id, "yunxin.export-premiere", &json!({ "masks_ok": true }), false, &note).unwrap_err();
        assert!(e.0.contains("_confirmed") && e.0.contains("街拍") && !e.0.contains("masks_ok"), "{}", e.0);
        let out_dir = app.store.dir(&id).unwrap().join("导出");
        assert!(!out_dir.exists());
        let got = host.run(&id, "yunxin.export-premiere", &json!({}), true, &note).unwrap();
        let file = PathBuf::from(got.data["file"].as_str().unwrap());
        assert!(file.is_file() && file.starts_with(&out_dir));
    }

    #[test]
    fn host_blocks_write_paths_and_protects_manual_edits_from_external_undo() {
        let t = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = app.store.create(Some("初始"), crate::new_project).unwrap().id;
        let host = Host(app.clone());
        let note = yunxin_mcp::Note::default();
        for bad in [
            t.path().join("outside.xml"),
            t.path().join(".hidden/out.xml"),
            app.dirs.data.join("secrets.json"),
            app.dirs.data.join("mep/o-1/requests/a.json"),
        ] {
            let err = host.run(&id, "yunxin.export-premiere", &json!({ "path": bad }), true, &note).unwrap_err();
            assert!(err.0.contains("写到哪不能由外面的 AI 定"), "{}", err.0);
            assert!(!bad.exists());
        }

        let set_name = |v: &str| -> Vec<yunxin_core::Op> {
            serde_json::from_value(json!([{ "op": "set_project", "path": "/name", "value": v }])).unwrap()
        };
        let bridge_dir = PathBuf::from(format!("/tmp/yxb-rev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bridge_dir);
        let handle = yunxin_mcp::bridge::serve(Arc::new(Host(app.clone())), &bridge_dir).unwrap();
        let mcp = yunxin_mcp::bridge::BridgeEditor::new(
            yunxin_mcp::Edition { customer: false },
            bridge_dir.clone(),
            None,
        );
        mcp.open(&id).unwrap();
        mcp.apply(&id, &set_name("外部改1"), &[]).unwrap();
        let rev_after_ext = app.sessions.snapshot(&id).unwrap().revision;
        app.sessions.apply(&id, &set_name("用户手动改"), By::Ui).unwrap();
        let rev_after_ui = app.sessions.snapshot(&id).unwrap().revision;
        assert!(rev_after_ui > rev_after_ext);
        let blocked = mcp.undo(&id, false).unwrap_err();
        assert!(blocked.0.contains("revision") || blocked.0.contains("手动修改"), "{}", blocked.0);
        assert_eq!(app.sessions.project(&id).unwrap().name, "用户手动改");
        let stale_apply = yunxin_mcp::bridge::with_expected_revision(Some(rev_after_ext), || {
            mcp.apply(&id, &set_name("过期覆盖"), &[])
        });
        assert!(stale_apply.is_err());
        assert_eq!(app.sessions.project(&id).unwrap().name, "用户手动改");
        let stale_undo = yunxin_mcp::bridge::with_expected_revision(Some(rev_after_ext), || {
            mcp.undo(&id, false)
        });
        assert!(stale_undo.is_err());
        assert_eq!(app.sessions.project(&id).unwrap().name, "用户手动改");
        yunxin_mcp::bridge::with_expected_revision(Some(rev_after_ui), || {
            mcp.undo(&id, false)
        })
        .unwrap();
        assert_eq!(app.sessions.project(&id).unwrap().name, "外部改1");
        let rev_now = app.sessions.snapshot(&id).unwrap().revision;
        yunxin_mcp::bridge::with_expected_revision(Some(rev_now), || {
            mcp.apply(&id, &set_name("匹配修订号"), &[])
        })
        .unwrap();
        assert_eq!(app.sessions.project(&id).unwrap().name, "匹配修订号");
        drop(handle);
        let _ = std::fs::remove_dir_all(&bridge_dir);
    }
}
