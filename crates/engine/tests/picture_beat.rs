#[path = "common/models.rs"]
mod test_models;
mod common;

use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use yunxin_core::{query::find_clip, Clip, Id, Op, Prop, Reporter, Source, Speed, TrackKind, Us, SECOND};
use yunxin_engine::{Config, ExportSpec, Session};

const S: Us = SECOND;
const FIELDS: [&str; 7] = ["exposure", "contrast", "highlights", "shadows", "temperature", "tint", "saturation"];

fn shots_dir() -> PathBuf {
    let dir = std::env::var_os("SHOTS").map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("yx-picture-shots-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

use common::sample;

fn ffmpeg(args: &[impl AsRef<OsStr> + std::fmt::Debug]) {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status().unwrap().success();
    assert!(ok, "ffmpeg 没跑成：{args:?}");
}

fn fresh(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-d4-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d, name, Config::from_env()).unwrap();
    std::fs::copy(sample(), d.join("assets/p.mp4")).unwrap();
    (s, d)
}

fn video(s: &Session, rel: &str, from: f64, to: f64) -> Clip {
    Clip::new(Id::default(), s.source_of(rel).unwrap(), 0, (from * 1e6) as Us, (to * 1e6) as Us)
}

fn on_main(s: &mut Session, clips: Vec<Clip>) -> Vec<Id> {
    let main = s.project().tracks.iter().find(|t| t.main).unwrap().id.clone();
    let mut at = 0;
    let ops: Vec<Op> = clips
        .into_iter()
        .map(|mut c| {
            c.start = at;
            at += c.len();
            Op::AddClip { track: main.clone(), clip: c }
        })
        .collect();
    s.apply(&ops, "放素材").unwrap()
}

fn music_file(s: &Session) -> &'static str {
    let path = "assets/bgm-music.wav";
    let drums: Vec<_> = (0..24_000 * 25).map(|i| {
        let k = (i as f64 / 24_000.0 - 0.25).rem_euclid(0.5);
        (0.9 * (std::f64::consts::TAU * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp()) as f32
    }).collect();
    std::fs::write(s.abs(path), yunxin_ai::tts::wav::encode(&drums)).unwrap();
    let opts = yunxin_media::AudioOpts::new(yunxin_audio::beats::BEAT_RATE, 1);
    let x = yunxin_media::decode_audio(&s.tools().unwrap(), &s.abs(path), &opts).unwrap();
    assert!(yunxin_audio::beats::find(&x, 0.0).stable);
    path
}

fn put_music(s: &mut Session, secs: f64) -> Id {
    let src = s.source_of(music_file(s)).unwrap();
    let ops = [
        Op::AddTrack { kind: TrackKind::Audio, at: None, name: "配乐".into(), id: Some("bgm".into()) },
        Op::AddClip { track: "bgm".into(), clip: Clip::new("music".into(), src, 0, 0, (secs * 1e6) as Us) },
    ];
    s.apply(&ops, "放配乐").unwrap();
    "music".into()
}

fn clip(s: &Session, id: &Id) -> Clip {
    find_clip(s.project(), id).unwrap().1.clone()
}

fn gpu() -> std::sync::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

fn export(s: &Session, name: &str, to: f64) -> PathBuf {
    let out = s.dir.join(format!("导出-{name}.mp4"));
    let got = s.export(&ExportSpec { out: Some(out.clone()), range: Some((0, (to * 1e6) as Us)), ..Default::default() }, &Reporter::silent()).unwrap();
    assert!(!got.text().contains('✗'), "导出查出问题：{}", got.text());
    out
}

fn sheet(file: &Path, times: &[f64], name: &str, cols: usize) {
    let out = shots_dir().join(format!("{name}.png"));
    let tmp = file.with_extension("frames");
    std::fs::create_dir_all(&tmp).unwrap();
    for (i, t) in times.iter().enumerate() {
        let png = tmp.join(format!("{i:02}.png"));
        ffmpeg(&["-ss", &format!("{t:.3}"), "-i", file.to_str().unwrap(), "-frames:v", "1", "-vf", "scale=-2:360", png.to_str().unwrap()]);
    }
    let rows = times.len().div_ceil(cols);
    ffmpeg(&[
        "-i".as_ref(), tmp.join("%02d.png").as_os_str(),
        "-vf".as_ref(), format!("tile={cols}x{rows}:padding=6:color=white").as_ref(),
        "-frames:v".as_ref(), "1".as_ref(), out.as_os_str(),
    ]);
}

fn rgb(file: &Path, t: f64) -> (usize, usize, Vec<u8>) {
    let out = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0"]).arg(file).output().unwrap().stdout;
    let wh: Vec<usize> = String::from_utf8_lossy(&out).trim().split(',').map(|x| x.parse().unwrap()).collect();
    let raw = Command::new("ffmpeg").args(["-v", "error", "-ss", &format!("{t}"), "-i"]).arg(file).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout;
    assert_eq!(raw.len(), wh[0] * wh[1] * 3);
    (wh[0], wh[1], raw)
}

fn luma(px: &[u8], w: usize, x: usize, y: usize) -> f64 {
    let i = (y * w + x) * 3;
    0.3 * px[i] as f64 + 0.59 * px[i + 1] as f64 + 0.11 * px[i + 2] as f64
}

fn run(s: &mut Session, name: &str, input: Value) -> yunxin_engine::Reply {
    s.run(name, &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{name} 没成：{}", e.message))
}

fn fails(s: &mut Session, name: &str, input: Value) -> String {
    let before = s.project().clone();
    let e = s.run(name, &input, &Reporter::silent()).expect_err("应该报错").message;
    assert_eq!(s.project(), &before, "{name} 报错时草稿不能动");
    e
}

#[test]
fn 按拍子排画面_刀口落在拍子上_不改倍速_一步撤销() {
    let (mut s, dir) = fresh("arrange");
    ffmpeg(&["-ss", "5", "-i", s.abs("assets/p.mp4").to_str().unwrap(), "-frames:v", "1", s.abs("assets/photo.jpg").to_str().unwrap()]);
    let photo = Clip::new(Id::default(), Source::Image { path: "assets/photo.jpg".into() }, 0, 0, 3 * S);
    let clips = vec![video(&s, "assets/p.mp4", 0.0, 3.0), video(&s, "assets/p.mp4", 10.0, 13.0), photo, video(&s, "assets/p.mp4", 40.95, 41.2), video(&s, "assets/p.mp4", 30.0, 33.0)];
    let ids = on_main(&mut s, clips);
    let look = |id: &Id, name: &str| Op::Set { clip: id.clone(), path: "/visual/filter".into(), value: json!({ "name": name, "intensity": 1.0 }) };
    s.apply(&[look(&ids[1], "look-mono"), look(&ids[2], "look-cyber"), look(&ids[4], "look-warm")], "换色调").unwrap();
    let music = put_music(&mut s, 20.0);
    let before = s.project().clone();

    let got = run(&mut s, "yunxin.beat-cut", json!({ "every": 2 }));
    assert_eq!(got.data["clips"].as_array().unwrap().len(), 5, "{}", got.text());
    assert_eq!(got.data["cuts"], 4, "素材只剩 0.3 秒那段（样片 41.27 秒）不到一拍，不落在拍上：{}", got.text());
    assert!(got.text().contains("不到一拍") && got.data["short"].as_array().unwrap().len() == 1, "{}", got.text());
    let cuts: Vec<Us> = got.data["clips"].as_array().unwrap().iter().filter(|c| c["length"].as_f64().unwrap() > 0.4).map(|c| ((c["at"].as_f64().unwrap() + c["length"].as_f64().unwrap()) * 1e6).round() as Us).collect();
    for id in &ids {
        assert_eq!(clip(&s, id).speed, Speed::Constant(1.0), "不许偷偷变速");
    }
    let after = s.project().clone();
    assert_eq!(s.undo().unwrap().as_deref(), Some("按拍子排画面"));
    assert_eq!(s.project(), &before, "一步撤销回到原样");

    run(&mut s, "yunxin.beats", json!({ "clip": music.as_str(), "every": 1 }));
    let marks: Vec<Us> = s.project().markers.iter().map(|m| m.at).collect();
    assert!(marks.len() > 20, "{marks:?}");
    for c in &cuts {
        assert!(marks.iter().any(|m| (m - c).abs() <= 1_000), "刀口 {c} 不在拍上：{marks:?}");
    }
    let got = run(&mut s, "yunxin.beat-arrange", json!({ "clips": [ids[0].as_str(), ids[1].as_str(), ids[2].as_str()], "music": music.as_str() }));
    assert!(got.text().contains("按「节拍」标记"), "{}", got.text());
    for id in &ids[..3] {
        let c = clip(&s, id);
        assert!(marks.contains(&c.end()), "{id} 的尾巴 {} 不在标记上", c.end());
    }
    assert!(fails(&mut s, "yunxin.beat-arrange", json!({ "clips": [music.as_str()] })).contains("只能用画面"));

    s.undo().unwrap();
    s.undo().unwrap();
    let broll = s.apply(&[Op::AddTrack { kind: TrackKind::Video, at: None, name: String::new(), id: Some("b".into()) }, Op::AddClip { track: "b".into(), clip: Clip { start: 4 * S + 123_000, ..video(&s, "assets/p.mp4", 12.0, 14.0) } }, Op::AddClip { track: "b".into(), clip: Clip { start: 9 * S, ..video(&s, "assets/p.mp4", 25.0, 28.0) } }], "放画中画").unwrap();
    let got = run(&mut s, "yunxin.beat-arrange", json!({ "clips": [broll[1].as_str(), broll[2].as_str()], "every": 4, "start": 3 }));
    let (a, b) = (clip(&s, &broll[1]), clip(&s, &broll[2]));
    assert!(marks.contains(&a.start) && marks.contains(&a.end()) && marks.contains(&b.end()) && a.end() == b.start, "{} | {} {} {}", got.text(), a.start, a.end(), b.end());
    assert_eq!(a.start, marks[2], "从第 3 拍起");
    s.undo().unwrap();

    s.editor = yunxin_core::Editor::new(after);
    let end = s.project().tracks.iter().find(|t| t.main).unwrap().clips.iter().map(Clip::end).max().unwrap() as f64 / 1e6;
    let film = { let _g = gpu(); export(&s, "按拍子排画面", end) };
    let times: Vec<f64> = cuts.iter().map(|&c| c as f64 / 1e6).filter(|&c| c < end - 0.05).flat_map(|c| [c - 0.07, c + 0.03]).collect();
    sheet(&film, &times, "按拍子排画面", times.len().min(8));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 卡点特效_放大闪白抖动_同一种再加是换掉_去掉() {
    let (mut s, dir) = fresh("beatfx");
    let v = vec![video(&s, "assets/p.mp4", 4.0, 10.0), video(&s, "assets/p.mp4", 20.0, 23.0)];
    let ids = on_main(&mut s, v);
    let music = put_music(&mut s, 9.0);
    s.apply(&[Op::SetKeyframe { clip: ids[1].clone(), prop: Prop::ScaleX, at: 7 * S, value: 1.3, ease: Default::default() }, Op::SetKeyframe { clip: ids[0].clone(), prop: Prop::Opacity, at: S, value: 0.8, ease: Default::default() }], "自己打的").unwrap();
    run(&mut s, "yunxin.beats", json!({ "clip": music.as_str(), "every": 1 }));
    let beats: Vec<Us> = s.project().markers.iter().map(|m| m.at).collect();

    let got = run(&mut s, "yunxin.beat-fx", json!({ "fx": "zoom" }));
    assert!(got.text().contains("没加") && got.text().contains("关键帧"), "自己打过关键帧的点名：{}", got.text());
    let n = got.data["count"].as_u64().unwrap() as usize;
    let on_first: Vec<Us> = beats.iter().copied().filter(|&t| t + 300_000 <= 6 * S).collect();
    assert_eq!(n, on_first.len(), "第一段里每一拍一下：{}", got.text());
    let scale_at = |s: &Session, t: Us| yunxin_core::layers_at(s.project(), t).into_iter().find(|l| l.clip == ids[0]).unwrap().visual.transform.scale_x;
    let t = on_first[2];
    assert!((scale_at(&s, t) - 1.14).abs() < 1e-6 && (scale_at(&s, t + 340_000) - 1.0).abs() < 1e-6, "拍上放大、过了落回：{} {}", scale_at(&s, t), scale_at(&s, t + 340_000));
    let keys = clip(&s, &ids[0]).keyframes[&Prop::ScaleX].len();
    assert_eq!(s.undo().unwrap().as_deref(), Some("卡点特效"));
    assert!(!clip(&s, &ids[0]).keyframes.contains_key(&Prop::ScaleX), "一步撤销");
    run(&mut s, "yunxin.beat-fx", json!({ "fx": "zoom" }));
    run(&mut s, "yunxin.beat-fx", json!({ "fx": "zoom" }));
    assert_eq!(clip(&s, &ids[0]).keyframes[&Prop::ScaleX].len(), keys, "再加一次是换掉，不叠");
    run(&mut s, "yunxin.beat-fx", json!({ "fx": "white", "clips": [ids[0].as_str()], "every": 2 }));
    let c = clip(&s, &ids[0]);
    assert!(!c.keyframes.contains_key(&Prop::ScaleX) && c.keyframes.contains_key(&Prop::Exposure), "{:?}", c.keyframes.keys());
    run(&mut s, "yunxin.beat-fx", json!({ "fx": "zoom", "clips": [ids[0].as_str()] }));

    let got = run(&mut s, "yunxin.beat-fx", json!({ "fx": "shake", "every": 2 }));
    let t = s.project().tracks.iter().find(|t| t.name == "卡点：抖动").expect("新开了特效轨");
    assert_eq!(t.kind, TrackKind::Effect);
    assert_eq!(t.clips.len() as u64, got.data["count"].as_u64().unwrap());
    assert!(t.clips.iter().all(|c| beats.contains(&c.start) && c.len() <= 350_000), "每段都从拍子上起");
    assert!(fails(&mut s, "yunxin.beat-fx", json!({ "fx": "nope" })).contains("fx（卡点特效） 不认得 \"nope\""));

    let film = { let _g = gpu(); export(&s, "卡点特效", 4.0) };
    let times: Vec<f64> = on_first.iter().take(6).flat_map(|&b| [b as f64 / 1e6 + 0.02, b as f64 / 1e6 + 0.3]).filter(|t| *t < 4.0).collect();
    sheet(&film, &times, "卡点特效", 6);

    let right = s.apply(&[Op::Split { clip: ids[0].clone(), at: 3 * S }], "切开").unwrap()[0].clone();
    assert!(clip(&s, &right).keyframes.contains_key(&Prop::ScaleX), "切开的右半段带着卡点");
    let got = run(&mut s, "yunxin.beat-fx", json!({ "off": true }));
    for half in [&ids[0], &right] {
        let ks: Vec<Prop> = clip(&s, half).keyframes.keys().copied().collect();
        assert_eq!(ks, vec![Prop::Opacity], "{half} 只剩自己打的透明度：{}", got.text());
    }
    assert!(!s.project().tracks.iter().any(|t| t.name.starts_with("卡点：")));
    assert_eq!(clip(&s, &ids[1]).keyframes[&Prop::ScaleX].len(), 1, "自己打的不动");
    assert!(fails(&mut s, "yunxin.beat-fx", json!({ "off": true })).contains("没有找到"));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn face_model() -> Option<PathBuf> {
    Some(test_models::face()).filter(|p| p.is_file())
}

fn detector() -> Option<yunxin_vision::face::yunet::YuNet> {
    let root = Config::from_env().speech_dir?.join("程序");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&root).ok()?.flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    v.sort();
    yunxin_vision::face::yunet::YuNet::new(&face_model()?, &v.first()?.join("lib/libonnxruntime.dylib")).ok()
}

fn heads_in_cells(det: &mut yunxin_vision::face::yunet::YuNet, file: &Path, t: f64, stage_w: usize, cells: &Value) {
    use yunxin_vision::face::FaceDetector;
    let (w, _, px) = rgb(file, t);
    for c in cells.as_array().unwrap() {
        let k = |v: &Value| (v.as_f64().unwrap() * w as f64 / stage_w as f64) as usize;
        let (x0, y0, cw, ch) = (k(&c["x"]), k(&c["y"]), k(&c["w"]), k(&c["h"]));
        let bgr: Vec<u8> = (y0..y0 + ch).flat_map(|y| (x0..x0 + cw).flat_map(move |x| [(y * w + x) * 3])).flat_map(|i| [px[i + 2], px[i + 1], px[i]]).collect();
        let sure = det.sure();
        let found = det.detect(&bgr, cw, ch, true).unwrap();
        assert!(found.iter().any(|b| b.conf >= sure), "{} 这一格（{x0},{y0} {cw}×{ch}）里看不到脸", c["id"]);
    }
}

fn check_grid(file: &Path, t: f64, stage_w: usize, gaps_x: &[usize], gaps_y: &[usize], centers: &[(usize, usize)]) {
    let (w, h, px) = rgb(file, t);
    let k = |v: usize| v * w / stage_w;
    let gaps_x: Vec<usize> = gaps_x.iter().map(|&x| k(x)).collect();
    let gaps_y: Vec<usize> = gaps_y.iter().map(|&y| k(y)).collect();
    let centers: Vec<(usize, usize)> = centers.iter().map(|&(x, y)| (k(x), k(y))).collect();
    for &x in &gaps_x {
        let dark = (0..h).step_by(40).filter(|&y| luma(&px, w, x, y) < 20.0).count();
        assert!(dark * 40 > h * 9 / 10, "x={x} 应该是一道黑缝");
    }
    for &y in &gaps_y {
        let dark = (0..w).step_by(40).filter(|&x| luma(&px, w, x, y) < 20.0).count();
        assert!(dark * 40 > w * 9 / 10, "y={y} 应该是一道黑缝");
    }
    for &(x, y) in &centers {
        assert!(luma(&px, w, x, y) > 40.0, "({x},{y}) 应该有画面");
    }
}

#[test]
fn 分屏_竖屏四宫格上下画中画_横屏三分_每格都看得到脸() {
    let (mut s, dir) = fresh("split");
    let mut det = detector();
    if det.is_none() {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "跳过“每格有脸”的检查：没有人脸模型或 ONNX Runtime");
    }
    s.config.face_model = face_model();
    let v = vec![video(&s, "assets/p.mp4", 0.0, 3.0), video(&s, "assets/p.mp4", 10.0, 13.0), video(&s, "assets/p.mp4", 20.0, 23.0), video(&s, "assets/p.mp4", 30.0, 33.0)];
    let ids = on_main(&mut s, v);
    let all: Vec<&str> = ids.iter().map(Id::as_str).collect();
    assert!(fails(&mut s, "yunxin.pic-split", json!({ "kind": "four", "clips": &all[..3] })).contains("正好选中 4 段"));
    let got = run(&mut s, "yunxin.split-screen", json!({ "layout": "four", "clips": all }));
    let p = s.project();
    assert!(ids.iter().all(|id| clip(&s, id).start == 0), "都挪到一起：{}", got.text());
    assert_eq!(yunxin_core::layers_at(p, S).len(), 4, "四层叠着");
    let tracks: std::collections::HashSet<String> = got.data["cells"].as_array().unwrap().iter().map(|c| c["track"].as_str().unwrap().to_string()).collect();
    assert_eq!(tracks.len(), 4, "各在一条轨上");
    if s.config.face_model.is_some() {
        assert!(got.text().contains("按脸取景"), "{}", got.text());
    }
    let film = { let _g = gpu(); export(&s, "分屏-四宫格", 1.0) };
    check_grid(&film, 0.5, 1080, &[540], &[960], &[(270, 480), (810, 480), (270, 1440), (810, 1440)]);
    if let Some(d) = det.as_mut() {
        heads_in_cells(d, &film, 0.5, 1080, &got.data["cells"]);
    }
    assert_eq!(s.undo().unwrap().as_deref(), Some("分屏"));

    let got = run(&mut s, "yunxin.pic-split", json!({ "kind": "tb", "clips": &all[..2] }));
    let tb = { let _g = gpu(); export(&s, "分屏-上下", 1.0) };
    check_grid(&tb, 0.5, 1080, &[], &[960], &[(540, 480), (540, 1440)]);
    if let Some(d) = det.as_mut() {
        heads_in_cells(d, &tb, 0.5, 1080, &got.data["cells"]);
    }
    s.undo().unwrap();
    let model = s.config.face_model.take();
    let got = run(&mut s, "yunxin.pic-split", json!({ "kind": "tb", "clips": &all[..2] }));
    assert!(got.text().contains("上三分之一"), "{}", got.text());
    let tb_plain = { let _g = gpu(); export(&s, "分屏-上下-没人脸模型", 1.0) };
    if let Some(d) = det.as_mut() {
        heads_in_cells(d, &tb_plain, 0.5, 1080, &got.data["cells"]);
    }
    s.undo().unwrap();
    s.config.face_model = model;
    let got = run(&mut s, "yunxin.pic-split", json!({ "kind": "pip", "clips": &all[..2] }));
    let small = clip(&s, &ids[1]);
    assert!(small.visual.corner_radius > 0.0 && small.visual.transform.scale_x < 0.5, "画中画小的有圆角：{:?}", small.visual.transform);
    let pip = { let _g = gpu(); export(&s, "分屏-画中画", 1.0) };
    if let Some(d) = det.as_mut() {
        heads_in_cells(d, &pip, 0.5, 1080, &got.data["cells"]);
    }

    let (mut w, wdir) = fresh("split-wide");
    w.apply(&[Op::SetProject { path: "/stage/width".into(), value: json!(1920) }, Op::SetProject { path: "/stage/height".into(), value: json!(1080) }], "横屏").unwrap();
    let v = vec![video(&w, "assets/p.mp4", 0.0, 2.0), video(&w, "assets/p.mp4", 10.0, 12.0), video(&w, "assets/p.mp4", 20.0, 22.0)];
    let wid = on_main(&mut w, v);
    w.config.face_model = face_model();
    let got = run(&mut w, "yunxin.pic-split", json!({ "kind": "three", "clips": wid.iter().map(Id::as_str).collect::<Vec<_>>() }));
    let three = { let _g = gpu(); export(&w, "分屏-横屏三分", 1.0) };
    check_grid(&three, 0.5, 1920, &[639, 1281], &[], &[(318, 540), (960, 540), (1602, 540)]);
    if let Some(d) = det.as_mut() {
        heads_in_cells(d, &three, 0.5, 1920, &got.data["cells"]);
    }

    let out = shots_dir().join("分屏.png");
    let parts = dir.join("parts");
    std::fs::create_dir_all(&parts).unwrap();
    for (i, f) in [&film, &tb, &tb_plain, &pip, &three].iter().enumerate() {
        ffmpeg(&["-ss", "0.5", "-i", f.to_str().unwrap(), "-frames:v", "1", "-vf", "scale=-2:480,pad=iw+8:480:0:0:white", parts.join(format!("{i:02}.png")).to_str().unwrap()]);
    }
    let mut args: Vec<OsString> = Vec::new();
    for i in 0..5 {
        args.extend(["-i".into(), parts.join(format!("{i:02}.png")).into_os_string()]);
    }
    args.extend(["-filter_complex".into(), "hstack=inputs=5".into(), out.into_os_string()]);
    ffmpeg(&args);
    drop(s);
    drop(w);
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&wdir).unwrap();
}

#[test]
fn 按镜头切开_硬切的地方切开_太短的镜头不切() {
    let (mut s, dir) = fresh("shots");
    let p = s.abs("assets/p.mp4");
    let fc = "[0:v]trim=0:2,setpts=PTS-STARTPTS[a];[0:v]trim=10:12,setpts=PTS-STARTPTS,negate[b];[0:v]trim=20:20.3,setpts=PTS-STARTPTS,hflip[c];[0:v]trim=30:32,setpts=PTS-STARTPTS,hue=h=150[d];[a][b][c][d]concat=n=4:v=1:a=0[v]";
    ffmpeg(&["-i", p.to_str().unwrap(), "-filter_complex", fc, "-map", "[v]", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-r", "30", s.abs("assets/cuts.mp4").to_str().unwrap()]);
    let v = vec![video(&s, "assets/cuts.mp4", 0.0, 6.3), video(&s, "assets/p.mp4", 5.0, 8.0)];
    let ids = on_main(&mut s, v);

    let stop = Reporter::silent();
    stop.cancel();
    let before = s.project().clone();
    let e = s.run("yunxin.pic-shots", &json!({}), &stop).unwrap_err();
    assert_eq!(e.code, yunxin_core::ErrorCode::Cancelled);
    assert!(s.run("yunxin.color-auto", &json!({}), &stop).is_err() && s.project() == &before, "停下了片子不动");
    let got = run(&mut s, "yunxin.scene-cut", json!({ "clip": ids[0].as_str() }));
    let found: Vec<f64> = got.data["cuts"][ids[0].as_str()].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert_eq!(found.len(), 2, "{}", got.text());
    assert!((found[0] - 2.0).abs() < 0.04 && (found[1] - 4.0).abs() < 0.04, "切在 2 秒、4 秒：{found:?}");
    let main = s.project().tracks.iter().find(|t| t.main).unwrap();
    assert_eq!(main.clips.len(), 4, "三段 + 后面那段");
    assert!(main.clips.windows(2).all(|w| w[0].end() == w[1].start), "切开不挪");
    let film = { let _g = gpu(); export(&s, "按镜头切开", 6.3) };
    let times: Vec<f64> = vec![0.1, 1.9, 2.1, 3.9, 4.1, 4.4, 6.2];
    sheet(&film, &times, "按镜头切开", 7);
    assert_eq!(s.undo().unwrap().as_deref(), Some("按镜头切开"));

    let got = run(&mut s, "yunxin.pic-shots", json!({ "clips": [ids[1].as_str()] }));
    assert!(got.text().contains("一个镜头"), "{}", got.text());
    assert!(fails(&mut s, "yunxin.pic-shots", json!({ "clips": ["nope"] })).contains("找不到"));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 智能调色_米色背景的真样片不发蓝_真偏蓝的拉回来_调过的不动_去掉只去自己的() {
    let (mut s, dir) = fresh("color");
    let p = s.abs("assets/p.mp4");
    ffmpeg(&["-ss", "5", "-t", "3", "-i", p.to_str().unwrap(), "-an", "-vf", "colorchannelmixer=rr=0.8:gg=0.9:bb=1.0,eq=brightness=-0.08", "-c:v", "libx264", "-pix_fmt", "yuv420p", s.abs("assets/blue.mp4").to_str().unwrap()]);
    let v = vec![video(&s, "assets/p.mp4", 5.0, 8.0), video(&s, "assets/p.mp4", 5.0, 8.0), video(&s, "assets/blue.mp4", 0.0, 3.0), video(&s, "assets/blue.mp4", 0.0, 3.0), video(&s, "assets/blue.mp4", 0.0, 3.0)];
    let ids = on_main(&mut s, v);
    s.apply(&[Op::Set { clip: ids[4].clone(), path: "/visual/adjust/contrast".into(), value: json!(0.5) }], "自己调").unwrap();

    let got = run(&mut s, "yunxin.auto-color", json!({ "clips": [ids[1].as_str(), ids[3].as_str(), ids[4].as_str()] }));
    let real = clip(&s, &ids[1]).visual.adjust;
    assert!(real.temperature.abs() <= 0.02 && real.tint.abs() <= 0.02, "米色布是场景本来的颜色，不当偏色：{real:?}（{}）", got.text());
    let a = clip(&s, &ids[3]).visual.adjust;
    assert!(a.temperature > 0.04, "真偏蓝：往暖拉：{a:?}");
    for v in [a.exposure, a.contrast, a.highlights, a.shadows, a.saturation, real.exposure, real.contrast, real.highlights, real.shadows, real.saturation] {
        assert!(v.abs() <= 0.3 + 1e-9, "每项最多 ±0.3");
    }
    assert!(a.temperature.abs() <= 0.1 && a.tint.abs() <= 0.1, "色温色调最多 ±0.1：{a:?}");
    assert_eq!(clip(&s, &ids[4]).visual.adjust.contrast, 0.5, "自己调过的不动：{}", got.text());
    assert!(got.text().contains("自己调过"), "{}", got.text());
    let film = { let _g = gpu(); export(&s, "智能调色", 12.0) };
    sheet(&film, &[1.5, 4.5, 7.5, 10.5], "智能调色", 4);
    let mean = |px: &[u8], c: usize| px.iter().skip(c).step_by(3).map(|&v| v as f64).sum::<f64>() / (px.len() / 3) as f64;
    let blue_red = |t: f64| {
        let (_, _, px) = rgb(&film, t);
        mean(&px, 2) / mean(&px, 0)
    };
    let (r0, r1, b0, b1) = (blue_red(1.5), blue_red(4.5), blue_red(7.5), blue_red(10.5));
    assert!(r1 <= r0 + 0.01, "真样片调完不能发蓝（蓝/红 {r0:.3} → {r1:.3}）");
    assert!(b1 < b0 - 0.02, "偏蓝的调完没那么蓝了（蓝/红 {b0:.3} → {b1:.3}）");
    assert_eq!(s.undo().unwrap().as_deref(), Some("智能调色"));

    run(&mut s, "yunxin.color-auto", json!({ "clips": [ids[3].as_str(), ids[4].as_str()], "force": true }));
    assert_ne!(clip(&s, &ids[4]).visual.adjust.contrast, 0.5);
    let again = run(&mut s, "yunxin.color-auto", json!({ "clips": [ids[3].as_str()] }));
    assert!(!again.text().contains("自己调过"), "{}", again.text());
    let right = s.apply(&[Op::Split { clip: ids[3].clone(), at: 10_500_000 }], "切开").unwrap()[0].clone();
    s.apply(&[Op::Set { clip: ids[3].clone(), path: "/visual/adjust/saturation".into(), value: json!(0.9) }], "又拉了一下").unwrap();
    run(&mut s, "yunxin.color-auto", json!({ "off": true }));
    let a = clip(&s, &ids[3]).visual.adjust;
    assert!(a.exposure == 0.0 && a.temperature == 0.0 && a.saturation == 0.9, "左半段：自己后来拉的饱和度留着：{a:?}");
    let b = clip(&s, &right).visual.adjust;
    assert!(FIELDS.iter().all(|f| serde_json::to_value(&b).unwrap()[*f] == 0.0), "右半段（新 id）也清干净了：{b:?}");
    assert!(fails(&mut s, "yunxin.color-auto", json!({ "off": true })).contains("还没有做过"));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 踩点再踩一次是换掉_换每几拍也是换掉_自己的标记不动() {
    let (mut s, dir) = fresh("beats-again");
    let music = put_music(&mut s, 12.0);
    s.apply(&[Op::AddMarker { at: 3 * S, label: "我的".into(), id: None }], "自己加的标记").unwrap();
    let count = |s: &Session| s.project().markers.iter().filter(|m| m.label == "节拍").count();
    run(&mut s, "yunxin.beats", json!({ "clip": music.as_str(), "every": 1 }));
    let n1 = count(&s);
    run(&mut s, "yunxin.beats", json!({ "clip": music.as_str(), "every": 1 }));
    assert_eq!(count(&s), n1, "同一段音乐再踩一次是换掉，不叠");
    run(&mut s, "yunxin.beats", json!({ "clip": music.as_str(), "every": 4 }));
    let n4 = count(&s);
    assert!(n4 < n1 && n4.abs_diff(n1 / 4) <= 1, "换成每四拍：{n1} → {n4}");
    assert_eq!(s.project().markers.iter().filter(|m| m.label == "我的").count(), 1, "自己加的标记不动");
    assert_eq!(s.undo().unwrap().as_deref(), Some("踩点"));
    assert_eq!(count(&s), n1, "一步撤销回到每一拍");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn pitch(file: &Path, from: f64, secs: f64) -> f64 {
    let raw = Command::new("ffmpeg").args(["-v", "error", "-ss", &format!("{from}"), "-t", &format!("{secs}"), "-i"]).arg(file).args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap().stdout;
    let x: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let zc = x.windows(2).filter(|w| (w[0] <= 0.0) != (w[1] <= 0.0)).count();
    zc as f64 / 2.0 / (x.len() as f64 / 48000.0)
}

#[test]
fn 整片变速_片段字幕标记关键帧一起变_声音不变调_一步撤销() {
    let (mut s, dir) = fresh("speedall");
    let v = vec![video(&s, "assets/p.mp4", 0.0, 4.0), video(&s, "assets/p.mp4", 10.0, 14.0)];
    let ids = on_main(&mut s, v);
    let tone: Vec<f32> = (0..24_000 * 8).map(|i| 0.3 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 24_000.0).sin()).collect();
    std::fs::write(s.abs("assets/tone.wav"), yunxin_ai::tts::wav::encode(&tone)).unwrap();
    let tone_src = s.source_of("assets/tone.wav").unwrap();
    let ops = [
        Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some("a".into()) },
        Op::AddClip { track: "a".into(), clip: Clip::new("tone".into(), tone_src, 0, 0, 8 * S) },
        Op::AddTrack { kind: TrackKind::Text, at: None, name: String::new(), id: Some("tx".into()) },
        Op::AddClip { track: "tx".into(), clip: Clip::new("title".into(), Source::Text(Box::new(yunxin_core::TextContent { text: "整片变速".into(), ..Default::default() })), 2 * S, 0, 4 * S) },
        Op::SetKeyframe { clip: "title".into(), prop: Prop::Opacity, at: 4 * S, value: 0.5, ease: Default::default() },
        Op::AddTrack { kind: TrackKind::Caption, at: None, name: String::new(), id: Some("cap".into()) },
        Op::AddCue { track: "cap".into(), cue: yunxin_core::CueInput { start: 6 * S, end: 7 * S, text: "第六秒".into(), words: vec![yunxin_core::WordTime { text: "第".into(), start: 6 * S, end: 6_300_000 }, yunxin_core::WordTime { text: "六秒".into(), start: 6_300_000, end: 7 * S }], second: None }, id: Some("cue".into()) },
        Op::AddMarker { at: 5 * S, label: "这里".into(), id: Some("m".into()) },
        Op::Set { clip: ids[0].clone(), path: "/audio/volume".into(), value: json!(0.0) },
        Op::Set { clip: ids[1].clone(), path: "/audio/volume".into(), value: json!(0.0) },
    ];
    s.apply(&ops, "放东西").unwrap();
    let before = s.project().clone();
    assert!(fails(&mut s, "yunxin.speed-all", json!({ "rate": 0.001 })).contains("要在 0.01 到 100 之间"));

    let got = run(&mut s, "yunxin.speed-all", json!({ "rate": 2 }));
    assert_eq!(got.data["before"], 8 * S);
    assert!((got.data["after"].as_i64().unwrap() - 4 * S).abs() <= 2, "{}", got.text());
    let p = s.project();
    assert_eq!(clip(&s, &ids[1]).start, 2 * S);
    assert_eq!(clip(&s, &ids[1]).speed, Speed::Constant(2.0));
    assert_eq!(clip(&s, &"tone".into()).speed, Speed::Constant(2.0));
    let title = clip(&s, &"title".into());
    assert_eq!((title.start, title.len()), (S, 2 * S), "文字跟着缩");
    let k = &title.keyframes[&Prop::Opacity][0];
    assert_eq!(title.time_of_moment(k.at), Some(2 * S));
    let cue = clip(&s, &"cue".into());
    assert_eq!((cue.start, cue.end()), (3 * S, 3_500_000), "字幕跟着走");
    let Source::Cue(q) = &cue.source else { panic!() };
    assert_eq!(cue.time_of_moment(q.words[1].start), Some(3_150_000), "逐字时间跟着缩");
    assert_eq!(p.markers[0].at, 2_500_000);
    assert_eq!((p.settings.magnet, p.settings.linkage), (before.settings.magnet, before.settings.linkage), "磁吸、联动照原样开着");
    let film = { let _g = gpu(); export(&s, "整片变速", 4.0) };
    let hz = pitch(&film, 0.5, 2.0);
    assert!((hz - 440.0).abs() < 15.0, "两倍速声音不变调：{hz} Hz");
    let times: Vec<f64> = (0..8).map(|i| 0.25 + i as f64 * 0.5).collect();
    sheet(&film, &times, "整片变速", 8);
    assert_eq!(s.undo().unwrap().as_deref(), Some("整片变速"));
    assert_eq!(s.project(), &before, "一步撤销回到原样");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 一键风格_设成风格滤镜_原来的滤镜换掉并说明_去掉() {
    let (mut s, dir) = fresh("look");
    let v = vec![video(&s, "assets/p.mp4", 5.0, 7.0), video(&s, "assets/p.mp4", 5.0, 7.0), video(&s, "assets/p.mp4", 5.0, 7.0)];
    let ids = on_main(&mut s, v);
    s.apply(&[Op::Set { clip: ids[2].clone(), path: "/visual/filter".into(), value: json!({ "name": "cream", "intensity": 1.0 }) }], "滤镜").unwrap();
    assert!(fails(&mut s, "yunxin.pic-look", json!({ "name": "nope" })).contains("name（风格） 不认得 \"nope\""));
    let got = run(&mut s, "yunxin.pic-look", json!({ "name": "cyber", "clips": [ids[1].as_str(), ids[2].as_str()] }));
    assert!(got.text().contains("cream"), "原来的滤镜换掉要说：{}", got.text());
    assert_eq!(clip(&s, &ids[1]).visual.filter.as_ref().unwrap().name, "look-cyber");
    assert!(clip(&s, &ids[0]).visual.filter.is_none());
    run(&mut s, "yunxin.pic-look", json!({ "look": "look-mono", "clips": [ids[2].as_str()] }));
    let film = { let _g = gpu(); export(&s, "一键风格", 6.0) };
    sheet(&film, &[1.0, 3.0, 5.0], "一键风格", 3);
    let (_, _, a) = rgb(&film, 1.0);
    let (_, _, b) = rgb(&film, 3.0);
    let diff = a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y) as f64).sum::<f64>() / a.len() as f64;
    assert!(diff > 8.0, "风格画出来了（同一段素材，差 {diff}）");
    run(&mut s, "yunxin.pic-look", json!({ "name": "off" }));
    assert!(ids.iter().all(|id| clip(&s, id).visual.filter.is_none()));
    assert!(fails(&mut s, "yunxin.pic-look", json!({ "name": "off" })).contains("还没有加过"));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 模板_列出来_套公路模板加照片和标题_导出不是空的() {
    let (mut s, dir) = fresh("tpl");
    let list = run(&mut s, "yunxin.template-list", json!({}));
    let all = list.data["templates"].as_array().unwrap();
    assert_eq!(all.iter().filter(|t| t["kind"] == "template").count(), 30);
    assert_eq!(all.iter().filter(|t| t["kind"] == "text").count(), 16);
    assert_eq!(all.iter().filter(|t| t["kind"] == "make").count(), 4);
    let road = all.iter().find(|t| t["id"] == "road").expect("有 road");
    assert!(!road["slots"].as_array().unwrap().is_empty() && road["category"].as_str().is_some_and(|c| !c.is_empty()), "{road}");
    let title = road["fields"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(run(&mut s, "yunxin.template-list", json!({ "kind": "text" })).data["templates"].as_array().unwrap().len(), 16);

    ffmpeg(&["-ss", "12", "-i", s.abs("assets/p.mp4").to_str().unwrap(), "-frames:v", "1", s.abs("assets/photo.jpg").to_str().unwrap()]);
    assert!(fails(&mut s, "yunxin.template-apply", json!({ "template": "nope" })).contains("不认得 \"nope\""));
    assert!(fails(&mut s, "yunxin.template-apply", json!({ "template": "road", "fill": { "photos": ["assets/photo.jpg"] } })).contains("fill 没有 photos 这个参数"));
    assert!(fails(&mut s, "yunxin.template-apply", json!({ "template": "road", "fill": { "texts": { "nope": "x" } } })).contains("没有 nope 这处字"));
    assert!(fails(&mut s, "yunxin.template-apply", json!({ "template": "road", "theme": 99 })).contains("配色"));
    assert!(fails(&mut s, "yunxin.template-apply", json!({ "template": "road", "fill": { "media": ["assets/没有.jpg"] } })).contains("找不到"));
    assert!(fails(&mut s, "yunxin.template-apply", json!({ "template": "make:product" })).contains("make-film"));

    let mut texts = serde_json::Map::new();
    texts.insert(title.clone(), json!("西安自驾三日"));
    let got = run(&mut s, "yunxin.template-apply", json!({ "template": "road", "fill": { "media": ["assets/photo.jpg"], "texts": texts } }));
    let id = Id::from(got.data["clip"].as_str().unwrap());
    let c = clip(&s, &id);
    let Source::Template { template, params, .. } = &c.source else { panic!("{:?}", c.source) };
    assert_eq!(template, "road");
    assert_eq!(params["fill"]["media"][0]["path"], "assets/photo.jpg");
    assert_eq!(params["fill"]["texts"][&title], "西安自驾三日");
    assert!(s.project().tracks.iter().find(|t| t.main).unwrap().clips.iter().any(|x| x.id == id), "30 套插在主轨上");
    let tt = all.iter().find(|t| t["kind"] == "text" && t["category"] == "标题").unwrap();
    let got_t = run(&mut s, "yunxin.template-apply", json!({ "template": tt["id"], "at": 1.0 }));
    let tc = clip(&s, &Id::from(got_t.data["clip"].as_str().unwrap()));
    assert!(tc.visual.transform.y < 0.0 && tc.start == S, "{:?}", tc.visual.transform);
    assert_eq!(s.undo().unwrap().as_deref().map(|l| l.starts_with("套模板")), Some(true), "一步撤销");

    let len = c.len() as f64 / 1e6;
    let film = { let _g = gpu(); export(&s, "套模板", len.min(8.0)) };
    let (w, h, px) = rgb(&film, 1.5);
    let n = (w * h) as f64;
    let mean = (0..w * h).map(|i| luma(&px, 1, i, 0)).sum::<f64>() / n;
    let sd = ((0..w * h).map(|i| (luma(&px, 1, i, 0) - mean).powi(2)).sum::<f64>() / n).sqrt();
    assert!(mean > 15.0 && sd > 15.0, "导出的画面不是空的：平均 {mean:.0}、起伏 {sd:.0}");
    let times: Vec<f64> = (0..6).map(|i| 0.3 + i as f64 * (len.min(8.0) - 0.6) / 5.0).collect();
    sheet(&film, &times, "套模板-公路", 6);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 输入写法_卡点特效和分屏是带中文名的选项_分屏写明要几段() {
    let fx = &yunxin_engine::inputs::input("yunxin.beat-fx").unwrap()["properties"]["fx"];
    let ids: Vec<&str> = fx["enum"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(&ids[..4], ["zoom", "white", "black", "blur"], "前 4 种是画面上的关键帧");
    assert!(ids.contains(&"shake") && ids.contains(&"strobe"), "{ids:?}");
    assert!(ids.iter().all(|id| fx["labels"][id].as_str().is_some_and(|l| !l.is_empty())), "每种都有中文名：{fx}");
    assert_eq!((fx["labels"]["zoom"].as_str(), fx["labels"]["blur"].as_str(), fx["labels"]["shake"].as_str()), (Some("放大一下"), Some("虚一下"), Some("抖动")));
    assert!(!yunxin_engine::inputs::check("yunxin.beat-fx", &json!({ "fx": "snow" })).is_empty(), "下雪不是卡点特效");
    let kind = &yunxin_engine::inputs::input("yunxin.pic-split").unwrap()["properties"]["kind"];
    let counts: Vec<(String, u64)> = kind["counts"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_u64().unwrap())).collect();
    assert_eq!(counts.len(), 5);
    for (k, n) in [("lr", 2), ("tb", 2), ("pip", 2), ("three", 3), ("four", 4)] {
        assert_eq!(kind["counts"][k], n, "{k}");
        assert!(kind["labels"][k].as_str().is_some_and(|l| !l.is_empty()));
    }
    let look = &yunxin_engine::inputs::input("yunxin.pic-look").unwrap()["properties"]["name"];
    assert_eq!(look["labels"]["cinema"], "电影感");
    let (mut s, dir) = fresh("split-count");
    let v = vec![video(&s, "assets/p.mp4", 0.0, 1.0), video(&s, "assets/p.mp4", 2.0, 3.0), video(&s, "assets/p.mp4", 4.0, 5.0)];
    let ids = on_main(&mut s, v);
    let e = fails(&mut s, "yunxin.pic-split", json!({ "kind": "lr", "clips": ids.iter().map(Id::as_str).collect::<Vec<_>>() }));
    assert!(e.contains("左右分屏要正好选中 2 段画面，现在选了 3 段"), "{e}");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 画面恢复_分屏切布局重开后还原轨道裁剪关键帧并能撤销() {
    let (mut s, dir) = fresh("split-restore");
    s.config.face_model = None;
    let mut clips = vec![video(&s, "assets/p.mp4", 0., 2.), video(&s, "assets/p.mp4", 3., 4.), video(&s, "assets/p.mp4", 4., 5.)];
    clips[1].visual.transform.x = 42.;
    clips[1].visual.crop.left = 0.08;
    clips[1].visual.corner_radius = 0.04;
    clips[1].transition = Some(yunxin_core::Transition { kind: "dissolve".into(), duration: S / 4 });
    clips[1].keyframes.insert(Prop::ScaleX, vec![yunxin_core::Keyframe { at: 3 * S, value: 1.2, ..Default::default() }]);
    let ids = on_main(&mut s, clips);
    let original = s.project().tracks[0].clone();
    run(&mut s, "yunxin.pic-split", json!({"kind":"pip", "clips":&ids[..2]}));
    assert!(!clip(&s, &ids[1]).keyframes.contains_key(&Prop::ScaleX));
    run(&mut s, "yunxin.pic-split", json!({"kind":"lr", "clips":&ids[..2]}));
    assert_eq!(s.project().tracks.len(), 2);
    assert_eq!(clip(&s, &ids[1]).visual.corner_radius, 0.04);
    s.save().unwrap();
    drop(s);
    let mut s = Session::open(&dir, Config::default()).unwrap();
    let split = s.project().clone();
    s.apply(&[Op::SetTrack { track: original.id.clone(), path: "/locked".into(), value: json!(true) }], "锁住原轨").unwrap();
    assert!(fails(&mut s, "yunxin.pic-split", json!({"kind":"off","clips":[ids[1]]})).contains("锁"));
    s.undo().unwrap();
    run(&mut s, "yunxin.pic-split", json!({"kind":"off", "clips":ids}));
    assert_eq!(s.project().tracks[0], original);
    assert!(fails(&mut s, "yunxin.pic-split", json!({"kind":"off","clips":[ids[1]]})).contains("没有分屏"));
    s.undo().unwrap();
    assert_eq!(s.project(), &split);
    run(&mut s, "yunxin.split-screen", json!({"layout":"off","clips":[ids[1]]}));
    assert_eq!(clip(&s, &ids[1]), original.clips[1]);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 画面恢复_推拉交替不碰已有动画去掉时保留手改() {
    let (mut s, dir) = fresh("look-motion");
    let mut v = vec![video(&s, "assets/p.mp4", 4., 6.); 4];
    v[1].keyframes.insert(Prop::X, vec![yunxin_core::Keyframe { at: 4 * S, value: 45., ..Default::default() }]);
    v[2].reverse = true;
    v[3].visual.transform.scale_y = 0.5;
    let ids = on_main(&mut s, v);
    let got = run(&mut s, "yunxin.pic-look", json!({"name":"cinema"}));
    assert_eq!(got.data["clips"], 4);
    for (i, first, last) in [(0, 1., 1.07), (2, 1.07, 1.)] {
        let c = clip(&s, &ids[i]);
        for prop in [Prop::ScaleX, Prop::ScaleY] {
            let keys = &c.keyframes[&prop];
            assert_eq!(keys.iter().find(|k| k.at == c.moment_at(c.start)).unwrap().value, first);
            assert_eq!(keys.iter().find(|k| k.at == c.moment_at(c.end())).unwrap().value, last);
        }
    }
    assert_eq!(clip(&s, &ids[1]).keyframes.len(), 1);
    assert!(clip(&s, &ids[3]).keyframes.is_empty());
    run(&mut s, "yunxin.pic-look", json!({"name":"dynamic"}));
    assert_eq!(clip(&s, &ids[0]).keyframes[&Prop::ScaleX][0].value, 1.22);
    s.apply(&[Op::Set { clip: ids[0].clone(), path: "/keyframes/scale_x".into(), value: json!([{"at":4*S,"value":1.3}]) }], "手调").unwrap();
    run(&mut s, "yunxin.pic-look", json!({"name":"off"}));
    assert_eq!(clip(&s, &ids[0]).keyframes[&Prop::ScaleX][0].value, 1.3);
    assert_eq!(clip(&s, &ids[0]).keyframes.len(), 1);
    assert!(clip(&s, &ids[2]).keyframes.is_empty());
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn face_centered_split(kind: &str, wide: bool, flip: bool) {
    use yunxin_vision::face::FaceDetector;
    let Some(mut det) = detector() else { return eprintln!("跳过：没有人脸模型或 ONNX Runtime") };
    let name = format!("split-face-{kind}{}{}", if wide { "-wide" } else { "" }, if flip { "-flip" } else { "" });
    let (mut s, dir) = fresh(&name);
    if wide {
        s.apply(&[Op::SetProject { path: "/stage/width".into(), value: json!(1920) }, Op::SetProject { path: "/stage/height".into(), value: json!(1080) }], "横屏").unwrap();
    }
    s.config.face_model = face_model();
    let mut v = vec![video(&s, "assets/p.mp4", 10.0, 13.0), video(&s, "assets/p.mp4", 20.0, 23.0)];
    v[1].visual.transform.flip_h = flip;
    let ids = on_main(&mut s, v);
    let got = run(&mut s, "yunxin.pic-split", json!({ "kind": kind, "clips": ids.iter().map(Id::as_str).collect::<Vec<_>>() }));
    assert!(got.text().contains("按脸取景"), "{}", got.text());
    let film = { let _g = gpu(); export(&s, &name, 1.6) };
    let stage_w = s.project().stage.width as f64;
    let (w, _, px) = rgb(&film, 1.5);
    for c in got.data["cells"].as_array().unwrap() {
        let k = |v: &Value| (v.as_f64().unwrap() * w as f64 / stage_w) as usize;
        let (x0, y0, cw, ch) = (k(&c["x"]), k(&c["y"]), k(&c["w"]), k(&c["h"]));
        let bgr: Vec<u8> = (y0..y0 + ch).flat_map(|y| (x0..x0 + cw).map(move |x| (y * w + x) * 3)).flat_map(|i| [px[i + 2], px[i + 1], px[i]]).collect();
        let sure = det.sure();
        let found = det.detect(&bgr, cw, ch, true).unwrap();
        let f = found.iter().filter(|b| b.conf >= sure).max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h))).unwrap_or_else(|| panic!("{name} {} 这一格里认不出脸", c["id"]));
        let (fx, fy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        assert!((0.3..=0.7).contains(&fx) && (0.2..=0.8).contains(&fy), "{name} {} 脸的中心不在格子中间一带：{f:?}", c["id"]);
        let inside = |a: f64, len: f64| len >= 0.96 || (a > 0.02 && a + len < 0.98);
        assert!(inside(f.x, f.w) && inside(f.y, f.h), "{name} {} 脸碰到格子边（被缝切到）：{f:?}", c["id"]);
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 分屏按脸取景_竖屏左右_脸在格子中间没被缝切到() {
    face_centered_split("lr", false, false);
}

#[test]
fn 分屏按脸取景_横屏上下_脸在格子中间() {
    face_centered_split("tb", true, false);
}

#[test]
fn 分屏按脸取景_左右带镜像_脸在格子中间没被缝切到() {
    face_centered_split("lr", false, true);
}
