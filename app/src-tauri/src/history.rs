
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

pub fn watcher(store: Arc<Store>) -> Watcher {
    Box::new(move |id, p| {
        let Ok(d) = store.dir(id) else { return };
        let now = now_ms();
        let recent = names(&dir_of(&d))
            .first()
            .is_some_and(|(at, _)| now.saturating_sub(*at) < EVERY_MS);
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
