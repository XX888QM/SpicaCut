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
#[cfg(test)]
mod busy_tests;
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
    #[cfg(test)]
    pub settle_waits: std::sync::atomic::AtomicUsize,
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
            #[cfg(test)]
            settle_waits: Default::default(),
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
            #[cfg(test)]
            self.settle_waits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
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
        let quiet = quiet_start().is_some();
        for w in &mut ctx.config_mut().app.windows {
            w.background_throttling =
                Some(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
            if quiet {
                (w.visible, w.focus) = (false, false);
            }
        }
    }
    ctx
}

#[cfg(debug_assertions)]
fn quiet_start() -> Option<String> {
    std::env::var("YUNXIN_QUIET_START")
        .ok()
        .filter(|v| v == "hidden" || v == "corner")
}

#[cfg(not(debug_assertions))]
fn quiet_start() -> Option<String> {
    None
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
    #[cfg(debug_assertions)]
    let builder = builder.on_page_load(|w, p| {
        if p.event() == tauri::webview::PageLoadEvent::Finished {
            if let Ok(js) = std::env::var("YUNXIN_DEBUG_JS") {
                let _ = w.eval(js);
            }
        }
    });
    let quiet = quiet_start();
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(quiet.is_none());
    let builder = match quiet {
        None => builder.plugin(tauri_plugin_window_state::Builder::default().build()),
        Some(_) => builder,
    };
    builder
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
            if quiet_start().as_deref() == Some("corner") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_size(tauri::LogicalSize::new(1100.0, 700.0));
                    if let (Ok(Some(m)), Ok(size)) = (w.primary_monitor(), w.outer_size()) {
                        let (p, s) = (m.position(), m.size());
                        let x = p.x + s.width as i32 - size.width as i32;
                        let y = p.y + s.height as i32 - size.height as i32;
                        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
                    }
                    let _ = w.show();
                }
            }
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

            #[cfg(debug_assertions)]
            if let (Some(win), Ok(page)) = (
                app.get_webview_window("main"),
                std::env::var("YUNXIN_START_PAGE"),
            ) {
                if page.starts_with("#/") {
                    let js = format!(
                        "location.hash = {}",
                        serde_json::to_string(&page).unwrap_or_default()
                    );
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                        let _ = win.eval(&js);
                    });
                }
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
            #[cfg(all(debug_assertions, feature = "shots", target_os = "macos"))]
            commands::debug_snapshot,
            #[cfg(debug_assertions)]
            commands::debug_preview_frame,
            #[cfg(debug_assertions)]
            commands::debug_menu_text,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn app(t: &std::path::Path) -> Arc<App> {
        let dirs = dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        Arc::new(App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap())
    }

    #[test]
    fn feature_runner_is_generic() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("功能"), new_project).unwrap().id;
        let got = a
            .run_feature(&id, "yunxin.auto-clean", &json!({ "what": "music" }))
            .unwrap();
        assert!(got["lines"][0].as_str().unwrap().contains("配乐"), "{got}");
        let err = a.run_feature(&id, "yunxin.没有", &json!({})).unwrap_err();
        assert!(err.message.contains("没有这个功能"), "{err:?}");
        assert!(a.running.lock().unwrap().is_empty());

        let r = yunxin_core::Reporter::silent();
        let since = std::time::Instant::now() - QUICK;
        a.running.lock().unwrap().insert(id.clone(), Job { stop: r.clone(), name: "yunxin.talk-listen".into(), since, by: editor::By::Ui });
        assert_eq!(
            a.run_feature(&id, "yunxin.auto-clean", &json!({}))
                .unwrap_err()
                .code,
            "busy"
        );
        a.cancel_feature(&id);
        assert!(r.is_cancelled());
        assert!(yunxin_engine::glue::actions_for(true)
            .iter()
            .any(|x| x.id == "yunxin.pic-mask"));
    }

    #[test]
    fn shop_name_reaches_engine() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("店名"), new_project).unwrap().id;
        a.settings
            .set(&json!({ "shop": { "name": " 星河租车 " } }))
            .unwrap();
        (a.refresh_engine)();
        let c = a
            .sessions
            .with(&id, editor::By::Ui, |e| Ok(e.config.clone()))
            .unwrap()
            .0;
        assert_eq!(c.hot_words, vec!["星河租车".to_string()]);
        assert_eq!(c.words_file, Some(a.dirs.data.join("words.json")));
        assert_eq!(c.font_dirs, vec![models::font_dir(a.models.store())]);
    }

    #[test]
    fn missing_model_opens_settings() {
        let t = tempfile::tempdir().unwrap();
        let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let s2 = seen.clone();
        let dirs = dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let a = App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |n: &str, v| {
            s2.lock().unwrap().push((n.into(), v))
        }))
        .unwrap();
        let e = a.guide(error::CmdError::new("inactive", "请配置模型"));
        assert_eq!(e.code, "inactive");
        a.guide(error::CmdError::new("io", "别的"));
        let got: Vec<_> = seen.lock().unwrap().iter().filter(|(n, _)| n == "settings:open").cloned().collect();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1, json!({ "page": "ai", "reason": "请配置模型" }));
    }

    #[test]
    fn mcp_actions_follow_the_real_table() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let tools = yunxin_mcp::tools::Tools::new(Arc::new(bridge::Host(a)), yunxin_mcp::Edition { customer: false });
        let desc = tools.list().into_iter().find(|x| x.name == "jianji_actions").unwrap().description.unwrap();
        for act in yunxin_engine::glue::actions_for(true) {
            assert!(desc.contains(&act.title) || act.id.starts_with("yunxin.auto-"), "{} 没写进说明：{desc}", act.title);
        }
        let titles: Vec<String> = yunxin_engine::glue::actions_for(true).into_iter().map(|a| a.title).collect();
        for word in ["分屏", "调色风格", "氛围特效", "卡点"] {
            let real = titles.iter().any(|t| t.contains(word));
            assert_eq!(desc.contains(word), real, "「{word}」：功能表里有没有 {real}，说明里却不一样：{desc}");
        }
    }

    #[test]
    fn jianying_export_goes_to_a_fake_home() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("探店"), new_project).unwrap().id;
        let op: yunxin_core::Op = serde_json::from_value(json!({ "op": "add_clip", "track": "t1", "clip": { "id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000, "source": { "type": "solid", "color": "#ff3300" } } })).unwrap();
        a.sessions.apply(&id, &[op], editor::By::Ui).unwrap();
        let use_home = |home: &std::path::Path| {
            let mut c = a.sessions.with(&id, editor::By::Ui, |s| Ok(s.config.clone())).unwrap().0;
            c.home = Some(home.to_path_buf());
            a.sessions.refresh_config(c);
        };
        let bare = t.path().join("家1");
        std::fs::create_dir_all(&bare).unwrap();
        use_home(&bare);
        let r = a.export_jianying(&id, None).unwrap();
        let folder = std::path::PathBuf::from(r["folder"].as_str().unwrap());
        assert!(folder.starts_with(a.store.dir(&id).unwrap()), "{r}");
        assert!(folder.join("draft_info.json").is_file());
        assert!(r["left_out"].is_array() && r["changed"].is_array());
        let home = t.path().join("家2");
        let root = home.join("Movies/JianyingPro/User Data/Projects/com.lveditor.draft");
        std::fs::create_dir_all(&root).unwrap();
        use_home(&home);
        let r = a.export_jianying(&id, None).unwrap();
        if cfg!(target_os = "macos") {
            assert_eq!(r["folder"], json!(root.join("探店").display().to_string()));
        }
        let given = t.path().join("给的");
        std::fs::create_dir_all(&given).unwrap();
        std::fs::write(given.join("x"), b"x").unwrap();
        assert!(a.export_jianying(&id, given.to_str()).is_err());
        assert_eq!(a.export_jianying(&id, Some("相对")).unwrap_err().code, "invalid");
    }

    #[test]
    fn legacy_links_never_reach_the_webview() {
        let t = tempfile::tempdir().unwrap();
        let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let s2 = seen.clone();
        let dirs = dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let a = App::new(dirs, t.path().join("exe"), true, Some("https://unused.invalid".into()), Arc::new(move |n: &str, v| {
            s2.lock().unwrap().push((n.into(), v))
        }))
        .unwrap();
        assert_eq!(a.info()["edition"], "self");
        a.link("yunxin-jianji-rs://activate?code=unused".into());
        a.link("yunxin-jianji-rs://ACTIVATE?code=unused".into());
        let open = "yunxin-jianji-rs://open?project=p1";
        a.link(open.into());
        assert_eq!(*a.links.lock().unwrap(), [open]);
        assert_eq!(*seen.lock().unwrap(), [("deep-link".to_string(), json!({ "url": open }))]);
    }

    #[test]
    fn diagnose_lands_in_export_dir() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let mut saved = a.settings.secrets();
        let old = "legacy-test-marker";
        let current = "current-test-marker";
        saved.legacy_secret = Some(old.into());
        saved.keys.insert("custom".into(), json!(current));
        a.settings.save_secrets(&saved).unwrap();
        let hidden = yunxin_mcp::Editor::secrets(&bridge::Host(a.clone()));
        assert!(hidden.iter().any(|s| s == old) && hidden.iter().any(|s| s == current));
        let logs = a.dirs.data.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("check.log"), format!("{old} {current}")).unwrap();
        let zip = a.diagnose().unwrap();
        assert_eq!(zip.parent(), Some(a.dirs.exports.as_path()));
        let mut z = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
        let mut log = String::new();
        std::io::Read::read_to_string(&mut z.by_name("logs/check.log").unwrap(), &mut log).unwrap();
        assert_eq!(log, "*** ***");
        let mut info = String::new();
        std::io::Read::read_to_string(&mut z.by_name("info.json").unwrap(), &mut info).unwrap();
        assert!(
            info.contains(env!("CARGO_PKG_VERSION")) && info.contains("\"arch\""),
            "{info}"
        );
    }

    #[test]
    fn unavailable_cutout_modes_are_hidden_and_rejected() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("抠像"), new_project).unwrap().id;
        let actions = yunxin_mcp::Editor::actions(&bridge::Host(a.clone())).unwrap();
        let cutout = actions.iter().find(|act| act.matches("pic-cutout")).unwrap();
        let modes = &cutout.input["properties"]["mode"]["enum"];
        for mode in [0, 1, 3] {
            assert!(modes.as_array().unwrap().contains(&json!(mode)));
        }
        for mode in [2, 4] {
            assert!(!modes.as_array().unwrap().contains(&json!(mode)));
            for name in ["yunxin.pic-cutout", "pic-cutout"] {
                assert_eq!(a.run_feature(&id, name, &json!({ "mode": mode })).unwrap_err().code, "invalid");
            }
        }
    }

    #[test]
    fn release_configs_enforce_csp_and_hide_global_tauri() {
        fn merge(dst: &mut Value, patch: &Value) {
            if let (Some(a), Some(b)) = (dst.as_object_mut(), patch.as_object()) {
                for (k, v) in b {
                    match a.get_mut(k) {
                        Some(existing) if existing.is_object() && v.is_object() => merge(existing, v),
                        _ => {
                            a.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let base: Value = serde_json::from_str(&std::fs::read_to_string(root.join("tauri.conf.json")).unwrap()).unwrap();
        let self_cfg: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("tauri.self.conf.json"))
                .expect("必须存在自用版正式安全配置 tauri.self.conf.json"),
        )
        .unwrap();

        let expected_csp = self_cfg.pointer("/app/security/csp").and_then(Value::as_str).unwrap();
        assert!(expected_csp.contains("default-src 'self'") && expected_csp.contains("asset:"), "{expected_csp}");

        let mut merged_self = base;
        merge(&mut merged_self, &self_cfg);
        assert_eq!(merged_self.pointer("/app/withGlobalTauri"), Some(&json!(false)));
        assert_eq!(merged_self.pointer("/app/security/csp").and_then(Value::as_str), Some(expected_csp));
        assert_eq!(merged_self.pointer("/identifier").and_then(Value::as_str), Some("com.yunxinzc.jianji.rs"));
        assert_eq!(
            merged_self.pointer("/plugins/deep-link/desktop/schemes"),
            Some(&json!(["yunxin-jianji-rs"]))
        );

        let doc = std::fs::read_to_string(root.join("../打包.md")).unwrap();
        assert!(doc.contains("tauri.self.conf.json"), "app/打包.md 自用版章节必须使用 tauri.self.conf.json");
        let self_script = std::fs::read_to_string(root.join("../打包-自用版.sh"))
            .expect("必须提供自用版一键打包校验脚本 app/打包-自用版.sh");
        assert!(self_script.contains("--config tauri.self.conf.json"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn self_pack_checks_bundled_runtime_before_touching_old_app() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let script = std::fs::read_to_string(root.join("../打包-自用版.sh")).unwrap();
        assert!(script.contains("0181c2458590a90540a64ec218a78c9a4879f55747349253e54fa97d0d8de7eb"));
        assert!(script.contains("--timestamp=none --options runtime") && script.contains("--entitlements \"$SRC/Entitlements.plist\""));
        assert!(script.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains("--deep")).all(|l| l.contains("--verify")), "签名不能用 --deep");
        for f in [script.clone(), std::fs::read_to_string(root.join("Entitlements.plist")).unwrap()] {
            assert!(!f.contains("disable-library-validation"));
        }

        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let put = |p: &str, body: &str| {
            let p = r.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, body).unwrap();
            p
        };
        let sh = put("app/打包-自用版.sh", &script);
        put("app/src-tauri/tauri.conf.json", r#"{"version":"0.0.0"}"#);
        let tauri = put("bin/cargo-tauri", "#!/bin/sh\ntouch \"$0.ran\"\n");
        std::fs::set_permissions(&tauri, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let old = put("target/UI/release/bundle/macos/帧穗 SpicaCut.app/Contents/旧包", "old");
        let check = |id: Option<&str>, want: &str| {
            let mut c = std::process::Command::new("/bin/bash");
            c.arg(&sh).arg("--replace").env("CARGO_TAURI", &tauri).env_remove("YX_E2E_ORT").env_remove("APPLE_SIGNING_IDENTITY");
            if let Some(id) = id {
                c.env("APPLE_SIGNING_IDENTITY", id);
            }
            let o = c.output().unwrap();
            let err = String::from_utf8_lossy(&o.stderr);
            assert_eq!(o.status.code(), Some(2), "{err}");
            assert!(err.contains(want), "{want}：{err}");
            assert!(old.is_file() && !r.join("bin/cargo-tauri.ran").exists(), "没过检查就不能动旧包、不能编");
            assert!(!r.join("target/UI/release/.自用版打包锁").exists());
        };
        check(None, "APPLE_SIGNING_IDENTITY");
        check(Some("-"), "APPLE_SIGNING_IDENTITY");
        check(Some("yx-test"), "没有本地解好的运行库");
        let lib = put("target/slow-models/packs/asr-runtime-macos/2.0.4/lib/libonnxruntime.dylib", "别的文件");
        check(Some("yx-test"), "没有运行库许可证");
        put("app/licenses/ONNX-RUNTIME-LICENSE.txt", "license");
        check(Some("yx-test"), "SHA256 不对");
        assert_eq!(std::fs::read_to_string(&lib).unwrap(), "别的文件", "原文件不动");
    }
}
