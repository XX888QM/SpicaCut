
use crate::editor::{By, Changed};
use crate::error::{CmdError, Res};
use crate::export::{ExportJob, ExportOptions};
use crate::media::{Filmstrip, MediaItem, Waveform};
use crate::preview::Rect;
use crate::projects::{ProjectInfo, TrashedProject};
use crate::App;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;
use tauri_plugin_dialog::DialogExt;
use yunxin_core::Op;

type S<'a> = State<'a, Arc<App>>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CmdError::new("io", format!("后台出错：{e}")))?
}


#[tauri::command]
pub async fn app_info(app: S<'_>) -> Res<Value> {
    Ok(app.info())
}

#[tauri::command]
pub async fn app_take_links(app: S<'_>) -> Res<Vec<String>> {
    Ok(std::mem::take(
        &mut *app.links.lock().unwrap_or_else(|e| e.into_inner()),
    ))
}

pub(crate) fn reveal(path: &str) -> Res<()> {
    if !std::path::Path::new(path).is_absolute() {
        return Err(CmdError::invalid("要给完整路径"));
    }
    if !cfg!(target_os = "macos") {
        return Err(CmdError::not_ready("这个系统上还不能在文件夹里显示"));
    }
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .status()?;
    Ok(())
}

pub(crate) fn open(url: &str) -> Res<()> {
    if !cfg!(target_os = "macos") {
        return Err(CmdError::not_ready(format!("这个系统上还不能打开 {url}")));
    }
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .status()?;
    Ok(())
}

#[tauri::command]
pub async fn app_reveal(path: String) -> Res<()> {
    reveal(&path)
}

#[tauri::command]
pub async fn app_open_url(url: String) -> Res<()> {
    if !url.starts_with("https://") || url.chars().any(char::is_whitespace) {
        return Err(CmdError::invalid("只能打开 https 网址"));
    }
    open(&url)
}

#[tauri::command]
pub async fn app_diagnose(app: S<'_>) -> Res<String> {
    let a = app.inner().clone();
    blocking(move || Ok(a.diagnose()?.display().to_string())).await
}

use crate::media::MEDIA_EXT;

#[tauri::command]
pub async fn app_check_update() -> Res<Value> {
    crate::update::check(
        crate::update::update_url().as_deref(),
        env!("CARGO_PKG_VERSION"),
    )
    .await
}

fn fake_pick() -> Option<Vec<String>> {
    #[cfg(debug_assertions)]
    if let Some(f) = std::env::var_os("YUNXIN_FAKE_PICK").filter(|v| !v.is_empty()) {
        let s = std::fs::read_to_string(f).unwrap_or_default();
        return Some(s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect());
    }
    None
}

fn picked_media(file: &std::path::Path, root: Option<&std::path::Path>) -> Option<PathBuf> {
    if !file.is_absolute() || !crate::media::is_media(file) || !file.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let real = crate::media::visible_path(file)?;
    if root.is_some_and(|dir| !real.starts_with(dir)) || !crate::media::is_media(&real) { return None; }
    Some(real)
}

async fn allow_picked_media(window: &tauri::Window, files: Vec<PathBuf>, root: Option<PathBuf>) -> Res<()> {
    use tauri::Manager;
    let scope = window.asset_protocol_scope();
    let app = window.state::<Arc<App>>().inner().clone();
    blocking(move || {
        for file in files {
            if scope.is_allowed(&file) { continue; }
            let Some(real) = picked_media(&file, root.as_deref()) else { continue };
            if app.media.probe(&real).is_err() || picked_media(&file, root.as_deref()).as_ref() != Some(&real) {
                continue;
            }
            scope.allow_file(&real).map_err(|_| CmdError::new("io", "不能预览所选素材，请检查文件位置"))?;
        }
        Ok(())
    }).await
}

const VIDEO_PICK: [&str; 9] = ["mp4", "mov", "m4v", "mkv", "avi", "webm", "mts", "m2ts", "ogv"];

fn picked_video(media: &crate::media::Media, paths: &[String]) -> Res<()> {
    let ok = match paths {
        [p] => {
            let file = std::path::Path::new(p);
            let ext = file.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            VIDEO_PICK.contains(&ext.as_str()) && picked_media(file, None).and_then(|real| media.probe(&real).ok()).is_some_and(|m| m.kind == "video")
        }
        _ => false,
    };
    if ok { Ok(()) } else { Err(CmdError::invalid(crate::lang::tr("这段打过码，只能换成一个视频文件", "This clip is blurred, so it can only be replaced with one video file"))) }
}

#[tauri::command]
pub async fn dialog_pick_media(window: tauri::Window, original: Option<String>, video: Option<bool>) -> Res<Vec<String>> {
    let video = video == Some(true);
    let paths = fake_pick().unwrap_or_else(|| {
        let d = window.dialog().file().set_parent(&window);
        let picked: Vec<_> = if video {
            d.add_filter(crate::lang::tr("视频", "Video"), &VIDEO_PICK).blocking_pick_file().into_iter().collect()
        } else {
            d.add_filter(crate::lang::tr("素材", "Media"), &[&MEDIA_EXT[..], &yunxin_engine::docs::DOC_EXT[..]].concat()).blocking_pick_files().unwrap_or_default()
        };
        picked.into_iter().filter_map(|p| p.into_path().ok()).map(|p| p.display().to_string()).collect()
    });
    let paths = if let Some(original) = original.filter(|_| !paths.is_empty()) {
        let expected = picked_media(std::path::Path::new(&original), None);
        if expected.is_none() || paths.len() != 1 || picked_media(std::path::Path::new(&paths[0]), None) != expected {
            return Err(CmdError::invalid(crate::lang::tr("请选择同一个原始媒体文件", "Select the same original media file")));
        }
        vec![original]
    } else { paths };
    if video && !paths.is_empty() {
        use tauri::Manager;
        let (app, one) = (window.state::<Arc<App>>().inner().clone(), paths.clone());
        blocking(move || picked_video(&app.media, &one)).await?;
    }
    allow_picked_media(&window, paths.iter().map(PathBuf::from).collect(), None).await?;
    Ok(paths)
}

#[tauri::command]
pub async fn dialog_pick_doc(window: tauri::Window) -> Res<Option<String>> {
    if let Some(v) = fake_pick() {
        return Ok(v.into_iter().next());
    }
    let p = window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("PDF / PPT", &yunxin_engine::docs::DOC_EXT)
        .blocking_pick_file();
    Ok(p.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

fn save_filter(name: &str) -> (&'static str, &'static [&'static str]) {
    use crate::lang::tr;
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("gif") => (tr("动图", "GIF"), &["gif"]),
        Some("txt") => (tr("文字稿", "Transcript"), &["txt"]),
        Some("srt" | "vtt") => (tr("字幕", "Subtitles"), &["srt", "vtt"]),
        Some("m4a" | "mp3" | "wav") => (tr("声音", "Audio"), &["m4a", "mp3", "wav"]),
        Some("jpg" | "jpeg" | "png") => (tr("图片", "Image"), &["jpg", "jpeg", "png"]),
        Some("webm") => (tr("透明视频", "Transparent video"), &["webm"]),
        Some("xml") => (tr("Premiere / 达芬奇工程", "Premiere / DaVinci project"), &["xml"]),
        Some("fcpxml") => (tr("Final Cut Pro 工程", "Final Cut Pro project"), &["fcpxml"]),
        Some("otio") => (tr("OpenTimelineIO 工程", "OpenTimelineIO project"), &["otio"]),
        Some("pdf") => ("PDF", &["pdf"]),
        Some("pptx") => ("PPT", &["pptx"]),
        Some("zip") => ("ZIP", &["zip"]),
        _ => (tr("视频", "Video"), &["mp4", "mov"]),
    }
}

#[tauri::command]
pub async fn dialog_pick_save(
    window: tauri::Window,
    app: S<'_>,
    name: String,
) -> Res<Option<String>> {
    let (kind, exts) = save_filter(&name);
    let p = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_directory(app.export_dir())
        .set_file_name(&name)
        .add_filter(kind, exts)
        .blocking_save_file();
    let chosen = p.and_then(|p| p.into_path().ok());
    if let Some(ref path) = chosen {
        app.approve_save_path(path);
    }
    Ok(chosen.map(|p| p.display().to_string()))
}

#[tauri::command]
pub async fn dialog_pick_file(
    window: tauri::Window,
    app: S<'_>,
    id: String,
    kinds: Vec<String>,
) -> Res<Option<String>> {
    if kinds.is_empty()
        || kinds.len() > 10
        || kinds
            .iter()
            .any(|k| k.is_empty() || k.len() > 8 || !k.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(CmdError::invalid("kinds 要是几个扩展名，比如 [\"cube\"]"));
    }
    app.store.dir(&id)?;
    let exts: Vec<&str> = kinds.iter().map(String::as_str).collect();
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter(kinds.join(crate::lang::tr("、", ", ")), &exts)
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok());
    match picked {
        None => Ok(None),
        Some(p) => {
            let a = app.inner().clone();
            blocking(move || a.adopt_file(&id, &p, &kinds).map(Some)).await
        }
    }
}

#[tauri::command]
pub async fn dialog_pick_files(window: tauri::Window) -> Res<Vec<String>> {
    if let Some(v) = fake_pick() {
        return Ok(v);
    }
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .blocking_pick_files()
        .unwrap_or_default();
    Ok(picked
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
        .collect())
}

#[tauri::command]
pub async fn dialog_pick_folder(window: tauri::Window, media: Option<bool>) -> Res<Option<String>> {
    let folder = match fake_pick() {
        Some(v) => v.into_iter().map(PathBuf::from).find(|p| p.is_dir()),
        None => window.dialog().file().set_parent(&window).blocking_pick_folder().and_then(|p| p.into_path().ok()),
    };
    let Some(path) = folder else { return Ok(None) };
    if media == Some(true) {
        let root = crate::media::visible_path(&path).ok_or_else(|| CmdError::invalid("请选择可读取的非隐藏素材文件夹，不能使用链接"))?;
        let chosen = root.clone();
        let files = blocking(move || Ok(crate::media::expand_folder(&chosen).0)).await?;
        allow_picked_media(&window, files, Some(root)).await?;
    }
    Ok(Some(path.display().to_string()))
}


fn tracks_have_face_mask(tracks: &[yunxin_core::Track]) -> bool {
    tracks.iter().any(|t| {
        t.clips.iter().any(|c| {
            c.face_mask.is_some()
                || matches!(&c.source, yunxin_core::Source::Compound { tracks } if tracks_have_face_mask(tracks))
        })
    })
}

fn project_has_face_mask(p: &yunxin_core::Project) -> bool {
    tracks_have_face_mask(&p.tracks)
        || p.timelines
            .iter()
            .any(|tl| tl.body.as_ref().is_some_and(|b| tracks_have_face_mask(&b.tracks)))
}

fn has_incomplete_mask_at(tracks: &[yunxin_core::Track], at: i64) -> bool {
    tracks.iter().any(|t| {
        !t.hidden
            && t.clips.iter().any(|c| {
                if c.disabled || at < c.start || at >= c.end() {
                    return false;
                }
                if c.face_mask
                    .as_ref()
                    .is_some_and(|m| !m.ok || m.frames.is_empty())
                {
                    return true;
                }
                if let yunxin_core::Source::Compound { tracks } = &c.source {
                    return has_incomplete_mask_at(tracks, c.moment_at(at));
                }
                false
            })
    })
}

fn preview_cover_size(p: &yunxin_core::Project) -> (u32, u32) {
    let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
    let k = 640.0 / sw.max(sh);
    let even = |v: f64| ((v.round() as u32) & !1).max(2);
    (even(sw * k), even(sh * k))
}

fn cover_of(app: &App, info: &ProjectInfo) -> Option<String> {
    let p = yunxin_core::Project::from_value(app.store.read(&info.id).ok()?).ok()?;
    let dir = std::path::Path::new(&info.dir);
    let masked = project_has_face_mask(&p);
    let at = crate::preview::cover_time(&p);
    let incomplete_at_cover = has_incomplete_mask_at(&p.tracks, at);
    if let Some(pv) = app.preview.get() {
        let covers = app.dirs.cache.join("covers");
        let file = covers.join(format!("{}-{}.png", info.id, info.modified_at));
        if incomplete_at_cover {
            let _ = std::fs::remove_file(&file);
            return None;
        }
        let pic = preview_cover_size(&p);
        if file.is_file() {
            if !masked {
                return Some(file.display().to_string());
            }
            let cfg = yunxin_engine::out::face_config();
            let mut gate = yunxin_engine::out::StillGate::new(
                &p,
                dir,
                &pv.font_dirs,
                yunxin_engine::out::FaceCheck::Auto(&cfg),
            );
            if gate
                .check_file(at, &file, pic, &yunxin_core::Reporter::silent())
                .is_ok()
            {
                return Some(file.display().to_string());
            }
            let _ = std::fs::remove_file(&file);
        }
        let _ = std::fs::create_dir_all(&covers);
        if yunxin_core::duration(&p) > 0 {
            if let Ok(tmp) = tempfile::Builder::new()
                .prefix(&format!(".{}-", info.id))
                .suffix(".png")
                .tempfile_in(&covers)
                .map(|f| f.into_temp_path())
            {
                match pv.cover(&p, dir, &tmp) {
                    Ok(()) => {
                        let cfg = yunxin_engine::out::face_config();
                        let mut gate = yunxin_engine::out::StillGate::new(
                            &p,
                            dir,
                            &pv.font_dirs,
                            yunxin_engine::out::FaceCheck::Auto(&cfg),
                        );
                        match gate.check_file(at, &tmp, pic, &yunxin_core::Reporter::silent()) {
                            Ok(()) => {
                                if tmp.persist(&file).is_ok() {
                                    let old = format!("{}-", info.id);
                                    for e in std::fs::read_dir(&covers).into_iter().flatten().flatten() {
                                        let n = e.file_name().to_string_lossy().into_owned();
                                        if n.starts_with(&old) && e.path() != file {
                                            let _ = std::fs::remove_file(e.path());
                                        }
                                    }
                                    return Some(file.display().to_string());
                                }
                            }
                            Err(e) => {
                                let _ = std::fs::remove_file(&tmp);
                                crate::diag::line(
                                    "出错",
                                    &format!("草稿 {} 的封面未通过打码复查：{}", info.id, e.message),
                                );
                            }
                        }
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&tmp);
                        crate::diag::line("出错", &format!("草稿 {} 的封面画不出来：{e}", info.id));
                    }
                }
            }
        }
    }
    if masked {
        return None;
    }
    let clip = p.tracks.iter().find(|t| t.main)?.clips.first()?;
    match &clip.source {
        yunxin_core::Source::Image { path } => Some(dir.join(path).display().to_string()),
        yunxin_core::Source::Video { path, .. } => app
            .media
            .thumbs(&dir.join(path).display().to_string(), 1, 360, 360)
            .ok()
            .map(|f| f.path),
        _ => None,
    }
}

#[tauri::command]
pub async fn project_list(app: S<'_>, editing: Option<String>, covers: Option<bool>) -> Res<Vec<ProjectInfo>> {
    let a = app.inner().clone();
    blocking(move || {
        let mut list = a.store.list();
        if covers.unwrap_or(true) {
            for info in list.iter_mut().filter(|i| i.cover.is_none()) {
                info.cover = cover_of(&a, info);
            }
        }
        if let Some(id) = editing.filter(|id| !list.iter().any(|p| &p.id == id)) {
            if let Some(start) = a.store.starting(&a.store.dir(&id)?) {
                list.push(start);
            }
        }
        crate::access::allow(list.iter().filter_map(|i| i.cover.as_deref()));
        Ok(list)
    })
    .await
}

#[tauri::command]
pub async fn project_cover(app: S<'_>, id: String, modified_at: Option<u64>) -> Res<Option<String>> {
    let a = app.inner().clone();
    blocking(move || {
        let info = a.store.info(&id)?;
        if modified_at.is_some_and(|time| info.modified_at != time) { return Ok(None); }
        Ok(info.cover.clone().or_else(|| cover_of(&a, &info)))
    }).await
}

#[tauri::command]
pub async fn project_create(app: S<'_>, name: Option<String>, temporary: Option<bool>) -> Res<ProjectInfo> {
    if temporary == Some(true) && name.is_none() {
        return app.store.begin();
    }
    app.store.create(name.as_deref(), crate::new_project)
}

#[tauri::command]
pub async fn project_retry_save(app: S<'_>, id: String) -> Res<()> {
    let a = app.inner().clone();
    blocking(move || a.sessions.retry_save(&id)).await
}

#[tauri::command]
pub async fn project_finish_start(app: S<'_>, id: String) -> Res<()> {
    if app.sessions.finish_when_idle(&id).await? {
        crate::mep::close_for(&app, &id);
        if let Some(pv) = app.preview.get() { pv.closed(&id); }
    }
    Ok(())
}

#[tauri::command]
pub async fn batch_folder(path: String) -> Res<Vec<String>> {
    blocking(move || crate::batch::folder(&path)).await
}

#[tauri::command]
pub async fn batch_create(app: S<'_>, spec: crate::batch::BatchSpec) -> Res<ProjectInfo> {
    let a = app.inner().clone();
    blocking(move || crate::batch::create(&a, &spec)).await
}

#[tauri::command]
pub async fn batch_preview(app: S<'_>, spec: crate::batch::BatchSpec) -> Res<String> {
    let a = app.inner().clone();
    blocking(move || crate::batch::preview(&a, &spec)).await
}

#[tauri::command]
pub async fn preflight_scan(app: S<'_>, id: String, run: String) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::preflight::scan(&a, &id, &run)).await
}

#[tauri::command]
pub async fn preflight_verify(app: S<'_>, id: String, job: String) -> Res<()> {
    let a = app.inner().clone();
    blocking(move || a.exports.verify_output(&id, &job).map(|_| ())).await
}

#[tauri::command]
pub async fn preflight_output(app: S<'_>, id: String, job: String, run: String) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::preflight::scan_output(&a, &id, &job, &run)).await
}

#[tauri::command]
pub async fn preflight_cancel(run: String) {
    crate::preflight::cancel(&run);
}

#[tauri::command]
pub async fn brand_voices() -> Vec<yunxin_ai::tts::Voice> {
    use yunxin_ai::tts::{SayTts, Tts};
    SayTts::new().voices(&Default::default()).await.unwrap_or_default()
}

#[tauri::command]
pub async fn project_snapshot(app: S<'_>, id: String) -> Res<Changed> {
    let a = app.inner().clone();
    blocking(move || {
        let c = a.sessions.snapshot(&id)?;
        crate::access::allow_project(&a, &id);
        Ok(c)
    }).await
}

#[tauri::command]
pub async fn highlight_listen(app: S<'_>, id: String, revision: u64) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || a.run_feature(&id, "highlight_listen", &json!({ "revision": revision }))).await
}

#[tauri::command]
pub async fn highlight_create(app: S<'_>, id: String, cut: crate::highlights::Cut) -> Res<ProjectInfo> {
    let a = app.inner().clone();
    let made = blocking(move || crate::highlights::create(&a, &id, cut)).await?;
    crate::access::allow(made.cover.as_deref());
    Ok(made)
}

#[tauri::command]
pub async fn platform_version(
    app: S<'_>, id: String, platform: String, mode: String, seconds: u32, preview: bool,
    token: Option<String>, revision: Option<u64>,
) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::platforms::version(&a, &id, &platform, &mode, seconds, preview, token.as_deref().unwrap_or_default(), revision)).await
}

#[tauri::command]
pub async fn platform_cancel(token: String) {
    crate::platforms::cancel(&token);
}

#[tauri::command]
pub async fn broll_probe(app: S<'_>, paths: Vec<String>) -> Res<Vec<MediaItem>> {
    let a = app.inner().clone();
    blocking(move || crate::broll::probe(&a, &paths)).await
}

#[tauri::command]
pub async fn project_open(app: S<'_>, id: String) -> Res<Changed> {
    let (c, busy) = crate::mep::transition(&app, || app.sessions.open_now(&id))?;
    crate::access::allow_project_later(app.inner().clone(), id.clone());
    if !busy && app.store.dir(&id)?.join(crate::projects::PROJECT_FILE).is_file() {
        crate::history::keep(&app, &id, "打开时");
    }
    crate::cache::reproxy(&app, &id);
    Ok(c)
}

#[tauri::command]
pub async fn project_close(app: S<'_>, id: String) -> Res<()> {
    crate::mep::transition(&app, || app.sessions.close_checked(&id))?;
    if let Some(pv) = app.preview.get() {
        pv.closed(&id);
    }
    Ok(())
}

#[tauri::command]
pub async fn mep_status(app: S<'_>, id: String) -> Res<Value> {
    Ok(crate::mep::status(&app, &id))
}

#[tauri::command]
pub async fn mep_start(app: S<'_>, id: String) -> Res<String> {
    let a = app.inner().clone();
    blocking(move || crate::mep::start(&a, &id)).await
}

#[tauri::command]
pub async fn mep_stop(app: S<'_>, id: String) -> Res<()> {
    crate::mep::stop(&app, &id);
    Ok(())
}

#[tauri::command]
pub async fn project_rename(app: S<'_>, id: String, name: String) -> Res<ProjectInfo> {
    app.sessions.rename(&id, &name)
}

#[tauri::command]
pub async fn project_delete(app: S<'_>, id: String) -> Res<()> {
    crate::projects::delete_with_chat(&app, &id).await
}

#[tauri::command]
pub async fn project_trash_list(app: S<'_>) -> Res<Vec<TrashedProject>> {
    let list = app.store.trash_list();
    crate::access::allow(list.iter().filter_map(|d| d.info.cover.as_deref()));
    Ok(list)
}

#[tauri::command]
pub async fn project_restore(app: S<'_>, id: String) -> Res<ProjectInfo> {
    app.store.restore(&id)
}

#[tauri::command]
pub async fn project_purge(app: S<'_>, ids: Vec<String>) -> Res<crate::recycle::Purged> {
    let a = app.inner().clone();
    blocking(move || {
        for id in &ids {
            crate::mep::close_for(&a, id);
        }
        crate::recycle::delete_forever(&a, &ids)
    })
    .await
}

#[tauri::command]
pub async fn project_trash_empty(app: S<'_>) -> Res<crate::recycle::Purged> {
    let a = app.inner().clone();
    blocking(move || {
        for item in a.store.trash_list() {
            crate::mep::close_for(&a, &item.info.id);
        }
        crate::recycle::empty(&a)
    })
    .await
}

#[tauri::command]
pub async fn project_duplicate(app: S<'_>, id: String) -> Res<ProjectInfo> {
    let a = app.inner().clone();
    blocking(move || a.store.duplicate(&id)).await
}

#[tauri::command]
pub async fn old_drafts_list() -> Res<Vec<crate::old_drafts::OldDraft>> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    blocking(move || {
        Ok(home
            .map(|h| crate::old_drafts::list(&crate::old_drafts::roots(&h)))
            .unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub async fn old_draft_import(app: S<'_>, path: String) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || {
        let v = a.import_old_draft(&path)?;
        if let Some(id) = v["id"].as_str() {
            crate::history::keep(&a, id, "从旧版导入");
        }
        Ok(v)
    })
    .await
}


#[tauri::command]
pub async fn history_list(app: S<'_>, id: String) -> Res<Vec<crate::history::Item>> {
    let a = app.inner().clone();
    blocking(move || crate::history::list(&a, &id)).await
}

#[tauri::command]
pub async fn history_peek(app: S<'_>, id: String, snap: String) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::history::peek(&a, &id, &snap)).await
}

#[tauri::command]
pub async fn history_restore(app: S<'_>, id: String, snap: String) -> Res<Changed> {
    let a = app.inner().clone();
    blocking(move || crate::history::restore(&a, &id, &snap)).await
}

#[tauri::command]
pub async fn history_recover(app: S<'_>, id: String, snap: String) -> Res<ProjectInfo> {
    let a = app.inner().clone();
    blocking(move || crate::history::recover(&a, &id, &snap)).await
}

#[tauri::command]
pub async fn history_snapshot(app: S<'_>, id: String, reason: Option<String>) -> Res<Option<String>> {
    let a = app.inner().clone();
    blocking(move || crate::history::snapshot(&a, &id, reason.as_deref())).await
}


#[tauri::command]
pub async fn media_import(app: S<'_>, id: String, paths: Vec<String>) -> Res<Vec<MediaItem>> {
    let a = app.inner().clone();
    let id2 = id.clone();
    let hold = a.sessions.hold_start(&id)?;
    let (got, skipped) = blocking(move || {
        let _hold = hold;
        a.import_media(&id2, &paths)
    }).await?;
    crate::access::allow(got.iter().map(|m| &m.path));
    if !got.is_empty() { (app.emit)("media:imported", json!({ "id": id })); }
    if !skipped.is_empty() {
        (app.emit)("media:skipped", json!({ "id": id, "items": skipped }));
    }
    Ok(got)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn docs_import(
    app: S<'_>,
    id: String,
    path: String,
    at: Option<i64>,
    per_page_secs: Option<f64>,
) -> Res<crate::docs_import::DocsImported> {
    let a = app.inner().clone();
    let hold = a.sessions.hold_start(&id)?;
    blocking(move || {
        let _hold = hold;
        crate::docs_import::import(&a, &id, &path, at, per_page_secs)
    }).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_slides(
    app: S<'_>,
    id: String,
    format: crate::docs_import::SlidesFormat,
    path: Option<String>,
    size: Option<u32>,
    at_us: Option<Vec<i64>>,
    frame: Option<String>,
    fill: Option<String>,
) -> Res<crate::docs_import::SlidesExported> {
    let a = app.inner().clone();
    blocking(move || crate::docs_import::export_slides(&a, &id, format, path, size, at_us, frame, fill)).await
}

#[tauri::command]
pub async fn media_proxy_cancel(app: S<'_>, path: Option<String>) -> Res<()> {
    app.proxies
        .cancel(path.as_deref().map(std::path::Path::new));
    Ok(())
}

#[tauri::command]
pub async fn fonts_list(app: S<'_>) -> Res<Vec<crate::fonts::FontItem>> {
    let dir = crate::models::font_dir(app.models.store());
    blocking(move || Ok(crate::fonts::list(&dir))).await
}

#[tauri::command]
pub async fn media_list(app: S<'_>, id: String) -> Res<Vec<MediaItem>> {
    let list = app.media.list(&id)?;
    crate::access::allow(list.iter().map(|m| &m.path));
    Ok(list)
}

#[tauri::command]
pub async fn media_shelf(app: S<'_>, paths: Vec<String>, folders: Vec<String>, duplicates: bool) -> Res<crate::media_shelf::Shelf> {
    let a = app.inner().clone();
    let shelf = blocking(move || crate::media_shelf::list(&a, paths, folders, duplicates)).await?;
    crate::access::allow(shelf.entries.iter().map(|e| &e.path));
    Ok(shelf)
}

#[tauri::command]
pub async fn media_trial(app: S<'_>, id: String, ops: Vec<Op>, at: i64) -> Res<String> {
    let a = app.inner().clone();
    blocking(move || crate::media_shelf::trial(&a, &id, ops, at)).await
}

#[tauri::command]
pub async fn media_audition(
    app: S<'_>, id: String, token: String, ops: Vec<Op>, times: Vec<i64>, small: bool,
) -> Res<Vec<String>> {
    let a = app.inner().clone();
    blocking(move || crate::audition::render(&a, &id, token, ops, times, small)).await
}

#[tauri::command]
pub async fn media_audition_cancel(token: String) {
    crate::audition::cancel(&token);
}

#[tauri::command]
pub async fn storage_info(app: S<'_>) -> Res<crate::storage::Info> {
    let a = app.inner().clone();
    blocking(move || Ok(crate::storage::info(&a))).await
}

#[tauri::command]
pub async fn storage_move(app: S<'_>, home: String) -> Res<crate::storage::Moved> {
    let a = app.inner().clone();
    let moved = blocking(move || crate::storage::move_to(&a, &home)).await?;
    crate::access::allow_roots(&app);
    Ok(moved)
}

#[tauri::command]
pub async fn media_missing(app: S<'_>, id: String) -> Res<Vec<crate::relink::Missing>> {
    let a = app.inner().clone();
    blocking(move || crate::relink::missing(&a, &id)).await
}

#[tauri::command]
pub async fn media_relink(app: S<'_>, id: String, folder: String) -> Res<crate::relink::Relinked> {
    let a = app.inner().clone();
    let id2 = id.clone();
    let got = blocking(move || crate::relink::relink(&a, &id2, &folder)).await?;
    crate::access::allow_project(&app, &id);
    Ok(got)
}

#[tauri::command]
pub async fn media_remove(app: S<'_>, id: String, path: String) -> Res<()> {
    app.media.remove(&id, &path)
}

#[tauri::command]
pub async fn media_marks(app: S<'_>, id: String, path: String, mark_in: Option<i64>, mark_out: Option<i64>) -> Res<MediaItem> {
    app.media.set_marks(&id, &path, mark_in, mark_out)
}

#[tauri::command]
pub async fn media_thumbs(
    app: S<'_>,
    path: String,
    count: u32,
    max_w: u32,
    max_h: u32,
) -> Res<Filmstrip> {
    let a = app.inner().clone();
    blocking(move || a.media.thumbs(&path, count, max_w, max_h)).await
}

#[tauri::command]
pub async fn media_shots(app: S<'_>, id: String, path: String) -> Res<Vec<crate::media::ShotSample>> {
    let a = app.inner().clone();
    blocking(move || a.media.shots(&id, &path)).await
}

#[tauri::command]
pub async fn media_waveform(app: S<'_>, path: String, px_per_sec: f64) -> Res<Waveform> {
    let a = app.inner().clone();
    blocking(move || a.media.waveform(&path, px_per_sec)).await
}


#[tauri::command]
pub async fn edit_apply(
    app: S<'_>, id: String, ops: Vec<Op>, group: Option<String>, expected_revision: Option<u64>,
) -> Res<Changed> {
    app.sessions.apply_checked(&id, &ops, &[], group.as_deref(), By::Ui, expected_revision)
}

#[tauri::command]
pub async fn edit_undo(app: S<'_>, id: String, expected_revision: Option<u64>) -> Res<Changed> {
    app.sessions.undo_checked(&id, By::Undo, expected_revision)
}

#[tauri::command]
pub async fn edit_redo(app: S<'_>, id: String) -> Res<Changed> {
    app.sessions.redo(&id, By::Redo)
}

#[tauri::command]
pub async fn edit_steps(app: S<'_>, id: String) -> Res<crate::steps::Steps> {
    crate::steps::list(&app.sessions, &id)
}

#[tauri::command]
pub async fn edit_steps_go(app: S<'_>, id: String, at: usize) -> Res<Changed> {
    crate::steps::go(&app.sessions, &id, at)
}

#[tauri::command]
pub async fn edit_snap_points(
    app: S<'_>,
    id: String,
    exclude: Option<Vec<String>>,
) -> Res<Vec<i64>> {
    app.sessions.snap_points(&id, &exclude.unwrap_or_default())
}


#[tauri::command]
pub async fn library_list(app: S<'_>, tab: String) -> Res<Vec<crate::library::LibraryItem>> {
    let a = app.inner().clone();
    blocking(move || a.library.list(&tab)).await
}


#[tauri::command]
pub async fn feature_list() -> Res<Vec<yunxin_mcp::Action>> {
    Ok(yunxin_engine::glue::actions_for(true))
}

#[tauri::command]
pub async fn feature_run(app: S<'_>, handle: tauri::AppHandle, id: String, name: String, input: Option<Value>) -> Res<Value> {
    let (a, pid, fname) = (app.inner().clone(), id.clone(), name.clone());
    let out = blocking(move || a.run_feature(&pid, &fname, &input.unwrap_or_else(|| json!({}))))
        .await
        .map_err(|e| app.guide(e))?;
    if name == "yunxin.voice-try" {
        if let Some(f) = try_file(&app.store.dir(&id)?, &out) {
            use tauri::Manager;
            let _ = handle.asset_protocol_scope().allow_file(f);
        }
    }
    Ok(out)
}

fn try_file(draft: &std::path::Path, out: &Value) -> Option<std::path::PathBuf> {
    let f = std::fs::canonicalize(out["data"]["file"].as_str()?).ok()?;
    let dir = std::fs::canonicalize(draft.join(".yunxin/try")).ok()?;
    (f.parent() == Some(dir.as_path()) && f.is_file()).then_some(f)
}

#[tauri::command]
pub async fn feature_cancel(app: S<'_>, id: String) -> Res<()> {
    app.cancel_feature(&id);
    Ok(())
}

#[tauri::command]
pub async fn feature_running(app: S<'_>, id: String) -> Res<Option<Value>> {
    Ok(app.running_job(&id))
}


#[tauri::command]
pub async fn voice_change_voices(app: S<'_>, api_key: String) -> Res<Value> {
    crate::voice_change::voices(&app, api_key).await
}

#[tauri::command]
pub async fn voice_change_make(app: S<'_>, handle: tauri::AppHandle, id: String, clip: Value, voice: String, api_key: String, confirmed: bool) -> Res<String> {
    use tauri::Manager;
    let path = crate::voice_change::make(app.inner().clone(), id.clone(), clip, voice, api_key, confirmed).await?;
    if handle.asset_protocol_scope().allow_file(&path).is_err() {
        let _ = crate::voice_change::finish(&app, &id, &path, false);
        return Err(CmdError::new("voice_change", "无法打开试听文件"));
    }
    Ok(path)
}

#[tauri::command]
pub async fn voice_change_use(app: S<'_>, id: String, preview: String, apply: bool) -> Res<()> {
    let a = app.inner().clone();
    blocking(move || crate::voice_change::finish(&a, &id, &preview, apply)).await
}

#[tauri::command]
pub async fn voice_list(app: S<'_>) -> Res<Vec<Value>> {
    let a = app.inner().clone();
    blocking(move || {
        let sp = a
            .sessions
            .speaker_now()
            .ok_or_else(|| CmdError::not_ready("AI 配音还没设置好"))?;
        let list = sp.voices()?;
        crate::access::allow(list.iter().filter_map(|v| v["sample"].as_str()));
        Ok(list)
    })
    .await
}

#[tauri::command]
pub async fn voice_speak(
    app: S<'_>,
    id: String,
    text: String,
    voice: Option<String>,
    at: Option<i64>,
    captions: Option<bool>,
    hold: Option<bool>,
) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || {
        let (emit, pid) = (a.emit.clone(), id.clone());
        let r = yunxin_core::Reporter::new(move |p: &yunxin_core::Progress| {
            emit(
                "voice:progress",
                json!({ "id": pid, "done": p.done, "total": p.total, "message": p.message }),
            );
        });
        let at = at.map(|t| t as f64 / 1e6);
        let (rep, _) = a.sessions.with(&id, By::Ui, |s| {
            Ok(s.make_voice_with(&text, voice.as_deref(), at, captions.unwrap_or(true), hold.unwrap_or(false), &r)?)
        })?;
        Ok(json!({ "lines": rep.lines, "data": rep.data }))
    })
    .await
}


fn preview(app: &App) -> Res<&Arc<crate::preview::Preview>> {
    app.preview
        .get()
        .ok_or_else(|| CmdError::not_ready("预览开不了（显卡用不了），导出不受影响"))
}

#[tauri::command]
pub async fn preview_attach(
    window: tauri::WebviewWindow,
    app: S<'_>,
    id: String,
    rect: Rect,
) -> Res<()> {
    let pv = preview(&app)?.clone();
    let (pv2, a, id2) = (pv.clone(), app.inner().clone(), id.clone());
    let shown = rect.w > 0.0 && rect.h > 0.0;
    if !blocking(move || pv2.attach(&id2, shown, || Ok((a.sessions.snapshot(&id2)?.project, a.store.dir(&id2)?)))).await? {
        return Ok(());
    }
    let dpr = window.scale_factor().unwrap_or(2.0);
    let vh = window
        .inner_size()
        .map(|s| s.height as f64 / dpr)
        .unwrap_or(0.0);
    pv.set_preview_size((rect.w * dpr) as u32, (rect.h * dpr) as u32);
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(pv.set_rect(rect, vh));
        })
        .map_err(|e| CmdError::new("io", e.to_string()))?;
    rx.await
        .map_err(|_| CmdError::new("io", "主线程没回话"))?
        .map_err(|e| CmdError::new("io", e))
}

#[tauri::command]
pub async fn preview_seek(app: S<'_>, id: String, at: i64) -> Res<()> {
    preview(&app)?.with(&id, |p| p.seek(at))
}

#[tauri::command]
pub async fn preview_play(app: S<'_>, id: String) -> Res<()> {
    preview(&app)?.with(&id, |p| p.play())
}

#[tauri::command]
pub async fn preview_pause(app: S<'_>, id: String) -> Res<()> {
    preview(&app)?.with(&id, |p| p.pause())
}

#[tauri::command]
pub async fn preview_toggle(app: S<'_>, id: String) -> Res<()> {
    preview(&app)?.with(&id, |p| p.toggle())
}

#[tauri::command]
pub async fn preview_rate(app: S<'_>, id: String, rate: f64) -> Res<()> {
    if !rate.is_finite() || rate == 0.0 {
        return Err(CmdError::invalid("倍速不能是 0（停下用 preview_pause）"));
    }
    preview(&app)?.with(&id, |p| p.set_rate(rate))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn preview_loop(
    app: S<'_>,
    id: String,
    on: bool,
    from_us: Option<i64>,
    to_us: Option<i64>,
) -> Res<()> {
    preview(&app)?.with(&id, |p| p.set_loop(loop_range(on, from_us, to_us, p.status().duration)))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn layers_at(app: S<'_>, id: String, t_us: i64) -> Res<Vec<Value>> {
    let pv = preview(&app)?.clone();
    pv.with(&id, |_| ())?;
    blocking(move || {
        Ok(pv
            .source()
            .quads_at(t_us)
            .into_iter()
            .map(|(clip, quad)| json!({ "id": clip, "quad": quad }))
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn preview_compare(app: S<'_>, id: String, on: bool, clip: Option<String>) -> Res<()> {
    preview(&app)?.compare(&id, on, clip)
}

#[tauri::command]
pub async fn preview_volume(app: S<'_>, volume: f64, muted: bool) -> Res<()> {
    preview(&app)?.set_volume(volume, muted)
}

#[tauri::command]
pub async fn preview_uncrop(app: S<'_>, id: String, clip: Option<String>) -> Res<()> {
    preview(&app)?.uncrop(&id, clip)
}

#[tauri::command]
pub async fn preview_try(app: S<'_>, id: String, ops: Option<Vec<Op>>) -> Res<()> {
    let pv = preview(&app)?;
    pv.with(&id, |_| ())?;
    pv.source().set_trial(ops).map_err(|e| CmdError::invalid(format!("试看不了：{e}")))
}

#[tauri::command]
pub async fn preview_fullscreen(window: tauri::Window, on: bool) -> Res<bool> {
    window.set_fullscreen(on).map_err(|e| CmdError::new("io", format!("全屏没切过去：{e}")))?;
    window.is_fullscreen().map_err(|e| CmdError::new("io", e.to_string()))
}

fn loop_range(on: bool, from: Option<i64>, to: Option<i64>, duration: i64) -> Option<(i64, i64)> {
    let (a, b) = (from.unwrap_or(0).max(0), to.unwrap_or(duration).min(duration));
    (on && b > a).then_some((a, b))
}

fn save_preview_switch(app: &App, key: &str, on: bool) -> Res<()> {
    let v = app.settings.set(&json!({ "preview": { key: on } }))?;
    (app.emit)("settings:changed", v);
    Ok(())
}

#[tauri::command]
pub async fn preview_keep_pitch(app: S<'_>, on: bool) -> Res<()> {
    save_preview_switch(&app, "keepPitch", on)?;
    if let Some(pv) = app.preview.get() {
        pv.set_keep_pitch(on);
    }
    Ok(())
}

#[tauri::command]
pub async fn preview_scrub_audio(app: S<'_>, on: bool) -> Res<()> {
    save_preview_switch(&app, "scrubAudio", on)?;
    if let Some(pv) = app.preview.get() {
        pv.set_scrub_audio(on);
    }
    Ok(())
}

#[tauri::command]
pub async fn preview_render(app: S<'_>, action: String) -> Res<Value> {
    if action == "status" && app.preview.get().is_none() {
        return Ok(crate::fine_preview::unavailable());
    }
    preview(&app)?.render_control(&action)
}

#[tauri::command]
pub async fn preview_peek(app: S<'_>, id: String, t: i64) -> Res<()> {
    preview(&app)?.peek(&id, t)
}

#[tauri::command]
pub async fn preview_peek_end(app: S<'_>, id: String) -> Res<()> {
    preview(&app)?.peek_end(&id)
}

#[tauri::command]
pub async fn preview_scrub(app: S<'_>, id: String, at: i64) -> Res<()> {
    preview(&app)?.with(&id, |p| p.scrub(at))
}

#[tauri::command]
pub async fn preview_scrub_end(app: S<'_>, id: String) -> Res<()> {
    preview(&app)?.with(&id, |p| p.scrub_end())
}


#[tauri::command]
pub async fn record_start(app: S<'_>, id: String, path: Option<String>) -> Res<String> {
    app.record_start(&id, path.as_deref())
}

#[tauri::command]
pub async fn record_stop(app: S<'_>, id: String) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || a.record_stop(&id)).await
}


#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)]
pub async fn export_cover(
    app: S<'_>,
    id: String,
    t_us: Option<i64>,
    title: Option<String>,
    path: Option<String>,
    platform: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    style: Option<String>,
    sub: Option<String>,
) -> Res<String> {
    let size = cover_size(platform.as_deref(), width, height)?;
    let a = app.inner().clone();
    blocking(move || a.export_cover(&id, t_us, (title, sub, style), path.as_deref(), size)).await
}

pub use yunxin_engine::cover::PLATFORMS as COVER_PLATFORMS;

fn cover_size(platform: Option<&str>, w: Option<u32>, h: Option<u32>) -> Res<Option<(u32, u32)>> {
    match (platform, w, h) {
        (None, None, None) => Ok(None),
        (Some(p), None, None) => COVER_PLATFORMS
            .iter()
            .find(|x| x.0 == p)
            .map(|x| Some((x.2, x.3)))
            .ok_or_else(|| CmdError::invalid(format!("不认识的平台：{p}"))),
        (None, Some(w), Some(h)) if (64..=4096).contains(&w) && (64..=4096).contains(&h) => {
            Ok(Some((w, h)))
        }
        (None, Some(_), Some(_)) => Err(CmdError::invalid("封面宽高要在 64–4096 之间")),
        _ => Err(CmdError::invalid(
            "封面大小：给平台，或者同时给宽和高，别混着给",
        )),
    }
}

#[tauri::command]
pub async fn cover_doc(app: S<'_>, id: String) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::cover::doc(&a, &id)).await
}

#[tauri::command]
pub async fn cover_preview(app: S<'_>, handle: tauri::AppHandle, id: String, design: Value) -> Res<Value> {
    let a = app.inner().clone();
    let (v, picture) = blocking(move || crate::cover::preview(&a, &id, design)).await?;
    if let Some(f) = picture {
        use tauri::Manager;
        let _ = handle.asset_protocol_scope().allow_file(f);
    }
    Ok(v)
}

#[tauri::command]
pub async fn export_cover_warnings(app: S<'_>, id: String) -> Res<Vec<String>> {
    Ok(app
        .cover_warnings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .cloned()
        .unwrap_or_default())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_subtitles(
    app: S<'_>,
    id: String,
    format: String,
    path: Option<String>,
    ranges: Option<Vec<(i64, i64)>>,
    timeline: Option<String>,
) -> Res<String> {
    app.export_subtitles_more(&id, &format, path.as_deref(), ranges, timeline.as_deref())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_gif(
    app: S<'_>,
    id: String,
    from_us: i64,
    to_us: i64,
    path: Option<String>,
    more: Option<crate::export::GifMore>,
    timeline: Option<String>,
) -> Res<String> {
    app.export_gif_more(&id, from_us, to_us, path.as_deref(), more.unwrap_or_default(), timeline.as_deref())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_audio_stems(
    app: S<'_>,
    id: String,
    format: String,
    folder: Option<String>,
    name: Option<String>,
    ranges: Option<Vec<(i64, i64)>>,
    loudness: Option<f64>,
    timeline: Option<String>,
) -> Res<Vec<String>> {
    app.export_audio_stems(&id, &format, folder.as_deref(), name.as_deref(), ranges, loudness, timeline.as_deref())
}

#[tauri::command]
pub async fn app_play(app: S<'_>, path: String, job: Option<String>) -> Res<()> {
    app.exports.verify_playback(job.as_deref(), &path)?;
    crate::export::play(&path)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_jianying(app: S<'_>, id: String, path: Option<String>, masks_ok: Option<bool>) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || a.export_jianying_with(&id, path.as_deref(), masks_ok.unwrap_or(false))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_premiere(app: S<'_>, id: String, path: Option<String>, render: Option<bool>, collect: Option<bool>, masks_ok: Option<bool>) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || a.export_editor_with(&id, "premiere", path.as_deref(), render.unwrap_or(false), collect.unwrap_or(false), masks_ok.unwrap_or(false))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_fcpxml(app: S<'_>, id: String, path: Option<String>, render: Option<bool>, collect: Option<bool>, masks_ok: Option<bool>) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || a.export_editor_with(&id, "fcpxml", path.as_deref(), render.unwrap_or(false), collect.unwrap_or(false), masks_ok.unwrap_or(false))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_otio(app: S<'_>, id: String, path: Option<String>, render: Option<bool>, collect: Option<bool>, masks_ok: Option<bool>) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || a.export_editor_with(&id, "otio", path.as_deref(), render.unwrap_or(false), collect.unwrap_or(false), masks_ok.unwrap_or(false))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_audio(
    app: S<'_>,
    id: String,
    format: String,
    path: Option<String>,
    ranges: Option<Vec<(i64, i64)>>,
    loudness: Option<f64>,
    timeline: Option<String>,
) -> Res<String> {
    app.export_audio_more(&id, &format, path.as_deref(), ranges, loudness, timeline.as_deref())
}

#[tauri::command]
pub async fn export_start(app: S<'_>, id: String, options: ExportOptions) -> Res<ExportJob> {
    app.submit_export(&id, options)
}

#[tauri::command]
pub async fn export_retry(app: S<'_>, job: String, folder: Option<String>) -> Res<ExportJob> {
    app.retry_export(&job, folder.as_deref())
}

#[tauri::command]
pub async fn export_cancel(app: S<'_>, job: String) -> Res<()> {
    app.exports.cancel(&job)
}

#[tauri::command]
pub async fn export_jobs(app: S<'_>) -> Res<Vec<ExportJob>> {
    Ok(app.exports.jobs())
}


#[tauri::command]
pub async fn models_list(app: S<'_>) -> Res<Vec<crate::models::ModelPack>> {
    Ok(app.models.list())
}

#[tauri::command]
pub async fn models_download(app: S<'_>, id: String) -> Res<()> {
    app.models.download(&id)
}

#[tauri::command]
pub async fn models_cancel(app: S<'_>, id: String) -> Res<()> {
    app.models.cancel(&id);
    Ok(())
}

#[tauri::command]
pub async fn models_remove(app: S<'_>, id: String) -> Res<()> {
    app.models.remove(&id)
}

#[tauri::command]
pub async fn models_install_file(app: S<'_>, id: String, paths: Vec<String>) -> Res<()> {
    app.models
        .install_files(&id, paths.into_iter().map(PathBuf::from).collect())
        .await
}

#[tauri::command]
pub async fn models_locate(app: S<'_>, id: String) -> Res<Vec<String>> {
    let a = app.inner().clone();
    blocking(move || a.models.locate(&id)).await
}

#[tauri::command]
pub async fn models_missing(app: S<'_>, feature: String) -> Res<Vec<String>> {
    Ok(app.models.missing(&feature))
}


#[tauri::command]
pub async fn ai_chat_send(app: S<'_>, id: String, text: String, clips: Option<Vec<String>>) -> Res<()> {
    let a = app.inner().clone();
    blocking(move || a.chats.send(&a, &id, &text, &clips.unwrap_or_default())).await.map_err(|e| app.guide(e))
}

#[tauri::command]
pub async fn ai_test(app: S<'_>) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || Ok(a.chats.test())).await
}

#[tauri::command]
pub async fn ai_publish_copy(app: S<'_>, ask: crate::writing::CopyAsk) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::writing::publish_copy(crate::writing::provider(&a)?, ask))
        .await
        .map_err(|e| app.guide(e))
}

#[tauri::command]
pub async fn ai_find_typos(app: S<'_>, id: String, run: Option<String>, revision: Option<u64>) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::preflight::with_typo_cancel(run.as_deref(), |cancel| {
        let snapshot = a.sessions.snapshot(&id)?;
        if revision.is_some_and(|r| r != snapshot.revision) {
            return Err(CmdError::new("stale", "草稿已更改，请重新检查"));
        }
        Ok(json!(crate::writing::find_typos(crate::writing::provider(&a)?, &snapshot.project, cancel)?))
    }))
    .await
    .map_err(|e| app.guide(e))
}

#[tauri::command]
pub async fn ai_chat_stop(app: S<'_>, id: String) -> Res<()> {
    app.chats.stop(&id);
    Ok(())
}

#[tauri::command]
pub async fn ai_chat_history(app: S<'_>, id: String) -> Res<Vec<crate::chat::ChatLine>> {
    app.chats.history(&id)
}

#[tauri::command]
pub async fn ai_chat_running(app: S<'_>, id: String) -> Res<crate::chat::ChatRunning> {
    app.chats.state(&id)
}

#[tauri::command]
pub async fn ai_chat_task(app: S<'_>, id: String) -> Res<Option<crate::assistant::Snapshot>> {
    Ok(app.assistant.snapshot(&id))
}

#[tauri::command]
pub async fn ai_chat_control(app: S<'_>, id: String, task: u64, step: usize, action: String) -> Res<Option<Changed>> {
    let a = app.inner().clone();
    blocking(move || crate::assistant::control(&a, &id, task, step, &action)).await
}

#[tauri::command]
pub async fn ai_chat_clear(app: S<'_>, id: String) -> Res<()> {
    app.chats.clear(&id)?;
    app.assistant.clear(&id);
    Ok(())
}


#[tauri::command]
pub async fn settings_get(app: S<'_>) -> Res<Value> {
    Ok(app.settings.view())
}

#[tauri::command]
pub async fn menu_set_keys(app: tauri::AppHandle, keys: std::collections::HashMap<String, Option<String>>) -> Res<std::collections::HashMap<String, Option<String>>> {
    crate::menu_keys::set(&app, keys)
}

#[tauri::command]
pub async fn shell_set_lang(app: tauri::AppHandle, lang: crate::lang::Lang) -> Res<()> {
    crate::lang::set(&app, lang)
}

#[cfg(debug_assertions)]
#[tauri::command]
pub async fn debug_menu_text(app: tauri::AppHandle) -> Res<Value> {
    Ok(crate::lang::menu_text(&app))
}

#[tauri::command]
pub async fn settings_set(app: S<'_>, patch: Value) -> Res<Value> {
    if patch.get("storage").is_some_and(|v| !v.is_object() || v.get("home").is_some()) {
        return Err(CmdError::invalid("请在存储空间中更换草稿位置"));
    }
    let v = app.settings.set(&patch)?;
    if patch.get("preview").is_some() {
        app.proxies.apply_settings(&app);
    }
    if patch.get("shop").is_some() {
        (app.refresh_engine)();
    }
    (app.emit)("settings:changed", v.clone());
    Ok(v)
}


#[tauri::command]
pub fn mcp_activity(app: S<'_>) -> Vec<Value> {
    app.mcp_activity.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[tauri::command]
pub async fn ai_clients_list(app: S<'_>) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::bridge::clients_list(&a)).await
}

#[tauri::command]
pub async fn ai_clients_connect(app: S<'_>, client: String, on: bool) -> Res<Value> {
    let a = app.inner().clone();
    blocking(move || crate::bridge::clients_connect(&a, &client, on)).await
}

#[tauri::command]
pub async fn ai_folders_list(app: S<'_>) -> Res<Vec<String>> {
    Ok(crate::access::ai_folders(&app))
}

#[tauri::command]
pub async fn ai_folders_add(window: tauri::Window, app: S<'_>) -> Res<Option<Vec<String>>> {
    let folder = match fake_pick() {
        Some(v) => v.into_iter().map(PathBuf::from).find(|p| p.is_dir()),
        None => window.dialog().file().set_parent(&window).blocking_pick_folder().and_then(|p| p.into_path().ok()),
    };
    let Some(folder) = folder else { return Ok(None) };
    let a = app.inner().clone();
    blocking(move || crate::access::add_ai_folder(&a, &folder).map(Some)).await
}

#[tauri::command]
pub async fn ai_folders_remove(app: S<'_>, path: String) -> Res<Vec<String>> {
    crate::access::remove_ai_folder(&app, &path)
}


#[tauri::command]
pub async fn fav_list(app: S<'_>) -> Res<Vec<crate::favorites::Fav>> {
    let a = app.inner().clone();
    let list = blocking(move || Ok(crate::favorites::list(&a))).await?;
    allow_fav_media(&list);
    Ok(list)
}

fn allow_fav_media(list: &[crate::favorites::Fav]) {
    crate::access::allow(list.iter().filter(|f| f.kind == "media").filter_map(|f| f.item["path"].as_str()));
}

#[tauri::command]
pub async fn fav_set(app: S<'_>, kind: String, item: Value, on: bool) -> Res<Vec<crate::favorites::Fav>> {
    let a = app.inner().clone();
    let list = blocking(move || crate::favorites::set(&a, &kind, item, on)).await?;
    allow_fav_media(&list);
    Ok(list)
}

#[tauri::command]
pub async fn folder_list(app: S<'_>) -> Res<crate::folders::Folders> {
    crate::folders::list(&app)
}

#[tauri::command]
pub async fn folder_create(app: S<'_>, name: String) -> Res<crate::folders::Folders> {
    crate::folders::create(&app, &name)
}

#[tauri::command]
pub async fn folder_rename(app: S<'_>, folder: String, name: String) -> Res<crate::folders::Folders> {
    crate::folders::rename(&app, &folder, &name)
}

#[tauri::command]
pub async fn folder_delete(app: S<'_>, folder: String) -> Res<crate::folders::Folders> {
    crate::folders::delete(&app, &folder)
}

#[tauri::command]
pub async fn folder_move(app: S<'_>, ids: Vec<String>, folder: Option<String>) -> Res<crate::folders::Folders> {
    crate::folders::place(&app, &ids, folder.as_deref())
}

#[tauri::command]
pub async fn pack_plan(app: S<'_>, id: String, history: Option<bool>, fonts: Option<bool>) -> Res<crate::pack::Plan> {
    let a = app.inner().clone();
    blocking(move || crate::pack::plan(&a, &id, history.unwrap_or(false), fonts.unwrap_or(false))).await
}

#[tauri::command]
pub async fn pack_start(app: S<'_>, id: String, dir: String, zip: bool, history: Option<bool>, fonts: Option<bool>, masks_ok: Option<bool>) -> Res<crate::pack::Packed> {
    let a = app.inner().clone();
    blocking(move || crate::pack::pack(&a, &id, std::path::Path::new(&dir), zip, history.unwrap_or(false), fonts.unwrap_or(false), masks_ok.unwrap_or(false))).await
}

#[tauri::command]
pub async fn pack_cancel() -> Res<()> {
    crate::pack::cancel();
    Ok(())
}

#[tauri::command]
pub async fn pack_open(app: S<'_>, path: String, name: Option<String>) -> Res<crate::pack::Opened> {
    let a = app.inner().clone();
    blocking(move || crate::pack::open(&a, std::path::Path::new(&path), name.as_deref())).await
}

#[tauri::command]
pub async fn dialog_pick_zip(window: tauri::Window) -> Res<Option<String>> {
    let p = window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter(crate::lang::tr("打包的草稿", "Packed draft"), &["zip"])
        .blocking_pick_file();
    Ok(p.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

#[tauri::command]
pub async fn cache_usage(app: S<'_>) -> Res<Vec<crate::cache::Part>> {
    let a = app.inner().clone();
    blocking(move || Ok(crate::cache::usage(&a))).await
}

#[tauri::command]
pub async fn cache_clear(app: S<'_>, cat: String, keep: Option<String>, twice: Option<bool>) -> Res<crate::cache::Cleared> {
    let a = app.inner().clone();
    blocking(move || crate::cache::clear(&a, &cat, keep.as_deref(), twice.unwrap_or(false))).await
}

impl App {
    pub fn adopt_file(&self, id: &str, src: &std::path::Path, kinds: &[String]) -> Res<String> {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !src.is_file() || !kinds.iter().any(|k| k.eq_ignore_ascii_case(&ext)) {
            return Err(CmdError::invalid(format!("要选 .{} 文件", kinds.join(" / ."))));
        }
        let dir = self.store.dir(id)?;
        let to = crate::media::copy_asset(&dir, src)?;
        Ok(to
            .strip_prefix(&dir)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| to.display().to_string()))
    }

    pub fn import_media(
        &self,
        id: &str,
        paths: &[String],
    ) -> Res<(Vec<MediaItem>, Vec<crate::media::Skipped>)> {
        let (paths, docs_skipped) = crate::docs_import::expand(self, id, paths);
        let (got, mut skipped) = self.media.import_with(id, &paths, self.settings.load().media.copy_on_import)?;
        skipped.extend(docs_skipped);
        if let Ok(tools) = self.media.tools() {
            self.proxies.want(
                tools,
                &self.store.dir(id)?,
                got.iter()
                    .filter(|m| m.kind == "video")
                    .filter_map(|m| Some((m.path.clone().into(), (m.width?, m.height?)))),
            );
        }
        Ok((got, skipped))
    }

    pub fn export(&self, id: &str, mut options: ExportOptions) -> Res<ExportJob> {
        self.video_job(id, &mut options, false)
    }

    fn font_dirs(&self) -> Vec<std::path::PathBuf> {
        vec![crate::models::font_dir(self.models.store())]
    }

    pub fn export_cover(
        &self,
        id: &str,
        at: Option<i64>,
        words: (Option<String>, Option<String>, Option<String>),
        path: Option<&str>,
        size: Option<(u32, u32)>,
    ) -> Res<String> {
        let p = self.sessions.project(id)?;
        let dir = self.store.dir(id)?;
        let raw = crate::export::out_path(
            path,
            &["jpg", "jpeg", "png"],
            &self.export_dir(),
            &format!("{}-封面", p.name),
        )?;
        let (out, approved) = self.resolve_save_target(raw)?;
        static COVER_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
        let parent = out.parent().ok_or_else(|| CmdError::invalid("封面保存目录无效"))?;
        std::fs::create_dir_all(parent)?;
        let tmp = parent.join(format!(
            ".yx-cover-{}-{}.{}",
            std::process::id(),
            COVER_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ext
        ));
        struct Cleanup<'a>(&'a std::path::Path);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0);
            }
        }
        let _clean = Cleanup(&tmp);
        let design = yunxin_engine::cover::design_for(&p, size)
            .filter(|_| at.is_none() && words.0.is_none() && words.1.is_none() && words.2.is_none());
        let warnings = if let Some(d) = design {
            yunxin_engine::cover::export_design(&p, &dir, d, &tmp, size, &self.font_dirs())?
        } else {
            let at = at.unwrap_or_else(|| crate::preview::cover_time(&p));
            let kept = yunxin_engine::cover::CoverText::of(&p);
            let text = yunxin_engine::cover::CoverText {
                title: words.0.unwrap_or(kept.title),
                sub: words.1.unwrap_or(kept.sub),
                style: words.2.unwrap_or(kept.style),
            };
            yunxin_engine::cover::export(&p, &dir, at, &text, &tmp, &self.font_dirs(), size)?
        };
        let final_out = if approved {
            if out.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(CmdError::invalid("目标路径是链接文件，拒绝写入"));
            }
            std::fs::rename(&tmp, &out)?;
            out
        } else {
            let mut candidate = out;
            loop {
                match std::fs::hard_link(&tmp, &candidate) {
                    Ok(()) => {
                        let _ = std::fs::remove_file(&tmp);
                        break candidate;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        candidate = crate::export::unique(candidate);
                    }
                    Err(_) => {
                        if candidate.symlink_metadata().is_ok() {
                            candidate = crate::export::unique(candidate);
                            continue;
                        }
                        std::fs::rename(&tmp, &candidate)?;
                        break candidate;
                    }
                }
            }
        };
        self.cover_warnings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), warnings);
        Ok(final_out.display().to_string())
    }

    pub fn export_subtitles(&self, id: &str, format: &str, path: Option<&str>) -> Res<String> {
        let p = self.sessions.project(id)?;
        let cues = yunxin_export::project_cues(&p);
        if cues.is_empty() {
            return Err(CmdError::invalid("片子里没有字幕"));
        }
        let (text, exts) = match format {
            "srt" => (yunxin_export::srt(&cues), ["srt"]),
            "vtt" => (yunxin_export::vtt(&cues), ["vtt"]),
            f => return Err(CmdError::invalid(format!("不认识的字幕格式：{f}（srt 或 vtt）"))),
        };
        let out = crate::export::out_path(path, &exts, &self.export_dir(), &p.name)?;
        crate::dirs::write_atomic(&out, text.as_bytes())?;
        Ok(out.display().to_string())
    }

    pub fn export_jianying(&self, id: &str, path: Option<&str>) -> Res<Value> {
        self.export_jianying_with(id, path, false)
    }

    pub fn export_jianying_with(&self, id: &str, path: Option<&str>, masks_ok: bool) -> Res<Value> {
        let out = match path {
            Some(p) if !std::path::Path::new(p).is_absolute() => {
                return Err(CmdError::invalid("剪映草稿要存的位置要是完整路径"))
            }
            p => p.map(std::path::PathBuf::from),
        };
        let (r, _) = self
            .sessions
            .with(id, By::Ui, |s| {
                let extras = yunxin_engine::out::DraftExtras { masks_ok, ..Default::default() };
                Ok(s.export_jianying_with(out, &extras, &yunxin_core::Reporter::silent())?)
            })?;
        Ok(serde_json::to_value(r)?)
    }

    pub fn export_audio(&self, id: &str, format: &str, path: Option<&str>) -> Res<String> {
        let p = self.sessions.project(id)?;
        let dir = self.store.dir(id)?;
        let (fmt, ext) = match format {
            "m4a" => (yunxin_export::AudioFormat::M4a, "m4a"),
            "mp3" => (yunxin_export::AudioFormat::Mp3, "mp3"),
            "wav" => (yunxin_export::AudioFormat::Wav, "wav"),
            f => return Err(CmdError::invalid(format!("不认识的声音格式：{f}（m4a、mp3 或 wav）"))),
        };
        let out = crate::export::out_path(path, &[ext], &self.export_dir(), &p.name)?;
        let job = self.exports.spawn(id, "audio", out, move |out, r| {
            yunxin_export::export_project_audio(&p, &dir, fmt, out, r)
                .map(|_| Vec::new())
                .map_err(crate::export::from_export)
        });
        Ok(job.output)
    }
}

#[cfg(debug_assertions)]
#[tauri::command(rename_all = "snake_case")]
pub async fn debug_preview_frame(app: S<'_>, id: String, path: String, at: Option<i64>, scrub: Option<bool>, long: Option<u32>) -> Res<Value> {
    let p = std::path::PathBuf::from(&path);
    if !p.is_absolute() || p.extension().and_then(|e| e.to_str()) != Some("png") {
        return Err(CmdError::invalid("要给完整路径，.png 结尾"));
    }
    let pv = preview(&app)?.clone();
    let (w, h, t) = blocking(move || pv.grab(&id, at, scrub.unwrap_or(false), long.unwrap_or(320), &p)).await?;
    Ok(json!({ "width": w, "height": h, "at": t }))
}

#[cfg(all(debug_assertions, feature = "shots", target_os = "macos"))]
fn hidden_snapshot_path(home: &std::path::Path, data: &std::path::Path, path: &std::path::Path) -> Option<std::ffi::CString> {
    use std::ffi::{c_char, CString};
    unsafe extern "C" {
        fn yx_isolated_home(path: *const c_char) -> bool;
    }
    if !home.is_absolute() || !data.is_absolute() || !path.is_absolute() {
        return None;
    }
    let home = home.canonicalize().ok()?;
    let work = home.parent()?;
    let home_c = CString::new(home.as_os_str().as_encoded_bytes()).ok()?;
    if !unsafe { yx_isolated_home(home_c.as_ptr()) } || !data.is_dir() || data.canonicalize().ok()? != home.join("data") {
        return None;
    }
    let dir = path.parent()?.canonicalize().ok()?;
    if !dir.starts_with(&home) && dir != work.join("shots") {
        return None;
    }
    let output = dir.join(path.file_name()?);
    if output.is_symlink() || (output.exists() && !output.is_file()) {
        return None;
    }
    CString::new(output.as_os_str().as_encoded_bytes()).ok()
}

#[cfg(all(debug_assertions, feature = "shots", target_os = "macos"))]
#[tauri::command]
pub async fn debug_snapshot(window: tauri::WebviewWindow, path: String) -> Res<()> {
    let p = std::path::PathBuf::from(&path);
    if !p.is_absolute() || p.extension().and_then(|e| e.to_str()) != Some("png") {
        return Err(CmdError::invalid("要给完整路径，.png 结尾"));
    }
    if crate::quiet_start().as_deref() == Some("hidden") {
        use std::ffi::{c_char, c_void, CStr};
        unsafe extern "C" {
            fn yx_render_hidden_window(web: *mut c_void, path: *const c_char) -> *const c_char;
        }
        if window.label() != "main" {
            return Err(CmdError::invalid("隐藏窗口验收仅支持主窗口"));
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let path = hidden_snapshot_path(&home, &crate::data_dir_override().unwrap_or_default(), &p)
            .ok_or_else(|| CmdError::invalid("隐藏窗口图片只能保存到隔离验收目录"))?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        window
            .with_webview(move |web| {
                let error = unsafe { yx_render_hidden_window(web.inner(), path.as_ptr()) };
                let result = if error.is_null() {
                    Ok(())
                } else {
                    Err(CmdError::new("io", unsafe { CStr::from_ptr(error) }.to_string_lossy()))
                };
                let _ = tx.send(result);
            })
            .map_err(|e| CmdError::new("io", e.to_string()))?;
        return rx.await.map_err(|_| CmdError::new("io", "主线程没回话"))?;
    }
    let hint = "请确认系统已解锁、应用窗口已就绪，并核对录屏权限";
    let ns = window
        .ns_window()
        .map_err(|e| CmdError::new("io", format!("无法获取本应用窗口（{e}），{hint}")))?
        as *mut objc2::runtime::AnyObject;
    if ns.is_null() {
        return Err(CmdError::new("io", format!("本应用窗口尚未就绪，{hint}")));
    }
    let number: isize = unsafe { objc2::msg_send![&*ns, windowNumber] };
    if number <= 0 || u32::try_from(number).is_err() {
        return Err(CmdError::new("io", format!("本应用窗口号无效，{hint}")));
    }
    let st = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-x")
        .arg("-o")
        .arg(format!("-l{number}"))
        .arg(&p)
        .status()
        .map_err(|e| CmdError::new("io", format!("无法启动窗口截图（{e}），{hint}")))?;
    if !st.success() || !p.is_file() {
        return Err(CmdError::new(
            "io",
            format!("窗口截图失败（{st}），{hint}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(debug_assertions, feature = "shots", target_os = "macos"))]
    #[test]
    fn hidden_snapshot_stays_inside_test_directories() {
        use std::os::unix::fs::symlink;
        let work = tempfile::tempdir().unwrap();
        let home = work.path().join("home");
        let data = home.join("data");
        let shots = work.path().join("shots");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir(&shots).unwrap();
        let output = shots.join("任意名称.png");
        assert!(hidden_snapshot_path(&home, &data, &output).is_some());
        assert!(hidden_snapshot_path(&home, &data, &data.join("frame.png")).is_some());
        assert!(hidden_snapshot_path(&PathBuf::from("home"), &data, &output).is_none());
        assert!(hidden_snapshot_path(&home, &PathBuf::from("data"), &output).is_none());
        assert!(hidden_snapshot_path(&home, &shots, &output).is_none());
        assert!(hidden_snapshot_path(&home, &data, &home.join("../outside.png")).is_none());
        symlink(work.path(), home.join("link")).unwrap();
        assert!(hidden_snapshot_path(&home, &data, &home.join("link/outside.png")).is_none());
        symlink(work.path().join("outside.png"), &output).unwrap();
        assert!(hidden_snapshot_path(&home, &data, &output).is_none());
    }

    #[test]
    fn folder_preview_allows_only_selected_regular_media() {
        let tmp = tempfile::Builder::new().prefix("yx-preview-").tempdir().unwrap();
        let dir = tmp.path().join("picked");
        std::fs::create_dir(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let file = dir.join("clip.mp4");
        let sibling = tmp.path().join("other.mp4");
        let text = dir.join("note.txt");
        for p in [&file, &sibling, &text] { std::fs::write(p, b"example").unwrap(); }
        assert_eq!(picked_media(&file, Some(&root)), Some(file.canonicalize().unwrap()));
        assert!(picked_media(&sibling, Some(&root)).is_none());
        assert!(picked_media(&dir.join("../other.mp4"), Some(&root)).is_none());
        assert!(picked_media(&text, None).is_none());
        assert!(picked_media(&dir, None).is_none());
        #[cfg(unix)]
        {
            let link = dir.join("linked.mp4");
            std::os::unix::fs::symlink(sibling, &link).unwrap();
            assert!(picked_media(&link, None).is_none());
            let linked_dir = tmp.path().join("other-dir");
            std::os::unix::fs::symlink(&dir, &linked_dir).unwrap();
            assert!(picked_media(&linked_dir.join("clip.mp4"), None).is_none());
        }
    }

    #[test]
    fn masked_replace_picks_only_real_video() {
        let t = tempfile::Builder::new().prefix("yx-pick-video-").tempdir().unwrap();
        let store = Arc::new(crate::projects::Store::new(t.path().join("P"), t.path().join("T")));
        let id = store.create(None, crate::new_project).unwrap().id;
        let m = crate::media::Media::new(store, t.path().join("cache"), Some(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/binaries"))));
        assert!(VIDEO_PICK.iter().all(|e| MEDIA_EXT.contains(e)));
        let Ok(tools) = m.tools() else { return };
        let ff = |args: &str, out: &std::path::Path| assert!(std::process::Command::new(&tools.ffmpeg).args(args.split(' ')).arg(out).status().unwrap().success());
        let (clip, photo, fake) = (t.path().join("新.mp4"), t.path().join("照片.png"), t.path().join("照片.mp4"));
        ff("-v error -f lavfi -i testsrc=size=64x48:rate=25:duration=0.4 -pix_fmt yuv420p", &clip);
        ff("-v error -f lavfi -i color=red:size=64x48 -frames:v 1", &photo);
        std::fs::copy(&photo, &fake).unwrap();
        let one = |p: &std::path::Path| vec![p.display().to_string()];
        picked_video(&m, &one(&clip)).unwrap();
        for bad in [one(&photo), one(&fake), [one(&clip), one(&clip)].concat(), vec![]] {
            assert_eq!(picked_video(&m, &bad).unwrap_err().code, "invalid", "{bad:?}");
        }
        assert!(m.list(&id).unwrap().is_empty(), "只看不导入");
    }

    #[test]
    fn try_file_only_inside_try_folder() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("草稿");
        std::fs::create_dir_all(d.join(".yunxin/try")).unwrap();
        std::fs::write(d.join(".yunxin/try/c1-off.wav"), b"RIFF").unwrap();
        std::fs::write(d.join("project.yxproj"), b"{}").unwrap();
        let out = |f: std::path::PathBuf| json!({ "lines": [], "data": { "file": f } });
        assert!(try_file(&d, &out(d.join(".yunxin/try/c1-off.wav"))).is_some());
        assert!(try_file(&d, &out(d.join(".yunxin/try/../../project.yxproj"))).is_none());
        assert!(try_file(&d, &out(d.join("project.yxproj"))).is_none());
        assert!(try_file(&d, &out(d.join(".yunxin/try/没有.wav"))).is_none());
        assert!(try_file(&d, &json!({ "data": {} })).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn clone_voice_settings_use_local_model() {
        let t = tempfile::tempdir().unwrap();
        let (home, lib) = (t.path().join("voice-model"), t.path().join("声音库"));
        std::fs::create_dir_all(home.join(".venv/bin")).unwrap();
        std::fs::write(home.join("voice.py"), "").unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("老板.wav"), "").unwrap();
        let tone: Vec<f32> = (0..19_200).map(|i| 0.3 * (i as f32 * 220.0 * std::f32::consts::TAU / 24_000.0).sin()).collect();
        std::fs::write(t.path().join("tone.wav"), yunxin_ai::tts::wav::encode(&tone)).unwrap();
        let py = home.join(".venv/bin/python");
        std::fs::write(&py, format!("#!/bin/sh\nout=$(plutil -extract out raw -o - \"$2\"); n=$(plutil -extract lines raw -o - \"$2\")\necho \"@@ready\" >&2\ni=0\nwhile [ $i -lt $n ]; do cp \"{}\" \"$out/$i.wav\"; echo \"@@ok $i 1\" >&2; i=$((i+1)); done\n", t.path().join("tone.wav").display())).unwrap();
        std::fs::set_permissions(&py, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let d = t.path();
        let a = App::new(crate::dirs::Dirs::new(d.join("d"), d.join("c"), &d.join("m")), d.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let folders = json!({ "cloneVoice": { "home": home, "voices": lib } });
        a.settings.set(&folders).unwrap();
        let has_voice = || a.sessions.speaker_now().unwrap().voices().unwrap().iter().any(|v| v["id"] == "lib:老板.wav");
        assert!(!has_voice());
        a.settings.set(&json!({"localVoice": {"home": home, "voices": lib}})).unwrap();
        assert!(!has_voice());
        a.settings.set(&json!({"localVoice": {"home": home, "voices": lib, "enabled": true}})).unwrap();
        let v = a.sessions.speaker_now().unwrap().voices().unwrap();
        assert_eq!((v[0]["id"].as_str(), v[0]["name"].as_str()), (Some("lib:老板.wav"), Some("老板（真人声）")), "{v:?}");
        let id = a.store.create(Some("克隆"), crate::new_project).unwrap().id;
        let (rep, c) = a
            .sessions
            .with(&id, By::Ui, |s| Ok(s.make_voice_with("第一句好了。", Some("lib:老板.wav"), None, false, false, &yunxin_core::Reporter::silent())?))
            .unwrap();
        assert_eq!(rep.data["engine"], "index", "{:?}", rep.lines);
        a.settings.set(&json!({"localVoice": {"home": null}})).unwrap();
        assert!(!has_voice());
        assert_eq!(a.settings.view()["cloneVoice"], folders["cloneVoice"]);
        assert!(c.project.tracks.iter().any(|t| t.clips.iter().any(|x| matches!(&x.source, yunxin_core::Source::Audio { .. }))), "配音放上了");
    }

    #[test]
    fn loop_range_defaults_and_clamps() {
        assert_eq!(loop_range(false, Some(1), Some(2), 10), None);
        assert_eq!(loop_range(true, None, None, 10), Some((0, 10)));
        assert_eq!(loop_range(true, Some(3), Some(99), 10), Some((3, 10)));
        assert_eq!(loop_range(true, Some(5), Some(5), 10), None);
    }

    #[test]
    fn picked_file_is_copied_into_assets() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let a = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let id = a.store.create(Some("调色"), crate::new_project).unwrap().id;
        let lut = t.path().join("暖色.CUBE");
        std::fs::write(&lut, b"LUT_3D_SIZE 2").unwrap();
        let k = vec!["cube".to_string()];
        assert_eq!(a.adopt_file(&id, &lut, &k).unwrap(), "assets/暖色.CUBE");
        assert_eq!(a.adopt_file(&id, &lut, &k).unwrap(), "assets/暖色 (2).CUBE");
        assert!(a.store.dir(&id).unwrap().join("assets/暖色.CUBE").is_file());
        assert_eq!(a.adopt_file(&id, &t.path().join("x.png"), &k).unwrap_err().code, "invalid");
    }

    #[test]
    fn cover_size_from_platform_or_numbers() {
        assert_eq!(cover_size(None, None, None).unwrap(), None);
        assert_eq!(cover_size(Some("xiaohongshu"), None, None).unwrap(), Some((1080, 1440)));
        assert_eq!(cover_size(Some("bilibili"), None, None).unwrap(), Some((1920, 1080)));
        assert_eq!(cover_size(None, Some(800), Some(600)).unwrap(), Some((800, 600)));
        for bad in [cover_size(Some("weibo"), None, None), cover_size(Some("douyin"), Some(1), Some(1)), cover_size(None, Some(800), None), cover_size(None, Some(9999), Some(10))] {
            assert_eq!(bad.unwrap_err().code, "invalid");
        }
    }

    #[test]
    fn save_dialog_type_follows_extension() {
        assert_eq!(save_filter("a.SRT").0, "字幕");
        assert_eq!(save_filter("a.gif").0, "动图");
        assert_eq!(save_filter("草稿").0, "视频");
        for (name, ext) in [("a.xml", "xml"), ("a.fcpxml", "fcpxml"), ("a.otio", "otio"), ("a.webm", "webm"), ("a.pdf", "pdf"), ("a.pptx", "pptx"), ("a.zip", "zip")] {
            assert_eq!(save_filter(name).1, [ext], "{name}");
        }
    }

    #[test]
    fn cover_export_avoids_unapproved_overwrite_and_rejects_symlinks() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let a = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let id = a.store.create(Some("封面保护"), crate::new_project).unwrap().id;
        let op: Op = serde_json::from_value(json!({
            "op": "add_clip",
            "track": "t1",
            "clip": { "id": "c1", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "solid", "color": "#2266cc" } }
        })).unwrap();
        a.sessions.apply(&id, &[op], By::Ui).unwrap();

        let target = t.path().join("cover.png");
        std::fs::write(&target, b"keep-me").unwrap();
        let saved = a
            .export_cover(&id, Some(0), (None, None, None), target.to_str(), Some((160, 90)))
            .unwrap();
        assert_ne!(PathBuf::from(&saved), target);
        assert_eq!(std::fs::read(&target).unwrap(), b"keep-me");
        assert!(PathBuf::from(&saved).is_file());

        a.approve_save_path(&target);
        let overwritten = a
            .export_cover(&id, Some(0), (None, None, None), target.to_str(), Some((160, 90)))
            .unwrap();
        assert_eq!(PathBuf::from(&overwritten), target);
        assert_ne!(std::fs::read(&target).unwrap(), b"keep-me");

        let again = a
            .export_cover(&id, Some(0), (None, None, None), target.to_str(), Some((160, 90)))
            .unwrap();
        assert_ne!(PathBuf::from(&again), target);

        #[cfg(unix)]
        {
            let link = t.path().join("cover-link.png");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            a.approve_save_path(&link);
            assert!(a.export_cover(&id, Some(0), (None, None, None), link.to_str(), Some((160, 90))).is_err());
        }
    }

    #[test]
    fn cover_of_refuses_raw_fallback_and_stale_cache_for_masked_drafts() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let a = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let make_masked = |compound: bool, ok: bool, frames: Value| {
            let id = a.store.create(Some("打码草稿"), crate::new_project).unwrap().id;
            let dir = a.store.dir(&id).unwrap();
            std::fs::write(dir.join("raw.png"), b"png").unwrap();
            let mut doc = a.store.read(&id).unwrap();
            let leaf = json!({
                "id": "c1",
                "start": 0,
                "src_in": 0,
                "src_out": 1_000_000,
                "source": { "type": "image", "path": "raw.png" },
                "face_mask": { "from": 0, "fps": 30.0, "cell": 0.05, "frames": frames, "ok": ok, "faces": true }
            });
            doc["tracks"][0]["clips"] = if compound {
                json!([{
                    "id": "wrap",
                    "start": 0,
                    "src_in": 0,
                    "src_out": 1_000_000,
                    "source": { "type": "compound", "tracks": [{ "id": "in1", "kind": "video", "clips": [leaf] }] }
                }])
            } else {
                json!([leaf])
            };
            a.store.write(&id, &doc).unwrap();
            a.store.info(&id).unwrap()
        };
        let direct = make_masked(false, true, json!([[]]));
        assert_eq!(cover_of(&a, &direct), None);
        let nested = make_masked(true, true, json!([[]]));
        assert_eq!(cover_of(&a, &nested), None);
        let incomplete = make_masked(false, false, json!([]));
        let covers = a.dirs.cache.join("covers");
        std::fs::create_dir_all(&covers).unwrap();
        let stale = covers.join(format!("{}-{}.png", incomplete.id, incomplete.modified_at));
        std::fs::write(&stale, b"stale").unwrap();
        if let Ok(tools) = yunxin_media::Tools::locate(None) {
            if let Ok(pv) = crate::preview::Preview::new(Arc::new(|_: &str, _| {}), tools, &[]) {
                let _ = a.preview.set(Arc::new(pv));
                assert_eq!(cover_of(&a, &incomplete), None);
                assert!(!stale.exists());
                let nested_incomplete = make_masked(true, true, json!([]));
                let nested_stale = covers.join(format!("{}-{}.png", nested_incomplete.id, nested_incomplete.modified_at));
                std::fs::write(&nested_stale, b"stale").unwrap();
                assert_eq!(cover_of(&a, &nested_incomplete), None);
                assert!(!nested_stale.exists());
            }
        }
    }
}
