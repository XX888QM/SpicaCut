
mod common;

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use yunxin_core::{Clip, ErrorCode, Id, Op, Reporter, Source, TrackKind, SECOND};
use yunxin_engine::{Config, ExportSpec, Session};

const S: i64 = SECOND;

use common::sample;

fn model() -> Option<PathBuf> {
    let p = std::env::var_os("YUNXIN_MATTING_MODEL").or_else(|| std::env::var_os("YX_MATTING_MODEL")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/slow-models/packs/matting-modnet/xenova-fa2fa54-fp16/portrait.onnx"));
    p.is_file().then_some(p)
}

fn skipped(why: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "跳过：{why}");
}

fn draft(name: &str, model: Option<PathBuf>) -> (Session, PathBuf, Id) {
    let d = std::env::temp_dir().join(format!("yx-cutout-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut s = Session::create(&d, name, Config { matting_model: model, ..Config::from_env() }).unwrap();
    std::fs::copy(sample(), d.join("assets/p.mp4")).unwrap();
    let src = s.source_of("assets/p.mp4").unwrap();
    let main = s.project().tracks[0].id.clone();
    let ops = [
        Op::AddTrack { kind: TrackKind::Video, at: Some(0), name: String::new(), id: Some("bg".into()) },
        Op::AddClip { track: "bg".into(), clip: Clip::new(Id::default(), Source::Solid { color: yunxin_core::Color([0, 255, 0, 255]) }, 0, 0, 3 * S) },
        Op::AddClip { track: main, clip: Clip::new("p".into(), src, 0, 10 * S, 12 * S) },
    ];
    s.apply(&ops, "放素材").unwrap();
    (s, d, "p".into())
}

fn clip(s: &Session) -> Clip {
    yunxin_core::query::find_clip(s.project(), &"p".into()).unwrap().1.clone()
}

fn pixels(file: &Path, t: f64, pts: &[(usize, usize)]) -> Vec<[u8; 3]> {
    let raw = Command::new("ffmpeg").args(["-v", "error", "-ss", &format!("{t}"), "-i"]).arg(file).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout;
    assert_eq!(raw.len(), 1080 * 1920 * 3, "成片大小不对");
    pts.iter().map(|&(x, y)| { let i = (y * 1080 + x) * 3; [raw[i], raw[i + 1], raw[i + 2]] }).collect()
}

#[test]
fn 没装模型_说还没装_让界面弹下载() {
    let (mut s, dir, _) = draft("nomodel", None);
    let e = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"] }), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("还没装") && e.message.contains("下载") && e.message.contains("人像抠图"), "{e}");
    assert!(clip(&s).matte.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 抠像_背景透明_一步撤销_裁短不重算_拉长只补_停下不动_导出() {
    let Some(m) = model() else { return skipped("没有人像抠图模型") };
    if Config::from_env().speech_dir.is_none() {
        return skipped("这台电脑没装语音识别程序包（ONNX Runtime）");
    }
    let (mut s, dir, id) = draft("real", Some(m));
    let me: Arc<OnceLock<Reporter>> = Arc::default();
    let stop = { let me = me.clone(); Reporter::new(move |p| if p.done >= 10 { if let Some(r) = me.get() { r.cancel() } }) };
    let _ = me.set(stop.clone());
    let e = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"] }), &stop).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled, "{e}");
    assert!(clip(&s).matte.is_empty() && clip(&s).visual.effects.is_empty());
    let left: Vec<_> = walk(&dir.join(".yunxin/matte")).into_iter().filter(|p| p.to_string_lossy().contains(".part")).collect();
    assert!(left.is_empty(), "留下了半截：{left:?}");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let r = { let seen = seen.clone(); Reporter::new(move |p| seen.lock().unwrap().push((p.done, p.total))) };
    let got = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"] }), &r).unwrap();
    let fps = got.data["fps"].as_f64().unwrap();
    println!("{}（{fps:.0} 帧/秒）", got.text());
    let (done, total) = *seen.lock().unwrap().last().unwrap();
    assert!(total >= 60 && done == total, "进度没走完：{done}/{total}");
    let c = clip(&s);
    assert!(c.visual.effects.iter().any(|e| e.name == "cutout"), "没开上抠像");
    assert!(c.matte.first().unwrap().from <= 10 * S && c.matte.last().unwrap().to >= 12 * S, "{:?}", c.matte);
    assert!(c.matte.iter().all(|p| dir.join(&p.file).is_file()));
    s.undo().unwrap();
    assert!(clip(&s).matte.is_empty() && clip(&s).visual.effects.is_empty());
    s.redo().unwrap();
    assert_eq!(clip(&s), c);

    let out = dir.join("out.mp4");
    s.export(&ExportSpec { out: Some(out.clone()), loudness: None, range: Some((0, 2 * S)), ..Default::default() }, &Reporter::silent()).unwrap();
    let px = pixels(&out, 1.0, &[(40, 40), (1040, 300), (60, 1500), (540, 1150), (520, 520)]);
    for p in &px[..3] {
        assert!(p[1] > 200 && p[0] < 60 && p[2] < 60, "背景该是绿的：{px:?}");
    }
    for p in &px[3..] {
        assert!(!(p[1] > 180 && p[0] < 80 && p[2] < 80), "人不该被抠掉：{px:?}");
    }

    s.apply(&[Op::Trim { clip: id.clone(), edge: yunxin_core::Edge::End, to: S + S / 2, ripple: false }], "裁短").unwrap();
    let again = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"] }), &Reporter::silent()).unwrap();
    assert_eq!(again.data["computed"], 0.0, "{}", again.text());
    s.apply(&[Op::Trim { clip: id.clone(), edge: yunxin_core::Edge::End, to: 3 * S, ripple: false }], "拉长").unwrap();
    let more = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"] }), &Reporter::silent()).unwrap();
    let fresh = more.data["computed"].as_f64().unwrap();
    assert!((0.9..1.2).contains(&fresh), "只该补 1 秒左右，算了 {fresh}：{}", more.text());
    assert!(clip(&s).matte.last().unwrap().to >= 13 * S);

    let off = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"], "off": true }), &Reporter::silent()).unwrap();
    assert!(clip(&s).matte.is_empty() && clip(&s).visual.effects.is_empty(), "{}", off.text());
    assert!(!walk(&dir.join(".yunxin/matte")).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

fn walk(d: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(d).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
}

#[test]
fn 图片也能抠_遮罩是一张图() {
    let Some(m) = model() else { return skipped("没有人像抠图模型") };
    if Config::from_env().speech_dir.is_none() {
        return skipped("这台电脑没装语音识别程序包（ONNX Runtime）");
    }
    let (mut s, dir, _) = draft("still", Some(m));
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", "5", "-i"]).arg(sample()).args(["-frames:v", "1"]).arg(dir.join("assets/still.png")).status().unwrap().success();
    assert!(ok);
    let src = s.source_of("assets/still.png").unwrap();
    s.apply(&[Op::ReplaceSource { clip: "p".into(), source: src }], "换成图片").unwrap();
    let got = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"] }), &Reporter::silent()).unwrap();
    let c = clip(&s);
    assert!(c.matte.len() == 1 && c.matte[0].file.ends_with("still.png") && dir.join(&c.matte[0].file).is_file(), "{}", got.text());
    let out = dir.join("still.mp4");
    s.export(&ExportSpec { out: Some(out.clone()), loudness: None, range: Some((0, S)), ..Default::default() }, &Reporter::silent()).unwrap();
    let px = pixels(&out, 0.5, &[(40, 40), (1040, 300), (540, 1150)]);
    assert!(px[0][1] > 200 && px[0][0] < 60 && px[1][1] > 200 && px[1][0] < 60, "背景该是绿的：{px:?}");
    assert!(!(px[2][1] > 180 && px[2][0] < 80), "人不该被抠掉：{px:?}");
    let again = s.run("yunxin.pic-cutout", &json!({ "clips": ["p"] }), &Reporter::silent()).unwrap();
    assert_eq!(again.data["frames"], 0, "{}", again.text());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 色度无需模型_切换失败不改片子_保护已有边缘参数() {
    let (mut s, dir, id) = draft("mode-errors", None);
    let original = json!([{"name":"cutout","params":{"softness":0.45,"shrink":-0.4,"despill":0.2}}, {"name":"beauty","params":{"smooth":0.3}}]);
    s.apply(&[
        Op::Set { clip: id.clone(), path: "/visual/effects".into(), value: original },
        Op::Set { clip: id, path:"/matte".into(), value:json!([{"from":0,"to":12*S,"file":"matte.mp4"}]) },
    ], "旧草稿").unwrap();
    let before = clip(&s);
    let apply = |s: &mut Session, mode: i64| s.run("yunxin.pic-cutout", &json!({"clips":["p"],"mode":mode}), &Reporter::silent());
    apply(&mut s, 3).unwrap();
    let chroma = clip(&s);
    assert!(chroma.matte.is_empty());
    assert_eq!(chroma.visual.effects[0].params["mode"], 3.);
    assert_eq!(chroma.visual.effects[0].params["shrink"], -0.4);
    assert_eq!(chroma.visual.effects[0].params["despill"], 0.2);
    assert_eq!(chroma.visual.effects[1], before.visual.effects[1]);
    assert!(apply(&mut s, 5).is_err());
    assert!(apply(&mut s, 1).is_err());
    let portrait = dir.join("portrait.onnx");
    std::fs::write(&portrait, b"test").unwrap();
    s.config.matting_model = Some(portrait);
    s.config.speech_dir = Some(dir.clone());
    assert!(s.config.customer);
    for mode in [2, 4] {
        let failure = apply(&mut s, mode).unwrap_err();
        assert!(failure.message.contains("不支持该抠像模式") && !failure.message.contains(".onnx"));
        assert_eq!(clip(&s), chroma);
    }
    s.config.customer = false;
    for (mode, file) in [(2, "subject.onnx"), (4, "refine.onnx")] {
        assert!(apply(&mut s, mode).unwrap_err().message.contains(file));
        std::fs::write(dir.join(file), b"test").unwrap();
        assert!(apply(&mut s, mode).unwrap_err().message.contains("校验没通过"));
    }
    assert_eq!(clip(&s), chroma);
    s.undo().unwrap();
    assert_eq!(clip(&s), before);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 快速模式和人像细节分开缓存() {
    let Some(m) = model() else { return skipped("没有人像抠图模型") };
    if Config::from_env().speech_dir.is_none() {
        return skipped("没有 ONNX Runtime");
    }
    let (mut s, dir, _) = draft("mode-cache", Some(m));
    let apply = |s: &mut Session, mode: i64| s.run("yunxin.pic-cutout", &json!({"clips":["p"],"mode":mode}), &Reporter::silent()).unwrap();
    let fast = apply(&mut s, 0);
    assert!(fast.data["frames"].as_u64().unwrap() > 0);
    let a = clip(&s).matte[0].file.clone();
    assert_eq!(clip(&s).visual.effects[0].params["mode"], 0.);
    let detail = apply(&mut s, 1);
    assert!(detail.data["frames"].as_u64().unwrap() > 0);
    let b = clip(&s).matte[0].file.clone();
    assert_ne!(a, b);
    let small = yunxin_vision::ffmpeg::facts(&dir.join(&a)).unwrap();
    let large = yunxin_vision::ffmpeg::facts(&dir.join(&b)).unwrap();
    assert!(small.w < large.w && small.h < large.h);
    assert_eq!(apply(&mut s, 0).data["frames"], 0);
    assert_eq!(clip(&s).matte[0].file, a);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}
