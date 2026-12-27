
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_core::{BlendMode, Clip, Color, FaceMask, Fps, Id, Op, Project, Reporter, Source, Track, TrackKind};
use yunxin_engine::out::{export_gif_checked, export_project_checked, FaceCheck, FaceSource, StillGate};
use yunxin_engine::{Config, OneSession, Session};
use yunxin_mcp::Editor;
use yunxin_vision::face::{FaceBox, FaceDetector};

const RED: Color = Color([255, 0, 0, 255]);
const GRAY: Color = Color([128, 128, 128, 255]);

struct RedBox;
impl FaceDetector for RedBox {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0usize);
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                let p = (y * w + x) * 3;
                if bgr[p + 2] > 180 && bgr[p + 1] < 80 && bgr[p] < 80 {
                    (x0, y0, x1, y1, n) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y), n + 1);
                }
            }
        }
        if n < 40 {
            return Ok(vec![]);
        }
        let (bw, bh) = ((x1 - x0) as f64 / w as f64, (y1 - y0) as f64 / h as f64);
        Ok(vec![FaceBox { x: x0 as f64 / w as f64 + bw / 4.0, y: y0 as f64 / h as f64 + bh / 4.0, w: bw / 2.0, h: bh / 2.0, conf: 0.95 }])
    }
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-mosaic-outlets-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn cfg() -> Config {
    Config { speech_dir: None, face_model: None, ..Config::from_env() }
}

fn mask(frames: usize) -> FaceMask {
    FaceMask { from: 0, fps: 10.0, cell: 0.05, frames: vec![vec![]; frames], ok: true, leaks: vec![], faces: true, picks: vec![] }
}

fn solid(id: &str, color: Color) -> Clip {
    Clip::new(Id::from(id), Source::Solid { color }, 0, 0, 1_000_000)
}

fn left_half(mut c: Clip, stage_w: f64) -> Clip {
    c.visual.transform.scale_x = 0.5;
    c.visual.transform.x = -stage_w / 4.0;
    c
}

fn project(street: Clip, top: Option<Clip>) -> Project {
    let mut p = Project::new(320, 240, Fps::new(10, 1));
    p.tracks[0].clips = vec![street];
    if let Some(t) = top {
        let mut tr = Track::new(Id::from("me"), TrackKind::Video);
        tr.clips.push(t);
        p.tracks.push(tr);
    }
    p
}

fn export(p: &Project, dir: &Path, name: &str) -> yunxin_core::Result<yunxin_engine::out::CheckedExport> {
    let mut o = yunxin_export::ExportOptions::new(dir.join(name));
    o.audio = None;
    export_project_checked(p, dir, &o, FaceCheck::With(&cfg(), Some(&mut RedBox)), &Reporter::silent())
}

#[test]
fn split_screen_face_on_other_layer_is_not_a_leak() {
    let dir = scratch("split");
    let mut street = solid("street", GRAY);
    street.face_mask = Some(mask(10));

    let got = export(&project(street.clone(), Some(left_half(solid("me", RED), 320.0))), &dir, "split.mp4").unwrap_or_else(|e| panic!("分屏另一边的本人脸不该拦：{}", e.message));
    assert_eq!(got.masked_count, 1);
    assert!(dir.join("split.mp4").exists());

    export(&project(street.clone(), Some(solid("me", RED))), &dir, "cover.mp4").unwrap_or_else(|e| panic!("盖住的打码片段不该拦：{}", e.message));

    let mut leak = solid("street", RED);
    leak.face_mask = Some(mask(10));
    let e = export(&project(leak.clone(), Some(left_half(solid("me", GRAY), 320.0))), &dir, "leak.mp4").err().expect("打码片段露脸必须拦");
    assert!(e.message.contains("还能认出脸") && e.message.contains("street"), "{}", e.message);
    assert!(!dir.join("leak.mp4").exists());

    let mut thin = solid("me", RED);
    thin.visual.opacity = 0.9;
    export(&project(street, Some(thin)), &dir, "thin.mp4").unwrap_or_else(|e| panic!("透着打了码的背景的本人脸不该拦：{}", e.message));
    let _ = std::fs::remove_dir_all(&dir);
}

fn gif(p: &Project, dir: &Path, name: &str, det: Option<&mut dyn FaceDetector>) -> yunxin_core::Result<()> {
    let o = yunxin_export::GifOptions { fps: Some(10), ..Default::default() };
    export_gif_checked(p, dir, 0, 1_000_000, &dir.join(name), &[], &o, FaceCheck::With(&cfg(), det), &Reporter::silent())
}

#[test]
fn gif_goes_through_the_same_mask_check() {
    let dir = scratch("gif");
    gif(&project(solid("plain", RED), None), &dir, "plain.gif", None).unwrap();
    assert!(dir.join("plain.gif").exists());

    let mut ok = solid("street", GRAY);
    ok.face_mask = Some(mask(10));
    let e = gif(&project(ok.clone(), None), &dir, "nodet.gif", None).unwrap_err();
    assert!(e.message.contains("没给找脸的工具"), "{}", e.message);
    gif(&project(ok.clone(), None), &dir, "ok.gif", Some(&mut RedBox)).unwrap();
    assert!(dir.join("ok.gif").exists());
    let n = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(dir.join("ok.gif"))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&n.stdout).trim(), "10", "静止的带码动图要有 10 帧");

    let mut short = ok.clone();
    short.face_mask = Some(mask(5));
    let e = gif(&project(short, None), &dir, "short.gif", Some(&mut RedBox)).unwrap_err();
    assert!(e.message.contains("未覆盖") && e.message.contains("动图"), "{}", e.message);
    assert!(!dir.join("short.gif").exists());

    let mut leak = solid("street", RED);
    leak.face_mask = Some(mask(10));
    let e = gif(&project(leak, None), &dir, "leak.gif", Some(&mut RedBox)).unwrap_err();
    assert!(e.message.contains("还能认出脸") && e.message.contains("street"), "{}", e.message);
    assert!(!dir.join("leak.gif").exists() && !dir.join(".leak.yx-check.gif").exists());

    gif(&project(ok, Some(left_half(solid("me", RED), 320.0))), &dir, "split.gif", Some(&mut RedBox)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

fn red_image() -> Vec<u8> {
    [255u8, 0, 0, 255].repeat(320 * 240)
}

#[test]
fn still_gate_checks_the_moment_it_shows() {
    let dir = scratch("still");
    let r = Reporter::silent();
    let c = cfg();
    let mut street = solid("street", RED);
    street.face_mask = Some(mask(5));
    let mut p = project(street, None);
    p.tracks[0].clips.push(Clip::new(Id::from("after"), Source::Solid { color: RED }, 1_000_000, 0, 1_000_000));
    let img = red_image();

    StillGate::new(&p, &dir, &[], FaceCheck::With(&c, None)).check(1_500_000, &img, (320, 240), (320, 240), &r).unwrap();
    let e = StillGate::new(&p, &dir, &[], FaceCheck::With(&c, Some(&mut RedBox))).check(700_000, &img, (320, 240), (320, 240), &r).unwrap_err();
    assert!(e.message.contains("没盖住这一刻"), "{}", e.message);
    let e = StillGate::new(&p, &dir, &[], FaceCheck::With(&c, Some(&mut RedBox))).check(200_000, &img, (320, 240), (320, 240), &r).unwrap_err();
    assert!(e.message.contains("还能认出脸") && e.message.contains("street"), "{}", e.message);
    let e = StillGate::new(&p, &dir, &[], FaceCheck::With(&c, None)).check(200_000, &img, (320, 240), (320, 240), &r).unwrap_err();
    assert!(e.message.contains("没给找脸的工具"), "{}", e.message);

    p.tracks[0].clips[0].source = Source::Solid { color: GRAY };
    let mut me = Track::new(Id::from("me"), TrackKind::Video);
    me.clips.push(solid("me", RED));
    p.tracks.push(me);
    StillGate::new(&p, &dir, &[], FaceCheck::With(&c, Some(&mut RedBox))).check(200_000, &img, (320, 240), (320, 240), &r).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

struct Blind;
impl FaceDetector for Blind {
    fn detect(&mut self, _: &[u8], _: usize, _: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        Ok(vec![])
    }
}

#[test]
fn empty_plan_counts_as_unscanned_everywhere() {
    let dir = scratch("empty");
    let r = Reporter::silent();
    let c = cfg();
    let mut street = solid("street", RED);
    street.face_mask = Some(FaceMask { frames: vec![], ok: false, ..mask(0) });
    let p = project(street, None);
    let mut o = yunxin_export::ExportOptions::new(dir.join("empty.mp4"));
    o.audio = None;
    let e = export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut Blind)), &r).err().expect("码整段没了不能导");
    assert!(e.message.contains("未覆盖") && e.message.contains("street"), "{}", e.message);
    assert!(!dir.join("empty.mp4").exists());
    let e = gif(&p, &dir, "empty.gif", Some(&mut Blind)).unwrap_err();
    assert!(e.message.contains("未覆盖"), "{}", e.message);
    let e = StillGate::new(&p, &dir, &[], FaceCheck::With(&c, Some(&mut Blind))).check(500_000, &red_image(), (320, 240), (320, 240), &r).unwrap_err();
    assert!(e.message.contains("没盖住"), "{}", e.message);
    let _ = std::fs::remove_dir_all(&dir);
}


struct Always;
impl FaceDetector for Always {
    fn detect(&mut self, _: &[u8], _: usize, _: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        Ok(vec![FaceBox { x: 0.3, y: 0.3, w: 0.4, h: 0.4, conf: 0.95 }])
    }
}

struct RedHead;
impl FaceDetector for RedHead {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        Ok(RedBox.detect(bgr, w, h, close)?.into_iter().map(|b| FaceBox { x: b.x - b.w * 0.3, y: b.y - b.h * 0.3, w: b.w * 1.6, h: b.h * 1.6, ..b }).collect())
    }
}

fn video(dir: &Path, rel: &str, color: &str, secs: u32) {
    std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={color}:size=320x240:rate=10:duration={secs}"), "-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "1"])
        .arg(dir.join(rel))
        .status()
        .unwrap()
        .success();
    assert!(ok, "造测试视频失败");
}

fn vclip(id: &str, rel: &str, start: i64, src_in: i64, src_out: i64) -> Clip {
    Clip::new(Id::from(id), Source::Video { path: rel.into(), duration: Some(2_000_000) }, start, src_in, src_out)
}

fn fake_cfg(det: fn() -> Box<dyn FaceDetector>) -> Config {
    Config { face_detector: Some(FaceSource(Arc::new(det))), ..cfg() }
}

#[test]
fn blend_and_grading_cannot_fake_an_other_layer_face() {
    let dir = scratch("blend");
    let r = Reporter::silent();
    let c = cfg();
    std::fs::write(
        dir.join("bump.cube"),
        (0..27).map(|i| if i == 13 { "1 1 1\n" } else { "0.5 0.5 0.5\n" }).fold("LUT_3D_SIZE 3\n".to_string(), |a, l| a + l),
    )
    .unwrap();
    video(&dir, "gray.mp4", "0x808080", 1);
    video(&dir, "blue.mp4", "0x0000ff", 1);
    video(&dir, "red.mp4", "0xff0000", 1);
    let masked = |rel: &str| {
        let mut m = vclip("street", rel, 0, 0, 1_000_000);
        m.face_mask = Some(mask(10));
        m
    };
    let cases: Vec<(&str, &str, &str, Box<dyn Fn(&mut Clip)>)> = vec![
        ("颜色", "red.mp4", "blue.mp4", Box::new(|m: &mut Clip| m.visual.blend = BlendMode::Color)),
        ("色相", "red.mp4", "blue.mp4", Box::new(|m: &mut Clip| m.visual.blend = BlendMode::Hue)),
        ("饱和度", "red.mp4", "blue.mp4", Box::new(|m: &mut Clip| m.visual.blend = BlendMode::Saturation)),
        ("差值", "gray.mp4", "gray.mp4", Box::new(|m: &mut Clip| m.visual.blend = BlendMode::Difference)),
        ("曲线", "red.mp4", "gray.mp4", Box::new(|m: &mut Clip| m.visual.curves.master = vec![[0.0, 0.5], [0.5, 1.0], [1.0, 0.5]])),
        ("LUT", "red.mp4", "gray.mp4", Box::new(|m: &mut Clip| m.visual.lut = Some("bump.cube".into()))),
    ];
    for (what, below, top, tweak) in cases {
        let mut m = masked(top);
        tweak(&mut m);
        let mut p = Project::new(320, 240, Fps::new(10, 1));
        p.tracks[0].clips = vec![vclip("me", below, 0, 0, 1_000_000)];
        let mut tr = Track::new(Id::from("top"), TrackKind::Video);
        tr.clips.push(m);
        p.tracks.push(tr);
        let e = StillGate::new(&p, &dir, &[], FaceCheck::With(&c, Some(&mut Always))).check(500_000, &red_image(), (320, 240), (320, 240), &r);
        assert!(e.is_err_and(|e| e.message.contains("还能认出脸")), "{what}：打码片段照样露着，不能放行");
    }
    let mut p = Project::new(320, 240, Fps::new(10, 1));
    p.tracks[0].clips = vec![masked("gray.mp4")];
    let mut tr = Track::new(Id::from("me"), TrackKind::Video);
    tr.clips.push(vclip("me", "red.mp4", 0, 0, 1_000_000));
    p.tracks.push(tr);
    StillGate::new(&p, &dir, &[], FaceCheck::With(&c, Some(&mut Always))).check(500_000, &red_image(), (320, 240), (320, 240), &r).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn split_screen_with_real_videos() {
    let dir = scratch("split-video");
    video(&dir, "assets/me.mp4", "0xff0000", 1);
    video(&dir, "assets/street.mp4", "0x808080", 1);
    video(&dir, "assets/leak.mp4", "0xff0000", 1);
    let mut street = vclip("street", "assets/street.mp4", 0, 0, 1_000_000);
    street.face_mask = Some(mask(10));
    let me = left_half(vclip("me", "assets/me.mp4", 0, 0, 1_000_000), 320.0);
    let got = export(&project(street, Some(me)), &dir, "split.mp4").unwrap_or_else(|e| panic!("真视频分屏的本人脸不该拦：{}", e.message));
    assert_eq!(got.masked_count, 1);
    let mut leak = vclip("street", "assets/leak.mp4", 0, 0, 1_000_000);
    leak.face_mask = Some(mask(10));
    let cover = left_half(vclip("me", "assets/street.mp4", 0, 0, 1_000_000), 320.0);
    let e = export(&project(leak, Some(cover)), &dir, "leak.mp4").err().expect("打码片段露脸必须拦");
    assert!(e.message.contains("还能认出脸"), "{}", e.message);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cutout_head_and_cover_first_frame_are_not_false_leaks() {
    let dir = scratch("cutout");
    let r = Reporter::silent();
    let c = cfg();
    let mut bg = solid("street", GRAY);
    bg.face_mask = Some(mask(10));
    let mut head = solid("me", RED);
    (head.visual.transform.scale_x, head.visual.transform.scale_y, head.visual.corner_radius) = (0.4, 0.4 * 320.0 / 240.0, 0.5);
    let p = project(bg.clone(), Some(head));
    let mut o = yunxin_export::ExportOptions::new(dir.join("cutout.mp4"));
    o.audio = None;
    export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut RedHead)), &r).unwrap_or_else(|e| panic!("抠出来的本人不该拦：{}", e.message));

    let cover = dir.join("cover.png");
    yunxin_render::harness::write_png(&cover, 320, 240, &red_image()).unwrap();
    bg.face_mask = Some(FaceMask { from: 100_000, ..mask(9) });
    let p = project(bg, None);
    let mut o = yunxin_export::ExportOptions::new(dir.join("first.mp4"));
    (o.audio, o.first_frame) = (None, Some(cover.clone()));
    export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut RedBox)), &r).unwrap_or_else(|e| panic!("封面首帧不是时间线画面，不该拦：{}", e.message));
    let mut after = solid("street", RED);
    after.face_mask = Some(mask(10));
    o.out = dir.join("after.mp4");
    o.range = Some((0, 200_000));
    let err = export_project_checked(&project(after, None), &dir, &o, FaceCheck::With(&c, Some(&mut RedBox)), &r).err().unwrap();
    assert!(err.message.contains("street 第 1 帧") && err.message.contains("共 1 帧"), "{}", err.message);
    let mut leak = solid("street", RED);
    leak.face_mask = Some(mask(10));
    let mut o = yunxin_export::ExportOptions::new(dir.join("leak.mp4"));
    o.audio = None;
    assert!(export_project_checked(&project(leak, None), &dir, &o, FaceCheck::With(&c, Some(&mut RedBox)), &r).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_still_outlet_is_gated_with_a_fake_detector() {
    let dir = scratch("outlets");
    let r = Reporter::silent();
    let cfg = fake_cfg(|| Box::new(RedBox));
    let cfg2 = cfg.clone();
    yunxin_engine::out::use_face_config(Arc::new(move || cfg2.clone()));
    let mut s = Session::create(&dir.join("p"), "出图", cfg).unwrap();
    for (rel, color) in [("assets/red.mp4", "0xff0000"), ("assets/gray.mp4", "0x808080")] {
        video(&s.dir, rel, color, 2);
    }
    let track = s.project().tracks[0].id.clone();
    let mut v = vclip("v", "assets/red.mp4", 0, 0, 1_000_000);
    v.face_mask = Some(mask(10));
    s.apply(&[Op::AddClip { track, clip: v }], "放").unwrap();
    let design = json!({ "cover": { "designs": [{ "width": 320, "height": 240, "background": { "type": "frame", "at": 500_000 }, "layers": [] }] } });
    let cover_at = |s: &Session, name: &str| yunxin_engine::cover::export(s.project(), &s.dir, 500_000, &yunxin_engine::cover::CoverText::of(s.project()), &dir.join(name), &[], None);
    let leak = |e: String, what: &str| assert!(e.contains("还能认出脸"), "{what} 没拦住：{e}");

    leak(s.run("yunxin.export-slides", &json!({ "format": "jpg", "at": [0.5] }), &r).unwrap_err().message, "导图片");
    leak(yunxin_engine::glue::frames(&s, &[0.5]).unwrap_err().0, "看画面");
    leak(s.run("yunxin.pic-frame", &json!({ "at": 0.5 }), &r).unwrap_err().message, "截素材画面");
    leak(cover_at(&s, "leak.jpg").unwrap_err().message, "导封面");
    assert!(!dir.join("leak.jpg").exists());
    leak(s.run("yunxin.cover-save", &design, &r).unwrap_err().message, "封面设计台");

    s.apply(&[Op::ReplaceSource { clip: "v".into(), source: Source::Video { path: "assets/gray.mp4".into(), duration: Some(2_000_000) } }], "换").unwrap();
    s.apply(&[Op::Set { clip: "v".into(), path: "/face_mask".into(), value: serde_json::to_value(mask(10)).unwrap() }], "扫过").unwrap();
    s.run("yunxin.export-slides", &json!({ "format": "jpg", "at": [0.5] }), &r).unwrap();
    yunxin_engine::glue::frames(&s, &[0.5]).unwrap();
    s.run("yunxin.pic-frame", &json!({ "at": 0.5 }), &r).unwrap();
    cover_at(&s, "ok.jpg").unwrap();
    s.run("yunxin.cover-save", &design, &r).unwrap();

    let by_video = json!({ "cover": { "designs": [{ "width": 320, "height": 240, "background": { "type": "image", "path": "assets/red.mp4" }, "layers": [] }] } });
    let e = s.run("yunxin.cover-save", &by_video, &r).unwrap_err();
    assert!(e.message.contains("要是图片"), "{}", e.message);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pic_frame_uses_other_clips_masks_only_where_they_reach() {
    let dir = scratch("picframe");
    let r = Reporter::silent();
    let mut s = Session::create(&dir.join("p"), "截帧", fake_cfg(|| Box::new(RedBox))).unwrap();
    video(&s.dir, "assets/long.mp4", "0xff0000", 2);
    let mut piece = vclip("piece", "assets/long.mp4", 0, 0, 1_000_000);
    piece.face_mask = Some(mask(10));
    let mut add = vec![Op::AddClip { track: s.project().tracks[0].id.clone(), clip: piece }];
    for (k, (id, src_in)) in [("later", 1_000_000), ("twin", 0)].into_iter().enumerate() {
        let tid = Id::from(format!("over{k}").as_str());
        add.push(Op::AddTrack { kind: TrackKind::Video, at: None, name: String::new(), id: Some(tid.clone()) });
        add.push(Op::AddClip { track: tid, clip: vclip(id, "assets/long.mp4", 0, src_in, src_in + 1_000_000) });
    }
    s.apply(&add, "放").unwrap();
    let shot = s.run("yunxin.pic-frame", &json!({ "at": 0.5, "clips": ["later"] }), &r).unwrap_or_else(|e| panic!("别段没扫到的这一刻不该拒：{}", e.message));
    assert_eq!(shot.data["clip"], "later");
    let e = s.run("yunxin.pic-frame", &json!({ "at": 0.5, "clips": ["twin"] }), &r).unwrap_err();
    assert!(e.message.contains("还能认出脸") && e.message.contains("piece") && !e.message.contains("twin"), "{}", e.message);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn project_exports_need_the_users_ok_at_the_root() {
    let dir = scratch("nle");
    let r = Reporter::silent();
    let mut s = Session::create(&dir.join("p"), "打码工程", Config { home: Some(dir.join("home")), ..cfg() }).unwrap();
    let mut c = vclip("c1", "a.mp4", 0, 0, 1_000_000);
    c.name = "街拍".into();
    c.face_mask = Some(mask(10));
    s.apply(&[Op::AddClip { track: s.project().tracks[0].id.clone(), clip: c }], "放").unwrap();
    let e = s.export_jianying(Some(dir.join("草稿"))).unwrap_err();
    assert!(e.message.contains("街拍") && e.message.contains("露脸"), "{}", e.message);
    assert!(!dir.join("草稿").exists());
    let e = s.export_editor("premiere", Some(dir.join("a.xml")), None).unwrap_err();
    assert!(e.message.contains("街拍"), "{}", e.message);
    assert!(!dir.join("a.xml").exists());
    s.export_jianying_with(Some(dir.join("草稿")), &yunxin_engine::out::DraftExtras { masks_ok: true, ..Default::default() }, &r).unwrap();
    s.export_editor_options("premiere", Some(dir.join("a.xml")), None, yunxin_engine::nle::Extras { masks_ok: true, ..Default::default() }, &r).unwrap();

    let one = OneSession::new(s);
    let note = yunxin_mcp::Note::default();
    let e = one.run("", "yunxin.export-premiere", &json!({ "path": dir.join("b.xml"), "masks_ok": true }), false, &note).unwrap_err();
    assert!(e.0.contains("_confirmed") && e.0.contains("街拍") && !e.0.contains("masks_ok"), "{}", e.0);
    assert!(!dir.join("b.xml").exists());
    one.run("", "yunxin.export-premiere", &json!({ "path": dir.join("b.xml") }), true, &note).unwrap();
    assert!(dir.join("b.xml").exists());
    drop(one);
    let _ = std::fs::remove_dir_all(&dir);
}

struct RedOrStripes;
impl FaceDetector for RedOrStripes {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        let mut out = RedBox.detect(bgr, w, h, close)?;
        let (mut jumps, mut total) = (0usize, 0usize);
        for y in h * 38 / 100..h * 62 / 100 {
            for x in w * 38 / 100..w * 62 / 100 {
                let (i, j) = ((y * w + x) * 3, (y * w + x + (w / 160).max(1)) * 3);
                jumps += usize::from((bgr[i] as i32 - bgr[j] as i32).abs() > 25);
                total += 1;
            }
        }
        if total > 0 && jumps * 4 > total {
            out.push(FaceBox { x: 0.32, y: 0.32, w: 0.36, h: 0.36, conf: 0.96 });
        }
        Ok(out)
    }
}

#[test]
fn dissolve_between_me_and_masked_street_exports_and_stays_masked() {
    let dir = scratch("dissolve");
    let r = Reporter::silent();
    let c = cfg();
    video(&dir, "me.mp4", "0xff0000", 1);
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x202020:size=320x240:rate=10:duration=1"])
        .args(["-vf", "geq=lum='if(between(X,100,220)*between(Y,60,180),if(mod(floor(X/2),2),240,16),80)':cb=128:cr=128", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "10", "-g", "1"])
        .arg(dir.join("street.mp4"))
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let face = yunxin_core::MaskRegion { x: 0.28, y: 0.22, w: 0.44, h: 0.56, oval: false };
    let build = |covered: bool| {
        let me = vclip("me", "me.mp4", 0, 0, 1_000_000);
        let mut street = vclip("street", "street.mp4", 1_000_000, 0, 1_000_000);
        street.transition = Some(yunxin_core::Transition { kind: "dissolve".into(), duration: 600_000 });
        street.face_mask = Some(FaceMask { frames: (0..10).map(|k| if covered || k >= 3 { vec![face] } else { vec![] }).collect(), ..mask(10) });
        let mut p = Project::new(320, 240, Fps::new(10, 1));
        p.tracks[0].clips = vec![me, street];
        p
    };
    let p = build(true);
    for k in 7..13 {
        let t = k * 100_000;
        let l = yunxin_core::layers_at(&p, t).into_iter().find(|l| l.clip.as_str() == "street").unwrap_or_else(|| panic!("{t} 路人不在画面上"));
        assert!(l.mosaic.iter().any(|g| g.x <= face.x && g.y <= face.y && g.x + g.w >= face.x + face.w && g.y + g.h >= face.y + face.h), "{t} 路人的脸没盖住：{:?}", l.mosaic);
    }
    let mut o = yunxin_export::ExportOptions::new(dir.join("ok.mp4"));
    o.audio = None;
    export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut RedOrStripes)), &r).unwrap_or_else(|e| panic!("叠化转场里的本人脸不该拦：{}", e.message));
    let mut o = yunxin_export::ExportOptions::new(dir.join("leak.mp4"));
    o.audio = None;
    let e = export_project_checked(&build(false), &dir, &o, FaceCheck::With(&c, Some(&mut RedOrStripes)), &r).err().expect("路人的码没盖住必须拦");
    assert!(e.message.contains("还能认出脸") && e.message.contains("street"), "{}", e.message);
    assert!(!dir.join("leak.mp4").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reused_layout_still_catches_a_later_leak_in_the_masked_half() {
    let dir = scratch("reuse");
    let r = Reporter::silent();
    let c = cfg();
    video(&dir, "me.mp4", "0xff0000", 1);
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x808080:size=320x240:rate=10:duration=1"])
        .args(["-vf", "drawbox=x=0:y=0:w=iw:h=ih:c=red:t=fill:enable='gte(t,0.5)'", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "1"])
        .arg(dir.join("street.mp4"))
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let mut street = vclip("street", "street.mp4", 0, 0, 1_000_000);
    street.face_mask = Some(mask(10));
    let mut p = project(street, Some(left_half(vclip("me", "me.mp4", 0, 0, 1_000_000), 320.0)));
    let mut words = Track::new(Id::from("words"), TrackKind::Caption);
    words.clips = (0..10).map(|k| Clip::new(Id::from(format!("q{k}").as_str()), Source::Cue(yunxin_core::CueContent { text: format!("第{k}句"), ..Default::default() }), k * 100_000, 0, 100_000)).collect();
    p.tracks.push(words);
    let mut o = yunxin_export::ExportOptions::new(dir.join("late.mp4"));
    o.audio = None;
    let e = export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut RedBox)), &r).err().expect("后半秒路人露脸必须拦");
    assert!(e.message.contains("还能认出脸") && e.message.contains("street"), "{}", e.message);
    let _ = std::fs::remove_dir_all(&dir);
}

struct UprightRed;
impl FaceDetector for UprightRed {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0usize);
        for y in 0..h {
            for x in 0..w {
                let p = (y * w + x) * 3;
                if bgr[p + 2] > 180 && bgr[p + 1] < 80 && bgr[p] < 80 {
                    (x0, y0, x1, y1, n) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y), n + 1);
                }
            }
        }
        if (n as f64) < 0.02 * (w * h) as f64 || y1 - y0 < x1 - x0 {
            return Ok(vec![]);
        }
        Ok(vec![FaceBox { x: x0 as f64 / w as f64, y: y0 as f64 / h as f64, w: (x1 - x0 + 1) as f64 / w as f64, h: (y1 - y0 + 1) as f64 / h as f64, conf: 0.95 }])
    }
}

#[test]
fn faces_only_the_timeline_reveals_are_still_blocked() {
    let dir = scratch("reveal");
    let r = Reporter::silent();
    let c = cfg();
    let cases: [(&str, &str, Box<dyn Fn(&mut Clip)>); 3] = [
        ("转正", "drawbox=x=100:y=110:w=120:h=20:c=red:t=fill", Box::new(|m: &mut Clip| m.visual.transform.rotation = 90.0)),
        ("调亮", "drawbox=x=120:y=70:w=80:h=100:c=0x3C0000:t=fill", Box::new(|m: &mut Clip| m.visual.adjust.exposure = 3.0)),
        ("放大", "drawbox=x=152:y=110:w=16:h=20:c=red:t=fill", Box::new(|m: &mut Clip| (m.visual.transform.scale_x, m.visual.transform.scale_y) = (4.0, 4.0))),
    ];
    for (what, draw, tweak) in cases {
        let rel = format!("{what}.mp4");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x808080:size=320x240:rate=10:duration=1", "-vf", draw, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "12", "-g", "1"])
            .arg(dir.join(&rel))
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let mut m = vclip("street", &rel, 0, 0, 1_000_000);
        m.face_mask = Some(mask(10));
        tweak(&mut m);
        let p = project(m, None);
        let mut o = yunxin_export::ExportOptions::new(dir.join(format!("{what}-out.mp4")));
        o.audio = None;
        let e = export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut UprightRed)), &r).err().unwrap_or_else(|| panic!("{what}：成片里认得出脸、打码没盖住，必须拦"));
        assert!(e.message.contains("还能认出脸"), "{what}：{}", e.message);
    }
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
fn see_through_video_on_top_never_hides_a_later_leak() {
    let dir = scratch("alpha");
    let r = Reporter::silent();
    let c = cfg();
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=red:size=320x240:rate=10:duration=1,format=rgba"])
        .args(["-vf", "geq=r='if(lt(T,0.5),255,0)':g=0:b='if(lt(T,0.5),0,255)':a='if(lt(T,0.5),255,0)'", "-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"])
        .arg(dir.join("top.mov"))
        .status()
        .unwrap()
        .success();
    assert!(ok, "造带透明的视频失败");
    let mut leak = solid("street", RED);
    leak.face_mask = Some(mask(10));
    let p = project(leak, Some(vclip("top", "top.mov", 0, 0, 1_000_000)));
    let out = dir.join("alpha.mp4");
    let mut o = yunxin_export::ExportOptions::new(&out);
    o.audio = None;
    match export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut RedBox)), &r) {
        Err(e) => assert!(e.message.contains("还能认出脸"), "{}", e.message),
        Ok(_) => {
            let raw = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-ss", "0.7", "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap()
                .stdout;
            let px = &raw[(120 * 320 + 160) * 3..][..3];
            assert!(!(px[0] > 180 && px[1] < 80 && px[2] < 80), "后半秒底下打码片段的脸露出来了，却没拦：{px:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
fn face_made_partly_by_the_masked_clip_is_blocked() {
    let dir = scratch("half");
    let r = Reporter::silent();
    let c = cfg();
    let mut top = solid("street", RED);
    (top.visual.transform.scale_x, top.visual.transform.scale_y, top.visual.transform.y) = (0.25, 50.0 / 240.0, -25.0);
    top.face_mask = Some(mask(10));
    let mut low = solid("me", RED);
    (low.visual.transform.scale_x, low.visual.transform.scale_y, low.visual.transform.y) = (0.25, 50.0 / 240.0, 25.0);
    let p = project(top, Some(low));
    let mut o = yunxin_export::ExportOptions::new(dir.join("half.mp4"));
    o.audio = None;
    let e = export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut UprightRed)), &r).err().expect("一半是打码片段画的脸必须拦");
    assert!(e.message.contains("还能认出脸"), "{}", e.message);
    let _ = std::fs::remove_dir_all(&dir);
}

struct RedWide;
impl FaceDetector for RedWide {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        Ok(RedBox.detect(bgr, w, h, close)?.into_iter().map(|b| FaceBox { x: b.x - b.w, y: b.y - b.h / 2.0, w: b.w * 3.0, h: b.h * 2.0, ..b }).collect())
    }
}

#[test]
fn split_line_face_with_a_leak_right_next_to_it_is_blocked() {
    let dir = scratch("seam");
    let r = Reporter::silent();
    let c = cfg();
    let make = |name: &str, base: &str, draw: &str| {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={base}:size=320x240:rate=10:duration=1"), "-vf", draw, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "1"])
            .arg(dir.join(name))
            .status()
            .unwrap()
            .success();
        assert!(ok, "造测试视频失败");
    };
    make("me.mp4", "0x404040", "drawbox=x=240:y=60:w=80:h=80:c=red:t=fill");
    make("street.mp4", "0x808080", "drawbox=x=0:y=70:w=40:h=60:c=red:t=fill:enable='gte(t,0.5)'");
    let mut street = vclip("street", "street.mp4", 0, 0, 1_000_000);
    (street.visual.transform.scale_x, street.visual.transform.x) = (0.5, 80.0);
    street.face_mask = Some(mask(10));
    let mut p = project(street, Some(left_half(vclip("me", "me.mp4", 0, 0, 1_000_000), 320.0)));
    let mut words = Track::new(Id::from("words"), TrackKind::Caption);
    words.clips = (0..10).map(|k| Clip::new(Id::from(format!("q{k}").as_str()), Source::Cue(yunxin_core::CueContent { text: format!("第{k}句"), ..Default::default() }), k * 100_000, 0, 100_000)).collect();
    p.tracks.push(words);
    let mut o = yunxin_export::ExportOptions::new(dir.join("seam.mp4"));
    o.audio = None;
    let e = export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut RedWide)), &r).err().expect("打码的那一格贴着缝露脸必须拦");
    assert!(e.message.contains("还能认出脸") && e.message.contains("共 5 帧") && e.message.contains("street 第 5 帧"), "{}", e.message);
    assert!(!e.message.contains("第 4 帧"), "前半秒是本人的脸，不该拦：{}", e.message);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn faint_alpha_frame_still_blocks_and_recheck_unwind_drops_staging() {
    let dir = scratch("faint");
    let mut c = solid("street", RED);
    c.visual.opacity = 0.02;
    c.face_mask = Some(mask(10));
    let mut p = project(c, None);
    let mut o = yunxin_export::ExportOptions::new(dir.join("faint.zip"));
    o.codec = yunxin_export::Codec::Png;
    o.container = yunxin_export::Container::Zip;
    o.audio = None;
    o.range = Some((0, 100_000));
    let r = Reporter::silent();
    let e = export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg(), Some(&mut RedBox)), &r).err().unwrap();
    assert!(e.message.contains("还能认出脸"), "{}", e.message);
    assert!(std::fs::read_dir(&dir).unwrap().next().is_none());

    struct Broken;
    impl FaceDetector for Broken {
        fn detect(&mut self, _: &[u8], _: usize, _: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
            panic!()
        }
    }
    let caught = std::panic::catch_unwind(|| {
        let _ = export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg(), Some(&mut Broken)), &Reporter::silent());
    });
    assert!(caught.is_err());
    assert!(std::fs::read_dir(&dir).unwrap().next().is_none());

    p.tracks[0].clips[0].visual.opacity = 0.0;
    export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg(), Some(&mut RedBox)), &r).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

fn first_red_video(path: &Path) {
    assert!(std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=black:size=320x240:rate=20:duration=1,geq=lum='if(between(Y,24,71),if(mod(floor(X/2),2),235,16),16)':cb=128:cr=128",
            "-vf", "drawbox=x=0:y=0:w=iw:h=ih:c=red:t=fill:enable='eq(n,0)'", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "1"])
        .arg(path).status().unwrap().success());
}

#[test]
fn first_paint_at_mixed_rate_keeps_the_source_frame() {
    let dir = scratch("mixed");
    first_red_video(&dir.join("street.mp4"));
    let mut street = vclip("street", "street.mp4", 0, 0, 200_000);
    street.face_mask = Some(FaceMask { fps: 20.0, ..mask(4) });
    let mut top = solid("top", GRAY);
    top.src_out = 30_000;
    let mut p = project(street, Some(top));
    p.stage.fps = Fps::new(30, 1);
    let e = export(&p, &dir, "mixed.mp4").err().unwrap();
    assert!(e.message.contains("street 第 1 帧") && e.message.contains("共 1 帧"), "{}", e.message);
    assert!(!dir.join("mixed.mp4").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn pic_frame_matches_video_freeze_and_all_applied_masks() {
    let dir = scratch("same-frame");
    let mut s = Session::create(&dir, "截图", fake_cfg(|| Box::new(RedBox))).unwrap();
    let path = "assets/color.mp4";
    first_red_video(&s.abs(path));
    let r = Reporter::silent();
    let video = vclip("video", "assets/../assets/color.mp4", 0, 0, 500_000);
    let frozen = Clip::new("still".into(), Source::Freeze { path: s.abs(path).to_string_lossy().into_owned(), at: 34_000 }, 500_000, 0, 500_000);
    let track = s.project().tracks[0].id.clone();
    s.apply(&[Op::AddClip { track: track.clone(), clip: video }, Op::AddClip { track, clip: frozen }], "片段").unwrap();
    let shot = |s: &mut Session, t| s.run("yunxin.pic-frame", &json!({ "at": t }), &r).unwrap().data;
    let red = |data: &serde_json::Value| {
        let (w, h, px) = shot_pixels(&dir, data);
        !yunxin_vision::face::faces_in(&px, w as usize, h as usize, &mut RedBox).unwrap().is_empty()
    };
    let a = shot(&mut s, 0.034);
    assert!(red(&a) && a["masks"].is_null());
    assert_eq!(a["at"], 0.0);
    assert_eq!(shot(&mut s, 0.5)["clip"], "still");
    assert!(!red(&shot(&mut s, 0.6)));
    let rect = |x| yunxin_core::MaskRegion { x, y: 0.1, w: 0.15, h: 0.2, oval: false };
    let mut video_mask = FaceMask { fps: 20.0, faces: false, ..mask(10) };
    video_mask.frames[0].push(rect(0.1));
    video_mask.frames[1].push(rect(0.4));
    let still_mask = FaceMask { from: 34_000, fps: 20.0, frames: vec![vec![rect(0.7)]], ..mask(1) };
    let set = |id: &str, f| Op::Set { clip: Id::from(id), path: "/face_mask".into(), value: json!(f) };
    s.apply(&[set("video", video_mask), set("still", still_mask)], "打码").unwrap();
    let a = shot(&mut s, 0.034);
    assert!(red(&a));
    assert_eq!(a["masks"], json!([rect(0.1)]));
    for t in [0.054, 0.6] {
        let a = shot(&mut s, t);
        assert!(!red(&a));
        assert_eq!(a["masks"], json!([rect(0.4), rect(0.7)]));
        let (w, _, px) = shot_pixels(&dir, &a);
        for x in [132, 228] {
            assert!(jumps(&px, w as usize, 44, x, x + 40) < 5);
        }
        assert!(jumps(&px, w as usize, 44, 180, 220) > 15);
    }
    let trimmed = vclip("trim", path, 1_000_000, 34_000, 234_000);
    s.apply(&[Op::AddClip { track: s.project().tracks[0].id.clone(), clip: trimmed }], "裁头").unwrap();
    s.mask_faces_with(&["trim".into()], &mut Blind, &r).unwrap();
    let scan = yunxin_core::query::find_clip(s.project(), &"trim".into()).unwrap().1.face_mask.as_ref().unwrap();
    assert_eq!((scan.from, scan.frames.len()), (0, 5));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn shot_pixels(dir: &Path, data: &serde_json::Value) -> (u32, u32, Vec<u8>) {
    use base64::Engine as _;
    let file = dir.join("shot.jpg");
    let image = data["image"].as_str().unwrap().split_once(',').unwrap().1;
    std::fs::write(&file, base64::engine::general_purpose::STANDARD.decode(image).unwrap()).unwrap();
    yunxin_render::harness::read_image_any(&file).unwrap()
}

fn jumps(px: &[u8], w: usize, y: usize, x0: usize, x1: usize) -> usize {
    (x0 + 1..x1).filter(|&x| {
        let i = 4 * (y * w + x);
        px[i].abs_diff(px[i - 4]) > 90
    }).count()
}

fn held_tail_video(file: &Path, audio: &str) {
    assert!(std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=320x240:r=20:d=0.6",
            "-f", "lavfi", "-i", "sine=d=1", "-vf", "geq=lum='if(eq(N,11)*between(X,105,214)*between(Y,80,159),if(mod(floor(X/2),2),235,16),100)':cb=128:cr=128",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", audio])
        .arg(file).status().unwrap().success());
}

#[test]
fn held_tail_uses_last_video_frame_through_the_audio_end() {
    let dir = scratch("held");
    let mut s = Session::create(&dir, "尾帧", fake_cfg(|| Box::new(RedOrStripes))).unwrap();
    let path = "assets/held.mp4";
    held_tail_video(&s.abs(path), "aac");
    s.place_videos(&[path.into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    let r = Reporter::silent();
    let pick = yunxin_vision::face::Pick { at: 900_000, x: 0.3, y: 0.28, w: 0.4, h: 0.44 };
    s.mask_box(&id, pick, &r).unwrap();
    for faces in [false, true] {
        if faces {
            s.mask_faces_with(std::slice::from_ref(&id), &mut RedOrStripes, &r).unwrap();
        }
        let clip = &s.project().tracks[0].clips[0];
        let f = clip.face_mask.as_ref().unwrap();
        assert_eq!(f.faces, faces);
        assert!(!f.frames[11].is_empty());
        assert_eq!(f.frames[19], f.frames[11]);
        assert_eq!(yunxin_core::layers_at(s.project(), 900_000)[0].mosaic, f.frames[11]);
        let data = s.run("yunxin.pic-frame", &json!({"at": 0.9}), &r).unwrap().data;
        let (w, h, px) = shot_pixels(&dir, &data);
        assert!(jumps(&px, w as usize, h as usize / 2, 110, 210) < 8);
        let mut p = s.project().clone();
        p.stage.width = 320;
        p.stage.height = 240;
        p.stage.fps = Fps::new(20, 1);
        let mut o = yunxin_export::ExportOptions::new(dir.join(format!("held-{faces}.mp4")));
        o.audio = None;
        o.range = Some((900_000, 1_000_000));
        export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg(), Some(&mut RedOrStripes)), &r).unwrap();
        let (w, h, px) = yunxin_render::harness::read_image_any(&o.out).unwrap();
        assert!(jumps(&px, w as usize, h as usize / 2, 110, 210) < 8);
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn untagged_held_tail_keeps_manual_masks_and_refuses_incomplete_plans() {
    let dir = scratch("untagged-held");
    let mut s = Session::create(&dir, "尾帧", cfg()).unwrap();
    let path = "assets/held.mkv";
    let file = s.abs(path);
    held_tail_video(&file, "pcm_s16le");
    let mut bytes = std::fs::read(&file).unwrap();
    for i in 0..bytes.len() - 8 {
        if &bytes[i..i + 8] == b"DURATION" {
            bytes[i] = b'X';
        }
    }
    std::fs::write(&file, bytes).unwrap();
    assert!(s.probe(path).unwrap().video_end_guessed);
    let raw = yunxin_media::Source::open(&s.tools().unwrap(), &file).unwrap();
    let last = raw.frame_at(0.55, &yunxin_media::FrameOpts::rgba(320, 240)).unwrap();
    assert!(jumps(&last.data, 320, 120, 110, 210) > 40);
    s.place_videos(&[path.into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    let pick = yunxin_vision::face::Pick { at: 550_000, x: 0.3, y: 0.28, w: 0.4, h: 0.44 };
    s.mask_box(&id, pick, &Reporter::silent()).unwrap();
    let mut p = s.project().clone();
    p.stage.width = 320;
    p.stage.height = 240;
    p.stage.fps = Fps::new(20, 1);
    let mask = p.tracks[0].clips[0].face_mask.as_ref().unwrap();
    assert!(!mask.faces && !mask.frames[11].is_empty());
    assert_eq!(mask.frames[19], mask.frames[11]);
    for reverse in [false, true] {
        p.tracks[0].clips[0].reverse = reverse;
        let out = export(&p, &dir, &format!("held-{reverse}.mp4")).unwrap().file;
        let raw = std::process::Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(out)
            .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]).output().unwrap();
        let stride = 320 * 240 * 4;
        assert!(raw.status.success());
        assert_eq!(raw.stdout.len(), 20 * stride);
        for px in raw.stdout.chunks_exact(stride) {
            assert!(jumps(px, 320, 120, 110, 210) < 8);
        }
    }
    let mask = p.tracks[0].clips[0].face_mask.as_mut().unwrap();
    mask.frames.truncate(12);
    let error = export(&p, &dir, "old.mp4").err().unwrap();
    assert!(error.message.contains("重新打码"), "{}", error.message);
    assert!(!dir.join("old.mp4").exists());
    p.tracks[0].clips[0].face_mask.as_mut().unwrap().faces = true;
    let error = export(&p, &dir, "faces.mp4").err().unwrap();
    assert!(error.message.contains("未覆盖"), "{}", error.message);
    assert!(!dir.join("faces.mp4").exists());
    s.apply(&[Op::Trim { clip: id.clone(), edge: yunxin_core::Edge::End, to: 600_000, ripple: true }], "裁到画面末尾").unwrap();
    s.mask_box(&id, pick, &Reporter::silent()).unwrap();
    assert_eq!(s.project().tracks[0].clips[0].face_mask.as_ref().unwrap().frames.len(), 12);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn moving_vfr_masks_match_screenshot_and_export() {
    let dir = scratch("vfr");
    let mut s = Session::create(&dir, "变帧率", fake_cfg(|| Box::new(RedOrStripes))).unwrap();
    let path = "assets/moving.mp4";
    assert!(std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=320x240:r=30:d=1",
            "-vf", "geq=lum='if(lt(Y,24),if(eq(N,5),235,16),if(between(X,106+96*not(eq(N,5)),213+96*not(eq(N,5)))*between(Y,80,159),if(mod(floor(X/2),2),235,16),100))':cb=128:cr=128,select='not(eq(mod(n,10),8))'",
            "-fps_mode", "vfr", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-qp", "0"])
        .arg(s.abs(path)).status().unwrap().success());
    let v = s.probe(path).unwrap().video.unwrap();
    assert_eq!((v.fps, v.nominal_fps), (27.0, 30.0));
    let id = Id::from("moving");
    let mut clip = Clip::new(id.clone(), s.source_of(path).unwrap(), 0, 37_037, 185_185);
    clip.face_mask = Some(FaceMask { fps: 30.0, faces: false, ..mask(10) });
    s.apply(&[Op::AddClip { track: s.project().tracks[0].id.clone(), clip }], "片段").unwrap();
    let r = Reporter::silent();
    let shot = |s: &mut Session| s.run("yunxin.pic-frame", &json!({"at": 0.111111}), &r);
    let save = |s: &Session, name| {
        let mut p = s.project().clone();
        p.stage.width = 320;
        p.stage.height = 240;
        p.stage.fps = Fps::new(30, 1);
        let mut o = yunxin_export::ExportOptions::new(dir.join(name));
        o.audio = None;
        o.range = Some((111_111, 144_444));
        export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg(), Some(&mut RedOrStripes)), &r)
    };
    assert!(shot(&mut s).unwrap_err().message.contains("帧率"));
    assert!(save(&s, "old.mp4").err().unwrap().message.contains("帧率"));
    s.unmask(std::slice::from_ref(&id)).unwrap();
    let (w, h, px) = shot_pixels(&dir, &shot(&mut s).unwrap().data);
    assert!(jumps(&px, w as usize, h as usize / 2, 112, 208) > 35);
    for (faces, name) in [(false, "manual.mp4"), (true, "auto.mp4")] {
        if faces {
            s.unmask(std::slice::from_ref(&id)).unwrap();
            s.mask_faces_with(std::slice::from_ref(&id), &mut RedOrStripes, &r).unwrap();
        } else {
            s.mask_box(&id, yunxin_vision::face::Pick { at: 148_148, x: 0.3, y: 0.28, w: 0.4, h: 0.44 }, &r).unwrap();
        }
        let mask = s.project().tracks[0].clips[0].face_mask.as_ref().unwrap();
        assert_eq!((mask.fps, mask.faces), (27.0, faces));
        assert_eq!(mask.from, 37_037);
        assert!(!mask.frames[3].is_empty());
        let jpeg = shot_pixels(&dir, &shot(&mut s).unwrap().data);
        let file = save(&s, name).unwrap().file;
        for (w, h, px) in [jpeg, yunxin_render::harness::read_image_any(&file).unwrap()] {
            assert!(px[8 * w as usize * 4] > 210);
            assert!(jumps(&px, w as usize, h as usize / 2, 112, 208) < 8);
        }
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn delayed_freeze_scans_the_frame_returned_by_both_outlets() {
    let dir = scratch("delayed-freeze");
    let mut s = Session::create(&dir, "定格", fake_cfg(|| Box::new(RedOrStripes))).unwrap();
    let path = "assets/delayed.mp4";
    let base = dir.join("base.mp4");
    assert!(std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=320x240:r=30:d=0.3",
            "-vf", "geq=lum='if(eq(N,2)*between(X,105,214)*between(Y,80,159),if(mod(floor(X/2),2),235,16),100)':cb=128:cr=128",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "1"])
        .arg(&base).status().unwrap().success());
    assert!(std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-itsoffset", "0.01", "-i"]).arg(base)
        .args(["-f", "lavfi", "-i", "sine=d=0.4", "-c:v", "copy", "-c:a", "aac"])
        .arg(s.abs(path)).status().unwrap().success());
    let id = Id::from("freeze");
    let clip = Clip::new(id.clone(), Source::Freeze { path: path.into(), at: 55_000 }, 0, 0, 100_000);
    s.apply(&[Op::AddClip { track: s.project().tracks[0].id.clone(), clip }], "定格").unwrap();
    let r = Reporter::silent();
    for masked in [false, true] {
        if masked {
            s.mask_faces_with(std::slice::from_ref(&id), &mut RedOrStripes, &r).unwrap();
            assert!(!s.project().tracks[0].clips[0].face_mask.as_ref().unwrap().frames[0].is_empty());
        }
        let data = s.run("yunxin.pic-frame", &json!({"at": 0.05}), &r).unwrap().data;
        assert_eq!(data["at"], 0.055);
        let mut p = s.project().clone();
        p.stage.width = 320;
        p.stage.height = 240;
        p.stage.fps = Fps::new(10, 1);
        let file = export(&p, &dir, &format!("still-{masked}.mp4")).unwrap().file;
        for (w, h, px) in [shot_pixels(&dir, &data), yunxin_render::harness::read_image_any(&file).unwrap()] {
            let edges = jumps(&px, w as usize, h as usize / 2, 110, 210);
            assert!(if masked { edges < 8 } else { edges > 35 });
        }
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn graded_sharpened_split_and_dissolve_pass_masked_and_block_single_frame_leak() {
    let dir = scratch("graded-synth");
    let r = Reporter::silent();
    let c = cfg();
    video(&dir, "me.mp4", "0xff0000", 1);
    assert!(std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x808080:size=320x240:rate=10:duration=1"])
        .args(["-vf", "geq=lum='if(between(X,100,220)*between(Y,60,180),if(mod(floor(X/2),2),240,16),180)':cb=128:cr=128", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "10", "-g", "1"])
        .arg(dir.join("street.mp4"))
        .status()
        .unwrap()
        .success());
    let face = yunxin_core::MaskRegion { x: 0.28, y: 0.22, w: 0.44, h: 0.56, oval: false };
    let build_dissolve = |drop_frame: Option<usize>| {
        let me = vclip("me", "me.mp4", 0, 0, 1_000_000);
        let mut street = vclip("street", "street.mp4", 1_000_000, 0, 1_000_000);
        street.transition = Some(yunxin_core::Transition { kind: "dissolve".into(), duration: 600_000 });
        street.visual.adjust.highlights = -0.4;
        street.visual.adjust.saturation = 0.4;
        street.visual.adjust.sharpen = 0.7;
        street.face_mask = Some(FaceMask {
            frames: (0..10).map(|k| if drop_frame == Some(k) { vec![] } else { vec![face] }).collect(),
            ..mask(10)
        });
        let mut p = Project::new(320, 240, Fps::new(10, 1));
        p.tracks[0].clips = vec![me, street];
        p
    };
    let ok_file = dir.join("dissolve-ok.mp4");
    let mut o = yunxin_export::ExportOptions::new(&ok_file);
    o.audio = None;
    export_project_checked(&build_dissolve(None), &dir, &o, FaceCheck::With(&c, Some(&mut RedOrStripes)), &r)
        .unwrap_or_else(|e| panic!("调色锐化叠化已打码不应误拦：{}", e.message));
    assert!(ok_file.exists());

    let leak_file = dir.join("dissolve-leak.mp4");
    let mut o_leak = yunxin_export::ExportOptions::new(&leak_file);
    o_leak.audio = None;
    let err = export_project_checked(&build_dissolve(Some(1)), &dir, &o_leak, FaceCheck::With(&c, Some(&mut RedOrStripes)), &r)
        .err()
        .expect("调色锐化叠化删掉单帧打码必须拦截");
    assert!(err.message.contains("还能认出脸") && err.message.contains("street"), "{}", err.message);
    assert!(!leak_file.exists());

    let build_split = |drop_frame: Option<usize>| {
        let mut street = vclip("street", "street.mp4", 0, 0, 1_000_000);
        street.visual.adjust.highlights = -0.4;
        street.visual.adjust.saturation = 0.4;
        street.visual.adjust.sharpen = 0.7;
        street.face_mask = Some(FaceMask {
            frames: (0..10).map(|k| if drop_frame == Some(k) { vec![] } else { vec![face] }).collect(),
            ..mask(10)
        });
        let mut me = left_half(vclip("me", "me.mp4", 0, 0, 1_000_000), 320.0);
        me.visual.opacity = 0.85;
        project(street, Some(me))
    };
    let ok_split = dir.join("split-ok.mp4");
    let mut os = yunxin_export::ExportOptions::new(&ok_split);
    os.audio = None;
    export_project_checked(&build_split(None), &dir, &os, FaceCheck::With(&c, Some(&mut RedOrStripes)), &r)
        .unwrap_or_else(|e| panic!("调色锐化分屏已打码不应误拦：{}", e.message));
    assert!(ok_split.exists());

    let leak_split = dir.join("split-leak.mp4");
    let mut os_leak = yunxin_export::ExportOptions::new(&leak_split);
    os_leak.audio = None;
    let err = export_project_checked(&build_split(Some(5)), &dir, &os_leak, FaceCheck::With(&c, Some(&mut RedOrStripes)), &r)
        .err()
        .expect("调色锐化分屏删掉单帧打码必须拦截");
    assert!(err.message.contains("还能认出脸") && err.message.contains("street 第 5 帧"), "{}", err.message);
    assert!(!leak_split.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn steady_watch_catches_single_frame_small_face_leak_off_thirty_stride() {
    struct SeamAndCloseSmall;
    impl FaceDetector for SeamAndCloseSmall {
        fn zooms(&self) -> bool {
            true
        }
        fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
            let mut out = RedWide.detect(bgr, w, h, close)?;
            if close {
                let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0usize);
                for y in 0..h {
                    for x in 0..w {
                        let p = (y * w + x) * 3;
                        if bgr[p + 1] > 180 && bgr[p] < 80 && bgr[p + 2] < 80 {
                            (x0, y0, x1, y1, n) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y), n + 1);
                        }
                    }
                }
                if n >= 20 {
                    out.push(FaceBox {
                        x: x0 as f64 / w as f64,
                        y: y0 as f64 / h as f64,
                        w: (x1 + 1 - x0) as f64 / w as f64,
                        h: (y1 + 1 - y0) as f64 / h as f64,
                        conf: 0.95,
                    });
                }
            }
            Ok(out)
        }
    }
    let dir = scratch("watch-single");
    let r = Reporter::silent();
    let c = cfg();
    let make = |name: &str, base: &str, draw: &str| {
        assert!(std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={base}:size=320x240:rate=10:duration=1"), "-vf", draw, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "1"])
            .arg(dir.join(name))
            .status()
            .unwrap()
            .success());
    };
    make("me.mp4", "0x404040", "drawbox=x=240:y=60:w=80:h=80:c=red:t=fill");
    make("street.mp4", "0x808080", "drawbox=x=120:y=90:w=24:h=24:c=0x00ff00:t=fill:enable='eq(n,5)'");
    let mut street = vclip("street", "street.mp4", 0, 0, 1_000_000);
    (street.visual.transform.scale_x, street.visual.transform.x) = (0.5, 80.0);
    street.face_mask = Some(mask(10));
    let mut p = project(street, Some(left_half(vclip("me", "me.mp4", 0, 0, 1_000_000), 320.0)));
    let mut words = Track::new(Id::from("words"), TrackKind::Caption);
    words.clips = (0..10)
        .map(|k| Clip::new(Id::from(format!("q{k}").as_str()), Source::Cue(yunxin_core::CueContent { text: format!("第{k}句"), ..Default::default() }), k * 100_000, 0, 100_000))
        .collect();
    p.tracks.push(words);
    let out = dir.join("watch-leak.mp4");
    let mut o = yunxin_export::ExportOptions::new(&out);
    o.audio = None;
    let err = export_project_checked(&p, &dir, &o, FaceCheck::With(&c, Some(&mut SeamAndCloseSmall)), &r)
        .err()
        .expect("steady 分支非 30 倍数单帧露小脸必须被拦");
    assert!(err.message.contains("还能认出脸") && err.message.contains("street 第 5 帧") && err.message.contains("共 1 帧"), "{}", err.message);
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cover_draw_and_export_design_recheck_after_crop_adjust_and_asset_change() {
    let dir = scratch("cover-recheck-post");
    let cfg_red = fake_cfg(|| Box::new(RedBox));
    let cfg_red2 = cfg_red.clone();
    yunxin_engine::out::use_face_config(Arc::new(move || cfg_red2.clone()));

    let make = |rel: &str, draw: &str| {
        std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
        assert!(std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x808080:size=320x240:rate=10:duration=1", "-vf", draw, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "12", "-g", "1"])
            .arg(dir.join(rel))
            .status()
            .unwrap()
            .success());
    };
    make("assets/dark.mp4", "drawbox=x=120:y=70:w=80:h=100:c=0x3C0000:t=fill");
    make("assets/tiny.mp4", "drawbox=x=155:y=115:w=10:h=10:c=red:t=fill");
    make("assets/gray.mp4", "null");
    make("assets/loud.mp4", "drawbox=x=120:y=70:w=80:h=100:c=red:t=fill");

    let mut dark_clip = vclip("street", "assets/dark.mp4", 0, 0, 1_000_000);
    dark_clip.face_mask = Some(mask(10));
    let p_dark = project(dark_clip, None);
    let mut d_adjust = yunxin_core::CoverDesign {
        width: 320,
        height: 240,
        background: yunxin_core::CoverBackground::Frame { at: 500_000 },
        crop: None,
        adjust: Default::default(),
        layers: vec![],
    };
    assert!(yunxin_engine::cover::picture_of(&p_dark, &dir, &d_adjust, &[]).is_ok());
    d_adjust.adjust.exposure = 3.0;
    let out_draw = dir.join("adjust-draw.jpg");
    let err = yunxin_engine::cover::draw(&p_dark, &dir, &d_adjust, &out_draw, None, &[]).err().expect("调亮后露脸必须拦");
    assert!(err.message.contains("还能认出脸"), "{}", err.message);
    assert!(!out_draw.exists());

    let out_exp = dir.join("adjust-exp.jpg");
    let err = yunxin_engine::cover::export_design(&p_dark, &dir, &d_adjust, &out_exp, Some((160, 120)), &[]).err().expect("export_design 调亮后露脸必须拦");
    assert!(err.message.contains("还能认出脸"), "{}", err.message);
    assert!(!out_exp.exists());

    let mut tiny_clip = vclip("street", "assets/tiny.mp4", 0, 0, 1_000_000);
    tiny_clip.face_mask = Some(mask(10));
    let p_tiny = project(tiny_clip, None);
    let d_tiny_base = yunxin_core::CoverDesign {
        width: 320,
        height: 240,
        background: yunxin_core::CoverBackground::Frame { at: 500_000 },
        crop: None,
        adjust: Default::default(),
        layers: vec![],
    };
    assert!(yunxin_engine::cover::picture_of(&p_tiny, &dir, &d_tiny_base, &[]).is_ok());
    let d_crop = yunxin_core::CoverDesign {
        width: 320,
        height: 240,
        background: yunxin_core::CoverBackground::Frame { at: 500_000 },
        crop: Some([-480.0, -360.0, 1280.0, 960.0]),
        adjust: Default::default(),
        layers: vec![],
    };
    let out_crop = dir.join("crop-draw.jpg");
    let err = yunxin_engine::cover::draw(&p_tiny, &dir, &d_crop, &out_crop, None, &[]).err().expect("裁剪放大后露脸必须拦");
    assert!(err.message.contains("还能认出脸"), "{}", err.message);
    assert!(!out_crop.exists());
    let out_crop_exp = dir.join("crop-exp.jpg");
    let err = yunxin_engine::cover::export_design(&p_tiny, &dir, &d_crop, &out_crop_exp, Some((320, 240)), &[]).err().expect("export_design 裁剪放大后露脸必须拦");
    assert!(err.message.contains("还能认出脸"), "{}", err.message);
    assert!(!out_crop_exp.exists());

    let mut street_ok = vclip("street", "assets/gray.mp4", 0, 0, 1_000_000);
    street_ok.face_mask = Some(mask(10));
    let p_split = project(street_ok, Some(left_half(vclip("me", "assets/loud.mp4", 0, 0, 1_000_000), 320.0)));
    let d_zoom_me = yunxin_core::CoverDesign {
        width: 320,
        height: 240,
        background: yunxin_core::CoverBackground::Frame { at: 500_000 },
        crop: Some([0.0, 0.0, 640.0, 480.0]),
        adjust: Default::default(),
        layers: vec![],
    };
    let out_me = dir.join("zoom-me.jpg");
    yunxin_engine::cover::draw(&p_split, &dir, &d_zoom_me, &out_me, None, &[]).unwrap_or_else(|e| panic!("裁剪放大未打码本人不应误拦：{}", e.message));
    assert!(out_me.exists());

    std::fs::copy(dir.join("assets/gray.mp4"), dir.join("assets/swap.mp4")).unwrap();
    let mut swap_clip = vclip("street", "assets/swap.mp4", 0, 0, 1_000_000);
    swap_clip.face_mask = Some(mask(10));
    let p_swap = project(swap_clip, None);
    let d_plain = yunxin_core::CoverDesign {
        width: 320,
        height: 240,
        background: yunxin_core::CoverBackground::Frame { at: 500_000 },
        crop: None,
        adjust: Default::default(),
        layers: vec![],
    };
    let (first_rel, _) = yunxin_engine::cover::picture_of(&p_swap, &dir, &d_plain, &[]).unwrap().unwrap();
    assert!(dir.join(&first_rel).is_file());
    std::fs::copy(dir.join("assets/loud.mp4"), dir.join("assets/swap.mp4")).unwrap();
    let err = yunxin_engine::cover::picture_of(&p_swap, &dir, &d_plain, &[]).err().expect("替换底层素材后缓存键必须失效并重新拦截");
    assert!(err.message.contains("还能认出脸"), "{}", err.message);

    let _ = std::fs::remove_dir_all(&dir);
}
