
use crate::error::{CmdError, Res};
use crate::projects::PROJECT_FILE;
use crate::App;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
pub struct DraftSize {
    pub id: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub projects_dir: String,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub drafts: Vec<DraftSize>,
    pub trash: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Moved {
    pub projects_dir: String,
    pub drafts: usize,
    pub bytes: u64,
    pub left: Vec<String>,
}

fn layout(home: &Path) -> (PathBuf, PathBuf) {
    (home.join("Projects"), home.join("最近删除"))
}

fn check_home(app: &App, home: &Path) -> Res<()> {
    let chosen = home.canonicalize()?;
    let (p, t) = layout(home);
    if p.is_symlink() || t.is_symlink()
        || chosen.starts_with(app.dirs.data.canonicalize()?)
        || chosen.starts_with(app.dirs.cache.canonicalize()?)
        || chosen.starts_with(app.models.store().root().canonicalize()?)
        || chosen.starts_with(app.store.root().canonicalize()?)
        || chosen.starts_with(app.store.trash_root().canonicalize()?)
        || chosen.components().any(|c| {
            let n = c.as_os_str().to_string_lossy();
            n.ends_with(".yx-parts") || n.contains(".yx-parts-") || n.ends_with(".part")
        })
    {
        return Err(CmdError::invalid("不能把草稿放在缓存、模型、导出临时目录或已有草稿目录中"));
    }
    Ok(())
}

fn only_drafts(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(rd) => rd.flatten().all(|e| e.file_name().to_string_lossy().starts_with('.') || e.path().join(PROJECT_FILE).is_file()),
    }
}

pub fn apply_saved(app: &App) {
    let Some(home) = app.settings.load().storage.home.filter(|h| !h.is_empty()) else { return };
    let (p, t) = layout(Path::new(&home));
    if p.is_absolute() && p.is_dir() && check_home(app, Path::new(&home)).is_ok() {
        let _ = std::fs::create_dir_all(&t);
        app.store.set_roots(p, t);
    } else {
        crate::diag::line("出错", &format!("设置里草稿放在 {home}，那里找不到（外接盘没插？），这次先用默认的地方"));
    }
}

pub fn info(app: &App) -> Info {
    let root = app.store.root();
    let mut drafts: Vec<DraftSize> = app
        .store
        .list()
        .into_iter()
        .map(|d| DraftSize { size: crate::cache::size(Path::new(&d.dir)), id: d.id, name: d.name })
        .collect();
    drafts.sort_by(|a, b| b.size.cmp(&a.size));
    Info {
        free: fs4::available_space(&root).ok(),
        total: fs4::total_space(&root).ok(),
        projects_dir: root.display().to_string(),
        drafts,
        trash: crate::cache::size(&app.store.trash_root()),
    }
}

fn files(dir: &Path) -> Res<Vec<(PathBuf, u64)>> {
    fn walk(base: &Path, d: &Path, out: &mut Vec<(PathBuf, u64)>) -> Res<()> {
        for e in std::fs::read_dir(d)? {
            let p = e?.path();
            let m = std::fs::symlink_metadata(&p)?;
            let rel = p.strip_prefix(base).unwrap_or(&p).to_path_buf();
            if m.is_dir() {
                walk(base, &p, out)?;
            } else {
                out.push((rel, if m.is_symlink() { 0 } else { m.len() }));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn rebase(v: &mut Value, from: &str, to: &str) -> bool {
    match v {
        Value::String(s) if s == from || s.starts_with(&format!("{from}/")) => {
            *s = format!("{to}{}", &s[from.len()..]);
            true
        }
        Value::Array(a) => a.iter_mut().fold(false, |c, x| rebase(x, from, to) | c),
        Value::Object(o) => o.values_mut().fold(false, |c, x| rebase(x, from, to) | c),
        _ => false,
    }
}

pub(crate) fn rebase_draft(new_dir: &Path, roots: &[(&Path, &Path)]) -> Res<()> {
    rebase_files(new_dir, roots, false).map(|_| ())
}

pub(crate) fn rebase_files(new_dir: &Path, roots: &[(&Path, &Path)], recovering: bool) -> Res<usize> {
    let mut skipped = 0;
    for (rel, _) in files(new_dir)? {
        if rel.extension().and_then(|e| e.to_str()) != Some("json") && rel.as_os_str() != PROJECT_FILE {
            continue;
        }
        let f = new_dir.join(&rel);
        if f.is_symlink() { continue; }
        let mut v: Value = match yunxin_core::io::read_json(std::fs::read(&f)?) {
            Ok(v) => v,
            Err(_) if recovering && rel.starts_with(".yunxin") => {
                std::fs::remove_file(&f)?;
                skipped += 1;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let mut changed = false;
        for (from, to) in roots {
            changed |= rebase(&mut v, &from.to_string_lossy(), &to.to_string_lossy());
        }
        if changed {
            crate::dirs::write_atomic(&f, &serde_json::to_vec_pretty(&v)?)?;
        }
    }
    Ok(skipped)
}

pub fn move_to(app: &App, home: &str) -> Res<Moved> {
    let home = Path::new(home);
    if !home.is_absolute() {
        return Err(CmdError::invalid("要选一个文件夹"));
    }
    let _changing = app.store.changing()?;
    let (old_p, old_t) = (app.store.root(), app.store.trash_root());
    let (new_p, new_t) = layout(home);
    if new_p == old_p {
        return Err(CmdError::invalid("草稿已经放在这里了"));
    }
    if new_p.starts_with(&old_p) || new_p.starts_with(&old_t) || old_p.starts_with(&new_p) || old_t.starts_with(&new_p) {
        return Err(CmdError::invalid("不能搬进现在的草稿文件夹里面，也不能搬到它外面那一层；换一个别的文件夹"));
    }
    std::fs::create_dir_all(home)?;
    check_home(app, home)?;
    if !only_drafts(&new_p) || !only_drafts(&new_t) {
        return Err(CmdError::invalid(format!(
            "{} 下面已经有放着别的东西的「Projects」或「最近删除」文件夹（比如选了主目录）。草稿文件夹会整个给软件界面显示用，换一个文件夹，或者新建一个空文件夹再选",
            home.display()
        )));
    }
    let running = app.settled(None);
    if !running.is_empty() || app.exports.jobs().iter().any(|j| j.state == "running") {
        return Err(CmdError::busy("有功能正在跑或者正在导出，等它做完再搬"));
    }
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    let _bin = app.media.lock();
    if app.store.has_blank() {
        return Err(CmdError::busy("请先回到首页，等草稿保存后再更换位置"));
    }
    for from in app.store.all_dirs()? {
        let to = if from.starts_with(&old_p) { &new_p } else { &new_t };
        let dst = to.join(from.file_name().unwrap());
        if dst.try_exists()? || dst.is_symlink() {
            return Err(CmdError::invalid(format!("新地方已经有一个同名的草稿文件夹：{}，换一个空的文件夹", dst.display())));
        }
        moves.push((from, dst));
    }
    std::fs::create_dir_all(&new_p).map_err(|e| CmdError::new("io", format!("那里建不了文件夹：{e}")))?;
    std::fs::create_dir_all(&new_t)?;
    let need: u64 = moves.iter().map(|(f, _)| crate::cache::size(f)).sum();
    if let Ok(free) = fs4::available_space(&new_p) {
        if free < need {
            return Err(CmdError::invalid(format!("那块硬盘不够：要 {} MB，只剩 {} MB", need >> 20, free >> 20)));
        }
    }
    let _sessions = crate::mep::transition(app, || app.sessions.pause_for_move())?;
    if let Some(pv) = app.preview.get() {
        if let Some(id) = pv.current() { pv.closed(&id); }
    }
    app.proxies.cancel(None);
    let mut made: Vec<&PathBuf> = Vec::new();
    let copied = moves.iter().try_for_each(|(from, to)| -> Res<()> {
        let want = files(from)?;
        std::fs::create_dir(to)?;
        made.push(to);
        crate::projects::copy_dir(from, to)?;
        if want != files(to)? || want != files(from)? {
            return Err(CmdError::new("io", format!("拷过去核对不上：{}，没搬（原来的没动）", from.display())));
        }
        rebase_draft(to, &[(&old_p, &new_p), (&old_t, &new_t)])
    });
    let switched = copied.and_then(|_| app.settings.set(&serde_json::json!({ "storage": { "home": home.display().to_string() } })).map(|_| ()));
    if let Err(e) = switched {
        for d in made {
            let _ = std::fs::remove_dir_all(d);
        }
        return Err(e);
    }
    app.store.set_roots(new_p.clone(), new_t);
    let left = moves.iter().map(|(from, _)| from.display().to_string()).collect();
    Ok(Moved { projects_dir: new_p.display().to_string(), drafts: moves.len(), bytes: need, left })
}
