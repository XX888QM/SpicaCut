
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
    fn ai_reads_only_what_the_user_put_in_or_allowed() {
        let tmp = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        let t = tmp.path().canonicalize().unwrap();
        let a = app(&t);
        let d = a.store.create(Some("草稿"), crate::new_project).unwrap();
        let shoot = t.join("外接盘/拍的");
        std::fs::create_dir_all(&shoot).unwrap();
        for f in ["已导入.mp4", "时间线上.jpg", "没导入.jpg"] {
            std::fs::write(shoot.join(f), b"x").unwrap();
        }
        let inside = Path::new(&d.dir).join("assets/里面.png");
        std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
        std::fs::write(&inside, b"x").unwrap();
        std::fs::write(Path::new(&d.dir).join("media.json"), serde_json::to_vec(&json!([{ "path": shoot.join("已导入.mp4"), "name": "已导入.mp4", "kind": "video", "hasAudio": false, "size": 1, "addedAt": 1 }])).unwrap()).unwrap();
        let mut doc = a.store.read(&d.id).unwrap();
        doc["tracks"][0]["clips"] = json!([{ "id": "c1", "start": 0, "src_in": 0, "src_out": 1000000, "source": { "type": "image", "path": shoot.join("时间线上.jpg") } }]);
        a.store.write(&d.id, &doc).unwrap();
        let s = |p: &Path| p.display().to_string();

        assert!(ai_may_read(&a, &d.id, "assets/里面.png").is_ok(), "相对草稿的由 MCP 那头管");
        assert!(ai_may_read(&a, &d.id, &s(&inside)).is_ok());
        assert!(ai_may_read(&a, &d.id, &s(&shoot.join("已导入.mp4"))).is_ok());
        assert!(ai_may_read(&a, &d.id, &s(&shoot.join("时间线上.jpg"))).is_ok());
        let no = ai_may_read(&a, &d.id, &s(&shoot.join("没导入.jpg"))).unwrap_err();
        assert!(no.contains("AI 能用的文件夹") && no.contains("导入素材栏"), "{no}");
        assert!(ai_may_read(&a, &d.id, &s(&t.join("没有这个.jpg"))).is_err());

        assert!(add_ai_folder(&a, &t.join("没有的文件夹")).is_err());
        assert!(add_ai_folder(&a, &shoot.join("没导入.jpg")).is_err(), "只收文件夹");
        assert!(add_ai_folder(&a, Path::new("/")).is_err(), "根目录太大");
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_dir()) {
            assert!(add_ai_folder(&a, &home).is_err(), "整个主目录太大");
        }
        let list = add_ai_folder(&a, &t.join("外接盘")).unwrap();
        assert_eq!(list, vec![s(&t.join("外接盘"))]);
        assert_eq!(add_ai_folder(&a, &t.join("外接盘")).unwrap().len(), 1, "不重复记");
        assert!(ai_may_read(&a, &d.id, &s(&shoot.join("没导入.jpg"))).is_ok(), "授权过的文件夹（含子文件夹）能用");
        assert!(ai_may_read(&a, &d.id, &s(&t.join("外接盘2/x.jpg"))).is_err());
        assert_eq!(ai_folders(&a), list, "记住了");
        assert!(remove_ai_folder(&a, &list[0]).unwrap().is_empty());
        assert!(ai_may_read(&a, &d.id, &s(&shoot.join("没导入.jpg"))).is_err(), "撤掉就不行了");
    }

    #[test]
    fn broad_folders_are_recognised_by_identity_not_spelling() {
        let tmp = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        let t = tmp.path().canonicalize().unwrap();
        let home = t.join("Users/me");
        let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs/拍的");
        for d in [&icloud, &home.join("Library/Preferences"), &home.join("Movies/素材")] {
            std::fs::create_dir_all(d).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&t, t.join("Data")).unwrap();
        let h = Some(home.as_path());
        for bad in [home.clone(), t.join("Users"), t.clone(), t.join("Data"), t.join("Data/Users/me"), home.join("Library"), home.join("Library/Preferences"), PathBuf::from("/"), PathBuf::from("/System/Volumes/Data")] {
            assert!(too_broad(&bad, h), "该拒没拒：{}", bad.display());
        }
        for good in [home.join("Movies/素材"), home.join("Movies"), icloud] {
            assert!(!too_broad(&good, h), "不该拒：{}", good.display());
        }
        if let Some(real_home) = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_dir()) {
            let a = app(&t);
            let data = Path::new("/System/Volumes/Data");
            let mut tries = vec![real_home.join("Library")];
            if data.is_dir() {
                tries.push(data.to_path_buf());
                tries.push(data.join(real_home.strip_prefix("/").unwrap()));
            }
            for p in tries.into_iter().filter(|p| p.is_dir()) {
                assert!(add_ai_folder(&a, &p).is_err(), "不该收：{}", p.display());
            }
            assert!(ai_folders(&a).is_empty());
        }
    }

    #[test]
    fn roots_cover_the_font_pack_but_not_the_data_folder() {
        let tmp = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        let a = app(tmp.path());
        let r = roots(&a);
        assert!(r.contains(&crate::models::font_dir(a.models.store())), "{r:?}");
        assert!(!r.iter().any(|d| a.dirs.data.starts_with(d)), "数据目录不能整个放开：{r:?}");
    }

    #[test]
    fn opening_a_draft_does_not_wait_for_media_checks() {
        let src = include_str!("commands.rs");
        let body = src.split("pub async fn project_open(").nth(1).and_then(|b| b.split("\n}\n").next()).unwrap();
        assert!(body.contains("allow_project_later(") && !body.contains("allow_project(&"), "{body}");
    }

    #[test]
    fn packaged_configs_do_not_open_the_whole_disk() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |f: &str| -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(dir.join(f)).unwrap()).unwrap() };
        let base = read("tauri.conf.json");
        for extra in [None, Some("tauri.self.conf.json")] {
            let mut merged = base.clone();
            if let Some(f) = extra {
                crate::settings::merge_patch(&mut merged, &read(f));
            }
            let scope = &merged["app"]["security"]["assetProtocol"]["scope"];
            let allow: Vec<&str> = scope["allow"].as_array().unwrap_or_else(|| panic!("{extra:?}：scope 要写成 allow / deny")).iter().filter_map(|v| v.as_str()).collect();
            assert!(allow.iter().all(|a| !a.contains("**") && !a.starts_with("$HOME") && !a.starts_with("/Volumes")), "{extra:?} 放开得太大：{allow:?}");
            assert_eq!(scope["requireLiteralLeadingDot"], true, "{extra:?}");
            let deny = scope["deny"].to_string();
            assert!(deny.contains("secrets.json") && deny.contains("mcp-bridge.json"), "{extra:?}");
        }
    }

    #[test]
    fn project_files_cover_every_timeline_and_the_bin() {
        let tmp = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        let t = tmp.path().canonicalize().unwrap();
        let a = app(&t);
        let d = a.store.create(Some("草稿"), crate::new_project).unwrap();
        let ext = t.join("SD卡");
        std::fs::create_dir_all(ext.join(".hidden")).unwrap();
        for f in ["主轨.mp4", "备用.mov", "素材栏.jpg", "原来.png", "封面.jpg", "说明.txt", ".hidden/藏.jpg"] {
            std::fs::write(ext.join(f), b"x").unwrap();
        }
        let mut doc = a.store.read(&d.id).unwrap();
        doc["tracks"][0]["clips"] = json!([{ "id": "c1", "start": 0, "src_in": 0, "src_out": 1000000, "source": { "type": "video", "path": ext.join("主轨.mp4") } }]);
        doc["timelines"] = json!([{ "id": "tl1", "name": "主" }, { "id": "tl2", "name": "备用", "body": { "stage": doc["stage"].clone(), "tracks": [{ "id": "v9", "kind": "video", "main": true, "clips": [
            { "id": "h", "start": 0, "src_in": 0, "src_out": 1000000, "source": { "type": "video", "path": ext.join("备用.mov") } }] }] } }]);
        doc["cover"] = json!({ "image": ext.join("封面.jpg") });
        a.store.write(&d.id, &doc).unwrap();
        std::fs::write(Path::new(&d.dir).join("media.json"), serde_json::to_vec(&json!([{ "path": ext.join("素材栏.jpg"), "from": ext.join("原来.png"), "name": "素材栏.jpg", "kind": "image", "hasAudio": false, "size": 1, "addedAt": 1 }])).unwrap()).unwrap();
        let got: Vec<PathBuf> = project_files(&a, &d.id);
        for f in ["主轨.mp4", "备用.mov", "素材栏.jpg", "原来.png", "封面.jpg"] {
            assert!(got.contains(&ext.join(f)), "{f} 没算进去：{got:?}");
        }
        assert!(media_file(&ext.join("主轨.mp4")).is_some());
        assert!(media_file(&ext.join("说明.txt")).is_none(), "不是素材的不放行");
        assert!(media_file(&ext.join(".hidden/藏.jpg")).is_none(), "点开头文件夹里的不放行");
        assert!(media_file(Path::new("主轨.mp4")).is_none(), "相对路径不放行");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(ext.join("说明.txt"), ext.join("伪装.jpg")).unwrap();
            assert!(media_file(&ext.join("伪装.jpg")).is_none(), "指向别的文件的软链按真实位置算");
        }
    }
}

#[cfg(test)]
mod props_shell_access {
    use super::*;
    use std::sync::Arc;

    struct Rng(u64);

    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng((seed ^ 0x9E37_79B9_7F4A_7C15) | 1)
        }
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
        fn one_in(&mut self, n: u64) -> bool {
            self.next() % n == 0
        }
    }

    fn tmp() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("yx").tempdir().unwrap()
    }

    #[test]
    fn media_file_passes_only_real_visible_media() {
        let media_ext = |e: &str| crate::media::MEDIA_EXT.contains(&e.to_ascii_lowercase().as_str());
        let mut n = 0;
        for seed in 1..=30u64 {
            let mut r = Rng::new(seed);
            let t = tmp();
            let root = t.path().canonicalize().unwrap();
            let mut dirs = vec![(root.clone(), false)];
            for _ in 0..3 + r.below(6) {
                let (parent, hid) = dirs[r.below(dirs.len())].clone();
                let dot = r.one_in(4);
                let d = parent.join(format!("{}{}", if dot { "." } else { "" }, ["拍的", "SD卡", "a b", "x.y", "UP"][r.below(5)]));
                if std::fs::create_dir(&d).is_ok() {
                    dirs.push((d, hid || dot));
                }
            }
            let mut files: Vec<(PathBuf, bool)> = Vec::new();
            let exts = ["jpg", "JPG", "Mp4", "mov", "png", "heic", "wav", "txt", "json", "pdf", ""];
            for i in 0..12 {
                let (d, hid) = dirs[r.below(dirs.len())].clone();
                let e = exts[r.below(exts.len())];
                let dot = r.one_in(5);
                let stem = format!("{}素材{i}", if dot { "." } else { "" });
                let f = if e.is_empty() { d.join(stem) } else { d.join(format!("{stem}.{e}")) };
                if std::fs::write(&f, b"x").is_ok() {
                    files.push((f, !hid && !dot && media_ext(e)));
                }
            }
            for k in ["secrets.json", "mcp-bridge.json"] {
                std::fs::write(root.join(k), b"{}").unwrap();
                files.push((root.join(k), false));
            }
            let mut links: Vec<(PathBuf, bool)> = Vec::new();
            #[cfg(unix)]
            for i in 0..5 {
                let (d, _) = dirs[r.below(dirs.len())].clone();
                let e = ["jpg", "mp4", "txt"][r.below(3)];
                let l = d.join(format!("链{i}.{e}"));
                let (target, ok) = match r.below(4) {
                    0 => (dirs[r.below(dirs.len())].0.clone(), false),
                    1 => (root.join("指空.jpg"), false),
                    _ => files[r.below(files.len())].clone(),
                };
                if std::os::unix::fs::symlink(&target, &l).is_ok() {
                    links.push((l, ok && media_ext(e)));
                }
            }
            for (p, ok) in files.iter().chain(links.iter()) {
                let dotted = p.parent().unwrap().join(".").join(p.file_name().unwrap());
                for (q, want) in [(p.clone(), *ok), (dotted, *ok), (PathBuf::from(p.file_name().unwrap()), false)] {
                    let got = media_file(&q);
                    assert_eq!(got.is_some(), want, "种子 {seed}：{} 该{}放行，实得 {got:?}", q.display(), if want { "" } else { "不" });
                    if let Some(real) = got {
                        assert!(real.starts_with(&root) && real.is_file(), "种子 {seed}：{}", real.display());
                        assert!(!real.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')), "种子 {seed}：{}", real.display());
                    }
                    n += 1;
                }
            }
            assert!(media_file(&root.join("没有.jpg")).is_none());
        }
        assert!(n > 1000, "{n}");
    }

    #[test]
    fn roots_never_cover_the_keys_wherever_the_drafts_go() {
        let tmp = tmp();
        let t = tmp.path().canonicalize().unwrap();
        let home = t.join("Users/me");
        let data = home.join("Library/Application Support/com.yunxinzc.jianji.rs");
        let dirs = crate::dirs::Dirs::new(data.clone(), home.join("Library/Caches/com.yunxinzc.jianji.rs"), &home.join("Movies/云鑫剪辑RS"));
        let a = App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let keys = [a.settings.secrets_file().to_path_buf(), data.join("mcp-bridge.json"), data.join(AI_FOLDERS), data.join("settings.json")];
        let mut places: Vec<PathBuf> = data.ancestors().map(PathBuf::from).collect();
        places.extend([a.dirs.cache.clone(), home.join("Movies"), t.join("外接盘"), data.join("models"), data.join("models/packs")]);
        let mut n = 0;
        for h in &places {
            a.store.set_roots(h.join("Projects"), h.join("最近删除"));
            for r in roots(&a) {
                for k in &keys {
                    assert!(!k.starts_with(&r), "草稿放在 {} 时网页放行的 {} 罩住了 {}", h.display(), r.display(), k.display());
                }
                assert!(!data.starts_with(&r) && !home.starts_with(&r), "草稿放在 {} 时网页放行的 {} 太大", h.display(), r.display());
                n += 1;
            }
        }
        assert_eq!(n, places.len() * 5);
    }

    #[test]
    fn too_broad_agrees_with_the_canonical_rule() {
        let tmp = tmp();
        let t = tmp.path().canonicalize().unwrap();
        let home = t.join("Users/me");
        let library = home.join("Library");
        let icloud = library.join("Mobile Documents/com~apple~CloudDocs");
        let mut dirs: Vec<PathBuf> = Vec::new();
        for d in [
            icloud.join("拍的/2024"), library.join("Preferences"), library.join("Application Support/com.yunxinzc.jianji.rs"),
            library.join("Caches"), home.join("Movies/素材"), home.join("Desktop/客户"), t.join("w/外接盘/拍的"), t.join("Volumes"),
        ] {
            std::fs::create_dir_all(&d).unwrap();
            dirs.extend(d.ancestors().filter(|x| x.starts_with(&t)).map(PathBuf::from));
        }
        dirs.extend(t.ancestors().map(PathBuf::from));
        dirs.sort();
        dirs.dedup();
        #[cfg(unix)]
        let aliases: Vec<PathBuf> = ["Data", "Again"]
            .iter()
            .map(|n| {
                let l = t.join("Volumes").join(n);
                std::os::unix::fs::symlink(&t, &l).unwrap();
                l
            })
            .collect();
        #[cfg(not(unix))]
        let aliases: Vec<PathBuf> = Vec::new();
        let want = |real: &Path| {
            if real.parent().is_none() || real.starts_with("/System") {
                return true;
            }
            let c = real.canonicalize().unwrap();
            home.starts_with(&c) || (c.starts_with(&library) && !c.starts_with(&icloud))
        };
        let mut n = 0;
        for d in &dirs {
            let mut spellings = vec![d.clone()];
            if let Ok(rel) = d.strip_prefix(&t) {
                spellings.extend(aliases.iter().map(|a| a.join(rel)));
            }
            for sp in spellings {
                assert_eq!(too_broad(&sp, Some(&home)), want(&sp), "{}", sp.display());
                assert_eq!(too_broad(&sp, None), sp.parent().is_none() || sp.starts_with("/System"), "不知道主目录：{}", sp.display());
                n += 1;
            }
        }
        for sys in ["/", "/System", "/System/Volumes/Data", "/System/Library/Frameworks"] {
            assert!(too_broad(Path::new(sys), Some(&home)), "{sys}");
        }
        assert!(n > 40, "{n}");
    }
}
