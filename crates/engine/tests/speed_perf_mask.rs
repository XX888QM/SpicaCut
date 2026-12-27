
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use yunxin_core::{Clip, Id, Reporter, Source, TrackKind};
use yunxin_engine::out::{export_project_checked, FaceCheck};
use yunxin_engine::{Config, Session};
use yunxin_vision::face::yunet::YuNet;
use yunxin_vision::face::{FaceBox, FaceDetector};

fn real() -> Config {
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx");
    let model = std::env::var_os("YUNXIN_FACE_MODEL").map(PathBuf::from).unwrap_or(dev);
    assert!(model.is_file(), "缺少人脸模型 {}", model.display());
    let cfg = Config { face_model: Some(model), ..Config::from_env() };
    cfg.yunet().expect("初始化人脸检测失败");
    cfg
}

fn ort_lib(cfg: &Config) -> PathBuf {
    let root = cfg.speech_dir.as_ref().unwrap().join("程序");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.')).collect();
    v.sort();
    v[0].join("lib/libonnxruntime.dylib")
}

use common::sample as fixture;

fn reps() -> usize {
    let n = std::env::var("REPS").map_or(3, |v| v.parse().expect("REPS 必须是正整数"));
    assert!(n > 0, "REPS 必须是正整数");
    n
}

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().unwrap().success();
    assert!(ok, "ffmpeg 没做成 {}", out.display());
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-perf-mask-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn load() -> String {
    let out = std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    out.trim_matches(|c| c == '{' || c == '}' || c == ' ').to_string()
}

#[derive(Default, Clone, Copy)]
struct Tally {
    calls: usize,
    secs: f64,
}

struct Timed {
    inner: YuNet,
    look: (usize, usize),
    zoom: (usize, usize),
    t: BTreeMap<&'static str, Tally>,
    zoom_prep: f64,
    last_end: Option<Instant>,
}

impl Timed {
    fn new(inner: YuNet, w: u32, h: u32) -> Timed {
        let look = yunxin_vision::face::look_size(w, h);
        let zoom = (look.0 * 3 / 5 * 2, look.1 * 3 / 5 * 2);
        Timed { inner, look, zoom, t: BTreeMap::new(), zoom_prep: 0.0, last_end: None }
    }
    fn add(&mut self, k: &'static str, at: Instant) {
        let e = self.t.entry(k).or_default();
        e.calls += 1;
        e.secs += at.elapsed().as_secs_f64();
        self.last_end = Some(Instant::now());
    }
    fn total(&self) -> f64 {
        self.t.values().map(|t| t.secs).sum()
    }
    fn line(&self) -> String {
        let mut s: Vec<String> = self.t.iter().map(|(k, t)| format!("{k} {}次 {:.2}s", t.calls, t.secs)).collect();
        s.push(format!("放大前的处理器活 {:.2}s", self.zoom_prep));
        s.join("；")
    }
}

impl FaceDetector for Timed {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        let at = Instant::now();
        let k = if (w, h) == self.look {
            if close { "整幅+凑近(11块)" } else { "整幅(3块)" }
        } else if (w, h) == self.zoom {
            if let Some(e) = self.last_end {
                self.zoom_prep += at.duration_since(e).as_secs_f64();
            }
            "放大四块的一块(11块)"
        } else if close {
            "别的大小凑近"
        } else {
            "别的大小整幅"
        };
        let got = self.inner.detect(bgr, w, h, close);
        self.add(k, at);
        got
    }
    fn detect_turned(&mut self, bgr: &[u8], w: usize, h: usize) -> yunxin_core::Result<Vec<FaceBox>> {
        let at = Instant::now();
        let k = if (w, h) == self.look {
            "转过来(6块)"
        } else if (w, h) == (640, 640) {
            "近看复核(640)"
        } else {
            "别的大小转过来"
        };
        let got = self.inner.detect_turned(bgr, w, h);
        self.add(k, at);
        got
    }
    fn sure(&self) -> f64 {
        self.inner.sure()
    }
    fn zooms(&self) -> bool {
        true
    }
}

#[derive(Clone)]
struct Clock(Arc<Mutex<Vec<(f64, String, u64, u64, String)>>>, Instant);

impl Clock {
    fn new() -> (Clock, Reporter) {
        let c = Clock(Arc::default(), Instant::now());
        let (log, t0) = (c.0.clone(), c.1);
        (c, Reporter::new(move |p| log.lock().unwrap().push((t0.elapsed().as_secs_f64(), p.task.clone(), p.done, p.total, p.message.clone()))))
    }
    fn spans(&self) -> String {
        let log = self.0.lock().unwrap();
        let mut seen: Vec<(String, f64, f64, usize)> = vec![];
        for (t, task, ..) in log.iter() {
            match seen.iter_mut().find(|s| &s.0 == task) {
                Some(s) => {
                    s.2 = *t;
                    s.3 += 1;
                }
                None => seen.push((task.clone(), *t, *t, 1)),
            }
        }
        seen.iter().map(|(k, a, b, n)| format!("{k} {a:.1}–{b:.1}s({n})")).collect::<Vec<_>>().join("；")
    }
    fn last(&self, task: &str) -> Option<f64> {
        self.0.lock().unwrap().iter().rev().find(|e| e.1 == task).map(|e| e.0)
    }
    fn steps(&self, task: &str, end: f64) -> Vec<(String, f64)> {
        let log = self.0.lock().unwrap();
        let marks: Vec<(f64, String)> = log.iter().filter(|e| e.1 == task && e.2 < e.3).map(|e| (e.0, e.4.clone())).collect();
        marks.iter().enumerate().map(|(i, (t, m))| (m.clone(), marks.get(i + 1).map_or(end, |n| n.0) - t)).collect()
    }
}


#[test]
#[ignore]
fn scan_plan_faces() {
    let cfg = real();
    let dir = scratch("scan");
    let src = fixture();
    let small = dir.join("small16.mp4");
    ffmpeg(&["-i", src.to_str().unwrap(), "-t", "10", "-an", "-vf", "scale=trunc(iw/16/2)*2:-2,pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=0x808080", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "16"], &small);
    let only = std::env::var("ONLY").unwrap_or_default();
    for (tag, file, len) in [("原样41秒", src.clone(), None), ("原样前10秒", src.clone(), Some(10_000_000i64)), ("小脸1/16 10秒", small.clone(), None)] {
        if !only.is_empty() && !tag.contains(&only) {
            continue;
        }
        let mut video = 0.0;
        let mut walls = vec![];
        let mut last = String::new();
        for _ in 0..reps() {
            let l0 = load();
            let mut det = Timed::new(cfg.yunet().unwrap(), 1080, 1920);
            let at = Instant::now();
            let plan = yunxin_vision::face::plan_faces(&file, 0, len, &mut det, &Reporter::silent()).unwrap();
            let wall = at.elapsed().as_secs_f64();
            walls.push(wall);
            video = plan.count as f64 / plan.fps;
            last = format!("{} 帧，找脸工具里 {:.1}s（{}），找脸以外 {:.1}s，负载 {l0}", plan.count, det.total(), det.line(), wall - det.total() - det.zoom_prep);
            eprintln!("测速|扫描|{tag}|一遍 {wall:.1}s|{last}");
        }
        let m = median(walls);
        eprintln!("测速|扫描中位数|{tag}|{m:.1}s|片长 {video:.1}s|实时倍率 {:.2}x|{last}", video / m);
    }
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
#[ignore]
fn yunet_tiles() {
    let cfg = real();
    let dir = scratch("tiles");
    let (lw, lh) = yunxin_vision::face::look_size(1080, 1920);
    let raw = |w: usize, h: usize| -> Vec<u8> {
        let f = dir.join(format!("f{w}x{h}.bgr"));
        ffmpeg(&["-ss", "5", "-i", fixture().to_str().unwrap(), "-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "bgr24"], &f);
        std::fs::read(&f).unwrap()
    };
    let look = raw(lw, lh);
    let (zw, zh) = (lw * 3 / 5 * 2, lh * 3 / 5 * 2);
    let zoom = raw(zw, zh);
    let (model, lib) = (cfg.face_model.clone().unwrap(), ort_lib(&cfg));
    let n = 20;
    for (name, sessions, threads, gpu) in [("默认:8会话×1线程+显卡", 8, 1, true), ("8会话×1线程 只用处理器", 8, 1, false), ("4会话×2线程 只用处理器", 4, 2, false), ("12会话×1线程+显卡", 12, 1, true), ("1会话×1线程+显卡", 1, 1, true), ("1会话×1线程 只用处理器", 1, 1, false)] {
        let mut det = YuNet::with_sessions(&model, &lib, sessions, threads, gpu).unwrap();
        det.detect(&look, lw, lh, true).unwrap();
        let l0 = load();
        let mut row = vec![];
        for (what, tiles) in [("整幅3块", 3usize), ("整幅+凑近11块", 11), ("转过来6块", 6), ("放大的一块11块", 11)] {
            let at = Instant::now();
            for _ in 0..n {
                match what {
                    "整幅3块" => drop(det.detect(&look, lw, lh, false).unwrap()),
                    "整幅+凑近11块" => drop(det.detect(&look, lw, lh, true).unwrap()),
                    "转过来6块" => drop(det.detect_turned(&look, lw, lh).unwrap()),
                    _ => drop(det.detect(&zoom, zw, zh, true).unwrap()),
                }
            }
            let ms = at.elapsed().as_secs_f64() * 1000.0 / n as f64;
            row.push(format!("{what} {ms:.1}ms/次 {:.2}ms/块", ms / tiles as f64));
        }
        eprintln!("测速|模型|{name}|{}|负载 {l0}", row.join("；"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn yunet_frames_in_flight() {
    let cfg = real();
    let dir = scratch("flight");
    let (lw, lh) = yunxin_vision::face::look_size(1080, 1920);
    let f = dir.join("look.bgr");
    ffmpeg(&["-ss", "5", "-i", fixture().to_str().unwrap(), "-frames:v", "1", "-vf", &format!("scale={lw}:{lh}"), "-f", "rawvideo", "-pix_fmt", "bgr24"], &f);
    let look = std::fs::read(&f).unwrap();
    let (model, lib) = (cfg.face_model.clone().unwrap(), ort_lib(&cfg));
    let frames = 90usize;
    for flight in [1usize, 2, 4] {
        let mut dets: Vec<YuNet> = (0..flight).map(|_| YuNet::with_sessions(&model, &lib, (8 / flight).max(2), 1, true).unwrap()).collect();
        for d in &mut dets {
            d.detect(&look, lw, lh, true).unwrap();
        }
        let l0 = load();
        let at = Instant::now();
        std::thread::scope(|sc| {
            for (i, d) in dets.iter_mut().enumerate() {
                let look = &look;
                sc.spawn(move || {
                    for k in (i..frames).step_by(flight) {
                        d.detect(look, lw, lh, k % 3 == 0).unwrap();
                        d.detect_turned(look, lw, lh).unwrap();
                    }
                });
            }
        });
        let s = at.elapsed().as_secs_f64();
        eprintln!("测速|几帧同时算|{flight} 帧在算（每份 {} 个会话）|{frames} 帧 {s:.2}s|{:.1} 帧/秒|每帧 {:.1}ms|负载 {l0}", (8 / flight).max(2), frames as f64 / s, s * 1000.0 / frames as f64);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn small_crop_divides_by_zero() {
    let cfg = real();
    let mut det = cfg.yunet().unwrap();
    for side in [100usize, 120, 160, 188, 192, 240] {
        let rgba = vec![128u8; side * side * 4];
        yunxin_vision::face::faces_quick(&rgba, side, side, &mut det).unwrap();
        yunxin_vision::face::faces_in(&rgba, side, side, &mut det).unwrap();
    }
}


fn split_draft(cfg: &Config, dir: &Path, secs: i64, seam: bool, masked: bool) -> (Session, f64) {
    let mut s = Session::create(&dir.join("p"), "打码分屏", cfg.clone()).unwrap();
    std::fs::create_dir_all(s.dir.join("assets")).unwrap();
    std::fs::copy(fixture(), s.dir.join("assets/person.mp4")).unwrap();
    let r = Reporter::silent();
    let main = s.project().tracks[0].id.clone();
    let person = |id: &str, from: i64| Clip::new(Id::from(id), Source::Video { path: "assets/person.mp4".into(), duration: Some(41_000_000) }, 0, from * 1_000_000, (from + secs) * 1_000_000);
    s.apply(&[yunxin_core::Op::AddTrack { kind: TrackKind::Video, at: None, name: "右边".into(), id: Some(Id::from("tp")) }, yunxin_core::Op::AddClip { track: main, clip: person("ml", 0) }, yunxin_core::Op::AddClip { track: Id::from("tp"), clip: person("mr", 20) }], "放").unwrap();
    let split = s.run("yunxin.pic-split", &serde_json::json!({ "kind": "lr", "clips": ["ml", "mr"] }), &r).unwrap();
    if seam {
        let stage_w = s.project().stage.width as f64;
        let mut ops = vec![];
        for cell in split.data["cells"].as_array().unwrap() {
            let id = Id::from(cell["id"].as_str().unwrap());
            let mut tf = yunxin_core::query::find_clip(s.project(), &id).unwrap().1.visual.transform.clone();
            tf.x = cell["x"].as_f64().unwrap();
            let crop = yunxin_core::Crop { right: 1.0 - cell["w"].as_f64().unwrap() / stage_w, ..Default::default() };
            ops.push(yunxin_core::Op::Set { clip: id.clone(), path: "/visual/transform".into(), value: serde_json::to_value(&tf).unwrap() });
            ops.push(yunxin_core::Op::Set { clip: id, path: "/visual/crop".into(), value: serde_json::to_value(&crop).unwrap() });
        }
        s.apply(&ops, "脸摆在缝上").unwrap();
    }
    let mut took = 0.0;
    if masked {
        let at = Instant::now();
        s.run("yunxin.pic-mask", &serde_json::json!({ "kind": "faces", "clips": ["ml"] }), &r).unwrap();
        took = at.elapsed().as_secs_f64();
    }
    let half = secs * 500_000;
    let cue = |start: i64, end: i64, text: &str| yunxin_core::Op::AddCue { track: Id::from("mc"), cue: yunxin_core::CueInput { start, end, text: text.into(), words: vec![], second: None }, id: None };
    s.apply(&[yunxin_core::Op::AddTrack { kind: TrackKind::Caption, at: None, name: String::new(), id: Some(Id::from("mc")) }, cue(0, half, "分屏打码"), cue(half, 2 * half, "带着字幕")], "字幕").unwrap();
    (s, took)
}

#[test]
#[ignore]
fn split_recheck() {
    let mut failures = 0;
    let cfg = real();
    let secs = std::env::var("SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(10i64);
    let only = std::env::var("ONLY").unwrap_or_default();
    for seam in [false, true] {
        let dir = scratch(&format!("split-{seam}"));
        let (plain, _) = split_draft(&cfg, &dir.join("plain"), secs, seam, false);
        let (mut s, mask_secs) = split_draft(&cfg, &dir.join("masked"), secs, seam, true);
        let where_ = if seam { "脸在缝上" } else { "脸不在缝上" };
        eprintln!("测速|打码一段|{where_}|{secs} 秒左格 pic-mask {mask_secs:.1}s（实时倍率 {:.2}x）", secs as f64 / mask_secs);
        let base = s.project().clone();
        let mut anim = base.clone();
        for t in anim.tracks.iter_mut().filter(|t| t.kind == TrackKind::Caption) {
            let mut cs = t.caption_style.clone().unwrap_or_default();
            cs.anim.enter = Some(yunxin_core::Anim { name: "pop".into(), duration: 300_000 });
            t.caption_style = Some(cs);
        }
        let r = Reporter::silent();
        s.run("yunxin.make-film", &serde_json::json!({ "template": "talk", "title": "分屏打码测速", "sub": "口播包装盖在上面", "end": false }), &r).unwrap();
        let tpl = s.project().clone();
        let cases: Vec<(&str, &yunxin_core::Project, &Path)> = vec![("不打码", plain.project(), plain.dir.as_path()), ("打码+字幕不动", &base, s.dir.as_path()), ("打码+字幕带动画", &anim, s.dir.as_path()), ("打码+口播包装模板", &tpl, s.dir.as_path())];
        for (name, p, pdir) in cases {
            if !only.is_empty() && !name.contains(&only) {
                continue;
            }
            let mut walls = vec![];
            let mut last = String::new();
            for k in 0..reps() {
                let l0 = load();
                let mut det = Timed::new(cfg.yunet().unwrap(), 1080, 1920);
                let mut o = yunxin_export::ExportOptions::new(dir.join(format!("{name}-{k}.mp4")));
                o.audio = None;
                o.font_dirs = cfg.font_dirs.clone();
                let (clock, rep) = Clock::new();
                let at = Instant::now();
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| export_project_checked(p, pdir, &o, FaceCheck::With(&cfg, Some(&mut det)), &rep)));
                let wall = at.elapsed().as_secs_f64();
                let Ok(got) = got else {
                    eprintln!("测速|分屏复查|{where_}|{name}|复查崩了（{wall:.1}s 时），没量到|进度 {}", clock.spans());
                    failures += 1;
                    break;
                };
                assert!(got.is_ok(), "{name}：{:?}", got.err().map(|e| e.message));
                walls.push(wall);
                let judged = clock.last("复查成片里的脸").map_or(0.0, |t| wall - t);
                last = format!("进度 {}；找完脸以后分辨是谁的脸 {judged:.1}s；找脸工具里 {:.1}s（{}），负载 {l0}", clock.spans(), det.total(), det.line());
                eprintln!("测速|分屏复查|{where_}|{name}|一遍 {wall:.1}s|{last}");
                let _ = std::fs::remove_file(dir.join(format!("{name}-{k}.mp4")));
            }
            if walls.len() != reps() {
                continue;
            }
            let m = median(walls);
            eprintln!("测速|分屏复查中位数|{where_}|{name}|{m:.1}s|片长 {secs}s|实时倍率 {:.2}x|{last}", secs as f64 / m);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert_eq!(failures, 0, "分屏复查崩溃");
}

#[test]
#[ignore]
fn mask_one_clip() {
    let cfg = real();
    let secs = std::env::var("SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(10i64);
    let mut walls = vec![];
    for k in 0..reps() {
        let dir = scratch(&format!("mask{k}"));
        let (mut s, _) = split_draft(&cfg, &dir, secs, false, false);
        let l0 = load();
        let mut det = Timed::new(cfg.yunet().unwrap(), 1080, 1920);
        let (clock, rep) = Clock::new();
        let at = Instant::now();
        let got = s.mask_faces_with(&[Id::from("ml")], &mut det, &rep).unwrap();
        let wall = at.elapsed().as_secs_f64();
        walls.push(wall);
        eprintln!("测速|打码一段|{secs} 秒|一遍 {wall:.1}s（实时倍率 {:.2}x）|进度 {}|找脸工具里 {:.1}s（{}）|{}|负载 {l0}", secs as f64 / wall, clock.spans(), det.total(), det.line(), got.lines.first().cloned().unwrap_or_default());
        let _ = std::fs::remove_dir_all(&dir);
    }
    eprintln!("测速|打码一段中位数|{secs} 秒|{:.1}s", median(walls));
}

#[test]
#[ignore]
fn template_frames() {
    let cfg = real();
    struct NoMedia;
    impl yunxin_render::Sources for NoMedia {
        fn frame(&mut self, _: &yunxin_render::Gpu, _: &yunxin_core::Layer) -> Option<Arc<yunxin_render::Image>> {
            None
        }
        fn image(&mut self, _: &yunxin_render::Gpu, _: &str) -> Option<Arc<yunxin_render::Image>> {
            None
        }
        fn text_file(&mut self, _: &str) -> Option<String> {
            None
        }
    }
    let dir = scratch("tplframes");
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    ffmpeg(&["-ss", "5", "-i", fixture().to_str().unwrap(), "-frames:v", "1"], &src.join("门店.jpg"));
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=1200x900", "-frames:v", "1"], &src.join("车.png"));
    ffmpeg(&["-f", "lavfi", "-i", "mandelbrot=size=800x800", "-frames:v", "1"], &src.join("花.png"));
    let mut s = Session::create(&dir.join("p"), "产品", cfg.clone()).unwrap();
    let rels = s.import(&["门店.jpg", "车.png", "花.png"].iter().map(|f| src.join(f)).collect::<Vec<_>>(), true).unwrap();
    s.run("yunxin.make-film", &serde_json::json!({ "template": "product", "name": "汉兰达七座", "tagline": "一家人出游正好", "photos": rels, "points": ["七座大空间|行李也放得下", "省油|百公里六个油", "手续全"], "price": "398元/天", "shop": "星河租车" }), &Reporter::silent()).unwrap();
    let c = s.project().tracks.iter().flat_map(|t| &t.clips).find(|c| matches!(c.source, Source::Template { .. })).cloned().unwrap();
    let Source::Template { template, params, .. } = &c.source else { unreachable!() };
    let gpu = yunxin_render::Gpu::new().unwrap();
    let mut tr = yunxin_templates::gpu::TemplateRenderer::new(&gpu, yunxin_engine::cover::fonts_of(&cfg.font_dirs), s.dir.clone());
    let n = ((c.end() - c.start) * 30 / 1_000_000) as usize;
    let mut media = NoMedia;
    for pass in 1..=3 {
        let l0 = load();
        let mut worst = (0.0f64, 0usize);
        let at = Instant::now();
        for k in 0..n {
            let t0 = Instant::now();
            tr.render(c.id.as_str(), template, params, k as i64 * 1_000_000 / 30, (1080, 1920), &mut media).unwrap();
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            if ms > worst.0 {
                worst = (ms, k);
            }
        }
        let sec = at.elapsed().as_secs_f64();
        eprintln!("测速|模板画面|第 {pass} 遍|{n} 帧 {sec:.2}s|每帧 {:.1}ms|最慢第 {} 帧 {:.0}ms|负载 {l0}", sec * 1000.0 / n as f64, worst.1, worst.0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
#[ignore]
fn film_and_one_click() {
    let cfg = real();
    let only = std::env::var("ONLY").unwrap_or_default();
    let export = |s: &Session, out: &Path| -> (f64, String) {
        let mut o = yunxin_export::ExportOptions::new(out);
        o.font_dirs = cfg.font_dirs.clone();
        o.audio = Some(yunxin_export::AudioSettings::default());
        let (clock, rep) = Clock::new();
        let at = Instant::now();
        let got = export_project_checked(s.project(), &s.dir, &o, FaceCheck::Auto(&cfg), &rep);
        assert!(got.is_ok(), "{:?}", got.err().map(|e| e.message));
        (at.elapsed().as_secs_f64(), clock.spans())
    };
    if only.is_empty() || only == "film" {
        let mut walls = vec![];
        for k in 0..reps() {
            let dir = scratch(&format!("film{k}"));
            let src = dir.join("src");
            std::fs::create_dir_all(&src).unwrap();
            ffmpeg(&["-ss", "5", "-i", fixture().to_str().unwrap(), "-frames:v", "1"], &src.join("门店.jpg"));
            ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=1200x900", "-frames:v", "1"], &src.join("车.png"));
            ffmpeg(&["-f", "lavfi", "-i", "mandelbrot=size=800x800", "-frames:v", "1"], &src.join("花.png"));
            let l0 = load();
            let mut s = Session::create(&dir.join("p"), "产品", cfg.clone()).unwrap();
            let files: Vec<PathBuf> = ["门店.jpg", "车.png", "花.png"].iter().map(|f| src.join(f)).collect();
            let rels = s.import(&files, true).unwrap();
            let at = Instant::now();
            let made = s.run("yunxin.make-film", &serde_json::json!({ "template": "product", "name": "汉兰达七座", "tagline": "一家人出游正好", "photos": rels, "points": ["七座大空间|行李也放得下", "省油|百公里六个油", "手续全"], "price": "398元/天", "shop": "星河租车" }), &Reporter::silent()).unwrap();
            let make = at.elapsed().as_secs_f64();
            let len = yunxin_core::to_secs(yunxin_core::duration(s.project()));
            let (ex, spans) = export(&s, &dir.join("成片.mp4"));
            walls.push(ex);
            eprintln!("测速|模板出片|一遍|排版 {make:.2}s|片长 {len:.1}s|导出 {ex:.1}s（实时倍率 {:.2}x）|进度 {spans}|{}|负载 {l0}", len / ex, made.lines[0]);
            let _ = std::fs::remove_dir_all(&dir);
        }
        eprintln!("测速|模板出片中位数|导出 {:.1}s", median(walls));
    }
    if only.is_empty() || only == "koubo" {
        if cfg.speech_dir.is_none() {
            panic!("缺少口播一键成片所需的语音识别");
        }
        let mut walls = vec![];
        for k in 0..reps() {
            let dir = scratch(&format!("koubo{k}"));
            let l0 = load();
            let mut s = Session::create(&dir.join("p"), "口播", cfg.clone()).unwrap();
            s.speaker = Some(Box::new(yunxin_engine::AiSpeaker::new()));
            let rels = s.import(&[fixture()], true).unwrap();
            let (clock, rep) = Clock::new();
            let at = Instant::now();
            let one = yunxin_engine::OneClick { kind: "koubo".into(), files: rels, fields: serde_json::json!({ "title": "租车怎么最划算", "brand": "星河租车", "phone": "029-8888 8888" }), ask: false, ..Default::default() };
            let got = s.one_click(&one, None, &rep).unwrap();
            let click = at.elapsed().as_secs_f64();
            let steps: Vec<String> = clock.steps("一键成片", click).iter().map(|(m, d)| format!("{m} {d:.1}s")).collect();
            let len = yunxin_core::to_secs(yunxin_core::duration(s.project()));
            let (ex, spans) = export(&s, &dir.join("成片.mp4"));
            walls.push(click + ex);
            eprintln!("测速|口播一键成片|一遍|一键 {click:.1}s（{}）|进度 {}|片长 {len:.1}s|导出 {ex:.1}s（实时倍率 {:.2}x）|进度 {spans}|{}|负载 {l0}", steps.join("；"), clock.spans(), len / ex, got.lines.join(" / "));
            let _ = std::fs::remove_dir_all(&dir);
        }
        eprintln!("测速|口播一键成片中位数|一键+导出 {:.1}s", median(walls));
    }
}
