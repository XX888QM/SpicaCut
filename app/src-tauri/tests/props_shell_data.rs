
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use yunxin_app::dirs::Dirs;
use yunxin_app::media::{Media, MediaItem};
use yunxin_app::projects::{check_id, Store};
use yunxin_app::App;
use yunxin_core::{Op, Project};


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
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
}

fn app_at(root: &Path) -> App {
    let dirs = Dirs::new(root.join("data"), root.join("cache"), &root.join("movies"));
    App::new(dirs, root.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
}

fn ops(v: Value) -> Vec<Op> {
    serde_json::from_value(v).unwrap()
}

fn main_track(p: &Project) -> String {
    p.tracks.iter().find(|t| t.main).unwrap().id.0.clone()
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            let ft = e.file_type().unwrap();
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_symlink() {
                out.insert(rel, format!("->{}", std::fs::read_link(&p).unwrap().display()).into_bytes());
            } else {
                out.insert(rel, std::fs::read(&p).unwrap_or_default());
            }
        }
    }
    out
}


fn marks_ok(kind: &str, dur: Option<i64>, a: Option<i64>, b: Option<i64>, got: (Option<i64>, Option<i64>)) -> Result<(), String> {
    let d = match dur {
        Some(d) if d > 0 && kind != "image" => d,
        _ => return if got == (None, None) { Ok(()) } else { Err("没时长或是图片却留了入出点".into()) },
    };
    let (gi, go) = got;
    if gi.is_some_and(|x| !(0..d).contains(&x)) {
        return Err("入点不在 [0, 时长)".into());
    }
    if go.is_some_and(|y| y <= 0 || y > d) {
        return Err("出点不在 (0, 时长]".into());
    }
    if let (Some(x), Some(y)) = got {
        if x >= y {
            return Err("入点不在出点前面".into());
        }
    }
    let a_valid = a.filter(|x| (0..d).contains(x));
    if gi != a_valid {
        return Err("合法的入点必须原样留着、不合法的必须丢掉".into());
    }
    let b_clamped = b.filter(|y| *y > 0).map(|y| y.min(d));
    let want_out = match (a_valid, b_clamped) {
        (Some(x), Some(y)) if x >= y => None,
        (_, y) => y,
    };
    if go != want_out {
        return Err(format!("出点应为 {want_out:?}"));
    }
    Ok(())
}

#[test]
fn b229_marks_read_from_any_bin_are_clamped_and_idempotent() {
    let t = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
    let id = store.create(None, yunxin_app::new_project).unwrap().id;
    let bin = store.dir(&id).unwrap().join("media.json");
    let kinds = ["video", "audio", "image"];
    let durs: Vec<Option<i64>> = std::iter::once(None).chain((-1..=6).map(Some)).collect();
    let marks: Vec<Option<i64>> = std::iter::once(None).chain((-2..=8).map(Some)).collect();
    let mut cases = Vec::new();
    let mut items = Vec::new();
    for kind in kinds {
        for &dur in &durs {
            for &a in &marks {
                for &b in &marks {
                    let n = cases.len();
                    let mut v = json!({"path": format!("/没有/{n}.mp4"), "name": format!("{n}.mp4"), "kind": kind, "hasAudio": false, "size": 1, "addedAt": 1});
                    if let Some(d) = dur { v["duration"] = d.into(); }
                    if let Some(x) = a { v["markIn"] = x.into(); }
                    if let Some(y) = b { v["markOut"] = y.into(); }
                    items.push(v);
                    cases.push((kind, dur, a, b));
                }
            }
        }
    }
    assert_eq!(cases.len(), 3888);
    std::fs::write(&bin, serde_json::to_vec(&items).unwrap()).unwrap();
    let media = Media::new(store.clone(), t.path().join("cache"), None);
    let got = media.list(&id).unwrap();
    assert_eq!(got.len(), cases.len());
    for (case, m) in cases.iter().zip(&got) {
        let (kind, dur, a, b) = *case;
        if let Err(why) = marks_ok(kind, dur, a, b, (m.mark_in, m.mark_out)) {
            panic!("入出点收回不对：种类 {kind}、时长 {dur:?}、存的入点 {a:?}、出点 {b:?} → 读出 {:?}，{why}", (m.mark_in, m.mark_out));
        }
    }
    std::fs::write(&bin, serde_json::to_vec(&got).unwrap()).unwrap();
    let again = Media::new(store, t.path().join("cache"), None).list(&id).unwrap();
    for ((case, x), y) in cases.iter().zip(&got).zip(&again) {
        assert_eq!((x.mark_in, x.mark_out), (y.mark_in, y.mark_out), "收回不幂等：{case:?}");
    }
}

#[test]
fn b229_set_marks_persist_across_reopen_and_vanish_on_remove() {
    let seed = 229;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
    let id = store.create(None, yunxin_app::new_project).unwrap().id;
    let bin = store.dir(&id).unwrap().join("media.json");
    let durs = [None, Some(0), Some(1), Some(7), Some(10_000_000), Some(i64::MAX)];
    let kinds = ["video", "audio", "image"];
    let items: Vec<Value> = (0..18)
        .map(|n| {
            let mut v = json!({"path": format!("/没有/{n}.mp4"), "name": "x", "kind": kinds[n % 3], "hasAudio": false, "size": 1, "addedAt": 1});
            if let Some(d) = durs[n / 3] { v["duration"] = d.into(); }
            v
        })
        .collect();
    std::fs::write(&bin, serde_json::to_vec(&items).unwrap()).unwrap();
    let edge = [None, Some(i64::MIN), Some(-1), Some(0), Some(1), Some(6), Some(7), Some(8), Some(9_999_999), Some(10_000_000), Some(i64::MAX)];
    for case in 0..400 {
        let n = r.below(items.len() as u64) as usize;
        let path = format!("/没有/{n}.mp4");
        let a = if r.chance(50) { *r.pick(&edge) } else { Some(r.range(-5, 12_000_000)) };
        let b = if r.chance(50) { *r.pick(&edge) } else { Some(r.range(-5, 12_000_000)) };
        let saved = Media::new(store.clone(), t.path().join("cache"), None).set_marks(&id, &path, a, b).unwrap();
        let kind = kinds[n % 3];
        let dur = durs[n / 3];
        if let Err(why) = marks_ok(kind, dur, a, b, (saved.mark_in, saved.mark_out)) {
            panic!("种子 {seed} 第 {case} 组：{kind} 时长 {dur:?} 标 {a:?}..{b:?} → {:?}：{why}", (saved.mark_in, saved.mark_out));
        }
        let back: Vec<MediaItem> = Media::new(store.clone(), t.path().join("cache"), None).list(&id).unwrap();
        let it = back.iter().find(|m| m.path == path).unwrap();
        assert_eq!((it.mark_in, it.mark_out), (saved.mark_in, saved.mark_out), "种子 {seed} 第 {case} 组：重开后入出点变了");
    }
    let m = Media::new(store.clone(), t.path().join("cache"), None);
    for n in 0..items.len() {
        m.remove(&id, &format!("/没有/{n}.mp4")).unwrap();
    }
    let text = std::fs::read_to_string(&bin).unwrap();
    assert!(!text.contains("markIn") && !text.contains("markOut"), "{text}");
}


#[test]
fn draft_ids_that_pass_never_leave_the_drafts_folder() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("P");
    let store = Store::new(root.clone(), t.path().join("T"));
    let judge = |id: &str| {
        let ok = check_id(id).is_ok();
        let model = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        assert_eq!(ok, model, "编号 {id:?} 的判断跟规矩不一致");
        if ok {
            let d = store.dir(id).unwrap();
            assert_eq!(d.parent(), Some(root.as_path()), "编号 {id:?} 拼出的路径跑出去了：{}", d.display());
            assert!(matches!(d.components().last(), Some(std::path::Component::Normal(_))), "{id:?}");
            assert_eq!(d.file_name().and_then(|n| n.to_str()), Some(id));
        } else {
            assert_eq!(store.dir(id).unwrap_err().code, "invalid", "{id:?}");
        }
    };
    judge("");
    for a in 0u8..128 {
        let s = String::from_utf8(vec![a]).unwrap();
        judge(&s);
        for b in 0u8..128 {
            judge(&String::from_utf8(vec![a, b]).unwrap());
        }
    }
    let alphabet: Vec<char> = "aZ09-_./\\: \u{0}\n草稿..%".chars().collect();
    let mut r = Rng::new(7);
    for _ in 0..20_000 {
        let len = r.below(80) as usize;
        let s: String = (0..len).map(|_| *r.pick(&alphabet)).collect();
        judge(&s);
    }
}

#[test]
fn renamed_drafts_always_get_a_clean_bounded_name() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("P"), t.path().join("T"));
    let id = store.create(Some("原名"), yunxin_app::new_project).unwrap().id;
    let alphabet: Vec<char> = " \t\n\r\u{7}\u{1b}a门店😀\u{200b}/.".chars().collect();
    let mut r = Rng::new(31);
    for n in [79usize, 80, 81, 82, 200] {
        for (pre, post) in [("", ""), ("  ", " \t"), ("\u{7}", "\u{1b}")] {
            let name = format!("{pre}{}{post}", "门".repeat(n));
            let (info, _) = store.rename(&id, &name).unwrap();
            assert_eq!(info.name.chars().count(), n.min(80), "{n} 个字、两头 {pre:?}/{post:?}");
        }
    }
    for case in 0..300 {
        let len = r.below(120) as usize;
        let name: String = (0..len).map(|_| *r.pick(&alphabet)).collect();
        let before = store.read(&id).unwrap()["name"].clone();
        match store.rename(&id, &name) {
            Ok((info, doc)) => {
                let want: String = name.trim().chars().filter(|c| !c.is_control()).take(80).collect();
                assert_eq!(info.name, want, "第 {case} 组 {name:?}");
                assert!(!want.is_empty() && !want.chars().any(char::is_control) && want.chars().count() <= 80);
                assert_eq!(doc["name"], json!(want));
            }
            Err(e) => {
                assert_eq!(e.code, "invalid", "第 {case} 组 {name:?}");
                assert!(name.trim().chars().all(char::is_control), "第 {case} 组 {name:?} 有字却被拒了");
                assert_eq!(store.read(&id).unwrap()["name"], before, "改名失败草稿却变了");
            }
        }
    }
}


fn timelines_project(r: &mut Rng) -> (Project, bool) {
    let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
    let mut any = false;
    let lines = r.range(1, 4);
    let mut n = 0;
    for i in 0..lines {
        if i > 0 {
            p = yunxin_core::apply(&p, &ops(json!([{"op": "add_timeline"}]))).unwrap().project;
        }
        let clips = if r.chance(40) { 0 } else { r.range(1, 3) };
        for k in 0..clips {
            n += 1;
            let op = json!([{"op": "add_clip", "track": main_track(&p), "clip": {"id": format!("c{n}"), "start": k * 1_000_000, "src_in": 0, "src_out": 1_000_000,
                "source": {"type": "video", "path": "a.mp4", "duration": 10_000_000}}}]);
            p = yunxin_core::apply(&p, &ops(op)).unwrap().project;
            any = true;
        }
    }
    if !p.timelines.is_empty() {
        let to = p.timelines[r.below(p.timelines.len() as u64) as usize].id.clone();
        if p.timelines.iter().any(|t| t.id == to && t.body.is_some()) {
            p = yunxin_core::apply(&p, &[Op::SwitchTimeline { timeline: to }]).unwrap().project;
        }
    }
    (p, any)
}

#[test]
fn b066_auto_versions_skip_only_drafts_empty_on_every_timeline() {
    let seed = 66;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let mut only_elsewhere = 0;
    for case in 0..250 {
        let (p, any) = timelines_project(&mut r);
        let here = p.tracks.iter().any(|t| !t.clips.is_empty());
        if any && !here {
            only_elsewhere += 1;
        }
        let draft = t.path().join(format!("d{case}"));
        std::fs::create_dir_all(&draft).unwrap();
        let saved = yunxin_app::history::save(&draft, &p, "编辑中自动存", false, 1_000_000).unwrap();
        assert_eq!(saved.is_some(), any, "种子 {seed} 第 {case} 组：时间线 {} 条、眼前这条有片段 {here}、任何一条有片段 {any}，自动存 = {saved:?}", p.timelines.len().max(1));
        if any {
            assert_eq!(yunxin_app::history::save(&draft, &p, "AI 改之前", false, 1_000_100).unwrap(), None, "种子 {seed} 第 {case} 组：同样内容又存了一份");
            assert_eq!(yunxin_app::history::summary(&p, &p), "跟现在一样");
        } else {
            assert!(yunxin_app::history::save(&draft, &p, "手动存的", true, 1_000_200).unwrap().is_some(), "手动存的空草稿也要存");
        }
    }
    assert!(only_elsewhere >= 10, "生成器没造出足够多「片段只在别的时间线上」的草稿：{only_elsewhere}");
}


const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

fn snap_names(d: &Path) -> BTreeSet<String> {
    std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

#[test]
fn version_pruning_follows_the_written_retention_rules() {
    let seed = 4040;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let now: u64 = 1_765_000_000_000;
    for case in 0..300 {
        let d = t.path().join(format!("v{case}"));
        std::fs::create_dir_all(&d).unwrap();
        let n = r.below(120);
        let mut entries: Vec<(u64, String, bool)> = Vec::new();
        for _ in 0..n {
            let age = match r.below(4) {
                0 => r.below(3 * HOUR),
                1 => r.below(3 * DAY),
                2 => r.below(40 * DAY),
                _ => HOUR * r.below(60) + r.below(3) * 1000,
            };
            let at = now.saturating_sub(age) + if r.chance(3) { 5 * HOUR } else { 0 };
            let h = format!("{:012x}", r.next() & 0xffff_ffff_ffff);
            let manual = r.chance(20);
            let name = format!("{at:013}-{h}{}", if manual { "-m" } else { "" });
            std::fs::write(d.join(format!("{name}.json")), b"{}").unwrap();
            entries.push((at, name, manual));
        }
        let junk = ["乱放的.json", "1700000000000-xyz.json", "1700000000000-0123456789ab.tmp", "1700000000000-0123456789AB.json"];
        for j in junk {
            std::fs::write(d.join(j), b"x").unwrap();
        }
        entries.sort_by(|a, b| (b.0, &b.1).cmp(&(a.0, &a.1)));
        entries.dedup_by(|a, b| a.1 == b.1);
        yunxin_app::history::prune(&d, now);
        let left = snap_names(&d);
        for j in junk {
            assert!(left.contains(j), "种子 {seed} 第 {case} 组：不认识的文件 {j} 被删了");
        }
        let kept = |name: &str| left.contains(&format!("{name}.json"));
        let manuals: Vec<_> = entries.iter().filter(|e| e.2).collect();
        for (i, e) in manuals.iter().enumerate() {
            assert_eq!(kept(&e.1), i < yunxin_app::history::MAX_MANUAL, "种子 {seed} 第 {case} 组：手动存的第 {i} 新那份 {}", e.1);
        }
        let mut slots = BTreeSet::new();
        let winners: Vec<&String> = entries
            .iter()
            .filter(|e| !e.2)
            .filter(|e| {
                let age = now.saturating_sub(e.0);
                age < 2 * HOUR || slots.insert(if age < 48 * HOUR { (0, e.0 / HOUR) } else { (1, e.0 / DAY) })
            })
            .map(|e| &e.1)
            .collect();
        for e in entries.iter().filter(|e| !e.2) {
            let want = winners.iter().position(|w| **w == e.1).is_some_and(|i| i < yunxin_app::history::MAX_AUTO);
            assert_eq!(kept(&e.1), want, "种子 {seed} 第 {case} 组：自动存的 {}（{} 小时前）", e.1, now.saturating_sub(e.0) / HOUR);
        }
        if let Some(newest) = entries.iter().find(|e| !e.2) {
            assert!(kept(&newest.1), "最新那份自动存的被删了");
        }
        yunxin_app::history::prune(&d, now);
        assert_eq!(snap_names(&d), left, "种子 {seed} 第 {case} 组：清第二遍还在删");
    }
}

#[test]
fn version_names_accepted_are_plain_and_own_names_are_always_accepted() {
    let mut r = Rng::new(26);
    let alphabet: Vec<char> = "0123456789abcdefABm-/.\\草".chars().collect();
    for _ in 0..200_000 {
        let len = if r.chance(50) { r.range(24, 30) as usize } else { r.below(40) as usize };
        let s: String = (0..len).map(|_| *r.pick(&alphabet)).collect();
        if yunxin_app::history::is_snap(&s) {
            assert!(s.is_ascii() && (s.len() == 26 || s.len() == 28) && !s.contains(['/', '.', '\\']), "{s:?}");
        }
    }
    for _ in 0..50_000 {
        let at = r.below(10_000_000_000_000);
        let h = format!("{:012x}", r.next() & 0xffff_ffff_ffff);
        let auto = format!("{at:013}-{h}");
        assert!(yunxin_app::history::is_snap(&auto), "{auto}");
        assert!(yunxin_app::history::is_snap(&format!("{auto}-m")), "{auto}-m");
    }
    for _ in 0..20_000 {
        let at = r.below(10_000_000_000_000);
        let h = format!("{:012x}", r.next() & 0xffff_ffff_ffff);
        let auto = format!("{at:013}-{h}");
        let mut bytes = auto.clone().into_bytes();
        let pos = if r.chance(50) { r.below(13) as usize } else { 14 + r.below(12) as usize };
        let bad = if pos < 13 { *r.pick(&[b'a', b'f', b'g', b'z', b'A']) } else { *r.pick(&[b'g', b'h', b'z', b'G', b'A', b'F', b'.', b'/']) };
        bytes[pos] = bad;
        let s = String::from_utf8(bytes).unwrap();
        assert!(!yunxin_app::history::is_snap(&s), "不该认：{s:?}（原 {auto}）");
    }
}


fn write_refs(app: &App, id: &str, refs: &[(u8, String)]) {
    let dir = app.store.dir(id).unwrap();
    let mut doc = app.store.read(id).unwrap();
    let mut media = Vec::new();
    let mut undo = Vec::new();
    let mut version = Vec::new();
    for (i, (where_, path)) in refs.iter().enumerate() {
        match where_ % 4 {
            0 => {
                doc["meta"][format!("r{i}")] = json!(path);
            }
            1 => media.push(json!({ "path": path })),
            2 => undo.push(json!({ "path": path })),
            _ => version.push(json!({ "path": path })),
        }
    }
    app.store.write(id, &doc).unwrap();
    std::fs::write(dir.join("media.json"), serde_json::to_vec(&media).unwrap()).unwrap();
    std::fs::create_dir_all(dir.join(".yunxin/versions")).unwrap();
    std::fs::write(dir.join(".yunxin/history.json"), serde_json::to_vec(&json!({ "undo": undo })).unwrap()).unwrap();
    std::fs::write(dir.join(".yunxin/versions/1700000000000-0123456789ab.json"), serde_json::to_vec(&json!({ "project": { "meta": version } })).unwrap()).unwrap();
}

#[test]
fn b090_purging_never_breaks_a_surviving_reference() {
    let seed = 90;
    let mut r = Rng::new(seed);
    for case in 0..120 {
        let t = tempfile::tempdir().unwrap();
        let app = app_at(t.path());
        let outside = t.path().join("外接盘/素材.mp4");
        std::fs::create_dir_all(outside.parent().unwrap()).unwrap();
        std::fs::write(&outside, b"outside-bytes").unwrap();
        let n = r.range(3, 6) as usize;
        let ids: Vec<String> = (0..n).map(|i| app.store.create(Some(&format!("草稿{i}")), yunxin_app::new_project).unwrap().id).collect();
        for id in &ids {
            let f = app.store.dir(id).unwrap().join("assets/f.bin");
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, id.as_bytes()).unwrap();
        }
        let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        for i in 0..n {
            let mut refs = vec![(r.below(4) as u8, outside.display().to_string())];
            for j in 0..n {
                if i != j && r.chance(30) {
                    edges.insert((i, j));
                    let path = match r.below(3) {
                        0 => app.store.root().join(&ids[j]).join("assets/f.bin").display().to_string(),
                        1 => app.store.trash_root().join(&ids[j]).join("assets/f.bin").display().to_string(),
                        _ => format!("../{}/assets/f.bin", ids[j]),
                    };
                    refs.push((r.below(4) as u8, path));
                }
            }
            write_refs(&app, &ids[i], &refs);
        }
        let deleted: Vec<usize> = (0..n).filter(|_| r.chance(60)).collect();
        if deleted.is_empty() {
            continue;
        }
        for &i in &deleted {
            app.store.delete(&ids[i]).unwrap();
        }
        let home: Vec<usize> = (0..n).filter(|i| !deleted.contains(i)).collect();
        let empty_all = r.chance(30);
        let asked: Vec<usize> = if empty_all { deleted.clone() } else { deleted.iter().copied().filter(|_| r.chance(60)).collect() };
        let corrupt = !home.is_empty() && r.chance(10);
        if corrupt {
            let victim = &ids[*r.pick(&home)];
            std::fs::write(app.store.dir(victim).unwrap().join("media.json"), b"{").unwrap();
        }
        let home_before: Vec<_> = home.iter().map(|&i| tree(&app.store.dir(&ids[i]).unwrap())).collect();
        let input = format!("种子 {seed} 第 {case} 组：{n} 份草稿，引用 {edges:?}，删进回收站 {deleted:?}，彻底删 {asked:?}（清空 {empty_all}），首页有坏文件 {corrupt}");
        let got = if empty_all {
            yunxin_app::recycle::empty(&app)
        } else {
            yunxin_app::recycle::delete_forever(&app, &asked.iter().map(|&i| ids[i].clone()).collect::<Vec<_>>())
        };
        if corrupt && !asked.is_empty() {
            assert!(got.is_err(), "{input}：首页草稿的引用读不了却删了");
            for &i in &deleted {
                assert!(app.store.trash_root().join(&ids[i]).is_dir(), "{input}：报错了却删掉了 {i}");
            }
            continue;
        }
        let got = got.unwrap_or_else(|e| panic!("{input}：{e:?}"));
        let mut alive: BTreeSet<usize> = (0..n).filter(|i| !asked.contains(i)).collect();
        loop {
            let more: Vec<usize> = asked.iter().copied().filter(|j| !alive.contains(j) && alive.iter().any(|&i| edges.contains(&(i, *j)))).collect();
            if more.is_empty() { break; }
            alive.extend(more);
        }
        let want_deleted: BTreeSet<String> = asked.iter().filter(|j| !alive.contains(j)).map(|&j| format!("草稿{j}")).collect();
        let want_kept: BTreeSet<String> = asked.iter().filter(|j| alive.contains(j)).map(|&j| ids[j].clone()).collect();
        assert_eq!(got.deleted.iter().cloned().collect::<BTreeSet<_>>(), want_deleted, "{input}");
        assert_eq!(got.kept.iter().map(|k| k.id.clone()).collect::<BTreeSet<_>>(), want_kept, "{input}");
        for k in &got.kept {
            assert!(!k.used_by.is_empty(), "{input}：留着的 {} 没说谁在用", k.id);
        }
        for i in 0..n {
            let exists = app.store.root().join(&ids[i]).is_dir() || app.store.trash_root().join(&ids[i]).is_dir();
            assert_eq!(exists, alive.contains(&i), "{input}：草稿{i} 在不在不对");
        }
        for &(i, j) in &edges {
            if alive.contains(&i) {
                let target = [app.store.root(), app.store.trash_root()].iter().any(|d| d.join(&ids[j]).join("assets/f.bin").is_file());
                assert!(target, "{input}：还在的草稿{i} 用着的草稿{j} 的文件没了");
            }
        }
        for (k, &i) in home.iter().enumerate() {
            assert_eq!(tree(&app.store.dir(&ids[i]).unwrap()), home_before[k], "{input}：首页草稿{i} 被动了");
        }
        assert_eq!(std::fs::read(&outside).unwrap(), b"outside-bytes", "{input}：外面的素材被动了");
    }
}


#[test]
fn b194_drafts_only_move_into_folders_that_hold_nothing_but_drafts() {
    let seed = 194;
    let mut r = Rng::new(seed);
    let (mut moved, mut refused) = (0, 0);
    for case in 0..120 {
        let t = tempfile::tempdir().unwrap();
        let app = app_at(t.path());
        app.store.create(Some("探店"), yunxin_app::new_project).unwrap();
        let gone = app.store.create(Some("删了的"), yunxin_app::new_project).unwrap();
        app.store.delete(&gone.id).unwrap();
        let home = t.path().join("选的文件夹");
        let mut plan = Vec::new();
        let mut clean = true;
        for sub in ["Projects", "最近删除"] {
            let state = r.below(7);
            let d = home.join(sub);
            match state {
                0 => {}
                1 => std::fs::create_dir_all(&d).unwrap(),
                2 | 3 => {
                    for k in 0..r.range(1, 3) {
                        let draft = d.join(format!("q{k}"));
                        std::fs::create_dir_all(&draft).unwrap();
                        std::fs::write(draft.join("project.yxproj"), b"{}").unwrap();
                    }
                    if state == 3 {
                        std::fs::write(d.join(".DS_Store"), b"").unwrap();
                        std::fs::create_dir_all(d.join(".隐藏的")).unwrap();
                    }
                }
                4 => {
                    std::fs::create_dir_all(d.join("写代码")).unwrap();
                    std::fs::write(d.join("写代码/main.rs"), b"fn main() {}").unwrap();
                    clean = false;
                }
                5 => {
                    std::fs::create_dir_all(&d).unwrap();
                    std::fs::write(d.join("笔记.txt"), b"x").unwrap();
                    clean = false;
                }
                _ => {
                    std::fs::create_dir_all(d.join("q9")).unwrap();
                    std::fs::write(d.join("project.yxproj"), b"{}").unwrap();
                    clean = false;
                }
            }
            plan.push((sub, state));
        }
        let before = tree(&home);
        let old_root = app.store.root();
        let got = yunxin_app::storage::move_to(&app, home.to_str().unwrap());
        let input = format!("种子 {seed} 第 {case} 组：{plan:?}");
        if clean {
            let m = got.unwrap_or_else(|e| panic!("{input}：只有草稿却没搬：{e:?}"));
            assert_eq!(m.drafts, 2, "{input}");
            assert_eq!(app.store.root(), home.join("Projects"), "{input}");
            moved += 1;
        } else {
            let e = got.expect_err(&input);
            assert_eq!(e.code, "invalid", "{input}：{e:?}");
            assert_eq!(app.store.root(), old_root, "{input}：没搬却换了位置");
            assert!(app.settings.load().storage.home.is_none(), "{input}：没搬却记进了设置");
            assert_eq!(tree(&home), before, "{input}：新地方原有的东西被动了");
            refused += 1;
        }
    }
    assert!(moved >= 5 && refused >= 5, "两种情况都要覆盖到：搬了 {moved}、拒了 {refused}");
}


#[test]
fn b108_save_targets_never_overwrite_without_a_one_time_approval() {
    let seed = 108;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let app = app_at(t.path());
    let outside = t.path().join("外面的.png");
    std::fs::write(&outside, b"outside").unwrap();
    for case in 0..200 {
        let d = t.path().join(format!("out{case}"));
        std::fs::create_dir_all(&d).unwrap();
        let names = [d.join("封面.png"), d.join("封面 (2).png"), d.join("b.jpg")];
        let mut approved: BTreeSet<PathBuf> = BTreeSet::new();
        let mut log = Vec::new();
        for _ in 0..r.range(1, 14) {
            let p = r.pick(&names).clone();
            let op = r.below(6);
            log.push((op, p.file_name().unwrap().to_string_lossy().into_owned()));
            let input = format!("种子 {seed} 第 {case} 组：{log:?}");
            match op {
                0 => {
                    app.approve_save_path(&p);
                    approved.insert(p);
                }
                1 => {
                    if p.symlink_metadata().is_err() {
                        std::fs::write(&p, b"old").unwrap();
                    }
                }
                2 => {
                    if p.symlink_metadata().is_err() {
                        #[cfg(unix)]
                        std::os::unix::fs::symlink(if r.chance(50) { outside.clone() } else { d.join("不存在.png") }, &p).unwrap();
                    }
                }
                3 => {
                    let _ = std::fs::remove_file(&p);
                }
                _ => {
                    let is_link = p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
                    let got = app.resolve_save_target(p.clone());
                    if is_link {
                        assert!(got.is_err(), "{input}：软链没拒");
                    } else if approved.remove(&p) {
                        assert_eq!(got.unwrap(), (p.clone(), true), "{input}：确认过的没放行");
                    } else {
                        let (q, ok) = got.unwrap();
                        assert!(!ok, "{input}");
                        assert!(q.symlink_metadata().is_err(), "{input}：给的位置 {} 已经有东西", q.display());
                        if p.symlink_metadata().is_err() {
                            assert_eq!(q, p, "{input}：空位置却改了名");
                        }
                        assert_eq!((q.parent(), q.extension()), (p.parent(), p.extension()), "{input}：{}", q.display());
                    }
                }
            }
        }
        for p in approved {
            let _ = app.resolve_save_target(p);
        }
    }
    assert_eq!(std::fs::read(&outside).unwrap(), b"outside");
}

#[test]
fn b108_recording_to_a_given_path_never_overwrites_or_follows_links() {
    use yunxin_app::record::{Mic, Recorder, Sink, Stop};
    let seed = 1080;
    let mut r = Rng::new(seed);
    let mic: Mic = Arc::new(|mut sink: Sink| {
        sink(&vec![0.25f32; 3200]);
        Ok((16000, Box::new(|| {}) as Stop))
    });
    let rec = Recorder::new(mic);
    let t = tempfile::tempdir().unwrap();
    let outside = t.path().join("外面的.wav");
    for case in 0..200 {
        std::fs::write(&outside, b"outside").unwrap();
        let d = t.path().join(format!("r{case}"));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("录音.wav");
        let before = r.below(4);
        let during = r.below(3);
        let approved = r.chance(50);
        let input = format!("种子 {seed} 第 {case} 组：开录前 {before}、中途 {during}、确认过 {approved}");
        match before {
            1 => std::fs::write(&p, b"old-take").unwrap(),
            2 => std::os::unix::fs::symlink(&outside, &p).unwrap(),
            3 => std::os::unix::fs::symlink(d.join("没有.wav"), &p).unwrap(),
            _ => {}
        }
        let started = rec.start_checked("草稿", &d, 0, Some(p.to_str().unwrap()), approved);
        if before >= 2 {
            assert!(started.is_err(), "{input}：软链没拒");
            assert_eq!(std::fs::read(&outside).unwrap(), b"outside");
            continue;
        }
        let first = started.unwrap_or_else(|e| panic!("{input}：{e:?}"));
        if approved || before == 0 {
            assert_eq!(first, p, "{input}");
        } else {
            assert_ne!(first, p, "{input}：没确认却要写已有的文件");
        }
        let squatter = first.clone();
        if first.symlink_metadata().is_err() {
            match during {
                1 => std::fs::write(&squatter, b"someone").unwrap(),
                2 => std::os::unix::fs::symlink(&outside, &squatter).unwrap(),
                _ => {}
            }
        }
        let placed = first.symlink_metadata().is_ok();
        let got = rec.stop("草稿");
        assert_eq!(std::fs::read(&outside).unwrap(), b"outside", "{input}：软链指着的被写了");
        if before == 1 && !approved {
            assert_eq!(std::fs::read(&p).unwrap(), b"old-take", "{input}：旧录音被盖了");
        }
        let is_link = squatter.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
        if is_link {
            assert!(got.is_err(), "{input}：中途换成软链却写了");
            continue;
        }
        let got = got.unwrap_or_else(|e| panic!("{input}：{e:?}"));
        let meta = got.path.symlink_metadata().unwrap();
        assert!(meta.file_type().is_file(), "{input}");
        assert_eq!(&std::fs::read(&got.path).unwrap()[..4], b"RIFF", "{input}");
        if placed && during == 1 && !approved {
            assert_eq!(std::fs::read(&squatter).unwrap(), b"someone", "{input}：中途放的文件被盖了");
            assert_ne!(got.path, squatter, "{input}");
        }
    }
}


#[test]
fn b020_cover_time_lands_inside_the_first_main_clip() {
    let seed = 20;
    let mut r = Rng::new(seed);
    let all = yunxin_templates::templates();
    assert!(!all.is_empty());
    let mut checked = 0;
    for case in 0..all.len() * 2 {
        let t = &all[case % all.len()];
        let natural = (t.beats * t.music.beat * 1e6) as i64;
        let len = match r.below(4) {
            0 => r.range(1, 40_000),
            1 => natural,
            2 => r.range(1, natural.max(2)),
            _ => r.range(natural, natural * 2 + 1),
        };
        let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        let tr = main_track(&p);
        let lead = r.chance(30);
        let mut list = Vec::new();
        if lead {
            list.push(json!({"op": "add_clip", "track": tr, "clip": {"id": "lead", "start": 0, "src_in": 0, "src_out": 2_000_000, "source": {"type": "video", "path": "a.mp4", "duration": 10_000_000}}}));
        }
        list.push(json!({"op": "add_clip", "track": tr, "clip": {"id": "tpl", "start": if lead { 2_000_000 } else { 0 }, "src_in": 0, "src_out": len,
            "source": {"type": "template", "template": t.id, "duration": len, "params": {}}}}));
        match yunxin_core::apply(&p, &ops(json!(list))) {
            Ok(c) => p = c.project,
            Err(_) => continue,
        }
        checked += 1;
        let c = p.tracks.iter().find(|t| t.main).unwrap().clips.first().unwrap();
        let at = yunxin_app::preview::cover_time(&p);
        let input = format!("种子 {seed} 第 {case} 组：模板 {}、长 {len}、前面有视频 {lead}", t.id);
        if lead {
            assert_eq!(at, c.start, "{input}");
        } else {
            assert!(c.start <= at && at < c.end().max(c.start + 1), "{input}：封面 {at} 不在模板片段 [{}, {}) 里", c.start, c.end());
            let beat = (t.cover * t.music.beat * 1e6) as i64;
            if beat < c.len() {
                assert_eq!(at, c.start + beat.max(0), "{input}：不是模板的封面拍");
            }
        }
    }
    assert!(checked >= all.len(), "能放上的模板片段太少：{checked}");
}

#[test]
fn cover_time_stays_inside_the_film_after_trimming() {
    let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
    let tr = main_track(&p);
    p = yunxin_core::apply(&p, &ops(json!([{"op": "add_clip", "track": tr, "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": 10_000_000,
        "source": {"type": "video", "path": "a.mp4", "duration": 10_000_000}}}]))).unwrap().project;
    p.cover = Some(yunxin_core::Cover { at: Some(8_000_000), ..Default::default() });
    p = yunxin_core::apply(&p, &[Op::CutRange { start: 5_000_000, end: 10_000_000 }]).unwrap().project;
    let len = yunxin_core::duration(&p);
    let at = yunxin_app::preview::cover_time(&p);
    assert!(len > 0 && (0..len).contains(&at), "片长 {len}，封面时刻 {at}");
}


fn random_json(r: &mut Rng, depth: u32, nulls: bool) -> Value {
    let keys = ["a", "b", "c", "d"];
    match r.below(if depth == 0 { 4 } else { 6 }) {
        0 if nulls => Value::Null,
        0 | 1 => json!(r.range(-3, 3)),
        2 => json!(r.chance(50)),
        3 => json!(*r.pick(&["", "x", "门店"])),
        _ => {
            let mut m = serde_json::Map::new();
            for _ in 0..r.below(4) {
                m.insert(r.pick(&keys).to_string(), random_json(r, depth - 1, nulls));
            }
            Value::Object(m)
        }
    }
}

#[test]
fn settings_merge_patch_is_idempotent_and_keeps_every_written_leaf() {
    fn leaves_hold(patch: &Value, merged: &Value) -> bool {
        match patch {
            Value::Object(p) => p.iter().all(|(k, v)| match v {
                Value::Null => merged.get(k).is_none(),
                Value::Object(_) => merged.get(k).is_some_and(|m| leaves_hold(v, m)),
                other => merged.get(k) == Some(other),
            }),
            other => merged == other,
        }
    }
    let seed = 7396;
    let mut r = Rng::new(seed);
    for case in 0..20_000 {
        let target = random_json(&mut r, 3, false);
        let patch = random_json(&mut r, 3, true);
        let mut once = target.clone();
        yunxin_app::settings::merge_patch(&mut once, &patch);
        let mut twice = once.clone();
        yunxin_app::settings::merge_patch(&mut twice, &patch);
        let input = format!("种子 {seed} 第 {case} 组：原 {target}，改 {patch}");
        assert_eq!(once, twice, "{input}：合并两次跟一次不一样");
        assert!(leaves_hold(&patch, &once), "{input}：合并后 {once}");
        if let (Value::Object(t), Value::Object(p)) = (&target, &patch) {
            for (k, v) in t {
                if !p.contains_key(k) {
                    assert_eq!(once.get(k), Some(v), "{input}：没提到的 {k} 变了");
                }
            }
        }
    }
}

#[test]
fn settings_set_is_all_or_nothing() {
    let seed = 1234;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let s = yunxin_app::settings::SettingsStore::new(t.path());
    let pieces: Vec<(&str, Value)> = vec![
        ("storage", json!({ "autoEmptyBin": true })),
        ("storage", json!({ "autoEmptyBin": false })),
        ("preview", json!({ "proxySize": 720 })),
        ("preview", json!({ "proxySize": 999 })),
        ("preview", json!({ "proxyOn": false, "keepPitch": true })),
        ("shop", json!({ "name": "星河租车" })),
        ("shop", json!({ "name": null })),
        ("media", json!({ "copyOnImport": true })),
        ("ui", json!({ "theme": "dark", "anything": [1, 2] })),
        ("nope", json!(1)),
        ("storage", json!({ "typo": 1 })),
        ("ai", json!({ "keys": { "custom": "sk-abcdefghijklmn" } })),
        ("ai", json!({ "keys": { "custom": null } })),
        ("ai", json!({ "keys": { "bogus": "sk-1234567890" } })),
        ("ai", json!({ "keys": { "custom": 5 } })),
        ("ai", json!({ "keys": { "custom": "   " } })),
        ("ai", json!({ "model": "m1", "thinking": true })),
        ("ai", json!(null)),
        ("export", json!({ "dir": "/tmp/x" })),
    ];
    let read = |p: &Path| std::fs::read(p).ok();
    for case in 0..400 {
        let mut patch = serde_json::Map::new();
        for _ in 0..r.range(1, 3) {
            let (k, v) = r.pick(&pieces).clone();
            let entry = patch.entry(k.to_string()).or_insert(json!({}));
            yunxin_app::settings::merge_patch(entry, &v);
            if v.is_null() { patch.insert(k.to_string(), Value::Null); }
        }
        let patch = Value::Object(patch);
        let (sf, kf) = (read(&t.path().join("settings.json")), read(&t.path().join("secrets.json")));
        let input = format!("种子 {seed} 第 {case} 组：{patch}");
        match s.set(&patch) {
            Err(_) => {
                assert_eq!(read(&t.path().join("settings.json")), sf, "{input}：报错了设置却变了");
                assert_eq!(read(&t.path().join("secrets.json")), kf, "{input}：报错了钥匙却变了");
            }
            Ok(view) => {
                let saved = serde_json::to_value(s.load()).unwrap();
                for (k, v) in patch.as_object().unwrap() {
                    let Value::Object(fields) = v else { continue };
                    for (f, x) in fields {
                        if k == "ai" && f == "keys" {
                            for (name, key) in x.as_object().unwrap() {
                                let stored = s.secrets().keys.get(name).cloned();
                                match key {
                                    Value::Null => assert!(stored.is_none(), "{input}"),
                                    Value::String(text) => {
                                        assert_eq!(stored, Some(json!(text.trim())), "{input}");
                                        let shown = view["ai"]["keys"][name].as_str().unwrap();
                                        assert!(!shown.contains(text.trim()) || text.trim().chars().count() <= 8 && shown == "…", "{input}：钥匙原样给了界面");
                                    }
                                    _ => unreachable!(),
                                }
                            }
                        } else if x.is_null() {
                            assert!(saved[k].get(f).is_none(), "{input}");
                        } else {
                            assert_eq!(&saved[k][f], x, "{input}：{k}.{f} 没存上");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn masked_keys_never_reveal_the_key() {
    let mut r = Rng::new(8);
    let alphabet: Vec<char> = "sk-AZaz09_密钥😀…".chars().collect();
    for _ in 0..50_000 {
        let len = r.below(40) as usize;
        let key: String = (0..len).map(|_| *r.pick(&alphabet)).collect();
        let m = yunxin_app::settings::mask(&key);
        let n = key.chars().count();
        if n <= 8 {
            assert_eq!(m, "…", "{key:?}");
        } else {
            assert_ne!(m, key);
            let shown = m.chars().count() - 1;
            assert!(shown <= 7 && n - shown >= 2, "{key:?} → {m:?}");
        }
    }
}


#[test]
fn favorites_match_a_newest_first_unique_model() {
    let seed = 500;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let app = app_at(t.path());
    let mut model: Vec<String> = Vec::new();
    let kinds = ["media", "audio", "sticker", "template", "火星"];
    for step in 0..50 {
        let kind = *r.pick(&kinds);
        let n = r.below(6);
        let on = r.chance(65);
        let item = match (kind, r.below(10)) {
            (_, 0) => json!("不是对象"),
            ("media", 1) => json!({ "path": format!("相对/{n}.mp4") }),
            ("media", _) => json!({ "path": t.path().join(format!("{n}.mp4")) }),
            (k, 1) => json!({ "kind": "text", "id": format!("i{n}") , "x": k }),
            (k, 2) => json!({ "kind": k }),
            (k, _) => json!({ "kind": k, "id": format!("i{n}") }),
        };
        let valid = kind != "火星" && item.is_object() && match kind {
            "media" => item["path"].as_str().is_some_and(|p| Path::new(p).is_absolute()),
            k => item["kind"] == k && item["id"].is_string(),
        };
        let before = std::fs::read(app.dirs.data.join("favorites.json")).ok();
        let got = yunxin_app::favorites::set(&app, kind, item.clone(), on);
        let input = format!("种子 {seed} 第 {step} 步：{kind} {item} 收藏={on}");
        if !valid {
            assert!(got.is_err(), "{input}：点错的却收了");
            assert_eq!(std::fs::read(app.dirs.data.join("favorites.json")).ok(), before, "{input}");
            continue;
        }
        let key = if kind == "media" { format!("media:{}", item["path"].as_str().unwrap()) } else { format!("{kind}:{}", item["id"].as_str().unwrap()) };
        model.retain(|k| *k != key);
        if on {
            model.insert(0, key);
            model.truncate(500);
        }
        let keys: Vec<String> = got.unwrap().into_iter().map(|f| f.key).collect();
        assert_eq!(keys, model, "{input}");
    }
}


static PACKING: Mutex<()> = Mutex::new(());

fn add_zip_dir(z: &mut zip::ZipWriter<std::fs::File>, root: &Path, prefix: &str, rename: &dyn Fn(&str) -> String) {
    for (rel, bytes) in tree(root) {
        if bytes.starts_with(b"->") {
            continue;
        }
        z.start_file(format!("{prefix}{}", rename(&rel)), zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&bytes).unwrap();
    }
}

#[test]
fn b214_opened_packages_never_reach_files_outside_the_draft() {
    let _one = PACKING.lock().unwrap_or_else(|e| e.into_inner());
    let seed = 214;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let app = app_at(t.path());
    let secret_dir = t.path().join("私密桌面");
    std::fs::create_dir_all(&secret_dir).unwrap();
    let secret = secret_dir.join("证件.jpg");
    let secret_bytes = b"TOP-SECRET-ID-CARD-0000".to_vec();
    std::fs::write(&secret, &secret_bytes).unwrap();
    let sec = secret.display().to_string();
    let real_font = Path::new("/System/Library/Fonts/Supplemental/NotoSansLycian-Regular.ttf");
    let user_fonts = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Fonts"));
    let mut font_names = Vec::new();
    let (mut opened, mut refused) = (0, 0);
    for case in 0..150 {
        let pkg = t.path().join(format!("包{case}"));
        std::fs::create_dir_all(pkg.join("assets")).unwrap();
        std::fs::write(pkg.join("assets/自己的.png"), b"own").unwrap();
        let ups = "../".repeat(r.range(1, 12) as usize);
        let forms = [sec.clone(), format!("{ups}{}", sec.trim_start_matches('/')), format!("assets/../../{}", "证件.jpg"), format!("{}/../私密桌面/证件.jpg", secret_dir.display())];
        let bad = |r: &mut Rng| r.pick(&forms).clone();
        let mut doc = serde_json::to_value(yunxin_app::new_project("别人的包")).unwrap();
        let mut clips = vec![json!({ "id": "a", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": "assets/自己的.png" } })];
        let mut what = Vec::new();
        let mut put = |k: u64, doc: &mut Value, clips: &mut Vec<Value>, path: String| {
            what.push(k);
            match k {
                0 => clips.push(json!({ "id": format!("b{}", clips.len()), "start": clips.len() as i64 * 1_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": path } })),
                1 => clips.push(json!({ "id": format!("v{}", clips.len()), "start": clips.len() as i64 * 1_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "video", "path": path.replace(".jpg", ".mpg") }, "face_points": path.replace(".jpg", ".json") })),
                2 => doc["cover"] = json!({ "image": path }),
                3 => doc["fonts"] = json!([{ "family": "外面的字体", "file": path.replace(".jpg", ".ttf") }]),
                4 => clips.push(json!({ "id": format!("t{}", clips.len()), "start": clips.len() as i64 * 1_000_000, "src_in": 0, "src_out": 1_000_000,
                    "source": { "type": "template", "template": "burn", "params": { "fill": { "photos": format!("assets/自己的.png\n{path}"), "logo": path, "media": [path] } } } })),
                _ => {
                    doc["timelines"] = json!([{ "id": "tl1", "name": "主" }, { "id": "tl2", "name": "备用", "body": { "stage": doc["stage"].clone(), "tracks": [{ "id": "v9", "kind": "video", "main": true, "clips": [
                        { "id": "h", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "image", "path": path } }] }] } }]);
                }
            }
        };
        for _ in 0..r.range(1, 5) {
            let k = r.below(6);
            let path = bad(&mut r);
            put(k, &mut doc, &mut clips, path);
        }
        doc["tracks"][0]["clips"] = json!(clips);
        if yunxin_core::Project::from_json(&doc.to_string()).is_err() {
            continue;
        }
        std::fs::write(pkg.join("project.yxproj"), serde_json::to_vec(&doc).unwrap()).unwrap();
        std::fs::write(pkg.join("media.json"), serde_json::to_vec(&json!([
            { "path": bad(&mut r), "from": sec, "name": "证件.jpg", "kind": "image", "hasAudio": false, "size": 6, "addedAt": 1 },
            { "path": "assets/自己的.png", "name": "自己的.png", "kind": "image", "hasAudio": false, "size": 3, "addedAt": 1 },
        ])).unwrap()).unwrap();
        if r.chance(50) {
            let mut old = doc.clone();
            old["tracks"][0]["clips"][0]["source"]["path"] = json!(bad(&mut r));
            std::fs::create_dir_all(pkg.join(".yunxin/versions")).unwrap();
            std::fs::write(pkg.join(".yunxin/versions/1700000000000-0123456789ab.json"), serde_json::to_vec(&json!({ "at": 1700000000000u64, "reason": "旧", "manual": true, "project": old })).unwrap()).unwrap();
        }
        let flip = |s: &str, r: &mut Rng| s.chars().map(|c| if r.chance(50) { c.to_ascii_uppercase() } else { c }).collect::<String>();
        for risky in [".yunxin/history.json", ".yunxin/proxy/x.mp4", ".yunxin/try/a.wav", "chat.json"] {
            if r.chance(60) {
                let rel = flip(risky, &mut r);
                let f = pkg.join(&rel);
                if f.symlink_metadata().is_ok() { continue; }
                std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                std::fs::write(&f, format!("{{\"path\":\"{sec}\"}}")).unwrap();
            }
        }
        std::fs::write(pkg.join(".yunxin/separated.json").tap_dir(), serde_json::to_vec(&json!({ "assets/人声.m4a": bad(&mut r), "assets/伴奏.m4a": "assets/原声.m4a" })).unwrap()).unwrap();
        let mut real_fonts = 0;
        std::fs::create_dir_all(pkg.join("fonts")).unwrap();
        if r.chance(60) && real_font.is_file() {
            std::fs::copy(real_font, pkg.join(format!("fonts/商用{case}.ttf"))).unwrap();
            font_names.push(format!("商用{case}.ttf"));
            real_fonts += 1;
        }
        if r.chance(50) {
            std::fs::write(pkg.join(format!("fonts/坏头{case}.ttf")), b"not-a-font").unwrap();
        }
        if r.chance(50) && real_font.is_file() {
            std::fs::copy(real_font, pkg.join(format!("fonts/伪装{case}.sh"))).unwrap();
        }
        let zipped = r.chance(50);
        if !zipped {
            if r.chance(60) {
                std::os::unix::fs::symlink(&secret, pkg.join("assets/偷读.png")).unwrap();
            }
            if r.chance(40) {
                std::os::unix::fs::symlink(&secret_dir, pkg.join("assets/整个文件夹")).unwrap();
            }
            if r.chance(40) && real_font.is_file() {
                std::os::unix::fs::symlink(real_font, pkg.join(format!("fonts/软链{case}.ttf"))).unwrap();
            }
        }
        let mut bomb = false;
        let source = if zipped {
            let z = t.path().join(format!("包{case}.zip"));
            {
                let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
                let prefix = if r.chance(50) { "包/" } else { "" };
                add_zip_dir(&mut w, &pkg, prefix, &|s| s.to_string());
                if r.chance(30) {
                    w.start_file(format!("{prefix}../../逃出去{case}.txt"), zip::write::SimpleFileOptions::default()).unwrap();
                    w.write_all(b"x").unwrap();
                }
                if r.chance(15) {
                    bomb = true;
                    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
                    w.start_file(format!("{prefix}assets/zero.bin"), opt).unwrap();
                    w.write_all(&vec![0u8; 1 << 20]).unwrap();
                }
                w.finish().unwrap();
            }
            if bomb {
                let mut raw = std::fs::read(&z).unwrap();
                let name = b"assets/zero.bin";
                let le16 = |raw: &[u8], at: usize| raw.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
                let mut patched = 0;
                for at in 0..raw.len().saturating_sub(4) {
                    let (size_at, len_at, name_at) = match &raw[at..at + 4] {
                        [0x50, 0x4b, 0x03, 0x04] => (at + 22, at + 26, at + 30),
                        [0x50, 0x4b, 0x01, 0x02] => (at + 24, at + 28, at + 46),
                        _ => continue,
                    };
                    let len = le16(&raw, len_at);
                    if raw.get(name_at..name_at + len).is_some_and(|s| s.ends_with(name)) {
                        raw[size_at..size_at + 4].copy_from_slice(&1000u32.to_le_bytes());
                        patched += 1;
                    }
                }
                assert_eq!(patched, 2, "本地头和中心目录都要改");
                std::fs::write(&z, raw).unwrap();
            }
            z
        } else {
            pkg.clone()
        };
        let input = format!("种子 {seed} 第 {case} 组：zip {zipped}、炸弹 {bomb}、写了 {what:?}");
        let drafts_before: BTreeSet<String> = std::fs::read_dir(app.store.root()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        match yunxin_app::pack::open(&app, &source, None) {
            Err(e) => {
                assert!(bomb, "{input}：好好的包打不开：{e:?}");
                let after: BTreeSet<String> = std::fs::read_dir(app.store.root()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
                assert_eq!(after, drafts_before, "{input}：打不开却留了半截草稿");
                refused += 1;
            }
            Ok(o) => {
                assert!(!bomb, "{input}：炸弹包打开了");
                opened += 1;
                let dir = app.store.dir(&o.id).unwrap();
                let files = tree(&dir);
                for (rel, bytes) in &files {
                    assert!(!bytes.starts_with(b"->"), "{input}：新草稿里有软链 {rel}");
                    assert!(!bytes.windows(secret_bytes.len()).any(|w| w == secret_bytes.as_slice()), "{input}：私密文件的内容进了新草稿的 {rel}");
                    let low = rel.to_lowercase();
                    for gone in [".yunxin/history.json", ".yunxin/proxy", ".yunxin/try", "chat.json"] {
                        assert!(!(low == gone || low.starts_with(&format!("{gone}/"))), "{input}：{rel} 不该留");
                    }
                    if rel.ends_with(".json") || rel.ends_with(".yxproj") {
                        let text = String::from_utf8_lossy(bytes);
                        assert!(!text.contains("私密桌面") && !text.contains(".."), "{input}：{rel} 还指着外面：{text}");
                    }
                }
                assert!(o.fonts.len() <= real_fonts, "{input}：认出的字体比包里的真字体多：{:?}", o.fonts);
                assert!(!t.path().join(format!("逃出去{case}.txt")).exists());
            }
        }
        assert_eq!(std::fs::read(&secret).unwrap(), secret_bytes, "{input}：私密文件被改了");
    }
    if let Some(d) = user_fonts {
        for n in &font_names {
            assert!(!d.join(n).exists(), "包里的字体 {n} 被装进了系统字体文件夹");
        }
    }
    assert!(opened >= 60 && refused >= 5, "两种情况都要覆盖到：打开 {opened}、拒了 {refused}");
}

trait TapDir {
    fn tap_dir(self) -> PathBuf;
}
impl TapDir for PathBuf {
    fn tap_dir(self) -> PathBuf {
        if let Some(p) = self.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        self
    }
}


fn until(what: &str, timeout_ms: u64, mut ok: impl FnMut() -> bool) {
    let t0 = std::time::Instant::now();
    while !ok() {
        assert!(t0.elapsed().as_millis() < timeout_ms as u128, "等「{what}」超时");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn b066_proxies_cover_every_big_video_in_the_bin_whatever_timeline_is_in_front() {
    let seed = 660;
    let mut r = Rng::new(seed);
    let t = tempfile::tempdir().unwrap();
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let s2 = seen.clone();
    let dirs = Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
    let app = App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |name: &str, v: Value| {
        if name == "media:proxy" {
            s2.lock().unwrap().push((v["path"].as_str().unwrap_or_default().into(), v["state"].as_str().unwrap_or_default().into()));
        }
    }))
    .unwrap();
    if app.media.tools().is_err() {
        eprintln!("这台机器没有 ffmpeg，跳过");
        return;
    }
    let sizes = [None, Some((720, 1280)), Some((1080, 1920)), Some((1081, 1920)), Some((1920, 1081)), Some((2160, 3840)), Some((3840, 1080))];
    let mut queued = 0;
    for case in 0..25 {
        let id = app.store.create(Some(&format!("代理{case}")), yunxin_app::new_project).unwrap().id;
        let mut items = Vec::new();
        let mut want = BTreeSet::new();
        for k in 0..r.range(0, 6) {
            let kind = *r.pick(&["video", "video", "audio", "image"]);
            let size = *r.pick(&sizes);
            let path = t.path().join(format!("没有/{case}-{k}.mp4")).display().to_string();
            let mut v = json!({ "path": path, "name": "x", "kind": kind, "hasAudio": false, "size": 1, "addedAt": 1, "duration": 1_000_000 });
            if let Some((w, h)) = size {
                v["width"] = w.into();
                v["height"] = h.into();
                if kind == "video" && w.min(h) > 1080 {
                    want.insert(path.clone());
                }
            }
            items.push(v);
        }
        std::fs::write(app.store.dir(&id).unwrap().join("media.json"), serde_json::to_vec(&items).unwrap()).unwrap();
        let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        for (k, it) in items.iter().enumerate() {
            let op = json!([{"op": "add_clip", "track": main_track(&p), "clip": {"id": format!("c{k}"), "start": k as i64 * 1_000_000, "src_in": 0, "src_out": 1_000_000,
                "source": {"type": "video", "path": it["path"], "duration": 1_000_000}}}]);
            p = yunxin_core::apply(&p, &ops(op)).unwrap().project;
        }
        p = yunxin_core::apply(&p, &ops(json!([{"op": "add_timeline"}]))).unwrap().project;
        let first = p.timelines[0].id.clone();
        for front in 0..2 {
            if front == 1 {
                p = yunxin_core::apply(&p, &[Op::SwitchTimeline { timeline: first.clone() }]).unwrap().project;
            }
            app.store.write(&id, &serde_json::to_value(&p).unwrap()).unwrap();
            seen.lock().unwrap().clear();
            yunxin_app::cache::reproxy(&app, &id);
            let finished = |s: &Vec<(String, String)>, path: &str| s.iter().any(|(p, st)| p == path && matches!(st.as_str(), "done" | "failed" | "cancelled"));
            until("代理排完", 20_000, || {
                let s = seen.lock().unwrap();
                want.iter().all(|w| finished(&s, w))
            });
            std::thread::sleep(std::time::Duration::from_millis(30));
            let got: BTreeSet<String> = seen.lock().unwrap().iter().map(|(p, _)| p.clone()).collect();
            assert_eq!(got, want, "种子 {seed} 第 {case} 组、眼前第 {} 条：素材栏 {items:?}", front + 1);
        }
        queued += usize::from(!want.is_empty());
    }
    assert!(queued >= 8, "排上代理的组太少：{queued}");
}


#[test]
fn b201_deleting_during_an_answer_always_leaves_a_restorable_draft() {
    use std::io::Read;
    let seed = 201;
    let mut r = Rng::new(seed);
    let mut mid = 0;
    for case in 0..10 {
        let finish = r.chance(40);
        let slow_done = r.range(0, 250) as u64;
        let wait_first_words = r.chance(70);
        mid += usize::from(!finish && wait_first_words);
        let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Some(Ok(mut s)) = l.incoming().next() {
                let _ = s.read(&mut [0u8; 16384]);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\xe5\x89\x8d\xe5\x8d\x8a\"}}]}\n\n");
                if finish {
                    let _ = s.write_all(b"data: [DONE]\n\n");
                } else {
                    let _ = hold_rx.recv();
                }
            }
        });
        let t = tempfile::tempdir().unwrap();
        let dirs = Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let emit: yunxin_app::Emit = Arc::new(move |name: &str, v: Value| {
            if name == "ai:event" && v["event"]["type"] == "done" {
                std::thread::sleep(std::time::Duration::from_millis(slow_done));
            }
        });
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, emit).unwrap());
        app.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": format!("http://{addr}/v1"), "model": "m1", "keys": { "custom": "sk-good-123456" } } })).unwrap();
        let id = app.store.create(Some("说着就删"), yunxin_app::new_project).unwrap().id;
        let dir = app.store.dir(&id).unwrap();
        app.sessions.open(&id).unwrap();
        app.chats.send(&app, &id, "把口误剪掉", &[]).unwrap();
        if wait_first_words {
            until("回了一半或已说完", 10_000, || app.chats.state(&id).is_ok_and(|s| !s.events.is_empty() || s.user.is_none()));
        }
        let input = format!("种子 {seed} 第 {case} 组：说完 {finish}、收尾慢 {slow_done} 毫秒、等到回了一半才删 {wait_first_words}");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(yunxin_app::projects::delete_with_chat(&app, &id)).unwrap_or_else(|e| panic!("{input}：{e:?}"));
        until("这一轮收完尾", 10_000, || app.chats.state(&id).is_ok_and(|s| s.user.is_none()));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!dir.exists(), "{input}：删掉后原处又冒出了草稿文件夹");
        assert!(app.store.trash_list().iter().any(|p| p.info.id == id), "{input}");
        app.store.restore(&id).unwrap_or_else(|e| panic!("{input}：最近删除里恢复不回来：{e:?}"));
        let said: Vec<String> = app.chats.history(&id).unwrap().into_iter().map(|l| l.text).collect();
        assert!(said.first().is_some_and(|s| s == "把口误剪掉"), "{input}：恢复后对话 {said:?}");
        drop(hold_tx);
    }
    assert!(mid >= 2, "「回了一半时删」的组太少：{mid}");
}
