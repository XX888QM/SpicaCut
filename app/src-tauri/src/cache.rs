
use crate::error::{CmdError, Res};
use crate::App;
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub bytes: u64,
    pub twice: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleared {
    pub freed: u64,
    pub skipped: Vec<String>,
}

const PARTS: [(&str, &str, &str, bool); 7] = [
    ("proxy", "低清代理", "大视频拖播放头时用的小份视频。清掉后拖动会卡一点，下次打开那个草稿会在后台重新做。", false),
    ("computed", "抠像、美型算好的数据", "清掉后导出时会提醒哪段没抠像、没美型，再点一次那个功能就重新算。", false),
    ("try", "试听的声音", "变声、降噪试听时临时做的声音。再试听会重新做。", false),
    ("versions", "历史版本", "每个草稿隔一阵存的一整份。清掉后就回不到以前的样子了（撤销不受影响），以后照常接着存。", true),
    ("export", "导出没做完的半截", "导出停下后留着、下次接着导用的。清掉后下次从头导。", false),
    ("thumbs", "缩略图、波形、小封面", "看素材、时间线、历史版本时做的小图。要看时会重新做。", false),
    ("models", "模型包", "语音识别、人声分离、字体这些。清掉后用到时会提示重新下载。", true),
];

fn in_draft(cat: &str) -> &'static [&'static str] {
    match cat {
        "proxy" => &[".yunxin/proxy"],
        "computed" => &[".yunxin/matte", yunxin_core::faces::FACES_DIR],
        "try" => &[yunxin_engine::sound::TRY_DIR],
        "versions" => &[crate::history::DIR],
        _ => &[],
    }
}

pub(crate) fn size(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if !m.is_dir() {
        return m.len();
    }
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| size(&e.path())).sum()
}

fn remove(p: &Path) -> u64 {
    let n = size(p);
    let gone = if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
    if gone.is_ok() { n } else { 0 }
}

fn export_cache(app: &App, clear: bool) -> u64 {
    let dirs: BTreeSet<PathBuf> = [app.dirs.exports.clone(), app.export_dir()].into_iter().collect();
    let mut bytes = 0;
    for entry in dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()) {
        let name = entry.file_name();
        let Some((out, suffix)) = name.to_str().and_then(|s| s.strip_prefix('.')).and_then(|s| s.rsplit_once(".yx-parts")) else { continue };
        if out.is_empty() || !(suffix.is_empty() || suffix.strip_prefix('-').is_some_and(|n| n.parse::<u32>().is_ok())) { continue; }
        let path = entry.path();
        let Some(_lock) = yunxin_export::lock_export_parts(&path) else { continue };
        bytes += if clear { remove(&path) } else { size(&path) };
    }
    bytes
}

fn thumbs(app: &App) -> Vec<PathBuf> {
    let roots = [app.store.root(), app.store.trash_root()];
    ["thumbs", "wave", "covers"].into_iter().map(|name| app.dirs.cache.join(name)).filter(|p| {
        !p.is_symlink() && p.canonicalize().is_ok_and(|path| roots.iter().all(|root| {
            root.canonicalize().is_ok_and(|r| !r.starts_with(&path) && !path.starts_with(r))
        }))
    }).collect()
}

pub fn usage(app: &App) -> Vec<Part> {
    let drafts = app.store.list();
    PARTS
        .iter()
        .map(|&(id, name, about, twice)| {
            let mut bytes: u64 = drafts.iter().map(|d| in_draft(id).iter().map(|r| size(&Path::new(&d.dir).join(r))).sum::<u64>()).sum();
            bytes += match id {
                "versions" => size(&app.dirs.cache.join("versions")),
                "export" => export_cache(app, false),
                "thumbs" => thumbs(app).iter().map(|p| size(p)).sum(),
                "models" => app.models.list().iter().filter(|p| p.status != "missing").map(|p| p.size_on_disk).sum(),
                _ => 0,
            };
            Part { id, name, about, bytes, twice }
        })
        .collect()
}

pub fn clear(app: &App, cat: &str, keep: Option<&str>, twice: bool) -> Res<Cleared> {
    let Some(&(_, name, _, need_twice)) = PARTS.iter().find(|p| p.0 == cat) else {
        return Err(CmdError::invalid(format!("没有这一项：{cat}")));
    };
    if need_twice && !twice {
        return Err(CmdError::new("denied", format!("「{name}」清了找不回来，要再确认一次")));
    }
    let _changing = app.store.changing()?;
    let mut busy: BTreeSet<String> = app.settled(None).keys().cloned().collect();
    busy.extend(app.exports.jobs().into_iter().filter(|j| j.state == "running").map(|j| j.id));
    busy.extend(keep.map(str::to_string));
    let (mut freed, mut skipped) = (0, Vec::new());
    for d in app.store.list() {
        let dir = Path::new(&d.dir);
        if dir.is_symlink() || dir.join(".yunxin").is_symlink() { continue; }
        let there: Vec<PathBuf> = in_draft(cat).iter().map(|r| dir.join(r)).filter(|p| p.exists()).collect();
        if there.is_empty() {
            continue;
        }
        if cat == "versions" && (dir.join(crate::projects::PROJECT_FILE).is_symlink() || yunxin_core::Project::load(dir.join(crate::projects::PROJECT_FILE)).is_err()) {
            skipped.push(format!("{}{}", d.name, crate::lang::tr(
                "（草稿打不开，已保留历史版本，请先在首页恢复副本）",
                " (unreadable draft, versions kept for recovery from Home)",
            )));
            continue;
        }
        if busy.contains(&d.id) {
            skipped.push(d.name);
            continue;
        }
        freed += there.iter().map(|p| remove(p)).sum::<u64>();
        if cat == "versions" {
            freed += remove(&app.dirs.cache.join("versions").join(&d.id));
        }
    }
    match cat {
        "export" => freed += export_cache(app, true),
        "thumbs" => freed += thumbs(app).iter().map(|p| remove(p)).sum::<u64>(),
        "models" => {
            if !app.settled(None).is_empty() {
                return Err(CmdError::busy("有功能正在跑，等它做完再清模型包"));
            }
            for p in app.models.list().into_iter().filter(|p| p.status != "missing") {
                if p.job.is_some() {
                    skipped.push(format!("{}（正在下载）", p.name));
                } else {
                    app.models.remove(&p.id)?;
                    freed += p.size_on_disk;
                }
            }
        }
        _ => {}
    }
    Ok(Cleared { freed, skipped })
}

pub fn reproxy(app: &App, id: &str) {
    let (Ok(tools), Ok(dir), Ok(list)) = (app.media.tools(), app.store.dir(id), app.media.list(id)) else { return };
    app.proxies.want(
        tools,
        &dir,
        list.into_iter().filter(|m| m.kind == "video").filter_map(|m| Some((m.path.into(), (m.width?, m.height?)))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn app(t: &Path) -> App {
        let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
    }

    fn put(p: &Path, n: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![1u8; n]).unwrap();
    }

    #[test]
    fn clearing_versions_preserves_the_only_readable_timeline() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let mut protected = Vec::new();
        for missing in [false, true] {
            let d = a.store.create(Some("备份"), crate::new_project).unwrap();
            let dir = Path::new(&d.dir);
            let file = dir.join(crate::projects::PROJECT_FILE);
            let project = yunxin_core::Project::load(&file).unwrap();
            let snap = crate::history::save(dir, &project, "手动存的", true, 1_700_000_000_000).unwrap().unwrap();
            protected.push(crate::history::dir_of(dir).join(format!("{snap}.json")));
            if missing {
                std::fs::remove_file(file).unwrap();
            } else {
                std::fs::write(file, b"{").unwrap();
            }
        }
        let healthy = a.store.create(Some("可读"), crate::new_project).unwrap();
        put(&crate::history::dir_of(Path::new(&healthy.dir)).join("old.json"), 19);
        let result = clear(&a, "versions", None, true).unwrap();
        assert_eq!(result.skipped.len(), 2);
        assert_eq!(result.freed, 19);
        for file in protected {
            assert!(crate::history::load(&file).is_ok());
        }
    }

    #[test]
    fn usage_and_clear_only_touch_caches() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d1 = a.store.create(Some("门店"), crate::new_project).unwrap();
        let d2 = a.store.create(Some("开着的"), crate::new_project).unwrap();
        let (p1, p2) = (PathBuf::from(&d1.dir), PathBuf::from(&d2.dir));
        for p in [&p1, &p2] {
            put(&p.join(".yunxin/proxy/a.mp4"), 1000);
            put(&p.join(".yunxin/matte/m.mp4"), 300);
            put(&p.join(".yunxin/faces/f.json"), 20);
            put(&p.join(".yunxin/try/t.wav"), 50);
            put(&p.join(".yunxin/versions/1-a.json"), 70);
            put(&p.join(".yunxin/history.json"), 9);
            put(&p.join("assets/素材.mp4"), 400);
        }
        let sig = "yunxin-export 1\nVideoSettings { test }\nframes=1\nkey=test\n";
        let parts = a.dirs.exports.join(".片子.mp4.yx-parts");
        put(&parts.join("c000000000.mp4"), 600);
        std::fs::write(parts.join("signature.txt"), sig).unwrap();
        let cached = 600 + sig.len() as u64;
        put(&a.dirs.exports.join(".别人的.yx-parts/素材"), 1000);
        put(&a.dirs.cache.join("Projects/test/project.yxproj"), 500);
        let lock = yunxin_export::lock_export_parts(&parts).unwrap();
        assert_eq!(clear(&a, "export", None, false).unwrap().freed, 0);
        drop(lock);
        put(&a.dirs.exports.join(".片子.mp4.part"), 6);
        put(&a.dirs.exports.join("片子.mp4"), 6000);
        put(&a.dirs.cache.join("thumbs/x.jpg"), 80);
        put(&a.dirs.cache.join("versions").join(&d1.id).join("p.jpg"), 8);
        let u = usage(&a);
        let of = |id: &str| u.iter().find(|p| p.id == id).unwrap().bytes;
        assert_eq!((of("proxy"), of("computed"), of("try"), of("versions"), of("export"), of("thumbs"), of("models")), (2000, 640, 100, 148, cached, 80, 0));

        let c = clear(&a, "proxy", Some(&d2.id), false).unwrap();
        assert_eq!((c.freed, c.skipped.clone()), (1000, vec!["开着的".to_string()]));
        assert!(!p1.join(".yunxin/proxy").exists() && p2.join(".yunxin/proxy/a.mp4").exists());
        assert_eq!(clear(&a, "computed", None, false).unwrap().freed, 640);
        assert_eq!(clear(&a, "versions", None, false).unwrap_err().code, "denied");
        assert_eq!(clear(&a, "versions", None, true).unwrap().freed, 148);
        assert_eq!(clear(&a, "export", None, false).unwrap().freed, cached);
        assert!(a.dirs.exports.join(".别人的.yx-parts/素材").is_file());
        assert!(a.dirs.exports.join(".片子.mp4.part").is_file());
        assert!(a.dirs.exports.join("片子.mp4").is_file());
        assert_eq!(clear(&a, "thumbs", None, false).unwrap().freed, 80);
        assert!(a.dirs.cache.join("Projects/test/project.yxproj").is_file());
        assert_eq!(clear(&a, "models", None, false).unwrap_err().code, "denied");
        assert_eq!(clear(&a, "models", None, true).unwrap().freed, 0);
        assert_eq!(clear(&a, "草稿", None, true).unwrap_err().code, "invalid");
        for p in [&p1, &p2] {
            assert!(p.join("assets/素材.mp4").is_file() && p.join(".yunxin/history.json").is_file() && p.join("project.yxproj").is_file());
        }
        let doc: yunxin_core::Project = serde_json::from_value(a.store.read(&d1.id).unwrap()).unwrap();
        assert!(crate::history::save(&p1, &doc, "测试", true, 1).unwrap().is_some());
    }
}
