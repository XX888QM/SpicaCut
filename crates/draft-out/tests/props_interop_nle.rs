
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use yunxin_core::{AudioProps, Clip, CueContent, Fps, Project, Reporter, Source, Track, TrackKind, SECOND};
use yunxin_draft_out::{build_draft, custom_draft_path, drafts_root_in, export_jianying_with, timelines_json, Extras, Facts, MEDIA};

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
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
    fn chance(&mut self, pct: i64) -> bool {
        self.range(0, 99) < pct
    }
}

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-draft-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn snapshot(root: &Path) -> BTreeMap<String, (bool, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, (bool, Vec<u8>)>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
            if e.file_type().unwrap().is_dir() {
                out.insert(rel, (true, Vec::new()));
                walk(base, &p, out);
            } else {
                out.insert(rel, (false, fs::read(&p).unwrap_or_default()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}


fn qt_escape(s: &str) -> String {
    let mut o = String::new();
    for u in s.encode_utf16() {
        match u {
            0x5c => o.push_str("\\\\"),
            0x22 => o.push_str("\\\""),
            0x20..=0x7e => o.push(u as u8 as char),
            _ => o.push_str(&format!("\\x{u:04x}")),
        }
    }
    o
}

const PATH_PIECES: &[&str] = &["a", "B", "7", " ", "中", "文", "草稿", "😀", "é", "\\", "\"", "'", "=", ";", "[", "]", "%", "&", ".", "-", "_", "(", ")", "/", "：", "x41"];

fn gen_path(r: &mut Rng) -> String {
    let n = r.range(1, 12);
    let s: String = (0..n).map(|_| *r.pick(PATH_PIECES)).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "x".to_string() } else { s }
}

#[test]
fn custom_draft_path_round_trips_any_path() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let path = gen_path(&mut r);
        let nl = if r.chance(30) { "\r\n" } else { "\n" };
        let mut text = String::new();
        if r.chance(20) {
            text.push('\u{feff}');
        }
        if r.chance(40) {
            text += &format!("[Other]{nl}currentCustomDraftPath=\"/wrong\"{nl}");
        }
        text += &format!("[General]{nl}");
        if r.chance(50) {
            text += &format!("currentCustomDraftPathX=\"/nope\"{nl}other=1{nl}");
        }
        let sp = if r.chance(30) { " " } else { "" };
        text += &format!("currentCustomDraftPath{sp}={sp}\"{}\"{nl}", qt_escape(&path));
        if r.chance(40) {
            text += &format!("currentCustomDraftPath=\"/second\"{nl}[Later]{nl}x=1{nl}");
        }
        assert_eq!(custom_draft_path(&text).as_deref(), Some(path.as_str()), "seed {seed} path={path:?}\n{text:?}");
    }
}

#[test]
fn custom_draft_path_never_panics_on_garbage() {
    let pieces = ["[General]", "[", "]", "\n", "\r\n", "currentCustomDraftPath", "=", "\"", "\\", "\\x", "\\xd83d", "\\xde00", "\\x41", "中", "😀", " ", "\u{feff}", "\\u", "\\0", "a"];
    for seed in 1..=20_000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 14);
        let s: String = (0..n).map(|_| *r.pick(&pieces)).collect();
        let got = std::panic::catch_unwind(|| custom_draft_path(&s));
        match got {
            Err(_) => panic!("seed {seed}: 崩溃 输入 {s:?}"),
            Ok(Some(p)) => assert!(!p.is_empty(), "seed {seed}: 回了空路径 输入 {s:?}"),
            Ok(None) => {}
        }
    }
}

#[test]
fn drafts_root_prefers_existing_custom_then_default() {
    let _g = serial();
    for seed in 1..=120u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("root{seed}"));
        let user = root.join("User Data");
        let default = user.join("Projects").join("com.lveditor.draft");
        let custom = root.join(gen_path(&mut r).replace(['/', '\\'], "_"));
        let (has_default, has_custom, has_setting) = (r.chance(60), r.chance(60), r.chance(80));
        if has_default {
            fs::create_dir_all(&default).unwrap();
        }
        if has_custom {
            fs::create_dir_all(&custom).unwrap();
        }
        if has_setting {
            fs::create_dir_all(user.join("Config")).unwrap();
            fs::write(user.join("Config").join("globalSetting"), format!("[General]\ncurrentCustomDraftPath=\"{}\"\n", qt_escape(&custom.to_string_lossy()))).unwrap();
        }
        let want = match (has_setting && has_custom, has_default) {
            (true, _) => Some(custom.clone()),
            (false, true) => Some(default.clone()),
            _ => None,
        };
        let got = drafts_root_in(&user);
        assert_eq!(got, want, "seed {seed} default={has_default} custom={has_custom} setting={has_setting} custom_path={}", custom.display());
        if let Some(g) = got {
            assert!(g.is_dir(), "seed {seed}：回了不存在的文件夹");
        }
        let _ = fs::remove_dir_all(&root);
    }
}


fn facts(p: &Path) -> Option<Facts> {
    let name = p.file_name()?.to_str()?;
    Some(match name {
        "a.mp4" => Facts { size: Some((1920, 1080)), duration: Some(100_000 * SECOND), audio: true },
        "b.png" => Facts { size: Some((800, 600)), duration: None, audio: false },
        "m.wav" => Facts { size: None, duration: Some(100_000 * SECOND), audio: true },
        _ => return None,
    })
}

fn gen_project(r: &mut Rng, fps: Fps) -> Project {
    let mut p = Project::new(1920, 1080, fps);
    let n = r.range(1, 6);
    let mut pos = 0i64;
    for k in 0..n {
        let gap = if r.chance(60) { 0 } else { r.range(0, 1_500_000) };
        let len = r.range(40_000, 3_000_000);
        let src_in = r.range(0, 4_000_000);
        let start = pos + gap;
        let source = if r.chance(25) { Source::Image { path: "b.png".into() } } else { Source::Video { path: "a.mp4".into(), duration: None } };
        let mut c = Clip::new(format!("v{k}").into(), source, start, src_in, src_in + len);
        if r.chance(30) {
            c.speed = yunxin_core::Speed::Constant(*r.pick(&[0.5, 2.0, 1.5, 4.0]));
        }
        pos = c.end();
        p.tracks[0].clips.push(c);
    }
    if r.chance(70) {
        let mut a = Track::new("ta".into(), TrackKind::Audio);
        let mut at = r.range(0, 1_000_000);
        for k in 0..r.range(1, 3) {
            let len = r.range(100_000, 2_000_000);
            let mut c = Clip::new(format!("a{k}").into(), Source::Audio { path: "m.wav".into(), duration: None, stream: None }, at, r.range(0, 1_000_000), 0);
            c.src_out = c.src_in + len;
            c.audio = AudioProps { volume: 0.5 + r.range(0, 10) as f64 / 10.0, fade_in: r.range(0, 300_000), fade_out: r.range(0, 300_000), ..Default::default() };
            at = c.end() + r.range(0, 500_000);
            a.clips.push(c);
        }
        p.tracks.push(a);
    }
    if r.chance(50) {
        let mut cap = Track::new("tc".into(), TrackKind::Caption);
        for k in 0..r.range(1, 3) {
            let (start, len) = (r.range(0, 4_000_000), r.range(200_000, 1_500_000));
            cap.clips.push(Clip::new(format!("q{k}").into(), Source::Cue(CueContent { text: format!("第{k}句"), ..Default::default() }), start, 0, len));
        }
        p.tracks.push(cap);
    }
    p
}

fn all_ids(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::Object(o) => {
            if let Some(Value::String(id)) = o.get("id") {
                out.insert(id.clone());
            }
            o.values().for_each(|x| all_ids(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| all_ids(x, out)),
        _ => {}
    }
}

#[test]
fn draft_json_is_internally_consistent() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let &(n, d) = r.pick(&[(24000u32, 1001u32), (24, 1), (25, 1), (30000, 1001), (30, 1), (60, 1)]);
        let fps = Fps::new(n, d);
        let p = gen_project(&mut r, fps);
        let (info, meta, _rep) = build_draft(&p, Path::new("/p"), Path::new("/d/Film"), &mut facts, 1_700_000_000_000);
        let tag = format!("seed {seed} {n}/{d}");
        let total = info["duration"].as_i64().unwrap();
        let mut ids = HashSet::new();
        all_ids(&info["materials"], &mut ids);
        let mut end_max = 0;
        for (ti, t) in info["tracks"].as_array().unwrap().iter().enumerate() {
            let mut last_end = 0i64;
            for s in t["segments"].as_array().unwrap() {
                let (st, du) = (s["target_timerange"]["start"].as_i64().unwrap(), s["target_timerange"]["duration"].as_i64().unwrap());
                assert!(st >= 0 && du > 0, "{tag}：轨 {ti} 的片段时间不对 start={st} duration={du}");
                if t["type"] != "text" {
                    assert!(st >= last_end, "{tag}：轨 {ti} 的片段重叠 {st} < {last_end}");
                }
                last_end = last_end.max(st + du);
                if t["type"] != "text" {
                    end_max = end_max.max(st + du);
                }
                assert_eq!(s["render_index"].as_u64(), Some(ti as u64), "{tag}：render_index 跟轨道位置不一致");
                if let Some(m) = s["material_id"].as_str() {
                    assert!(ids.contains(m), "{tag}：片段引用的素材 {m} 不存在");
                }
                for x in s["extra_material_refs"].as_array().map_or(&[][..], |v| &v[..]) {
                    assert!(ids.contains(x.as_str().unwrap()), "{tag}：附加素材 {x} 不存在");
                }
                if let (Some(sp), Some(sd)) = (s["speed"].as_f64(), s["source_timerange"]["duration"].as_i64()) {
                    if t["type"] != "text" {
                        assert!((sd as f64 - du as f64 * sp).abs() <= 2.0 + sp, "{tag}：轨 {ti} 素材长 {sd} ≠ 轨上长 {du} × 倍速 {sp}");
                    }
                }
            }
        }
        assert_eq!(total, end_max.max(total), "{tag}：总长 {total} 短过最后一个片段的结尾 {end_max}");
        assert!((info["fps"].as_f64().unwrap() - fps.as_f64()).abs() < 5e-4, "{tag}：fps 字段 {}", info["fps"]);
        assert_eq!(meta["draft_id"], info["id"], "{tag}");
        assert_eq!(meta["tm_duration"], info["duration"], "{tag}");
    }
}

#[test]
fn zero_length_clips_do_not_become_zero_length_segments() {
    for kind in 0..3 {
        let mut p = Project::new(1920, 1080, Fps::new(30, 1));
        let src = match kind {
            0 => Source::Video { path: "a.mp4".into(), duration: None },
            1 => Source::Image { path: "b.png".into() },
            _ => Source::Audio { path: "m.wav".into(), duration: None, stream: None },
        };
        let c = Clip::new("z".into(), src, SECOND, 500_000, 500_000);
        if kind == 2 {
            let mut t = Track::new("ta".into(), TrackKind::Audio);
            t.clips.push(c);
            p.tracks.push(t);
        } else {
            p.tracks[0].clips.push(c);
        }
        let (info, ..) = build_draft(&p, Path::new("/p"), Path::new("/d/Film"), &mut facts, 0);
        for t in info["tracks"].as_array().unwrap() {
            for s in t["segments"].as_array().unwrap() {
                assert!(s["target_timerange"]["duration"].as_i64().unwrap() > 0, "kind {kind}：写出了长度 0 的片段");
            }
        }
    }
}

#[test]
fn timelines_json_lists_every_timeline_once_in_order() {
    for n in 0..=20usize {
        let list: Vec<(String, String)> = (0..n).map(|i| (format!("ID-{i}"), format!("时间线 {i} \"{i}\""))).collect();
        let (proj, layout) = timelines_json(&list, 1_700_000_000_000_000);
        let ts = proj["timelines"].as_array().unwrap();
        assert_eq!(ts.len(), n);
        let main = list.first().map(|x| x.0.as_str()).unwrap_or("");
        assert_eq!(proj["main_timeline_id"], main);
        assert_eq!(proj["id"], main);
        assert_eq!(layout["activeTimeline"], main);
        for (i, t) in ts.iter().enumerate() {
            assert_eq!((t["id"].as_str().unwrap(), t["name"].as_str().unwrap()), (list[i].0.as_str(), list[i].1.as_str()));
        }
        let dock = &layout["dockItems"][0];
        assert_eq!(dock["timelineIds"].as_array().unwrap().len(), n);
        assert_eq!(dock["timelineNames"].as_array().unwrap().len(), n);
        for i in 0..n {
            assert_eq!(dock["timelineIds"][i], ts[i]["id"]);
            assert_eq!(dock["timelineNames"][i], ts[i]["name"]);
        }
    }
}


fn image_project(root: &Path, files: &[&str]) -> Project {
    let mut p = Project::new(320, 568, Fps::new(30, 1));
    for (k, f) in files.iter().enumerate() {
        fs::write(root.join(f), format!("content of {f}")).unwrap();
        p.tracks[0].clips.push(Clip::new(format!("c{k}").into(), Source::Image { path: (*f).into() }, k as i64 * SECOND, 0, SECOND));
    }
    p
}

fn folder_name(r: &mut Rng) -> String {
    let s: String = (0..r.range(1, 6)).map(|_| *r.pick(&["草稿", " ", "a", "B", "😀", "'", "&", "(", ")", "x.y", "é", "-", "_", "\""])).collect();
    let s = s.trim().to_string();
    if s.is_empty() || s.starts_with('.') { format!("d{s}") } else { s }
}

#[test]
fn export_is_all_or_nothing_and_paths_point_at_the_final_folder() {
    let _g = serial();
    for seed in 1..=80u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("exp{seed}"));
        let proj_dir = root.join("proj");
        fs::create_dir_all(&proj_dir).unwrap();
        let p = image_project(&proj_dir, &["一张.png", "second 2.png"]);
        let parent = root.join("剪映草稿");
        fs::create_dir_all(&parent).unwrap();
        let name = folder_name(&mut r);
        let out = parent.join(&name);
        let collect = r.chance(60);
        let extras = Extras { collect, ..Default::default() };
        let tag = format!("seed {seed} out={}", out.display());
        match r.range(0, 3) {
            0 => {
                fs::create_dir_all(&out).unwrap();
                fs::write(out.join("别人的.txt"), b"x").unwrap();
                let before = snapshot(&root);
                assert!(export_jianying_with(&p, &proj_dir, &out, None, &extras, &Reporter::silent()).is_err(), "{tag}：盖了有东西的文件夹");
                assert_eq!(snapshot(&root), before, "{tag}");
            }
            1 => {
                let before = snapshot(&root);
                let bad = Extras { fps: Some(*r.pick(&[Fps::new(0, 1), Fps::new(30, 0), Fps::new(200, 1), Fps::new(1, 2)])), ..extras.clone() };
                assert!(export_jianying_with(&p, &proj_dir, &out, None, &bad, &Reporter::silent()).is_err(), "{tag}");
                assert_eq!(snapshot(&root), before, "{tag}：帧率不对也留了东西");
            }
            2 => {
                let before = snapshot(&root);
                let rep = Reporter::silent();
                rep.cancel();
                assert!(export_jianying_with(&p, &proj_dir, &out, None, &extras, &rep).is_err(), "{tag}");
                assert_eq!(snapshot(&root), before, "{tag}：停了还留了东西");
            }
            _ => {
                if r.chance(30) {
                    fs::create_dir_all(&out).unwrap();
                }
                let rep = export_jianying_with(&p, &proj_dir, &out, None, &extras, &Reporter::silent()).unwrap_or_else(|e| panic!("{tag}：{}", e.message));
                assert_eq!(rep.folder, out, "{tag}");
                let left: Vec<String> = fs::read_dir(&parent).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
                assert_eq!(left, vec![name.clone()], "{tag}：旁边留了临时文件夹 {left:?}");
                let read = |f: &str| -> Value { serde_json::from_str(&fs::read_to_string(out.join(f)).unwrap()).unwrap() };
                let (info, meta) = (read("draft_info.json"), read("draft_meta_info.json"));
                assert_eq!(info, read("draft_content.json"), "{tag}");
                assert_eq!(meta["draft_fold_path"], out.display().to_string(), "{tag}");
                assert_eq!(meta["draft_name"], name.as_str(), "{tag}");
                assert_eq!(info["name"], name.as_str(), "{tag}");
                let text = fs::read_to_string(out.join("draft_info.json")).unwrap() + &fs::read_to_string(out.join("draft_meta_info.json")).unwrap();
                assert!(!text.contains(".part"), "{tag}：草稿里写了临时文件夹的位置");
                if collect {
                    for v in info["materials"]["videos"].as_array().unwrap() {
                        let path = PathBuf::from(v["path"].as_str().unwrap());
                        assert!(path.starts_with(out.join(MEDIA)), "{tag}：素材没指向拷过去的位置 {}", path.display());
                        assert!(path.is_file(), "{tag}：指着的文件不在 {}", path.display());
                        let src = proj_dir.join(path.file_name().unwrap());
                        assert_eq!(fs::read(&path).unwrap(), fs::read(&src).unwrap(), "{tag}：拷过去的内容不对");
                    }
                }
            }
        }
        let _ = fs::remove_dir_all(&root);
    }
}
