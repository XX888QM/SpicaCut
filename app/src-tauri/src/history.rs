
use crate::editor::{By, Changed, Watcher};
use crate::error::{CmdError, Res};
use crate::projects::{ProjectInfo, Store, PROJECT_FILE};
use crate::App;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use yunxin_core::{Op, Patch, Project, TrackKind};

pub const DIR: &str = ".yunxin/versions";
pub const EVERY_MS: u64 = 5 * 60_000;
const KEEP_ALL_MS: u64 = 2 * HOUR;
const HOURLY_MS: u64 = 48 * HOUR;
pub const MAX_AUTO: usize = 40;
pub const MAX_MANUAL: usize = 30;
const BURST_MS: u64 = 2 * 60_000;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
const MANUAL: &str = "-m";

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub snap: String,
    pub at: u64,
    pub reason: String,
    pub size: u64,
    pub summary: String,
    pub manual: bool,
}

#[derive(Serialize)]
struct Out<'a> {
    at: u64,
    reason: &'a str,
    manual: bool,
    project: &'a Project,
}

#[derive(Deserialize)]
struct In {
    at: u64,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    manual: bool,
    project: Value,
}

pub fn dir_of(draft: &Path) -> PathBuf {
    draft.join(DIR)
}

pub fn is_snap(s: &str) -> bool {
    let b = s.strip_suffix(MANUAL).unwrap_or(s);
    b.is_ascii()
        && b.len() == 26
        && b.as_bytes()[13] == b'-'
        && b[..13].bytes().all(|c| c.is_ascii_digit())
        && b[14..]
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn names(d: &Path) -> Vec<(u64, String)> {
    let mut v: Vec<(u64, String)> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            let s = n.strip_suffix(".json").filter(|s| is_snap(s))?;
            Some((s[..13].parse().ok()?, s.to_string()))
        })
        .collect();
    v.sort_by(|a, b| b.cmp(a));
    v
}

fn fingerprint(json: &str) -> String {
    Sha256::digest(json.as_bytes())
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn empty(p: &Project) -> bool {
    let others = p.timelines.iter().filter_map(|t| t.body.as_ref()).flat_map(|b| &b.tracks);
    p.tracks.iter().chain(others).all(|t| t.clips.is_empty())
}

pub fn save(draft: &Path, p: &Project, reason: &str, manual: bool, now: u64) -> Res<Option<String>> {
    if !manual && empty(p) {
        return Ok(None);
    }
    let h = fingerprint(&serde_json::to_string(p)?);
    let d = dir_of(draft);
    let mut promote = None;
    if let Some((_, n)) = names(&d).into_iter().next() {
        if n.strip_suffix(MANUAL).unwrap_or(&n).ends_with(&h) {
            if !manual || n.ends_with(MANUAL) {
                return Ok(None);
            }
            promote = Some(n);
        }
    }
    std::fs::create_dir_all(&d)?;
    let name = format!("{now:013}-{h}{}", if manual { MANUAL } else { "" });
    let body = serde_json::to_vec(&Out {
        at: now,
        reason,
        manual,
        project: p,
    })?;
    crate::dirs::write_atomic(&d.join(format!("{name}.json")), &body)?;
    if let Some(n) = promote.filter(|n| *n != name) {
        let _ = std::fs::remove_file(d.join(format!("{n}.json")));
    }
    prune(&d, now);
    Ok(Some(name))
}

pub fn prune(d: &Path, now: u64) {
    let (mut autos, mut manuals) = (0, 0);
    let mut slots = HashSet::new();
    for (at, name) in names(d) {
        let keep = if name.ends_with(MANUAL) {
            manuals += 1;
            manuals <= MAX_MANUAL
        } else {
            let age = now.saturating_sub(at);
            let slot = if age < KEEP_ALL_MS {
                None
            } else if age < HOURLY_MS {
                Some((0, at / HOUR))
            } else {
                Some((1, at / DAY))
            };
            slot.is_none_or(|s| slots.insert(s)) && {
                autos += 1;
                autos <= MAX_AUTO
            }
        };
        if !keep {
            let _ = std::fs::remove_file(d.join(format!("{name}.json")));
        }
    }
}

pub(crate) fn load(file: &Path) -> Result<(u64, String, bool, Project), String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let v: In = yunxin_core::io::read_json(text).map_err(|e| e.message)?;
    let p = Project::from_value(v.project).map_err(|e| e.message)?;
    Ok((v.at, v.reason, v.manual, p))
}

fn file_of(draft: &Path, snap: &str) -> Res<PathBuf> {
    if !is_snap(snap) {
        return Err(CmdError::invalid("版本名不对"));
    }
    let f = dir_of(draft).join(format!("{snap}.json"));
    if draft.is_symlink() || draft.join(".yunxin").is_symlink() || dir_of(draft).is_symlink() || f.is_symlink() {
        return Err(CmdError::invalid("历史版本不能是符号链接"));
    }
    if !f.is_file() {
        return Err(CmdError::not_found("这个版本已经没有了（可能被清理掉了），刷新一下列表"));
    }
    Ok(f)
}

struct Stats {
    clips: usize,
    captions: usize,
    len: i64,
}

fn stats(p: &Project) -> Stats {
    let count = |cap: bool| -> usize {
        p.tracks
            .iter()
            .filter(|t| (t.kind == TrackKind::Caption) == cap)
            .map(|t| t.clips.len())
            .sum()
    };
    Stats {
        clips: count(false),
        captions: count(true),
        len: yunxin_core::duration(p),
    }
}

fn same(a: &Project, b: &Project) -> bool {
    let mut x = a.clone();
    (x.name, x.next_id, x.version) = (b.name.clone(), b.next_id, b.version);
    x == *b
}

pub fn summary(then: &Project, now: &Project) -> String {
    if same(then, now) {
        return "跟现在一样".into();
    }
    let (a, b) = (stats(then), stats(now));
    let mut parts = Vec::new();
    let more = |d: i64| if d < 0 { "少" } else { "多" };
    let dc = a.clips as i64 - b.clips as i64;
    if dc != 0 {
        parts.push(format!("{} {} 个片段", more(dc), dc.abs()));
    }
    let dl = a.len - b.len;
    if dl.abs() >= 50_000 {
        let s = format!("{:.1}", dl.abs() as f64 / 1e6);
        let s = s.strip_suffix(".0").unwrap_or(&s);
        parts.push(format!("{} {s} 秒", if dl < 0 { "短" } else { "长" }));
    }
    let dk = a.captions as i64 - b.captions as i64;
    if dk != 0 {
        parts.push(format!("{} {} 条字幕", more(dk), dk.abs()));
    }
    if parts.is_empty() {
        "片段、长度、字幕条数都跟现在一样，细节有改动".into()
    } else {
        format!("比现在{}", parts.join("、"))
    }
}

fn now_ms() -> u64 {
    crate::dirs::now_ms()
}

fn when(at: u64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(at as i64)
        .single()
        .map(|t| t.format("%-m月%-d日 %H:%M").to_string())
        .unwrap_or_default()
}

fn log(reason: &str, e: &CmdError) {
    crate::diag::line("出错", &format!("历史版本没存上（{reason}）：{}", e.message));
}

pub fn keep(app: &App, id: &str, reason: &str) {
    let r = app
        .store
        .dir(id)
        .and_then(|d| save(&d, &app.sessions.project(id)?, reason, false, now_ms()));
    if let Err(e) = r {
        log(reason, &e);
    }
}

pub fn before_feature(app: &App, id: &str, name: &str) {
    let Some(a) = yunxin_engine::glue::actions()
        .into_iter()
        .find(|a| a.id == name)
    else {
        return;
    };
    if a.effects != "read" {
        keep(app, id, &format!("「{}」之前", a.title));
    }
}

pub fn before_ai(app: &App, id: &str) {
    static LAST: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());
    let now = now_ms();
    let fresh = {
        let mut m = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let was = m.insert(id.to_string(), now);
        was.is_none_or(|t| now.saturating_sub(t) >= BURST_MS)
    };
    if fresh {
        keep(app, id, "AI 改之前");
    }
}

fn every() -> u64 {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("YUNXIN_HISTORY_EVERY_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return ms;
    }
    EVERY_MS
}

pub fn watcher(store: Arc<Store>) -> Watcher {
    Box::new(move |id, p| {
        let Ok(d) = store.dir(id) else { return };
        let now = now_ms();
        let recent = names(&dir_of(&d))
            .first()
            .is_some_and(|(at, _)| now.saturating_sub(*at) < every());
        if !recent {
            if let Err(e) = save(&d, p, "编辑中自动存", false, now) {
                log("编辑中自动存", &e);
            }
        }
    })
}

pub(crate) fn posters(app: &App, id: &str) -> PathBuf {
    app.dirs.cache.join("versions").join(id)
}

pub fn list(app: &App, id: &str) -> Res<Vec<Item>> {
    let draft = app.store.dir(id)?;
    if !draft.is_dir() || draft.is_symlink() {
        return Err(CmdError::not_found("找不到这个草稿"));
    }
    let now = app.sessions.project(id).ok();
    let mut out = Vec::new();
    for (f, _) in crate::pack::version_files(&draft)?.into_iter().rev() {
        let snap = f.file_stem().unwrap().to_string_lossy().into_owned();
        match load(&f) {
            Ok((at, reason, manual, p)) => out.push(Item {
                size: std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0),
                summary: version_summary(&p, now.as_ref()),
                snap,
                at,
                reason,
                manual,
            }),
            Err(_) if !f.exists() => {}
            Err(e) => crate::diag::line("出错", &format!("历史版本 {} 读不了，跳过：{e}", f.display())),
        }
    }
    let alive: HashSet<&str> = out.iter().map(|i| i.snap.as_str()).collect();
    for e in std::fs::read_dir(posters(app, id)).into_iter().flatten().flatten() {
        let p = e.path();
        if p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| !alive.contains(s)) {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(out)
}

fn version_summary(p: &Project, now: Option<&Project>) -> String {
    if let Some(now) = now {
        return summary(p, now);
    }
    let s = stats(p);
    if crate::lang::en() {
        format!("{} clips · {} captions · {:.1} s", s.clips, s.captions, s.len as f64 / 1e6)
    } else {
        format!("{} 个片段 · {} 条字幕 · {:.1} 秒", s.clips, s.captions, s.len as f64 / 1e6)
    }
}

pub fn peek(app: &App, id: &str, snap: &str) -> Res<Value> {
    let draft = app.store.dir(id)?;
    let (at, reason, manual, p) = load(&file_of(&draft, snap)?)
        .map_err(|e| CmdError::invalid(format!("这个版本的文件坏了：{e}")))?;
    let now = app.sessions.project(id).ok();
    let out = posters(app, id).join(format!("{snap}.jpg"));
    let fonts = [crate::models::font_dir(app.models.store())];
    let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
    let k = 320.0 / sw.max(sh);
    let even = |v: f64| ((v * k / 2.0).round() as u32 * 2).max(16);
    let (tw, th) = (even(sw), even(sh));
    let pk = (tw as f64 / sw).max(th as f64 / sh);
    let pic = ((sw * pk).round() as u32, (sh * pk).round() as u32);
    let cover_at = crate::preview::cover_time(&p)
        .clamp(0, yunxin_core::duration(&p).saturating_sub(1));
    let poster = if out.is_file() {
        if yunxin_engine::out::masked_names(&p, false).is_empty() {
            Some(out)
        } else {
            let cfg = yunxin_engine::out::face_config();
            match yunxin_engine::out::StillGate::new(
                &p,
                &draft,
                &fonts,
                yunxin_engine::out::FaceCheck::Auto(&cfg),
            )
            .check_file(cover_at, &out, pic, &yunxin_core::Reporter::silent())
            {
                Ok(()) => Some(out),
                Err(e) => {
                    let _ = std::fs::remove_file(&out);
                    crate::diag::line("出错", &format!("历史版本 {snap} 的小封面未通过打码复查：{e}"));
                    None
                }
            }
        }
    } else if p.tracks.iter().all(|t| t.clips.is_empty()) {
        None
    } else {
        let tmp = out.with_extension("tmp.jpg");
        let made = std::fs::create_dir_all(posters(app, id))
            .map_err(|e| e.to_string())
            .and_then(|_| {
                yunxin_export::export_cover_full(
                    &p,
                    &draft,
                    cover_at,
                    "",
                    &tmp,
                    &fonts,
                    Some((tw, th)),
                )
                .map_err(|e| {
                    let _ = std::fs::remove_file(&tmp);
                    e.to_string()
                })
            })
            .and_then(|_| {
                let cfg = yunxin_engine::out::face_config();
                let checked = yunxin_engine::out::StillGate::new(
                    &p,
                    &draft,
                    &fonts,
                    yunxin_engine::out::FaceCheck::Auto(&cfg),
                )
                .check_file(cover_at, &tmp, pic, &yunxin_core::Reporter::silent());
                if let Err(e) = checked {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e.to_string());
                }
                std::fs::rename(&tmp, &out).map_err(|e| {
                    let _ = std::fs::remove_file(&tmp);
                    e.to_string()
                })
            });
        match made {
            Ok(()) => Some(out),
            Err(e) => {
                crate::diag::line("出错", &format!("历史版本 {snap} 的小封面没画出来：{e}"));
                None
            }
        }
    };
    let s = stats(&p);
    Ok(json!({
        "snap": snap, "at": at, "reason": reason, "manual": manual,
        "poster": poster, "summary": version_summary(&p, now.as_ref()),
        "clips": s.clips, "captions": s.captions, "duration": s.len,
    }))
}

pub fn restore(app: &App, id: &str, snap: &str) -> Res<Changed> {
    let (_, c) = app.sessions.with(id, By::Ui, |s| {
        let draft = app.store.dir(id)?;
        let (at, _, _, mut target) = load(&file_of(&draft, snap)?)
            .map_err(|e| CmdError::invalid(format!("这个版本的文件坏了，恢复不了：{e}")))?;
        let note = format!("恢复到 {} 的版本", when(at));
        let cur = s.project().clone();
        save(&draft, &cur, "恢复之前", false, now_ms())?;
        target.name = cur.name.clone();
        target.next_id = target.next_id.max(cur.next_id);
        target.version = target.version.max(cur.version);
        let patch = Patch::diff(&cur, &target);
        if !patch.is_empty() {
            s.apply_noted(&[Op::Patch(patch)], std::slice::from_ref(&note), "恢复历史版本")?;
        }
        Ok(())
    })?;
    Ok(c)
}

pub fn snapshot(app: &App, id: &str, reason: Option<&str>) -> Res<Option<String>> {
    let draft = app.store.dir(id)?;
    let reason: String = reason
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    let reason = if reason.is_empty() { "手动存的".to_string() } else { reason };
    save(&draft, &app.sessions.project(id)?, &reason, true, now_ms())
}

pub fn recover(app: &App, id: &str, snap: &str) -> Res<ProjectInfo> {
    let _changing = app.store.changing()?;
    let from = app.store.dir(id)?;
    let (_, _, _, mut p) = load(&file_of(&from, snap)?)
        .map_err(|e| CmdError::invalid(format!("这个版本的文件坏了，恢复不了：{e}")))?;
    let name = if p.name.trim().is_empty() { id } else { p.name.trim() };
    p.name = format!("{} {}", name.chars().filter(|c| !c.is_control()).take(68).collect::<String>(), crate::lang::tr("恢复副本", "Recovered"));
    let to = app.store.fresh_dir()?;
    let result = (|| {
        let _bin = app.media.lock();
        let skip = [PROJECT_FILE, DIR, ".yunxin/history.json", ".yunxin/history-backups", ".yunxin/proxy", ".yunxin/try", "chat.json"];
        crate::projects::copy_if(&from, &to, &|src, t| {
            (t.is_dir() || t.is_file()) && !skip.iter().any(|rel| src == from.join(rel))
        })?;
        let staged = tempfile::Builder::new().suffix(".json").tempfile_in(&to)?.into_temp_path();
        p.save(&staged)?;
        let skipped = crate::storage::rebase_files(&to, &[(&from, &to)], true)?;
        Project::load(&staged)?;
        staged.persist_noclobber(to.join(PROJECT_FILE)).map_err(|e| e.error)?;
        let mut info = app.store.info(to.file_name().unwrap().to_string_lossy().as_ref())?;
        if skipped > 0 {
            info.warning = Some(if crate::lang::en() {
                format!("Skipped {skipped} damaged cache files. Recompute the affected effects before exporting.")
            } else {
                format!("已跳过 {skipped} 个损坏的缓存文件，请在导出前重新计算受影响的效果。")
            });
        }
        Ok(info)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&to);
    }
    result
}

pub(crate) fn recoverable(dir: &Path) -> Option<ProjectInfo> {
    let id = dir.file_name()?.to_str()?;
    crate::projects::check_id(id).ok()?;
    if dir.is_symlink() || !dir.is_dir() { return None; }
    let (at, _, _, p) = crate::pack::version_files(dir).ok()?.into_iter().rev().find_map(|(file, _)| load(&file).ok())?;
    Some(ProjectInfo {
        warning: None,
        temporary: false,
        id: id.into(),
        name: if p.name.trim().is_empty() { id.into() } else { p.name },
        dir: dir.display().to_string(),
        created_at: at,
        modified_at: at,
        width: None,
        height: None,
        cover: None,
        duration: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(t: &Path) -> Arc<App> {
        let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        Arc::new(App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap())
    }

    fn ops(v: Value) -> Vec<Op> {
        serde_json::from_value(v).unwrap()
    }

    fn clip(id: &str, start: i64) -> Value {
        json!({"op": "add_clip", "track": "t1", "clip": {"id": id, "start": start, "src_in": 0, "src_out": 2_000_000,
            "source": {"type": "video", "path": "a.mp4", "duration": 10_000_000}}})
    }

    fn proj(n: u64) -> Project {
        let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        p.meta.insert("n".into(), n.to_string());
        yunxin_core::apply(&p, &ops(json!([clip("c1", 0)]))).unwrap().project
    }

    #[test]
    fn same_content_is_kept_once() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let a = save(d, &proj(1), "打开时", false, 1_000).unwrap();
        assert!(a.is_some());
        assert_eq!(save(d, &proj(1), "AI 之前", false, 2_000).unwrap(), None, "跟最近一份一样不存");
        assert!(save(d, &proj(2), "AI 之前", false, 3_000).unwrap().is_some());
        assert!(save(d, &proj(1), "编辑中自动存", false, 4_000).unwrap().is_some());
        let blank = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        assert_eq!(save(d, &blank, "打开时", false, 5_000).unwrap(), None);
        let other = yunxin_core::apply(&proj(9), &ops(json!([{"op": "add_timeline", "name": "竖版"}]))).unwrap().project;
        assert!(other.tracks.iter().all(|t| t.clips.is_empty()) && !empty(&other));
        assert!(empty(&yunxin_core::apply(&blank, &ops(json!([{"op": "add_timeline"}]))).unwrap().project));
        let m = save(d, &blank, "手动存的", true, 6_000).unwrap().unwrap();
        assert!(m.ends_with("-m") && is_snap(&m), "{m}");
        assert_eq!(save(d, &blank, "手动存的", true, 6_500).unwrap(), None, "手动的也不重复存");
        assert_eq!(names(&dir_of(d)).len(), 4);
        save(d, &proj(5), "编辑中自动存", false, 7_000).unwrap().unwrap();
        let m = save(d, &proj(5), "手动存的", true, 8_000).unwrap().unwrap();
        let left = names(&dir_of(d));
        assert_eq!((left.len(), left[0].1.as_str()), (5, m.as_str()));
        let all: Vec<_> = std::fs::read_dir(dir_of(d)).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(all.iter().all(|n| n.to_string_lossy().ends_with(".json")), "{all:?}");
    }

    #[test]
    fn old_ones_are_thinned_and_capped() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let now = 100 * DAY;
        let mut n = 0;
        let mut put = |at: u64, manual: bool| {
            n += 1;
            save(d, &proj(n), "x", manual, at).unwrap().unwrap();
        };
        let mut plan = Vec::new();
        for i in 0..10 {
            plan.push((now - i * 10 * 60_000, false));
        }
        plan.push((now, false));
        for h in 3..13 {
            for m in [5, 25, 45] {
                plan.push((now - h * HOUR + m * 60_000, false));
            }
        }
        for day in 3..10 {
            for h in [1, 7, 13, 19] {
                plan.push((now - day * DAY + h * HOUR, false));
            }
        }
        plan.push((now - 60 * DAY, true));
        plan.push((now - 61 * DAY, true));
        plan.sort();
        for (at, manual) in plan {
            put(at, manual);
        }
        prune(&dir_of(d), now);
        let left = names(&dir_of(d));
        let auto = left.iter().filter(|(_, s)| !s.ends_with(MANUAL)).count();
        let manual = left.len() - auto;
        assert_eq!((auto, manual), (11 + 10 + 7, 2), "{left:?}");
        assert!(left.iter().any(|(at, _)| *at == now - 3 * HOUR + 45 * 60_000));
        assert!(!left.iter().any(|(at, _)| *at == now - 3 * HOUR + 5 * 60_000));

        for i in 0..(MAX_AUTO as u64 + 5) {
            put(now + 1 + i, false);
        }
        for i in 0..(MAX_MANUAL as u64 + 3) {
            put(now + 1_000 + i, true);
        }
        let left = names(&dir_of(d));
        let auto = left.iter().filter(|(_, s)| !s.ends_with(MANUAL)).count();
        assert_eq!((auto, left.len() - auto), (MAX_AUTO, MAX_MANUAL));
        assert_eq!(left[0].0, now + 1_000 + MAX_MANUAL as u64 + 2, "最新的一份留着");
    }

    #[test]
    fn restore_is_one_undo_step_and_keeps_now() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("历史"), crate::new_project).unwrap().id;
        a.sessions.open(&id).unwrap();
        a.sessions.apply(&id, &ops(json!([clip("c1", 0)])), By::Ui).unwrap();
        let s1 = snapshot(&a, &id, None).unwrap().unwrap();
        assert_eq!(snapshot(&a, &id, Some("再存")).unwrap(), None, "没改过不用再存");
        let one = a.sessions.project(&id).unwrap();
        a.sessions
            .apply(&id, &ops(json!([clip("c2", 2_000_000), {"op": "add_track", "kind": "caption", "id": "tc"},
                {"op": "add_cue", "track": "tc", "cue": {"start": 0, "end": 1_000_000, "text": "你好"}}])), By::Ui)
            .unwrap();
        a.sessions.rename(&id, "改了名").unwrap();
        let two = a.sessions.project(&id).unwrap();

        let items = list(&a, &id).unwrap();
        assert_eq!(items[0].snap, s1);
        assert_eq!(items[0].summary, "比现在少 1 个片段、短 2 秒、少 1 条字幕");
        assert!(items[0].manual && items[0].size > 100);

        let c = restore(&a, &id, &s1).unwrap();
        assert!(same(&c.project, &one), "恢复成那一份");
        assert_eq!(c.project.name, "改了名", "名字照现在的");
        assert_eq!(c.undo_label.as_deref(), Some("恢复历史版本"));
        let items = list(&a, &id).unwrap();
        assert_eq!(items[0].reason, "恢复之前");
        assert_eq!(items[0].summary, "比现在多 1 个片段、长 2 秒、多 1 条字幕");
        assert_eq!(items[1].summary, "跟现在一样");

        let c = a.sessions.undo(&id, By::Undo).unwrap();
        assert_eq!(c.project, two);
        let c = a.sessions.redo(&id, By::Redo).unwrap();
        assert!(same(&c.project, &one));
        a.sessions.close(&id);
        assert_eq!(a.sessions.undo(&id, By::Undo).unwrap().project, two);
        let dup = a.store.duplicate(&id).unwrap();
        assert_eq!(list(&a, &dup.id).unwrap().len(), items.len());
    }

    #[test]
    fn damaged_project_recovers_a_valid_snapshot_to_a_separate_draft() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("门店"), crate::new_project).unwrap().id;
        let from = a.store.dir(&id).unwrap();
        let src = from.join("assets/镜头.mp4");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, b"video").unwrap();
        let mut op = clip("c1", 0);
        op["clip"]["source"]["path"] = json!(src);
        a.sessions.apply(&id, &ops(json!([op])), By::Ui).unwrap();
        let snap = snapshot(&a, &id, None).unwrap().unwrap();
        a.sessions.close(&id);
        let bad = "1000000000000-aaaaaaaaaaaa";
        std::fs::write(dir_of(&from).join(format!("{bad}.json")), b"{").unwrap();
        std::fs::write(from.join(PROJECT_FILE), b"a broken project").unwrap();
        std::fs::write(from.join(".yunxin/history.json"), b"broken history").unwrap();
        let cache = ".yunxin/talk/key/chars.json";
        std::fs::create_dir_all(from.join(".yunxin/talk/key")).unwrap();
        std::fs::write(from.join(cache), b"broken cache").unwrap();
        assert!(a.sessions.project(&id).is_err());
        assert_eq!(list(&a, &id).unwrap()[0].snap, snap);
        assert!(recover(&a, &id, bad).is_err());
        assert!(recover(&a, &id, "../elsewhere").is_err());
        assert_eq!(a.store.list().len(), 1);
        let copy = recover(&a, &id, &snap).unwrap();
        assert_ne!(copy.id, id);
        let to = Path::new(&copy.dir);
        assert!(copy.warning.is_some());
        assert!(!to.join(cache).exists());
        assert_eq!(std::fs::read(from.join(cache)).unwrap(), b"broken cache");
        let media = to.join("assets/镜头.mp4");
        assert_eq!(std::fs::read(&media).unwrap(), b"video");
        let draft = a.sessions.open(&copy.id).unwrap();
        assert_eq!(draft.project.tracks[0].clips[0].source.path(), media.to_str());
        assert!(!draft.can_undo);
        assert_eq!(std::fs::read(from.join(PROJECT_FILE)).unwrap(), b"a broken project");
        assert_eq!(std::fs::read(from.join(".yunxin/history.json")).unwrap(), b"broken history");
        assert_eq!(std::fs::read(&src).unwrap(), b"video");
        assert!(file_of(&from, &snap).is_ok());
        std::fs::remove_file(from.join(PROJECT_FILE)).unwrap();
        assert!(a.store.list().iter().any(|x| x.id == id && x.name == "门店"));
        assert_eq!(list(&a, &id).unwrap()[0].snap, snap);
        assert!(recover(&a, &id, &snap).is_ok());
        assert!(!from.join(PROJECT_FILE).exists());
    }

    #[test]
    fn broken_or_newer_versions_are_skipped_not_fatal() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("坏的"), crate::new_project).unwrap().id;
        a.sessions.apply(&id, &ops(json!([clip("c1", 0)])), By::Ui).unwrap();
        let good = snapshot(&a, &id, None).unwrap().unwrap();
        let d = dir_of(&a.store.dir(&id).unwrap());
        std::fs::write(d.join("1000000000000-aaaaaaaaaaaa.json"), "{坏了").unwrap();
        let mut newer = serde_json::to_value(proj(9)).unwrap();
        newer["version"] = json!(99);
        std::fs::write(
            d.join("1000000000001-bbbbbbbbbbbb.json"),
            json!({"at": 1000000000001u64, "reason": "新版存的", "project": newer}).to_string(),
        )
        .unwrap();
        let mut old = serde_json::to_value(proj(8)).unwrap();
        old.as_object_mut().unwrap().retain(|k, _| ["version", "name", "stage", "tracks"].contains(&k.as_str()));
        std::fs::write(
            d.join("1000000000002-cccccccccccc.json"),
            json!({"at": 1000000000002u64, "reason": "旧的", "project": old}).to_string(),
        )
        .unwrap();
        std::fs::write(d.join("乱放的.json"), "x").unwrap();

        let items = list(&a, &id).unwrap();
        let snaps: Vec<&str> = items.iter().map(|i| i.snap.as_str()).collect();
        assert_eq!(snaps, [good.as_str(), "1000000000002-cccccccccccc"], "坏的、比软件新的都跳过");

        let before = a.sessions.project(&id).unwrap();
        let e = restore(&a, &id, "1000000000000-aaaaaaaaaaaa").unwrap_err();
        assert!(e.message.contains("坏了"), "{e:?}");
        let e = restore(&a, &id, "1000000000001-bbbbbbbbbbbb").unwrap_err();
        assert!(e.message.contains("新版软件"), "{e:?}");
        assert_eq!(restore(&a, &id, "../../x").unwrap_err().code, "invalid");
        assert_eq!(restore(&a, &id, "1000000000003-dddddddddddd").unwrap_err().code, "not_found");
        assert_eq!(a.sessions.project(&id).unwrap(), before, "恢复不了草稿不动");
        let c = restore(&a, &id, "1000000000002-cccccccccccc").unwrap();
        assert_eq!(c.project.meta.get("n").map(String::as_str), None);
        assert_eq!(c.project.tracks[0].clips[0].id.0, "c1");
    }

    #[test]
    fn edits_every_few_minutes_and_ai_bursts() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("自动"), crate::new_project).unwrap().id;
        let w = watcher(a.store.clone());
        let d = dir_of(&a.store.dir(&id).unwrap());
        w(&id, &proj(1));
        w(&id, &proj(2));
        assert_eq!(names(&d).len(), 1);
        let (at, n) = names(&d)[0].clone();
        let old = format!("{:013}{}", at - 6 * 60_000, &n[13..]);
        std::fs::rename(d.join(format!("{n}.json")), d.join(format!("{old}.json"))).unwrap();
        w(&id, &proj(3));
        assert_eq!(names(&d).len(), 2);

        a.sessions.apply(&id, &ops(json!([clip("c1", 0)])), By::Ui).unwrap();
        before_ai(&a, &id);
        a.sessions.apply(&id, &ops(json!([clip("c2", 2_000_000)])), By::Mcp).unwrap();
        before_ai(&a, &id);
        assert_eq!(names(&d).len(), 3);
        assert_eq!(list(&a, &id).unwrap()[0].reason, "AI 改之前");
        before_feature(&a, &id, "yunxin.auto-clean");
        assert_eq!(list(&a, &id).unwrap()[0].reason, "「去掉一键成片的配音或配乐」之前");
        a.sessions.apply(&id, &ops(json!([clip("c3", 4_000_000)])), By::Ui).unwrap();
        before_feature(&a, &id, "yunxin.没有这个");
        assert_eq!(names(&d).len(), 4, "不认识的功能不存");
    }

    #[test]
    fn peek_blocks_masked_snapshot_poster_and_clears_stale_cache() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("打码版本"), crate::new_project).unwrap().id;
        let mut p_plain = Project::new(360, 640, yunxin_core::Fps::new(10, 1));
        p_plain.tracks[0].clips.push(yunxin_core::Clip::new(
            yunxin_core::Id::from("c1"),
            yunxin_core::Source::Solid { color: yunxin_core::Color([40, 120, 200, 255]) },
            0,
            0,
            yunxin_core::SECOND,
        ));
        let draft = a.store.dir(&id).unwrap();
        let plain_snap = save(&draft, &p_plain, "无码", true, 10_000).unwrap().unwrap();
        let plain_res = peek(&a, &id, &plain_snap).unwrap();
        assert!(plain_res["poster"].is_string());
        assert!(posters(&a, &id).join(format!("{plain_snap}.jpg")).is_file());

        let mut p_masked = p_plain.clone();
        p_masked.tracks[0].clips[0].face_mask = Some(yunxin_core::FaceMask {
            from: 0,
            fps: 10.0,
            cell: 0.05,
            frames: vec![vec![]; 10],
            ok: true,
            leaks: vec![],
            faces: true,
            picks: vec![],
        });
        let masked_snap = save(&draft, &p_masked, "有码", true, 20_000).unwrap().unwrap();
        let masked_res = peek(&a, &id, &masked_snap).unwrap();
        assert!(masked_res["poster"].is_null());
        let out_file = posters(&a, &id).join(format!("{masked_snap}.jpg"));
        assert!(!out_file.exists());
        assert!(!out_file.with_extension("tmp.jpg").exists());

        std::fs::copy(posters(&a, &id).join(format!("{plain_snap}.jpg")), &out_file).unwrap();
        assert!(out_file.is_file());
        let stale_res = peek(&a, &id, &masked_snap).unwrap();
        assert!(stale_res["poster"].is_null());
        assert!(!out_file.exists());
    }
}
