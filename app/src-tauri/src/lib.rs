pub mod access;
mod assistant;
mod audition;
mod batch;
mod broll;
mod highlights;
mod platforms;
mod preflight;
mod writing;
mod brand;
pub mod bridge;
pub mod cache;
pub mod chat;
pub mod commands;
pub mod cover;
pub mod diag;
pub mod dirs;
pub mod docs_import;
pub mod editor;
pub mod error;
pub mod export;
pub mod favorites;
mod fine_preview;
pub mod folders;
pub mod fonts;
pub mod history;
pub mod interchange;
pub mod library;
pub mod media;
mod mep;
pub mod media_shelf;
pub mod lang;
pub mod menu;
pub mod menu_keys;
pub mod meters;
pub mod models;
pub mod old_drafts;
pub mod pack;
pub mod preview;
pub mod projects;
pub mod proxy;
pub mod record;
pub mod recycle;
pub mod relink;
pub mod storage;
pub mod settings;
pub mod steps;
pub mod update;
mod voice_change;

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};

pub type Emit = Arc<dyn Fn(&str, Value) + Send + Sync>;

pub fn new_project(_name: &str) -> Value {
    serde_json::to_value(yunxin_core::Project::new(
        1080,
        1920,
        yunxin_core::Fps::new(30, 1),
    ))
    .unwrap_or_default()
}

pub const PRODUCT_NAME: &str = "帧穗 SpicaCut";

pub const QUICK: std::time::Duration = std::time::Duration::from_secs(2);

pub struct Job {
    pub stop: yunxin_core::Reporter,
    pub name: String,
    pub since: std::time::Instant,
    pub by: editor::By,
}

impl Job {
    pub fn title(&self) -> String {
        if self.name == "highlight_listen" {
            return lang::tr("长片听写", "Transcribe for highlights").into();
        }
        static TITLES: std::sync::LazyLock<HashMap<String, String>> = std::sync::LazyLock::new(|| {
            yunxin_engine::tools::actions().as_array().into_iter().flatten()
                .filter_map(|a| Some((a["id"].as_str()?.to_owned(), a["title"].as_str()?.to_owned())))
                .collect()
        });
        TITLES.get(&self.name).unwrap_or(&self.name).clone()
    }
}

pub struct App {
    pub dirs: dirs::Dirs,
    pub exe_dir: PathBuf,
    pub emit: Emit,
    mcp_activity: Mutex<Vec<Value>>,
    external_revs: Mutex<HashMap<String, u64>>,
    last_change_by: Arc<Mutex<HashMap<String, (u64, String)>>>,
    mep: Mutex<Option<mep::Order>>,
    pub store: Arc<projects::Store>,
    pub sessions: Arc<editor::Sessions>,
    pub media: media::Media,
    pub proxies: Arc<proxy::Proxies>,
    pub recorder: record::Recorder,
    voice_preview: tokio::sync::Mutex<Option<voice_change::Preview>>,
    pub exports: export::Exports,
    pub models: models::Models,
    pub settings: Arc<settings::SettingsStore>,
    pub chats: chat::Chats,
    pub(crate) assistant: Arc<assistant::Tasks>,
    pub preview: std::sync::OnceLock<Arc<preview::Preview>>,
    pub library: library::Library,
    pub links: Mutex<Vec<String>>,
    pub cover_warnings: Mutex<HashMap<String, Vec<String>>>,
    pub approved_saves: Mutex<HashSet<PathBuf>>,
    pub running: Mutex<HashMap<String, Job>>,
    pub freed: std::sync::Condvar,
    pub refresh_engine: Arc<dyn Fn() + Send + Sync>,
}

impl App {
    pub fn new(
        dirs: dirs::Dirs,
        exe_dir: PathBuf,
        _: bool,
        _: Option<String>,
        emit: Emit,
    ) -> error::Res<App> {
        dirs.create()?;
        mep::recover(&dirs.data);
        let store = Arc::new(projects::Store::new(
            dirs.projects.clone(),
            dirs.trash.clone(),
        ));
        let settings = Arc::new(settings::SettingsStore::new(&dirs.data));
        let models = models::Models::new(dirs.data.join("models"), emit.clone())?;
        let bundled_lib = exe_dir
            .parent()
            .map(|c| c.join("Resources/library"))
            .filter(|d| d.join("index.json").is_file());
        let library_root = bundled_lib.unwrap_or_else(library::Library::dev_root);
        let config = models::engine_config(
            models.store(),
            &dirs.data,
            &exe_dir,
            &library_root,
            &settings.load(),
        );
        let assistant = Arc::new(assistant::Tasks::default());
        let last_change_by: Arc<Mutex<HashMap<String, (u64, String)>>> = Arc::default();
        let tracked_emit: Emit = {
            let emit = emit.clone();
            let last_change_by = last_change_by.clone();
            let assistant = assistant.clone();
            Arc::new(move |name: &str, payload: Value| {
                if name == "project:changed" {
                    assistant.changed(&payload);
                    if let (Some(id), Some(rev), Some(by)) = (
                        payload.get("id").and_then(Value::as_str),
                        payload.get("revision").and_then(Value::as_u64),
                        payload.get("by").and_then(Value::as_str),
                    ) {
                        last_change_by
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(id.to_owned(), (rev, by.to_owned()));
                    }
                }
                emit(name, payload);
            })
        };
        let sessions = Arc::new(editor::Sessions::new(store.clone(), tracked_emit, config));
        sessions.add_watcher(history::watcher(store.clone()));
        let s2 = settings.clone();
        sessions.set_brain(Box::new(move || {
            let p = chat::provider_of(&s2).ok()?;
            Some(Box::new(yunxin_engine::AiBrain(yunxin_ai::ChatClient::new(
                p,
                Default::default(),
            )))
                as Box<dyn yunxin_engine::Brain + Send + Sync>)
        }));
        let (st, d2, e2, l2, ss, set) = (
            models.store().clone(),
            dirs.data.clone(),
            exe_dir.clone(),
            library_root.clone(),
            sessions.clone(),
            settings.clone(),
        );
        let make_cfg = {
            let (st, d2, e2, l2, set) = (st.clone(), d2.clone(), e2.clone(), l2.clone(), set.clone());
            Arc::new(move || models::engine_config(&st, &d2, &e2, &l2, &set.load()))
        };
        let make_cfg2 = make_cfg.clone();
        yunxin_engine::out::use_face_config(make_cfg.clone());
        let refresh_engine: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            ss.refresh_config(make_cfg2())
        });
        let r2 = refresh_engine.clone();
        models.on_installed(Box::new(move || r2()));
        let s3 = settings.clone();
        sessions.set_speaker(Box::new(move || {
            let mut sp = yunxin_engine::AiSpeaker::new();
            if let Some(program) = s3.load().local_voice.and_then(|v| v.program()) {
                sp = sp.with_clone(program);
            }
            Box::new(sp) as Box<dyn yunxin_engine::Speaker>
        }));
        let proxies = proxy::Proxies::new(emit.clone());
        proxies.configure(&settings.load().preview);
        Ok(App {
            media: media::Media::new(store.clone(), dirs.cache.clone(), Some(exe_dir.clone())),
            exports: export::Exports::new(
                Arc::new(export::ProjectExporter {
                    font_dirs: vec![models::font_dir(models.store())],
                    config: Some(make_cfg),
                }),
                emit.clone(),
            ).with_history(dirs.data.join("export-jobs")),
            proxies,
            recorder: record::Recorder::new(record::default_mic()),
            voice_preview: Default::default(),
            models,
            chats: chat::Chats::new(sessions.clone(), settings.clone(), emit.clone()),
            assistant,
            preview: std::sync::OnceLock::new(),
            library: library::Library::new(library_root),
            links: Mutex::default(),
            mcp_activity: Mutex::default(),
            external_revs: Mutex::default(),
            last_change_by,
            mep: Mutex::default(),
            cover_warnings: Mutex::default(),
            approved_saves: Mutex::default(),
            running: Mutex::default(),
            freed: std::sync::Condvar::new(),
            refresh_engine,
            store,
            sessions,
            settings,
            dirs,
            exe_dir,
            emit,
        })
    }

    pub fn info(&self) -> Value {
        let state = |ready: bool| if ready { "ready" } else { "stub" };
        json!({
            "name": lang::product_name(),
            "version": env!("CARGO_PKG_VERSION"),
            "edition": "self",
            "dataDir": self.dirs.data,
            "projectsDir": self.store.root(),
            "exportsDir": self.export_dir(),
            "modules": {
                "core": "ready", "media": state(self.media.tools().is_ok()), "export": state(self.exports.ready()),
                "models": "ready", "ai": "ready", "preview": state(self.preview.get().is_some()),
                "mcp": state(self.exe_dir.join("yunxin-mcp").is_file()),
            },
        })
    }

    pub fn export_dir(&self) -> PathBuf {
        self.settings
            .load()
            .export
            .dir
            .map(PathBuf::from)
            .unwrap_or_else(|| self.dirs.exports.clone())
    }

    pub fn approve_save_path(&self, path: &std::path::Path) {
        self.approved_saves
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf());
    }

    pub fn take_approved_save(&self, path: &std::path::Path) -> bool {
        self.approved_saves
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(path)
    }

    pub fn resolve_save_target(&self, out: PathBuf) -> error::Res<(PathBuf, bool)> {
        if out.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(error::CmdError::invalid("目标路径是链接文件，拒绝写入"));
        }
        if self.take_approved_save(&out) {
            Ok((out, true))
        } else {
            Ok((export::unique(out), false))
        }
    }

    fn busy_error(j: &Job) -> error::CmdError {
        let who = if j.by == editor::By::Mcp { "（外面的 AI 叫的）" } else { "" };
        error::CmdError::busy(format!(
            "这个草稿正在「{}」{who}，等它做完或先停下",
            j.title()
        ))
    }

    pub fn ensure_not_busy(&self, id: &str) -> error::Res<()> {
        let run = self.settled(Some(id));
        if let Some(j) = run.get(id) {
            return Err(Self::busy_error(j));
        }
        Ok(())
    }

    pub fn settled(&self, id: Option<&str>) -> std::sync::MutexGuard<'_, HashMap<String, Job>> {
        let mut run = self.running.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let wait = run
                .iter()
                .filter(|(k, _)| id.is_none_or(|i| i == k.as_str()))
                .map(|(_, j)| QUICK.saturating_sub(j.since.elapsed()))
                .max()
                .unwrap_or_default();
            if wait.is_zero() {
                return run;
            }
            run = self.freed.wait_timeout(run, wait).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    pub fn run_feature(&self, id: &str, name: &str, input: &Value) -> error::Res<Value> {
        let got = self.run_job(id, name, input, editor::By::Ui, |_| {})?;
        Ok(serde_json::to_value(got)?)
    }

    pub fn run_job(
        &self,
        id: &str,
        name: &str,
        input: &Value,
        by: editor::By,
        also: impl Fn(&yunxin_core::Progress) + Send + Sync + 'static,
    ) -> error::Res<yunxin_engine::Reply> {
        self.run_job_with(id, name, input, by, also, |s, r| Ok(s.run(name, input, r)?))
    }

    fn run_job_with(
        &self,
        id: &str,
        name: &str,
        input: &Value,
        by: editor::By,
        also: impl Fn(&yunxin_core::Progress) + Send + Sync + 'static,
        dispatch: impl FnOnce(&mut yunxin_engine::Session, &yunxin_core::Reporter) -> error::Res<yunxin_engine::Reply>,
    ) -> error::Res<yunxin_engine::Reply> {
        if matches!(name, "yunxin.pic-cutout" | "pic-cutout")
            && input.get("off").and_then(Value::as_bool) != Some(true)
            && matches!(input.get("mode").and_then(Value::as_i64), Some(2 | 4))
        {
            return Err(error::CmdError::invalid(
                "该抠像模式不可用，请使用快速人像、人像细节或色度抠像",
            ));
        }
        let (emit, pid, fname) = (self.emit.clone(), id.to_string(), name.to_string());
        let r = yunxin_core::Reporter::new(move |p: &yunxin_core::Progress| {
            emit(
                "feature:progress",
                json!({ "id": pid, "name": fname, "task": p.task, "done": p.done, "total": p.total, "message": p.message, "by": by }),
            );
            also(p);
        });
        {
            let t0 = std::time::Instant::now();
            let mut run = self.settled(Some(id));
            if let Some(j) = run.get(id) {
                if cfg!(debug_assertions) {
                    diag::line("忙", &format!("{name} 被挡：{} 已经跑了 {}ms", j.name, j.since.elapsed().as_millis()));
                }
                return Err(Self::busy_error(j));
            }
            if cfg!(debug_assertions) && t0.elapsed().as_millis() > 0 {
                diag::line("忙", &format!("{name} 排队等了 {}ms", t0.elapsed().as_millis()));
            }
            run.insert(id.into(), Job { stop: r.clone(), name: name.into(), since: std::time::Instant::now(), by });
        }
        struct Done<'a>(&'a App, &'a str);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.running.lock().unwrap_or_else(|e| e.into_inner()).remove(self.1);
                self.0.freed.notify_all();
            }
        }
        let _done = Done(self, id);
        crate::chat::track_job(&r)?;
        history::before_feature(self, id, name);
        if by == editor::By::Ui && name == "highlight_listen" {
            let revision = input.get("revision").and_then(Value::as_u64)
                .filter(|_| input.as_object().is_some_and(|o| o.len() == 1))
                .ok_or_else(|| error::CmdError::invalid("请重新读取拆条草稿"))?;
            return self.sessions.with_revision(id, by, Some(revision), |s| {
                r.check()?;
                highlights::listen(s, !self.models.missing("asr").is_empty(), &r)
            }).map(|(reply, _)| reply);
        }
        let got = self.sessions.with_brain(id, by, |s| {
            r.check()?;
            dispatch(s, &r)
        })?;
        Ok(got.0)
    }

    pub fn running_job(&self, id: &str) -> Option<Value> {
        let run = self.running.lock().unwrap_or_else(|e| e.into_inner());
        run.get(id).map(|j| {
            json!({ "name": j.name, "title": j.title(), "by": j.by, "secs": j.since.elapsed().as_secs_f64() })
        })
    }

    pub fn guide(&self, e: error::CmdError) -> error::CmdError {
        if e.code == "inactive" {
            (self.emit)(
                "settings:open",
                json!({ "page": "ai", "reason": e.message }),
            );
        }
        e
    }

    pub fn cancel_feature(&self, id: &str) {
        if let Some(r) = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            r.stop.cancel();
        }
    }

    pub fn diagnose(&self) -> error::Res<PathBuf> {
        let os = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|_| cfg!(target_os = "macos"))
            .map(|o| format!("macOS {}", String::from_utf8_lossy(&o.stdout).trim()))
            .unwrap_or_else(|| std::env::consts::OS.into());
        let models: Vec<Value> = self
            .models
            .list()
            .iter()
            .map(|m| json!({ "id": m.id, "status": m.status, "version": m.version }))
            .collect();
        let info = json!({
            "app": self.info(), "os": os, "arch": std::env::consts::ARCH,
            "time": chrono::Local::now().to_rfc3339(), "models": models,
            "exports": self.exports.jobs().into_iter().filter(|job| !job.restored).collect::<Vec<_>>(),
            "preview": self.preview.get().is_some(),
        });
        diag::pack(
            &self.dirs.data.join("logs"),
            &self.export_dir(),
            &info,
            &self.settings.view(),
            &self.secret_values(),
        )
    }

    fn secret_values(&self) -> Vec<String> {
        let s = self.settings.secrets();
        s.keys.values().filter_map(|v| v.as_str().map(str::to_string)).chain(s.legacy_secret).collect()
    }

    pub fn link(&self, url: String) {
        if url.trim_start().to_ascii_lowercase().contains("://activate") {
            return;
        }
        self.links
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(url.clone());
        (self.emit)("deep-link", json!({ "url": url }));
    }
}

fn focus_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn data_dir_override() -> Option<PathBuf> {
    std::env::var_os("YUNXIN_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn context() -> tauri::Context<tauri::Wry> {
    #[allow(unused_mut)]
    let mut ctx = tauri::generate_context!();
    #[cfg(debug_assertions)]
    {
        use sha2::{Digest, Sha256};
        let tag: String = data_dir_override()
            .map(|d| {
                Sha256::digest(d.as_os_str().as_encoded_bytes())
                    .iter()
                    .take(4)
                    .map(|b| format!("{b:02x}"))
                    .collect()
            })
            .unwrap_or_default();
        ctx.config_mut().identifier = format!("{}.dev{tag}", ctx.config().identifier);
        if let Some(url) = std::env::var("YUNXIN_DEV_PORT")
            .ok()
            .and_then(|p| p.trim().parse::<u16>().ok())
            .and_then(|p| format!("http://localhost:{p}").parse().ok())
        {
            ctx.config_mut().build.dev_url = Some(url);
        }
        for w in &mut ctx.config_mut().app.windows {
            w.background_throttling =
                Some(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
        }
    }
    ctx
}

pub fn run() {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(PathBuf::from))
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        if let Ok(joined) =
            std::env::join_paths(std::iter::once(dir).chain(std::env::split_paths(&path)))
        {
            std::env::set_var("PATH", joined);
        }
    }
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(true);
    builder
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            focus_main(app)
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .menu(menu::build)
        .on_menu_event(|app, e| {
            #[cfg(target_os = "macos")]
            if menu::system_edit(app, &e.id().0) { return; }
            if e.id().0 == "diagnose" {
                if let Some(a) = app.try_state::<Arc<App>>() {
                    let (a, h) = (a.inner().clone(), app.clone());
                    std::thread::spawn(move || match a.diagnose() {
                        Ok(p) => {
                            let _ = commands::reveal(&p.display().to_string());
                        }
                        Err(e) => {
                            use tauri_plugin_dialog::DialogExt;
                            h.dialog()
                                .message(format!("{}{}", lang::tr("诊断包没打成：", "Couldn't export diagnostics: "), e.message))
                                .show(|_| {});
                        }
                    });
                }
                return;
            }
            let _ = app.emit("menu", json!({ "action": e.id().0 }));
        })
        .setup(|app| {
            let h = app.handle().clone();
            let emit: Emit = Arc::new(move |name: &str, payload: Value| {
                let _ = h.emit(name, payload);
            });
            let dirs = match data_dir_override() {
                Some(d) => dirs::Dirs::new(d.clone(), d.join("cache"), &d.join("movies")),
                None => {
                    dirs::Dirs::standard(app.path().app_data_dir()?, app.path().app_cache_dir()?)
                }
            };
            let exe_dir = std::env::current_exe()?
                .parent()
                .map(PathBuf::from)
                .unwrap_or_default();
            diag::init(&dirs.data);
            let shared = Arc::new(App::new(dirs, exe_dir, false, None, emit)?);
            let _ = app.asset_protocol_scope().forbid_file(shared.settings.secrets_file());
            let _ = app.asset_protocol_scope().forbid_file(shared.dirs.data.join("mcp-bridge.json"));
            let _ = app.asset_protocol_scope().forbid_file(shared.dirs.data.join("ai-folders.json"));
            let _ = app.asset_protocol_scope().forbid_directory(shared.dirs.data.join("mep"), true);
            lang::from_settings(app.handle(), &shared.settings.load().ui);
            storage::apply_saved(&shared);
            access::init(app.asset_protocol_scope(), &shared);
            recycle::start_auto_purge(shared.clone());

            use tauri_plugin_deep_link::DeepLinkExt;
            for u in app
                .deep_link()
                .get_current()
                .ok()
                .flatten()
                .unwrap_or_default()
            {
                shared.link(u.to_string());
            }
            let s2 = shared.clone();
            app.deep_link()
                .on_open_url(move |e| e.urls().into_iter().for_each(|u| s2.link(u.to_string())));

            match shared.media.tools().cloned().and_then(|t| {
                let fonts = [models::font_dir(shared.models.store())];
                preview::Preview::new(shared.emit.clone(), t, &fonts)
            }) {
                Ok(pv) => {
                    let pv = Arc::new(pv);
                    let ps = shared.settings.load().preview;
                    pv.set_keep_pitch(ps.keep_pitch);
                    pv.set_scrub_audio(ps.scrub_audio);
                    pv.set_playback_options(&ps);
                    let _ = shared.preview.set(pv.clone());
                    let p2 = pv.clone();
                    shared
                        .sessions
                        .add_watcher(Box::new(move |id, p| p2.changed(id, p)));
                    #[cfg(target_os = "macos")]
                    if let Some(win) = app.get_webview_window("main") {
                        let p3 = pv.clone();
                        win.with_webview(move |w| {
                            match unsafe {
                                yunxin_preview::NativeSurface::attach(
                                    w.inner(),
                                    false,
                                    Some(&p3.ctx),
                                )
                            } {
                                Ok(s) => p3.set_surface(s),
                                Err(e) => diag::line("出错", &format!("播放器图层没挂上：{e}")),
                            }
                        })?;
                    }
                }
                Err(e) => diag::line("出错", &format!("预览开不了：{}", e.message)),
            }

            let _ = bridge::write_launcher(&shared);
            match yunxin_mcp::bridge::serve(
                Arc::new(bridge::Host(shared.clone())),
                &shared.dirs.data,
            ) {
                Ok(handle) => {
                    app.manage(Mutex::new(Some(handle)));
                }
                Err(e) => diag::line("出错", &format!("MCP 桥没开起来：{e}")),
            }
            {
                use tauri::Listener;
                let h = app.handle().clone();
                app.listen_any("export:finished", move |e| {
                    let ended = serde_json::from_str::<Value>(e.payload())
                        .ok()
                        .and_then(|v| v["state"].as_str().map(str::to_string));
                    if matches!(ended.as_deref(), Some("done" | "failed")) {
                        if let Some(w) = h.get_webview_window("main") {
                            if !w.is_focused().unwrap_or(true) {
                                let _ = w.request_user_attention(Some(
                                    tauri::UserAttentionType::Informational,
                                ));
                            }
                        }
                    }
                });
            }
            app.manage(shared);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::app_take_links,
            commands::app_reveal,
            commands::app_open_url,
            commands::app_diagnose,
            commands::dialog_pick_media,
            commands::dialog_pick_save,
            commands::dialog_pick_folder,
            commands::dialog_pick_file,
            commands::project_list,
            commands::project_cover,
            commands::project_create,
            commands::project_finish_start,
            commands::project_retry_save,
            commands::batch_create,
            commands::batch_folder,
            commands::batch_preview,
            commands::preflight_scan,
            commands::preflight_output,
            commands::preflight_verify,
            commands::preflight_cancel,
            commands::brand_voices,
            commands::project_snapshot,
            commands::highlight_create,
            commands::highlight_listen,
            commands::platform_version,
            commands::platform_cancel,
            commands::broll_probe,
            commands::project_open,
            commands::project_close,
            commands::mep_status,
            commands::mep_start,
            commands::mep_stop,
            commands::project_rename,
            commands::project_delete,
            commands::project_trash_list,
            commands::project_restore,
            commands::project_duplicate,
            commands::project_purge,
            commands::project_trash_empty,
            commands::media_missing,
            commands::media_relink,
            commands::storage_info,
            commands::storage_move,
            commands::history_list,
            commands::history_peek,
            commands::history_restore,
            commands::history_recover,
            commands::history_snapshot,
            commands::old_drafts_list,
            commands::old_draft_import,
            commands::media_proxy_cancel,
            commands::fonts_list,
            commands::app_check_update,
            commands::export_cover,
            commands::export_cover_warnings,
            commands::cover_doc,
            commands::cover_preview,
            commands::export_subtitles,
            commands::export_gif,
            commands::export_audio,
            commands::export_audio_stems,
            commands::app_play,
            commands::export_jianying,
            commands::export_premiere,
            commands::export_fcpxml,
            commands::export_otio,
            commands::media_import,
            commands::docs_import,
            commands::export_slides,
            commands::media_list,
            commands::media_remove,
            commands::media_marks,
            commands::media_thumbs,
            commands::media_shots,
            commands::media_waveform,
            commands::edit_apply,
            commands::edit_undo,
            commands::edit_redo,
            commands::edit_steps,
            commands::edit_steps_go,
            commands::edit_snap_points,
            commands::media_shelf,
            commands::media_trial,
            commands::media_audition,
            commands::media_audition_cancel,
            commands::library_list,
            commands::feature_list,
            commands::feature_run,
            commands::feature_cancel,
            commands::feature_running,
            commands::voice_list,
            commands::voice_change_voices,
            commands::voice_change_make,
            commands::voice_change_use,
            commands::voice_speak,
            commands::ai_test,
            commands::ai_publish_copy,
            commands::ai_find_typos,
            commands::preview_attach,
            commands::preview_seek,
            commands::preview_play,
            commands::preview_pause,
            commands::preview_toggle,
            commands::preview_scrub,
            commands::preview_scrub_end,
            commands::preview_rate,
            commands::preview_keep_pitch,
            commands::preview_scrub_audio,
            commands::preview_render,
            commands::preview_peek,
            commands::preview_peek_end,
            commands::preview_loop,
            commands::preview_compare,
            commands::preview_volume,
            commands::preview_uncrop,
            commands::preview_try,
            commands::preview_fullscreen,
            commands::layers_at,
            commands::record_start,
            commands::record_stop,
            commands::export_start,
            commands::export_retry,
            commands::export_cancel,
            commands::export_jobs,
            commands::models_list,
            commands::models_download,
            commands::models_cancel,
            commands::models_remove,
            commands::models_missing,
            commands::models_install_file,
            commands::models_locate,
            commands::dialog_pick_files,
            commands::ai_chat_send,
            commands::ai_chat_stop,
            commands::ai_chat_history,
            commands::ai_chat_running,
            commands::ai_chat_task,
            commands::ai_chat_control,
            commands::ai_chat_clear,
            commands::settings_get,
            commands::settings_set,
            commands::menu_set_keys,
            commands::shell_set_lang,
            commands::mcp_activity,
            commands::ai_clients_list,
            commands::ai_clients_connect,
            commands::ai_folders_list,
            commands::ai_folders_add,
            commands::ai_folders_remove,
            commands::fav_list,
            commands::fav_set,
            commands::folder_list,
            commands::folder_create,
            commands::folder_rename,
            commands::folder_delete,
            commands::folder_move,
            commands::pack_plan,
            commands::pack_start,
            commands::pack_cancel,
            commands::pack_open,
            commands::dialog_pick_zip,
            commands::dialog_pick_doc,
            commands::cache_usage,
            commands::cache_clear,
        ])
        .build(context())
        .expect("帧穗 SpicaCut 起不来")
        .run(|app, event| {
            let close = matches!(&event, tauri::RunEvent::WindowEvent { event: tauri::WindowEvent::CloseRequested { .. }, .. });
            if close || matches!(&event, tauri::RunEvent::ExitRequested { .. }) {
                if let Some(state) = app.try_state::<Arc<App>>() {
                    mep::shutdown(&state);
                    if let Err(e) = state.sessions.flush_all() {
                        match &event {
                            tauri::RunEvent::ExitRequested { api, .. } => api.prevent_exit(),
                            tauri::RunEvent::WindowEvent { event: tauri::WindowEvent::CloseRequested { api, .. }, .. } => api.prevent_close(),
                            _ => {}
                        }
                        use tauri_plugin_dialog::DialogExt;
                        app.dialog().message(e.message).show(|_| {});
                    }
                }
            }
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<Arc<App>>() {
                    mep::shutdown(&state);
                    if let Some(id) = state.sessions.current() {
                        let _ = state.sessions.finish_start(&id);
                    }
                }
                if let Some(h) = app.try_state::<Mutex<Option<yunxin_mcp::bridge::BridgeHandle>>>()
                {
                    h.lock().unwrap_or_else(|e| e.into_inner()).take();
                }
            }
        });
}
