
mod common;

use std::path::{Path, PathBuf};
use std::time::Instant;
use yunxin_core::{Clip, FaceMask, Fps, Id, Project, Reporter, Source, Track, TrackKind};
use yunxin_engine::out::{export_project_checked, FaceCheck};
use yunxin_engine::Config;

fn real() -> Option<Config> {
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx");
    let model = std::env::var_os("YUNXIN_FACE_MODEL").map(PathBuf::from).or(Some(dev)).filter(|p| p.is_file())?;
    let cfg = Config { face_model: Some(model), ..Config::from_env() };
    cfg.yunet().ok().map(|_| cfg)
}

use common::sample as fixture;

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().unwrap().success();
    assert!(ok, "ffmpeg 没做成 {}", out.display());
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-mosaic-speed-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
#[ignore]
fn split_screen_export_timing() {
    let Some(cfg) = real() else { return eprintln!("没装人脸模型，跳过") };
    let dir = scratch("split");
    std::fs::copy(fixture(), dir.join("me.mp4")).unwrap();
    ffmpeg(&["-f", "lavfi", "-i", "color=c=0x606060:size=1080x1920:rate=30:duration=10", "-pix_fmt", "yuv420p", "-c:v", "libx264"], &dir.join("street.mp4"));
    let len = 10_000_000;
    let mut street = Clip::new(Id::from("street"), Source::Video { path: "street.mp4".into(), duration: Some(len) }, 0, 0, len);
    street.face_mask = Some(FaceMask { from: 0, fps: 30.0, cell: 0.05, frames: vec![vec![]; 300], ok: true, leaks: vec![], faces: true, picks: vec![] });
    let mut me = Clip::new(Id::from("me"), Source::Video { path: "me.mp4".into(), duration: Some(41_000_000) }, 0, 0, len);
    (me.visual.transform.scale_x, me.visual.transform.scale_y, me.visual.transform.x) = (0.5, 0.5, -270.0);
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.tracks[0].clips = vec![street];
    let mut t = Track::new(Id::from("me"), TrackKind::Video);
    t.clips.push(me);
    p.tracks.push(t);
    let run = |p: &Project, name: &str| {
        let mut o = yunxin_export::ExportOptions::new(dir.join(name));
        o.audio = None;
        let at = Instant::now();
        let got = export_project_checked(p, &dir, &o, FaceCheck::Auto(&cfg), &Reporter::silent());
        (at.elapsed(), got.map(|g| g.masked_count).map_err(|e| e.message))
    };
    let (masked, got) = run(&p, "split.mp4");
    let mut plain = p.clone();
    plain.tracks[0].clips[0].face_mask = None;
    let (bare, _) = run(&plain, "plain.mp4");
    eprintln!("分屏 10 秒：带复查 {masked:.1?}（{got:?}），不带打码 {bare:.1?}，复查多花 {:.1?}", masked.saturating_sub(bare));
    let mut words = Track::new(Id::from("words"), TrackKind::Caption);
    words.clips = (0..20)
        .map(|k| Clip::new(Id::from(format!("q{k}").as_str()), Source::Cue(yunxin_core::CueContent { text: format!("这是第{k}句口播字幕"), ..Default::default() }), k * 500_000, 0, 500_000))
        .collect();
    let (mut cap, mut cap_plain) = (p.clone(), plain.clone());
    cap.tracks.push(words.clone());
    cap_plain.tracks.push(words);
    let (masked, got) = run(&cap, "cap.mp4");
    let (bare, _) = run(&cap_plain, "cap-plain.mp4");
    eprintln!("分屏带字幕 10 秒：带复查 {masked:.1?}（{got:?}），不带打码 {bare:.1?}，复查多花 {:.1?}", masked.saturating_sub(bare));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn small_and_turned_face_misses() {
    let Some(cfg) = real() else { return eprintln!("没装人脸模型，跳过") };
    let dir = scratch("misses");
    let src = fixture();
    let src = src.to_str().unwrap();
    for (tag, scale) in [("原样", 1.0f64), ("1/12", 1.0 / 12.0), ("1/16", 1.0 / 16.0), ("1/20", 1.0 / 20.0), ("1/24", 1.0 / 24.0), ("1/32", 1.0 / 32.0), ("1/40", 1.0 / 40.0)] {
        let file = dir.join(format!("{}.mp4", tag.replace('/', "-")));
        let vf = if scale == 1.0 {
            "null".to_string()
        } else {
            format!("scale=trunc(iw*{scale}/2)*2:-2,pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=0x808080")
        };
        ffmpeg(&["-i", src, "-t", "10", "-an", "-vf", &vf, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "16"], &file);
        let mut det = cfg.yunet().unwrap();
        let at = Instant::now();
        let plan = yunxin_vision::face::plan_faces(&file, 0, Some(10_000_000), &mut det, &Reporter::silent()).unwrap();
        let took = at.elapsed();
        let sure = 0.6;
        let seen = plan.found.iter().filter(|f| f.iter().any(|b| b.conf >= sure)).count();
        let covered = plan.regions.iter().filter(|r| !r.is_empty()).count();
        eprintln!("{tag}：{} 帧，找脸漏 {} 帧，打码漏 {} 帧，扫一遍 {took:.1?}", plan.count, plan.count - seen, plan.count - covered);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn real_app_split_draft_timing() {
    let Some(cfg) = real() else { return eprintln!("没装人脸模型，跳过") };
    struct Count(yunxin_vision::face::yunet::YuNet, usize, usize);
    impl yunxin_vision::face::FaceDetector for Count {
        fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> yunxin_core::Result<Vec<yunxin_vision::face::FaceBox>> {
            self.1 += 1;
            self.0.detect(bgr, w, h, close)
        }
        fn detect_turned(&mut self, bgr: &[u8], w: usize, h: usize) -> yunxin_core::Result<Vec<yunxin_vision::face::FaceBox>> {
            self.2 += 1;
            self.0.detect_turned(bgr, w, h)
        }
        fn zooms(&self) -> bool {
            true
        }
    }
    for (secs, from_l, from_r) in [(3, 10, 20), (20, 0, 20)] {
        for masked in [false, true] {
            let dir = scratch(&format!("realapp-{secs}-{masked}"));
            let mut s = yunxin_engine::Session::create(&dir.join("p"), "打码分屏", cfg.clone()).unwrap();
            std::fs::create_dir_all(s.dir.join("assets")).unwrap();
            std::fs::copy(fixture(), s.dir.join("assets/person.mp4")).unwrap();
            let r = Reporter::silent();
            let main = s.project().tracks[0].id.clone();
            let person = |id: &str, from: i64| Clip::new(Id::from(id), Source::Video { path: "assets/person.mp4".into(), duration: Some(41_000_000) }, 0, from * 1_000_000, (from + secs) * 1_000_000);
            s.apply(&[yunxin_core::Op::AddTrack { kind: TrackKind::Video, at: None, name: "右边".into(), id: Some(Id::from("tp")) }, yunxin_core::Op::AddClip { track: main, clip: person("ml", from_l) }, yunxin_core::Op::AddClip { track: Id::from("tp"), clip: person("mr", from_r) }], "放").unwrap();
            let split = s.run("yunxin.pic-split", &serde_json::json!({ "kind": "lr", "clips": ["ml", "mr"] }), &r).unwrap();
            let stage_w = s.project().stage.width as f64;
            let mut seam = vec![];
            for cell in split.data["cells"].as_array().unwrap() {
                let id = Id::from(cell["id"].as_str().unwrap());
                let mut tf = yunxin_core::query::find_clip(s.project(), &id).unwrap().1.visual.transform.clone();
                tf.x = cell["x"].as_f64().unwrap();
                let crop = yunxin_core::Crop { right: 1.0 - cell["w"].as_f64().unwrap() / stage_w, ..Default::default() };
                seam.push(yunxin_core::Op::Set { clip: id.clone(), path: "/visual/transform".into(), value: serde_json::to_value(&tf).unwrap() });
                seam.push(yunxin_core::Op::Set { clip: id, path: "/visual/crop".into(), value: serde_json::to_value(&crop).unwrap() });
            }
            s.apply(&seam, "脸摆在缝上").unwrap();
            if masked {
                s.run("yunxin.pic-mask", &serde_json::json!({ "kind": "faces", "clips": ["ml"] }), &r).unwrap();
            }
            let half = secs * 500_000;
            let cue = |start: i64, end: i64, text: &str| yunxin_core::Op::AddCue { track: Id::from("mc"), cue: yunxin_core::CueInput { start, end, text: text.into(), words: vec![], second: None }, id: None };
            s.apply(&[yunxin_core::Op::AddTrack { kind: TrackKind::Caption, at: None, name: String::new(), id: Some(Id::from("mc")) }, cue(0, half, "分屏打码"), cue(half, 2 * half, "带着字幕")], "字幕").unwrap();
            let mut det = Count(cfg.yunet().unwrap(), 0, 0);
            let mut o = yunxin_export::ExportOptions::new(dir.join("out.mp4"));
            o.audio = None;
            let at = Instant::now();
            let got = export_project_checked(s.project(), &s.dir, &o, FaceCheck::With(&cfg, Some(&mut det)), &Reporter::silent());
            let took = at.elapsed();
            eprintln!("分屏 {secs} 秒{}：导出 {took:.1?}，找脸 detect {} 次、转过来 {} 次", if masked { "、左边打码" } else { "、不打码" }, det.1, det.2);
            assert!(got.is_ok(), "{:?}", got.err().map(|e| e.message));
            assert!(det.1 <= secs as usize * 30 * 5, "找脸叫得太多：{} 次", det.1);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
