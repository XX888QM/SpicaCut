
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
