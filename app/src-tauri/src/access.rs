
use crate::error::{CmdError, Res};
use crate::App;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const AI_FOLDERS: &str = "ai-folders.json";

static SCOPE: OnceLock<tauri::scope::fs::Scope> = OnceLock::new();

pub fn init(scope: tauri::scope::fs::Scope, app: &App) {
    let _ = SCOPE.set(scope);
    allow_roots(app);
}

pub fn allow_roots(app: &App) {
    let Some(scope) = SCOPE.get() else { return };
    for d in roots(app) {
        let _ = scope.allow_directory(&d, true);
    }
}

fn roots(app: &App) -> Vec<PathBuf> {
    vec![
        app.dirs.cache.clone(),
        app.store.root(),
        app.store.trash_root(),
        app.library.root().to_path_buf(),
        crate::models::font_dir(app.models.store()),
    ]
}

fn media_file(p: &Path) -> Option<PathBuf> {
    if !p.is_absolute() || !crate::media::is_media(p) {
        return None;
    }
    let real = std::fs::canonicalize(p).ok()?;
    let hidden = real.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
    (real.is_file() && crate::media::is_media(&real) && !hidden).then_some(real)
}

pub fn allow<P: AsRef<Path>>(files: impl IntoIterator<Item = P>) {
    let Some(scope) = SCOPE.get() else { return };
    for f in files {
        if let Some(real) = media_file(f.as_ref()) {
            let _ = scope.allow_file(&real);
        }
    }
}

pub fn allow_project(app: &App, id: &str) {
    if SCOPE.get().is_some() {
        allow(project_files(app, id));
    }
}

pub fn allow_project_later(app: std::sync::Arc<App>, id: String) {
    if SCOPE.get().is_some() {
        std::thread::spawn(move || allow_project(&app, &id));
    }
}

pub(crate) fn project_files(app: &App, id: &str) -> Vec<PathBuf> {
    let Ok(dir) = app.store.dir(id) else { return vec![] };
    let mut out = Vec::new();
    if let Ok(mut doc) = app.store.read(id) {
        crate::pack::each_resource(&mut doc, "", &mut |s| {
            out.push(dir.join(s));
            None
        });
    }
    for m in app.media.list(id).unwrap_or_default() {
        out.push(PathBuf::from(m.path));
        out.extend(m.from.map(PathBuf::from));
    }
    out
}


pub fn ai_folders(app: &App) -> Vec<String> {
    std::fs::read(app.dirs.data.join(AI_FOLDERS))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(app: &App, list: &[String]) -> Res<Vec<String>> {
    crate::dirs::write_atomic(&app.dirs.data.join(AI_FOLDERS), &serde_json::to_vec_pretty(list)?)?;
    Ok(list.to_vec())
}

pub fn add_ai_folder(app: &App, folder: &Path) -> Res<Vec<String>> {
    let real = crate::media::visible_path(folder)
        .filter(|p| p.is_dir())
        .ok_or_else(|| CmdError::invalid(crate::lang::tr("请选一个能打开的、不是隐藏的文件夹（不能是链接）", "Pick a folder that can be opened, is not hidden and is not a link")))?;
    let home = std::env::var_os("HOME").map(PathBuf::from).and_then(|h| h.canonicalize().ok());
    if too_broad(&real, home.as_deref()) {
        return Err(CmdError::invalid(crate::lang::tr(
            "这个文件夹太大了（整个主目录或整块系统盘），请选放素材的那个文件夹",
            "This folder is too broad (the whole home folder or system disk). Pick the folder that holds the media",
        )));
    }
    let mut list = ai_folders(app);
    let s = real.display().to_string();
    if !list.contains(&s) {
        list.push(s);
    }
    save(app, &list)
}

fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        a.canonicalize().ok().is_some_and(|x| b.canonicalize().ok().as_deref() == Some(x.as_path()))
    }
}

fn too_broad(real: &Path, home: Option<&Path>) -> bool {
    if real.parent().is_none() || real.starts_with("/System") {
        return true;
    }
    let Some(home) = home else { return false };
    if home.ancestors().any(|up| home.strip_prefix(up).is_ok_and(|rel| same_file(&real.join(rel), home))) {
        return true;
    }
    let library = home.join("Library");
    let icloud = library.join("Mobile Documents/com~apple~CloudDocs");
    real.ancestors().any(|up| same_file(up, &library)) && !real.ancestors().any(|up| same_file(up, &icloud))
}

pub fn remove_ai_folder(app: &App, folder: &str) -> Res<Vec<String>> {
    let mut list = ai_folders(app);
    list.retain(|f| f != folder);
    save(app, &list)
}

pub fn ai_may_read(app: &App, project: &str, file: &str) -> Result<(), String> {
    let p = Path::new(file.trim());
    if !p.is_absolute() {
        return Ok(());
    }
    let denied = || {
        Err(format!(
            "「{}」不在素材栏里，AI 不能直接拿电脑上的文件。请用户把它导入素材栏，或者打开「设置 → 连接 AI → AI 能用的文件夹」把它所在的文件夹加进去，然后再说一遍",
            p.display()
        ))
    };
    let Ok(real) = std::fs::canonicalize(p) else { return denied() };
    if app.store.dir(project).ok().and_then(|d| d.canonicalize().ok()).is_some_and(|d| real.starts_with(d)) {
        return Ok(());
    }
    if ai_folders(app).iter().any(|f| real.starts_with(f)) {
        return Ok(());
    }
    if project_files(app, project).iter().any(|f| f.canonicalize().ok().as_ref() == Some(&real)) {
        return Ok(());
    }
    denied()
}
