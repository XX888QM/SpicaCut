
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    fn app(t: &Path) -> App {
        let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
    }

    #[test]
    fn move_carries_snapshot_only_drafts_and_rebases_their_media() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let draft = a.store.create(Some("历史草稿"), crate::new_project).unwrap();
        let dir = Path::new(&draft.dir);
        let file = dir.join(PROJECT_FILE);
        let mut project = yunxin_core::Project::load(&file).unwrap();
        project.meta.insert("path".into(), dir.join("a.mp4").display().to_string());
        std::fs::write(dir.join("a.mp4"), b"media").unwrap();
        let snap = crate::history::save(dir, &project, "手动存的", true, 1_700_000_000_000).unwrap().unwrap();
        std::fs::remove_file(file).unwrap();
        let moved = move_to(&a, t.path().join("moved").to_str().unwrap()).unwrap();
        assert_eq!(moved.drafts, 1);
        let target = a.store.dir(&draft.id).unwrap();
        assert_eq!(a.store.list()[0].name, "历史草稿");
        let snapshot = |dir: &Path| crate::history::load(&crate::history::dir_of(dir).join(format!("{snap}.json"))).unwrap().3;
        assert_eq!(snapshot(dir), project);
        assert_eq!(snapshot(&target).meta["path"], target.join("a.mp4").display().to_string());
        assert_eq!(std::fs::read(target.join("a.mp4")).unwrap(), b"media");
    }

    #[test]
    fn pending_edit_cannot_be_missed_while_collecting_the_move_list() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.begin().unwrap();
        let target = t.path().join("moved");
        assert_eq!(move_to(&a, target.to_str().unwrap()).unwrap_err().code, "busy");
        a.sessions.open(&d.id).unwrap();
        a.sessions.rename(&d.id, "第一次保存").unwrap();
        assert!(!a.sessions.finish_start(&d.id).unwrap());
        assert_eq!(move_to(&a, target.to_str().unwrap()).unwrap().drafts, 1);
        assert_eq!(a.store.info(&d.id).unwrap().name, "第一次保存");
    }

    #[test]
    fn move_refuses_a_projects_folder_holding_other_things() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        a.store.create(Some("探店"), crate::new_project).unwrap();
        let home = t.path().join("我的主目录");
        std::fs::create_dir_all(home.join("Projects/写代码")).unwrap();
        std::fs::write(home.join("Projects/写代码/main.rs"), b"fn main() {}").unwrap();
        let no = move_to(&a, home.to_str().unwrap()).unwrap_err();
        assert!(no.code == "invalid" && no.message.contains("Projects"), "{no:?}");
        assert!(!a.store.root().starts_with(&home), "没换过去");
        let old = t.path().join("以前搬过的");
        std::fs::create_dir_all(old.join("Projects/p1/assets")).unwrap();
        std::fs::write(old.join("Projects/p1").join(PROJECT_FILE), b"{}").unwrap();
        std::fs::write(old.join("Projects/.DS_Store"), b"").unwrap();
        assert!(only_drafts(&old.join("Projects")) && only_drafts(&t.path().join("没有的")));
        assert!(!only_drafts(&home.join("Projects")));
        assert_eq!(move_to(&a, t.path().join("空的").to_str().unwrap()).unwrap().drafts, 1);
    }

    #[test]
    fn move_copies_checks_rebases_then_switches() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.create(Some("探店"), crate::new_project).unwrap();
        let gone = a.store.create(Some("删了的"), crate::new_project).unwrap();
        a.store.delete(&gone.id).unwrap();
        let old = PathBuf::from(&d.dir);
        let inside = old.join("assets/录音.m4a");
        std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
        std::fs::write(&inside, vec![1u8; 4000]).unwrap();
        let outside = t.path().join("外面/镜头.mp4");
        std::fs::write(old.join("media.json"), serde_json::to_vec(&json!([{ "path": inside }, { "path": outside }])).unwrap()).unwrap();

        let i = info(&a);
        assert_eq!(i.drafts[0].name, "探店");
        assert!(i.drafts[0].size >= 4000 && i.free.is_some() && i.trash > 0, "{i:?}");

        assert_eq!(move_to(&a, "相对").unwrap_err().code, "invalid");
        assert_eq!(move_to(&a, old.join("里面").to_str().unwrap()).unwrap_err().code, "invalid");
        let to = t.path().join("外接盘/云鑫");
        let m = move_to(&a, to.to_str().unwrap()).unwrap();
        assert_eq!((m.drafts, m.left.len()), (2, 2));
        assert_eq!(a.store.root(), to.join("Projects"));
        assert!(old.join(PROJECT_FILE).is_file(), "旧的保留");
        let new_dir = a.store.dir(&d.id).unwrap();
        assert_eq!(std::fs::read(new_dir.join("assets/录音.m4a")).unwrap().len(), 4000);
        let bin: Value = serde_json::from_slice(&std::fs::read(new_dir.join("media.json")).unwrap()).unwrap();
        assert_eq!(bin[0]["path"], json!(new_dir.join("assets/录音.m4a")));
        assert_eq!(bin[1]["path"], json!(outside), "外面的素材路径不动");
        assert_eq!(a.store.list().len(), 1);
        assert_eq!(a.store.trash_list()[0].info.name, "删了的");
        assert!(a.store.create(Some("新建的"), crate::new_project).unwrap().dir.starts_with(to.to_str().unwrap()));

        drop(a);
        let b = app(t.path());
        apply_saved(&b);
        assert_eq!(b.store.root(), to.join("Projects"));
        assert_eq!(b.store.list().len(), 2);
    }

    #[test]
    fn move_refuses_cache_links_and_live_editors() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.create(Some("继续编辑"), crate::new_project).unwrap();
        for dst in [
            a.dirs.data.clone(),
            a.dirs.data.join("sub"),
            a.dirs.cache.join("thumbs"),
            a.dirs.data.join("models/packs"),
            t.path().join(".movie.yx-parts/0"),
        ] {
            assert_eq!(move_to(&a, dst.to_str().unwrap()).unwrap_err().code, "invalid");
        }
        #[cfg(unix)]
        {
            let link = t.path().join("cache-link");
            std::os::unix::fs::symlink(&a.dirs.cache, &link).unwrap();
            assert_eq!(move_to(&a, link.to_str().unwrap()).unwrap_err().code, "invalid");
        }
        a.sessions.open(&d.id).unwrap();
        let target = t.path().join("new");
        a.sessions.with(&d.id, crate::editor::By::Ui, |_| {
            assert_eq!(move_to(&a, target.to_str().unwrap()).unwrap_err().code, "busy");
            Ok(())
        }).unwrap();
        assert!(Path::new(&d.dir).join(PROJECT_FILE).is_file());
        move_to(&a, target.to_str().unwrap()).unwrap();
        assert!(a.sessions.current().is_none());
        assert!(a.store.info(&d.id).unwrap().dir.starts_with(target.to_str().unwrap()));
    }

    #[test]
    fn move_rebases_cross_draft_links_and_rejects_nested_destination() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.create(Some("素材"), crate::new_project).unwrap();
        let other = a.store.create(Some("引用"), crate::new_project).unwrap();
        let path = Path::new(&d.dir).join("x.mp4");
        std::fs::write(&path, [1]).unwrap();
        std::fs::write(Path::new(&other.dir).join("media.json"), serde_json::to_vec(&json!([{ "path": path }])).unwrap()).unwrap();
        #[cfg(unix)]
        {
            let link = t.path().join("link");
            std::os::unix::fs::symlink(&d.dir, &link).unwrap();
            assert!(move_to(&a, link.to_str().unwrap()).is_err());
            assert!(path.is_file());
        }
        let to = t.path().join("硬盘");
        move_to(&a, to.to_str().unwrap()).unwrap();
        let bin: Value = serde_json::from_slice(&std::fs::read(a.store.dir(&other.id).unwrap().join("media.json")).unwrap()).unwrap();
        assert_eq!(bin[0]["path"], json!(a.store.dir(&d.id).unwrap().join("x.mp4")));
    }

    #[test]
    fn failed_move_leaves_everything_as_it_was() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.create(Some("探店"), crate::new_project).unwrap();
        let to = t.path().join("新家");
        std::fs::create_dir_all(to.join("Projects").join(&d.id)).unwrap();
        assert_eq!(move_to(&a, to.to_str().unwrap()).unwrap_err().code, "invalid");
        assert_eq!(a.store.root(), PathBuf::from(&d.dir).parent().unwrap());
        assert!(a.settings.load().storage.home.is_none());
        assert!(PathBuf::from(&d.dir).join(PROJECT_FILE).is_file());

        let to2 = t.path().join("新家2");
        std::fs::write(PathBuf::from(&d.dir).join("大.bin"), vec![0u8; 10]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let f = PathBuf::from(&d.dir).join("大.bin");
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
            let e = move_to(&a, to2.to_str().unwrap()).unwrap_err();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(e.code, "io", "{e:?}");
            assert!(!to2.join("Projects").join(&d.id).exists(), "新地方不留半截");
            assert!(a.settings.load().storage.home.is_none());
            assert!(PathBuf::from(&d.dir).join(PROJECT_FILE).is_file());
        }
    }
}

#[cfg(test)]
mod props_shell_data {
    use super::*;
    use serde_json::json;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
        fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
            &v[self.below(v.len() as u64) as usize]
        }
    }

    fn strings(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
            Value::Object(o) => o.values().for_each(|x| strings(x, out)),
            _ => {}
        }
    }

    #[test]
    fn rebasing_only_rewrites_paths_under_the_old_folder() {
        let from = "/Users/a/Movies/云鑫剪辑/Projects";
        let to = "/Volumes/外接盘/云鑫/Projects";
        let pieces = [
            from.to_string(), format!("{from}/p1/a.mp4"), format!("{from}2/p1/a.mp4"), format!("{from}.bak"), format!("x{from}/a"),
            format!("/other{from}"), format!("{from}//b"), "assets/a.mp4".into(), String::new(), to.into(), format!("{to}/p1"), "门店".into(),
        ];
        let mut r = Rng::new(141);
        for case in 0..20_000 {
            let mut v = json!([]);
            for _ in 0..1 + r.below(6) {
                let s = r.pick(&pieces).clone();
                let node = match r.below(3) {
                    0 => json!(s),
                    1 => json!({ "path": s, "n": 3 }),
                    _ => json!({ "a": [s, 1, null] }),
                };
                v.as_array_mut().unwrap().push(node);
            }
            let mut before = Vec::new();
            strings(&v, &mut before);
            let mut after_v = v.clone();
            let changed = rebase(&mut after_v, from, to);
            let mut after = Vec::new();
            strings(&after_v, &mut after);
            let input = format!("第 {case} 组：{v}");
            assert_eq!(before.len(), after.len(), "{input}");
            let mut any = false;
            for (b, a) in before.iter().zip(&after) {
                let under = b == from || b.starts_with(&format!("{from}/"));
                if under {
                    any = true;
                    assert_eq!(*a, format!("{to}{}", &b[from.len()..]), "{input}");
                } else {
                    assert_eq!(a, b, "{input}：不该动的 {b:?} 被改了");
                }
            }
            assert_eq!(changed, any, "{input}");
            let mut twice = after_v.clone();
            assert!(!rebase(&mut twice, from, to) && twice == after_v, "{input}：改第二遍还在改");
        }
    }
}
