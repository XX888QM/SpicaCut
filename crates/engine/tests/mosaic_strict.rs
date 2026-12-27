
use std::path::PathBuf;
use std::process::Command;
use yunxin_core::{Op, Reporter};
use yunxin_engine::{Config, Session};
use yunxin_vision::face::{FaceBox, FaceDetector, Pick};

struct Fake {
    calls: usize,
    real: usize,
    leak: bool,
}
impl FaceDetector for Fake {
    fn detect(&mut self, _: &[u8], _: usize, _: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        self.calls += 1;
        let face = FaceBox { x: 0.4, y: 0.3, w: 0.2, h: 0.3, conf: 0.95 };
        Ok(if self.calls <= self.real || self.leak { vec![face] } else { vec![] })
    }
}

#[test]
fn lost_mosaic_plan_never_exports_as_done() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-mosaic-strict-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = Session::create(&dir, "打码严", Config { speech_dir: None, ..Config::from_env() }).unwrap();
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=10:duration=1", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac", "-shortest"])
        .arg(dir.join("assets/test.mp4"))
        .status()
        .unwrap()
        .success();
    assert!(ok, "造测试视频失败");
    s.place_videos(&["assets/test.mp4".into()]).unwrap();
    let r = Reporter::silent();
    s.mask_faces_with(&[], &mut Fake { calls: 0, real: 10, leak: false }, &r).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    s.apply(&[Op::Set { clip: id, path: "/face_mask/frames".into(), value: serde_json::json!([]) }], "丢了打码计划").unwrap();
    let m = s.project().tracks[0].clips[0].face_mask.clone().unwrap();
    assert!(m.faces && m.frames.is_empty());
    assert!(yunxin_core::layers_at(s.project(), 500_000)[0].mosaic.is_empty(), "这一帧确实没有打码");
    assert!(s.export(&Default::default(), &Reporter::silent()).unwrap_err().message.contains("未覆盖"));
    for leak in [true, false] {
        let e = s.export_with(&Default::default(), Some(&mut Fake { calls: 0, real: 0, leak }), &r).unwrap_err();
        assert!(e.message.starts_with("✗") && e.message.contains("未覆盖") && e.message.contains("重新扫描"), "{}", e.message);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

struct CheckerFaceDetector;
impl FaceDetector for CheckerFaceDetector {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        if w < 32 || h < 32 || bgr.len() < w * h * 3 {
            return Ok(vec![]);
        }
        let (x0, x1) = (w * 38 / 100, w * 62 / 100);
        let (y0, y1) = (h * 38 / 100, h * 62 / 100);
        let step = (w / 160).max(1);
        let (mut jumps, mut total) = (0usize, 0usize);
        for y in y0..y1 {
            for x in x0..x1.saturating_sub(step) {
                let i = (y * w + x) * 3;
                let j = (y * w + x + step) * 3;
                let diff = (bgr[i] as i32 - bgr[j] as i32).abs();
                if diff > 25 {
                    jumps += 1;
                }
                total += 1;
            }
        }
        if total > 0 && (jumps as f64 / total as f64) > 0.25 {
            Ok(vec![FaceBox { x: 0.32, y: 0.32, w: 0.36, h: 0.36, conf: 0.96 }])
        } else {
            Ok(vec![])
        }
    }
}

struct OddRedDetector;
impl FaceDetector for OddRedDetector {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        if w == 0 || h == 0 || bgr.len() < w * h * 3 {
            return Ok(vec![]);
        }
        let i = ((h / 2) * w + (w / 2)) * 3;
        let (b, g, r) = (bgr[i], bgr[i + 1], bgr[i + 2]);
        if r > 180 && g < 70 && b < 70 {
            Ok(vec![FaceBox { x: 0.3, y: 0.3, w: 0.4, h: 0.4, conf: 0.99 }])
        } else {
            Ok(vec![])
        }
    }
}

#[test]
fn fps_120_export_checks_odd_frames_and_png_zip_uses_visible_names() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-120-png-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = Config { speech_dir: None, ..Config::from_env() };
    let mut s = Session::create(&dir, "高帧与序列", cfg.clone()).unwrap();
    let ok = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi",
            "-i", "color=c=0x555555:size=320x240:rate=120:duration=0.25",
            "-vf", "drawbox=x=0:y=0:w=iw:h=ih:c=red:t=fill:enable='eq(n,5)'",
            "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "12", "-g", "1",
        ])
        .arg(dir.join("assets/odd120.mp4"))
        .status()
        .unwrap()
        .success();
    assert!(ok, "造 120fps 测试视频失败");
    s.place_videos(&["assets/odd120.mp4".into()]).unwrap();
    let clip_id = s.project().tracks[0].clips[0].id.clone();
    s.apply(
        &[Op::Set {
            clip: clip_id,
            path: "/face_mask".into(),
            value: serde_json::json!({ "from": 0, "fps": 120.0, "cell": 0.05, "frames": vec![Vec::<u8>::new(); 30], "ok": true, "faces": true }),
        }],
        "标成需复查人脸",
    )
    .unwrap();

    let r = Reporter::silent();
    let out120 = dir.join("高帧120.mp4");
    let err = s
        .export_with(
            &yunxin_engine::ExportSpec { out: Some(out120.clone()), fps: Some(120), loudness: None, ..Default::default() },
            Some(&mut OddRedDetector),
            &r,
        )
        .expect_err("120fps 第 5 帧（奇数帧）露脸必须被检出，不能因降成 60fps 漏过");
    assert!(err.message.contains("还能认出脸"), "{}", err.message);
    assert!(!out120.exists());

    let s_png = Session::create(&dir.join("png_proj"), "序列工程", cfg.clone()).unwrap();
    let solid_id = yunxin_core::Id::from("solid1");
    let mut p = s_png.project().clone();
    p.stage.width = 160;
    p.stage.height = 120;
    p.stage.fps = yunxin_core::Fps::new(10, 1);
    p.tracks[0].clips = vec![yunxin_core::Clip::new(
        solid_id,
        yunxin_core::Source::Solid { color: yunxin_core::Color([40, 120, 220, 255]) },
        0,
        0,
        300_000,
    )];
    let zip_out = dir.join("透明序列.zip");
    let mut opts = yunxin_export::ExportOptions::new(&zip_out);
    opts.codec = yunxin_export::Codec::Png;
    opts.container = yunxin_export::Container::Zip;
    opts.audio = None;
    yunxin_engine::out::export_project_checked(&p, &dir, &opts, yunxin_engine::out::FaceCheck::With(&cfg, None), &r).unwrap();
    let zf = std::fs::File::open(&zip_out).unwrap();
    let mut z = zip::ZipArchive::new(zf).unwrap();
    assert_eq!(z.len(), 3);
    for idx in 0..z.len() {
        let name = z.by_index(idx).unwrap().name().to_string();
        assert!(!name.starts_with('.'), "PNG 序列文件名不能以点号开头变隐藏文件：{name}");
        assert!(!name.contains("yx-check"), "PNG 序列文件名不能残留临时校验后缀：{name}");
        assert_eq!(name, format!("透明序列_{idx:06}.png"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn transition_overlap_gets_real_mosaic_and_face_recheck() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-tr-mask-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = Config { speech_dir: None, ..Config::from_env() };
    let mut s = Session::create(&dir, "转场打码", cfg).unwrap();

    let ok_a = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi",
            "-i", "color=c=0x202020:size=640x360:rate=20:duration=2",
            "-vf", "geq=lum='if(between(X,200,440)*between(Y,100,260),if(mod(floor(X/4),2),240,16),80)':cb=128:cr=128",
            "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "10", "-g", "1",
        ])
        .arg(dir.join("assets/face_a.mp4"))
        .status()
        .unwrap()
        .success();
    let ok_b = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi",
            "-i", "color=c=0x808080:size=640x360:rate=20:duration=2",
            "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "18",
        ])
        .arg(dir.join("assets/plain_b.mp4"))
        .status()
        .unwrap()
        .success();
    assert!(ok_a && ok_b, "造转场测试素材失败");

    s.place_videos(&["assets/face_a.mp4".into(), "assets/plain_b.mp4".into()]).unwrap();
    let a_id = s.project().tracks[0].clips[0].id.clone();
    let b_id = s.project().tracks[0].clips[1].id.clone();
    s.apply(
        &[
            Op::Trim { clip: a_id.clone(), edge: yunxin_core::Edge::End, to: 1_000_000, ripple: true },
            Op::AddTransition { clip: b_id.clone(), kind: "dissolve".into(), duration: 800_000 },
        ],
        "裁出余量并加转场",
    )
    .unwrap();

    let r = Reporter::silent();
    let rep = s.mask_faces_with(std::slice::from_ref(&a_id), &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    let layers = yunxin_core::layers_at(s.project(), 1_150_000);
    let a_layer = layers.iter().find(|l| l.clip == a_id).expect("转场后半段 A 仍在画面上");
    assert!(!a_layer.mosaic.is_empty(), "转场叠化伸入素材余量区间 [1.0s, 1.4s) 时 A 必须继续带实际马赛克遮罩");

    let ok_out = dir.join("转场已打码.mp4");
    s.export_with(
        &yunxin_engine::ExportSpec { out: Some(ok_out.clone()), fps: Some(20), loudness: None, ..Default::default() },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("转场余量已补齐实际打码遮罩时成片导出复查应通过");
    assert!(ok_out.exists());

    let mut mask = s.project().tracks[0].clips[0].face_mask.clone().unwrap();
    assert!(mask.frames.len() >= 28, "含 0.4s 转场余量应至少算到 28 帧，实际 {}", mask.frames.len());
    for f in &mut mask.frames[20..] {
        f.clear();
    }
    s.apply(
        &[Op::Set { clip: a_id, path: "/face_mask".into(), value: serde_json::to_value(&mask).unwrap() }],
        "清掉转场余量帧打码模拟转场漏脸",
    )
    .unwrap();
    let leak_out = dir.join("转场漏脸.mp4");
    let err = s
        .export_with(
            &yunxin_engine::ExportSpec { out: Some(leak_out.clone()), fps: Some(20), loudness: None, ..Default::default() },
            Some(&mut CheckerFaceDetector),
            &r,
        )
        .expect_err("转场叠化后半段 [1.0s, 1.4s) 露脸必须被导出复查拦住");
    assert!(err.message.contains("还能认出脸"), "{}", err.message);
    assert!(!leak_out.exists());

    mask.frames.truncate(20);
    assert!(!mask.frames[19].is_empty(), "第 19 帧（片尾）本身有遮罩");
    s.apply(
        &[Op::Set { clip: s.project().tracks[0].clips[0].id.clone(), path: "/face_mask".into(), value: serde_json::to_value(&mask).unwrap() }],
        "模拟先打码仅 20 帧、后加转场",
    )
    .unwrap();
    let held_layers = yunxin_core::layers_at(s.project(), 1_150_000);
    let held_a = held_layers.iter().find(|l| l.clip == s.project().tracks[0].clips[0].id).unwrap();
    assert_eq!(held_a.mosaic, mask.frames[19], "先打码后加转场时，未扫描的转场余量帧应沿用边界遮罩兜底");

    let ok_rev = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi",
            "-i", "color=c=0x555555:size=320x240:rate=10:duration=2",
            "-vf", "drawbox=x=0:y=0:w=iw:h=ih:c=red:t=fill:enable='eq(n,10)'",
            "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "12", "-g", "1",
        ])
        .arg(dir.join("assets/rev_edge.mp4"))
        .status()
        .unwrap()
        .success();
    assert!(ok_rev);
    let mut s_rev = Session::create(&dir.join("rev_proj"), "倒放边界", Config { speech_dir: None, ..Config::from_env() }).unwrap();
    s_rev.place_videos(&["../assets/rev_edge.mp4".into()]).unwrap_or_else(|_| {
        std::fs::create_dir_all(dir.join("rev_proj/assets")).unwrap();
        std::fs::copy(dir.join("assets/rev_edge.mp4"), dir.join("rev_proj/assets/rev_edge.mp4")).unwrap();
        s_rev.place_videos(&["assets/rev_edge.mp4".into()]).unwrap()
    });
    let rev_id = s_rev.project().tracks[0].clips[0].id.clone();
    s_rev
        .apply(
            &[
                Op::Trim { clip: rev_id.clone(), edge: yunxin_core::Edge::End, to: 1_000_000, ripple: true },
                Op::Reverse { clip: rev_id.clone() },
            ],
            "裁到 1 秒并倒放",
        )
        .unwrap();
    s_rev.mask_faces_with(&[], &mut OddRedDetector, &r).unwrap();
    assert!(
        s_rev.project().tracks[0].clips[0].face_mask.is_some(),
        "倒放首帧取到 m == src_out（第 10 帧）的脸必须被扫到并挂上打码计划"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn make_stripe_video(path: &std::path::Path, fps: u32, secs: &str, enable: &str) {
    let vf = format!(
        "geq=lum='if(between(X,200,440)*between(Y,100,260)*({enable}),if(mod(floor(X/4),2),240,16),80)':cb=128:cr=128"
    );
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("color=c=0x202020:size=640x360:rate={fps}:duration={secs}"),
            "-vf",
            &vf,
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-crf",
            "10",
            "-g",
            "1",
        ])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "造条纹测试视频失败：{}", path.display());
}

fn make_plain_video(path: &std::path::Path, fps: u32, secs: &str) {
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("color=c=0x808080:size=640x360:rate={fps}:duration={secs}"),
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-crf",
            "18",
            "-g",
            "1",
        ])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "造纯色测试视频失败：{}", path.display());
}

#[test]
fn empty_face_scan_preserves_requirement_across_transition_overlap_and_compound() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-empty-scan-tr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = Config { speech_dir: None, face_model: None, ..Config::from_env() };
    let mut s = Session::create(&dir, "空检转场打码", cfg.clone()).unwrap();

    make_stripe_video(&dir.join("assets/face_late.mp4"), 20, "2", "gte(T,1.0)");
    make_plain_video(&dir.join("assets/plain_b.mp4"), 20, "2");
    make_stripe_video(&dir.join("assets/unrelated_face.mp4"), 20, "1", "1");

    s.place_videos(&[
        "assets/face_late.mp4".into(),
        "assets/plain_b.mp4".into(),
        "assets/unrelated_face.mp4".into(),
    ])
    .unwrap();
    let a_id = s.project().tracks[0].clips[0].id.clone();
    let b_id = s.project().tracks[0].clips[1].id.clone();
    let u_id = s.project().tracks[0].clips[2].id.clone();

    s.apply(
        &[Op::Trim { clip: a_id.clone(), edge: yunxin_core::Edge::End, to: 1_000_000, ripple: true }],
        "裁出无脸前段",
    )
    .unwrap();

    let r = Reporter::silent();
    let rep = s.mask_faces_with(std::slice::from_ref(&a_id), &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    assert_eq!(rep.data["noFaces"], 1, "{}", rep.text());
    let a_mask = s.project().tracks[0].clips[0]
        .face_mask
        .clone()
        .expect("原范围无脸也必须保留自动打码语义与已扫描区间");
    assert!(a_mask.faces, "必须标记为自动人脸打码");
    assert!(!a_mask.frames.is_empty(), "必须保留已扫描帧范围，避免与丢计划混淆");
    assert!(s.project().tracks[0].clips[1].face_mask.is_none());
    assert!(s.project().tracks[0].clips[2].face_mask.is_none());

    let pre_full = dir.join("加转场前整片.mp4");
    s.export_with(
        &yunxin_engine::ExportSpec { out: Some(pre_full.clone()), fps: Some(20), loudness: None, ..Default::default() },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("原范围已扫描干净且未扩大可见范围时，整片导出应通过且不误查无关未打码片段");
    assert!(pre_full.exists());

    let u_clip = s.project().tracks[0].clips[2].clone();
    assert_eq!(u_clip.id, u_id);
    let pre_u = dir.join("仅导无关未打码片段.mp4");
    s.export_with(
        &yunxin_engine::ExportSpec {
            out: Some(pre_u.clone()),
            fps: Some(20),
            loudness: None,
            range: Some((u_clip.start, u_clip.end())),
            ..Default::default()
        },
        None,
        &r,
    )
    .expect("仅导无关未打码片段不应被误算进人脸打码复查");
    assert!(pre_u.exists());

    s.apply(
        &[Op::AddTransition { clip: b_id.clone(), kind: "dissolve".into(), duration: 800_000 }],
        "后加转场露出原范围外的脸",
    )
    .unwrap();

    let blocked_full = dir.join("后加转场未重扫整片.mp4");
    let err_full = s
        .export_with(
            &yunxin_engine::ExportSpec { out: Some(blocked_full.clone()), fps: Some(20), loudness: None, ..Default::default() },
            Some(&mut CheckerFaceDetector),
            &r,
        )
        .expect_err("先打码（原范围无脸）后加转场露出新范围时必须阻止出片");
    assert!(
        err_full.message.contains("重新扫描"),
        "应明确提示需重新扫描：{}",
        err_full.message
    );
    assert!(!blocked_full.exists(), "被拦截后不得留下成片");

    let blocked_overlap = dir.join("后加转场仅导交叠区.mp4");
    let err_overlap = s
        .export_with(
            &yunxin_engine::ExportSpec {
                out: Some(blocked_overlap.clone()),
                fps: Some(20),
                loudness: None,
                range: Some((1_000_000, 1_400_000)),
                ..Default::default()
            },
            Some(&mut CheckerFaceDetector),
            &r,
        )
        .expect_err("仅导转场交叠区 [1.0s, 1.4s) 时也必须拦截未扫描风险");
    assert!(
        err_overlap.message.contains("重新扫描"),
        "仅导转场交叠区应明确提示需重新扫描：{}",
        err_overlap.message
    );
    assert!(!blocked_overlap.exists());

    let after_u = dir.join("加转场后仅导无关片段.mp4");
    s.export_with(
        &yunxin_engine::ExportSpec {
            out: Some(after_u.clone()),
            fps: Some(20),
            loudness: None,
            range: Some((u_clip.start, u_clip.end())),
            ..Default::default()
        },
        None,
        &r,
    )
    .expect("加转场后仅导无关未打码片段仍应放行");
    assert!(after_u.exists());

    let rep2 = s.mask_faces_with(std::slice::from_ref(&a_id), &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep2.data["ok"], true, "{}", rep2.text());
    let layers = yunxin_core::layers_at(s.project(), 1_150_000);
    let a_layer = layers.iter().find(|l| l.clip == a_id).unwrap();
    assert!(!a_layer.mosaic.is_empty(), "重新扫描后转场余量必须有真实马赛克遮罩");

    let ok_overlap = dir.join("重扫后仅导交叠区.mp4");
    s.export_with(
        &yunxin_engine::ExportSpec {
            out: Some(ok_overlap.clone()),
            fps: Some(20),
            loudness: None,
            range: Some((1_000_000, 1_400_000)),
            ..Default::default()
        },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("重新扫描后仅导转场交叠区应通过真实像素复查");
    assert!(ok_overlap.exists());

    let dir_first = dir.join("tr_first");
    let mut s_tr = Session::create(&dir_first, "先转场后打码", cfg.clone()).unwrap();
    std::fs::copy(dir.join("assets/face_late.mp4"), dir_first.join("assets/face_late.mp4")).unwrap();
    std::fs::copy(dir.join("assets/plain_b.mp4"), dir_first.join("assets/plain_b.mp4")).unwrap();
    s_tr.place_videos(&["assets/face_late.mp4".into(), "assets/plain_b.mp4".into()]).unwrap();
    let ta_id = s_tr.project().tracks[0].clips[0].id.clone();
    let tb_id = s_tr.project().tracks[0].clips[1].id.clone();
    s_tr.apply(
        &[
            Op::Trim { clip: ta_id.clone(), edge: yunxin_core::Edge::End, to: 1_000_000, ripple: true },
            Op::AddTransition { clip: tb_id.clone(), kind: "dissolve".into(), duration: 800_000 },
        ],
        "先裁再加转场",
    )
    .unwrap();
    let rep_tr = s_tr.mask_faces_with(std::slice::from_ref(&ta_id), &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep_tr.data["ok"], true, "{}", rep_tr.text());
    let tl = yunxin_core::layers_at(s_tr.project(), 1_150_000);
    assert!(
        !tl.iter().find(|l| l.clip == ta_id).unwrap().mosaic.is_empty(),
        "先加转场后打码必须扫到并遮挡转场余量区的脸"
    );
    let tr_first_overlap = dir_first.join("先转场后打码交叠区.mp4");
    s_tr.export_with(
        &yunxin_engine::ExportSpec {
            out: Some(tr_first_overlap.clone()),
            fps: Some(20),
            loudness: None,
            range: Some((1_000_000, 1_400_000)),
            ..Default::default()
        },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("先加转场后打码仅导交叠区应通过复查");
    assert!(tr_first_overlap.exists());

    let mut inner_a = s.project().tracks[0].clips[0].clone();
    inner_a.id = yunxin_core::Id::from("inner_a");
    inner_a.start = 0;
    inner_a.src_in = 0;
    inner_a.src_out = 1_000_000;
    inner_a.face_mask = Some(a_mask.clone());
    let mut inner_b = s.project().tracks[0].clips[1].clone();
    inner_b.id = yunxin_core::Id::from("inner_b");
    inner_b.start = 1_000_000;
    inner_b.transition = Some(yunxin_core::Transition { kind: "dissolve".into(), duration: 800_000 });
    let inner_track = yunxin_core::Track {
        clips: vec![inner_a.clone(), inner_b],
        ..yunxin_core::Track::new(yunxin_core::Id::from("in_v"), yunxin_core::TrackKind::Video)
    };
    let mut comp_proj = s.project().clone();
    let comp_clip = yunxin_core::Clip::new(
        yunxin_core::Id::from("comp1"),
        yunxin_core::Source::Compound { tracks: vec![inner_track] },
        0,
        0,
        3_000_000,
    );
    let mut outer_u = u_clip.clone();
    outer_u.start = 3_000_000;
    comp_proj.tracks[0].clips = vec![comp_clip, outer_u.clone()];

    let comp_overlap_out = dir.join("复合内转场交叠区.mp4");
    let mut comp_opts = yunxin_export::ExportOptions::new(&comp_overlap_out);
    comp_opts.fps = Some(yunxin_core::Fps::new(20, 1));
    comp_opts.audio = None;
    comp_opts.range = Some((1_000_000, 1_400_000));
    let comp_err = yunxin_engine::out::export_project_checked(
        &comp_proj,
        &dir,
        &comp_opts,
        yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut CheckerFaceDetector)),
        &r,
    )
    .err()
    .expect("复合片段内部转场露出未扫描人脸时，仅导交叠区必须被拦截");
    assert!(comp_err.message.contains("重新扫描"), "{}", comp_err.message);
    assert!(!comp_overlap_out.exists());

    let comp_u_out = dir.join("复合外无关片段.mp4");
    let mut comp_u_opts = yunxin_export::ExportOptions::new(&comp_u_out);
    comp_u_opts.fps = Some(yunxin_core::Fps::new(20, 1));
    comp_u_opts.audio = None;
    comp_u_opts.range = Some((outer_u.start, outer_u.end()));
    yunxin_engine::out::export_project_checked(
        &comp_proj,
        &dir,
        &comp_u_opts,
        yunxin_engine::out::FaceCheck::With(&cfg, None),
        &r,
    )
    .expect("复合片段外无关未打码片段不应被误算");
    assert!(comp_u_out.exists());

    let mut inner_full_a = inner_a;
    inner_full_a.src_out = 2_000_000;
    let inner_track2 = yunxin_core::Track {
        clips: vec![inner_full_a],
        ..yunxin_core::Track::new(yunxin_core::Id::from("in_v2"), yunxin_core::TrackKind::Video)
    };
    let comp_trimmed = yunxin_core::Clip::new(
        yunxin_core::Id::from("comp2"),
        yunxin_core::Source::Compound { tracks: vec![inner_track2] },
        0,
        0,
        1_000_000,
    );
    let mut outer_b = s.project().tracks[0].clips[1].clone();
    outer_b.id = yunxin_core::Id::from("outer_b");
    outer_b.start = 1_000_000;
    outer_b.transition = Some(yunxin_core::Transition { kind: "dissolve".into(), duration: 800_000 });
    let mut comp_proj2 = s.project().clone();
    comp_proj2.tracks[0].clips = vec![comp_trimmed, outer_b];

    let comp2_out = dir.join("外层复合转场交叠区.mp4");
    let mut comp2_opts = yunxin_export::ExportOptions::new(&comp2_out);
    comp2_opts.fps = Some(yunxin_core::Fps::new(20, 1));
    comp2_opts.audio = None;
    comp2_opts.range = Some((1_000_000, 1_400_000));
    let comp2_err = yunxin_engine::out::export_project_checked(
        &comp_proj2,
        &dir,
        &comp2_opts,
        yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut CheckerFaceDetector)),
        &r,
    )
    .err()
    .expect("外层复合片段加转场把内部未扫描区间画出来时，仅导交叠区必须拦截");
    assert!(comp2_err.message.contains("重新扫描"), "{}", comp2_err.message);
    assert!(!comp2_out.exists());

    let mut inner_a_lost = s.project().tracks[0].clips[0].clone();
    inner_a_lost.id = yunxin_core::Id::from("inner_a_lost");
    inner_a_lost.start = 0;
    inner_a_lost.src_in = 0;
    inner_a_lost.src_out = 1_000_000;
    let rescan_mask = inner_a_lost.face_mask.clone().unwrap();
    inner_a_lost.face_mask = Some(serde_json::from_str(r#"{"from":0,"fps":20.0,"cell":0.05,"frames":[],"ok":true}"#).unwrap());
    let mut inner_b_lost = s.project().tracks[0].clips[1].clone();
    inner_b_lost.id = yunxin_core::Id::from("inner_b_lost");
    inner_b_lost.start = 1_000_000;
    inner_b_lost.transition = Some(yunxin_core::Transition { kind: "dissolve".into(), duration: 800_000 });
    let mut comp_proj3 = s.project().clone();
    comp_proj3.tracks[0].clips = vec![yunxin_core::Clip::new(
        yunxin_core::Id::from("comp3"),
        yunxin_core::Source::Compound {
            tracks: vec![yunxin_core::Track {
                clips: vec![inner_a_lost.clone(), inner_b_lost.clone()],
                ..yunxin_core::Track::new(yunxin_core::Id::from("in_v3"), yunxin_core::TrackKind::Video)
            }],
        },
        0,
        0,
        3_000_000,
    )];
    let comp3_leak_out = dir.join("复合旧草稿空计划交叠区.mp4");
    let mut comp3_opts = yunxin_export::ExportOptions::new(&comp3_leak_out);
    comp3_opts.fps = Some(yunxin_core::Fps::new(20, 1));
    comp3_opts.audio = None;
    comp3_opts.range = Some((1_000_000, 1_400_000));
    let comp3_err = yunxin_engine::out::export_project_checked(
        &comp_proj3,
        &dir,
        &comp3_opts,
        yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut CheckerFaceDetector)),
        &r,
    )
    .err()
    .expect("复合片段内转场叠化露出空计划片段时必须拦下");
    assert!(comp3_err.message.contains("未覆盖") && comp3_err.message.contains("inner_a_lost") && comp3_err.message.contains("重新扫描"), "{}", comp3_err.message);
    assert!(!comp3_leak_out.exists());

    let mut inner_a_ok = inner_a_lost;
    inner_a_ok.face_mask = Some(rescan_mask);
    comp_proj3.tracks[0].clips = vec![yunxin_core::Clip::new(
        yunxin_core::Id::from("comp3"),
        yunxin_core::Source::Compound {
            tracks: vec![yunxin_core::Track {
                clips: vec![inner_a_ok, inner_b_lost],
                ..yunxin_core::Track::new(yunxin_core::Id::from("in_v3"), yunxin_core::TrackKind::Video)
            }],
        },
        0,
        0,
        3_000_000,
    )];
    let comp3_ok_out = dir.join("复合重扫交叠区通过.mp4");
    let mut comp3_ok_opts = yunxin_export::ExportOptions::new(&comp3_ok_out);
    comp3_ok_opts.fps = Some(yunxin_core::Fps::new(20, 1));
    comp3_ok_opts.audio = None;
    comp3_ok_opts.range = Some((1_000_000, 1_400_000));
    yunxin_engine::out::export_project_checked(
        &comp_proj3,
        &dir,
        &comp3_ok_opts,
        yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut CheckerFaceDetector)),
        &r,
    )
    .expect("复合片段内转场重扫后仅导交叠区应通过复查");
    assert!(comp3_ok_out.exists());

    let mut stale_box_mask = a_mask;
    stale_box_mask.frames = vec![vec![yunxin_core::MaskRegion { x: 0.0, y: 0.0, w: 0.15, h: 0.15, oval: true }]; 20];
    s.apply(
        &[Op::Set { clip: a_id.clone(), path: "/face_mask".into(), value: serde_json::to_value(&stale_box_mask).unwrap() }],
        "设左上角边界框模拟转场新位置露脸",
    )
    .unwrap();
    let stale_out = dir.join("旧边界框未挡住转场新脸.mp4");
    let stale_err = s
        .export_with(
            &yunxin_engine::ExportSpec {
                out: Some(stale_out.clone()),
                fps: Some(20),
                loudness: None,
                range: Some((1_000_000, 1_400_000)),
                ..Default::default()
            },
            Some(&mut CheckerFaceDetector),
            &r,
        )
        .expect_err("边界框未盖住转场区新脸时，导出像素复查必须拦截");
    assert!(stale_err.message.contains("还能认出脸") && stale_err.message.contains("重新扫描"), "{}", stale_err.message);
    assert!(!stale_out.exists());

    let dir_box = dir.join("manual_box");
    let mut s_box = Session::create(&dir_box, "手动画框", cfg).unwrap();
    std::fs::copy(dir.join("assets/face_late.mp4"), dir_box.join("assets/face_late.mp4")).unwrap();
    std::fs::copy(dir.join("assets/plain_b.mp4"), dir_box.join("assets/plain_b.mp4")).unwrap();
    s_box.place_videos(&["assets/face_late.mp4".into(), "assets/plain_b.mp4".into()]).unwrap();
    let ba_id = s_box.project().tracks[0].clips[0].id.clone();
    let bb_id = s_box.project().tracks[0].clips[1].id.clone();
    s_box
        .apply(
            &[Op::Trim { clip: ba_id.clone(), edge: yunxin_core::Edge::End, to: 1_000_000, ripple: true }],
            "裁到 1 秒",
        )
        .unwrap();
    let got_box = s_box
        .mask_box(
            &ba_id,
            yunxin_vision::face::Pick { at: 200_000, x: 0.2, y: 0.2, w: 0.2, h: 0.2 },
            &r,
        )
        .unwrap();
    assert_eq!(got_box.data["checked"], false, "{}", got_box.text());
    assert!(!s_box.project().tracks[0].clips[0].face_mask.as_ref().unwrap().faces);
    s_box
        .apply(
            &[Op::AddTransition { clip: bb_id, kind: "dissolve".into(), duration: 800_000 }],
            "手动画框后加转场",
        )
        .unwrap();
    let box_out = dir_box.join("手动画框加转场.mp4");
    s_box
        .export_with(
            &yunxin_engine::ExportSpec { out: Some(box_out.clone()), fps: Some(20), loudness: None, ..Default::default() },
            None,
            &r,
        )
        .expect("仅手动画框片段后加转场仍保持原行为，无需人脸模型也不误拦截");
    assert!(box_out.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reversed_full_clip_first_frame_masks_last_source_frame_and_passes_recheck() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-rev-full-30fps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = Config { speech_dir: None, face_model: None, ..Config::from_env() };
    let r = Reporter::silent();

    let src_dir = dir.join("src_media");
    std::fs::create_dir_all(&src_dir).unwrap();
    let full_1s = src_dir.join("full_1s_30fps.mp4");
    make_stripe_video(&full_1s, 30, "1", "eq(N,29)");

    let dir_a = dir.join("rev_then_mask");
    let mut sa = Session::create(&dir_a, "先倒放再打码", cfg.clone()).unwrap();
    std::fs::copy(&full_1s, dir_a.join("assets/full_1s_30fps.mp4")).unwrap();
    sa.place_videos(&["assets/full_1s_30fps.mp4".into()]).unwrap();
    let ca_id = sa.project().tracks[0].clips[0].id.clone();
    assert_eq!(sa.project().tracks[0].clips[0].src_in, 0);
    assert_eq!(sa.project().tracks[0].clips[0].src_out, 1_000_000);
    assert_eq!(sa.project().tracks[0].clips[0].source.duration(), Some(1_000_000));

    sa.apply(&[Op::Reverse { clip: ca_id.clone() }], "先倒放").unwrap();
    let rep_a = sa.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep_a.data["ok"], true, "{}", rep_a.text());
    let mask_a = sa.project().tracks[0].clips[0].face_mask.clone().unwrap();
    assert_eq!(mask_a.frames.len(), 30, "1 秒 30 帧素材共 30 帧");
    assert!(!mask_a.frames[29].is_empty(), "第 29 帧（最后一帧）必须有遮罩");

    let layer_a0 = &yunxin_core::layers_at(sa.project(), 0)[0];
    assert_eq!(layer_a0.source_time, 1_000_000);
    assert_eq!(
        layer_a0.mosaic, mask_a.frames[29],
        "先倒放再打码：完整 1s 30fps 素材倒放首帧 m==src_out 必须命中最后一帧遮罩"
    );
    let out_a = dir_a.join("先倒放再打码.mp4");
    sa.export_with(
        &yunxin_engine::ExportSpec { out: Some(out_a.clone()), fps: Some(30), loudness: None, ..Default::default() },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("先倒放再打码导出 30fps 成片后首帧及全片像素复查必须通过");
    assert!(out_a.exists());

    let dir_b = dir.join("mask_then_rev");
    let mut sb = Session::create(&dir_b, "先打码再倒放", cfg.clone()).unwrap();
    std::fs::copy(&full_1s, dir_b.join("assets/full_1s_30fps.mp4")).unwrap();
    sb.place_videos(&["assets/full_1s_30fps.mp4".into()]).unwrap();
    let cb_id = sb.project().tracks[0].clips[0].id.clone();

    let rep_b = sb.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep_b.data["ok"], true, "{}", rep_b.text());
    sb.apply(&[Op::Reverse { clip: cb_id.clone() }], "再倒放").unwrap();
    let mask_b = sb.project().tracks[0].clips[0].face_mask.clone().unwrap();
    assert_eq!(mask_b.frames.len(), 30);
    assert!(!mask_b.frames[29].is_empty());

    let layer_b0 = &yunxin_core::layers_at(sb.project(), 0)[0];
    assert_eq!(
        layer_b0.mosaic, mask_b.frames[29],
        "先打码再倒放：完整 1s 30fps 素材倒放首帧 m==src_out 必须命中最后一帧遮罩"
    );
    let out_b30 = dir_b.join("先打码再倒放30.mp4");
    sb.export_with(
        &yunxin_engine::ExportSpec { out: Some(out_b30.clone()), fps: Some(30), loudness: None, ..Default::default() },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("先打码再倒放导出 30fps 成片后首帧及全片像素复查必须通过");
    assert!(out_b30.exists());

    let out_b60 = dir_b.join("先打码再倒放60.mp4");
    sb.export_with(
        &yunxin_engine::ExportSpec { out: Some(out_b60.clone()), fps: Some(60), loudness: None, ..Default::default() },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("先打码再倒放导出 60fps 成片后首帧及全片像素复查必须通过");
    assert!(out_b60.exists());

    let trim_2s = src_dir.join("trim_2s_30fps.mp4");
    make_stripe_video(&trim_2s, 30, "2", "eq(N,30)");

    let dir_c = dir.join("trimmed_rev");
    let mut sc = Session::create(&dir_c, "裁尾倒放", cfg).unwrap();
    std::fs::copy(&trim_2s, dir_c.join("assets/trim_2s_30fps.mp4")).unwrap();
    sc.place_videos(&["assets/trim_2s_30fps.mp4".into()]).unwrap();
    let cc_id = sc.project().tracks[0].clips[0].id.clone();
    sc.apply(
        &[Op::Trim { clip: cc_id.clone(), edge: yunxin_core::Edge::End, to: 1_000_000, ripple: true }],
        "裁到 1 秒",
    )
    .unwrap();
    sc.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    sc.apply(&[Op::Reverse { clip: cc_id.clone() }], "再倒放").unwrap();
    assert!(yunxin_core::layers_at(sc.project(), 0)[0].mosaic.is_empty());
    let trim_blocked = dir_c.join("裁尾先码后倒未重扫.mp4");
    let trim_err = sc
        .export_with(
            &yunxin_engine::ExportSpec { out: Some(trim_blocked.clone()), fps: Some(30), loudness: None, ..Default::default() },
            Some(&mut CheckerFaceDetector),
            &r,
        )
        .expect_err("裁尾素材先打码再倒放，首帧取到未扫描的 m==src_out（第 30 帧）必须拦截");
    assert!(trim_err.message.contains("重新扫描"), "{}", trim_err.message);
    assert!(!trim_blocked.exists());

    let rep_c = sc.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep_c.data["ok"], true, "{}", rep_c.text());
    let layer_c0 = &yunxin_core::layers_at(sc.project(), 0)[0];
    assert!(!layer_c0.mosaic.is_empty(), "裁尾先倒放再打码：首帧 m==src_out 必须有真实遮罩");
    let trim_ok = dir_c.join("裁尾先倒后码.mp4");
    sc.export_with(
        &yunxin_engine::ExportSpec { out: Some(trim_ok.clone()), fps: Some(30), loudness: None, ..Default::default() },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("裁尾先倒放再打码后首帧与全片复查必须通过");
    assert!(trim_ok.exists());

    let partial_box = yunxin_core::MaskRegion { x: 0.2, y: 0.2, w: 0.3, h: 0.3, oval: true };
    let partial_mask = yunxin_core::FaceMask {
        from: 0,
        fps: 30.0,
        cell: 0.05,
        frames: vec![vec![partial_box]; 15],
        ok: true,
        leaks: vec![],
        faces: true,
        picks: vec![],
    };
    let mut p_check = sb.project().clone();
    p_check.tracks[0].clips[0].reverse = false;
    p_check.tracks[0].clips[0].face_mask = Some(partial_mask.clone());
    assert!(
        yunxin_core::layers_at(&p_check, 600_000)[0].mosaic.is_empty(),
        "非转场正放超出计划区间（0.6s）不得误打码"
    );
    assert!(
        yunxin_core::layers_at(&p_check, 966_667)[0].mosaic.is_empty(),
        "非转场正放末尾（第 29 帧）超出前 15 帧计划不得误打码"
    );
    p_check.tracks[0].clips[0].reverse = true;
    assert!(
        yunxin_core::layers_at(&p_check, 0)[0].mosaic.is_empty(),
        "倒放首帧实际取第 29 帧，仅扫了前 15 帧时绝不能误沿用第 14 帧"
    );
    assert_eq!(
        yunxin_core::layers_at(&p_check, 533_334)[0].mosaic,
        vec![partial_box],
        "倒放落回已扫描区间第 14 帧时正常打码"
    );
    assert!(partial_mask.at(1_000_000).is_empty(), "无总长上下文直接查超范围仍返回空");
    assert!(partial_mask.at(-1).is_empty(), "早于 from 的时刻仍返回空");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn head_trimmed_non_frame_aligned_reversed_clip_masks_real_tail_frame() {
    let tail_box = yunxin_core::MaskRegion { x: 0.25, y: 0.25, w: 0.5, h: 0.5, oval: true };
    let mut frames_29 = vec![vec![]; 29];
    frames_29[28] = vec![tail_box];
    let fm = yunxin_core::FaceMask {
        from: 40_000,
        fps: 30.0,
        cell: 0.05,
        frames: frames_29,
        ok: true,
        leaks: vec![],
        faces: true,
        picks: vec![],
    };
    assert_eq!(
        fm.at_for(1_000_000, Some(1_000_000)),
        &[tail_box],
        "非整帧入点 from=40ms 且保留文件尾时，倒放首帧 m=1s 必须命中已扫描尾帧 frames[28]"
    );
    assert!(fm.covers_for(1_000_000, Some(1_000_000)));
    assert!(fm.at_for(1_500_000, Some(1_000_000)).is_empty());
    assert!(!fm.covers_for(1_500_000, Some(1_000_000)));
    let partial_28 = yunxin_core::FaceMask { frames: vec![vec![tail_box]; 28], ..fm.clone() };
    assert!(partial_28.at_for(1_000_000, Some(1_000_000)).is_empty());
    assert!(!partial_28.covers_for(1_000_000, Some(1_000_000)));
    assert!(partial_28.at_for(1_000_000, Some(2_000_000)).is_empty());

    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-rev-head40-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = Config { speech_dir: None, face_model: None, ..Config::from_env() };
    let mut s = Session::create(&dir, "非整帧裁头倒放", cfg).unwrap();
    make_stripe_video(&dir.join("assets/full_1s_30fps.mp4"), 30, "1", "eq(N,29)");
    s.place_videos(&["assets/full_1s_30fps.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    s.apply(
        &[
            Op::Trim { clip: id.clone(), edge: yunxin_core::Edge::Start, to: 40_000, ripple: true },
            Op::Reverse { clip: id },
        ],
        "裁头 40ms 并倒放",
    )
    .unwrap();
    let r = Reporter::silent();
    let rep = s.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    let clip = &s.project().tracks[0].clips[0];
    assert!(clip.reverse);
    assert_eq!((clip.src_in, clip.src_out, clip.len()), (40_000, 1_000_000, 960_000));
    let m = clip.face_mask.as_ref().unwrap();
    let first = clip.src_in * 30 / 1_000_000;
    assert_eq!(m.fps, 30.0);
    assert_eq!(m.from, (first * 1_000_000 + 15) / 30);
    assert_eq!(m.frames.len(), 29);
    assert!(!m.frames[28].is_empty());
    let head = &yunxin_core::layers_at(s.project(), 0)[0];
    assert_eq!(head.source_time, 1_000_000);
    assert!(head.mask_scanned);
    assert_eq!(head.mosaic, m.frames[28]);
    let last_output = &yunxin_core::layers_at(s.project(), (28 * 1_000_000 + 29) / 30)[0];
    assert_eq!(last_output.source_time, 66_666);
    assert!(last_output.mask_scanned);
    assert_eq!(last_output.mosaic, m.frames[1]);
    let tail = &yunxin_core::layers_at(s.project(), clip.end() - 1)[0];
    assert_eq!(tail.source_time, 40_001);
    assert!(tail.mask_scanned);
    assert!(m.frames[0].is_empty());
    assert_eq!(tail.mosaic, m.frames[0]);
    let mut marked = s.project().clone();
    let frames = &mut marked.tracks[0].clips[0].face_mask.as_mut().unwrap().frames;
    let source_1 = yunxin_core::MaskRegion { x: 0.1, ..tail_box };
    let source_2 = yunxin_core::MaskRegion { x: 0.4, ..tail_box };
    frames[0] = vec![source_1];
    frames[1] = vec![source_2];
    for (at, moment, expected, marker) in [(933_334, 66_666, 2.0, source_2), (959_999, 40_001, 1.0, source_1)] {
        let layer = &yunxin_core::layers_at(&marked, at)[0];
        assert_eq!(layer.source_time, moment);
        assert_eq!(yunxin_core::video_frame(moment, 30.0, Some(1_000_000)), expected);
        assert_eq!(layer.mosaic, vec![marker]);
    }
    let out = dir.join("裁头40ms倒放.mp4");
    s.export_with(
        &yunxin_engine::ExportSpec { out: Some(out.clone()), fps: Some(30), loudness: None, ..Default::default() },
        Some(&mut CheckerFaceDetector),
        &r,
    )
    .expect("裁头 40ms 倒放实导复查必须通过");
    assert!(out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reversed_compound_cutpoint_single_frame_export_enforces_face_check() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-rev-comp-cut-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = Config { speech_dir: None, face_model: None, ..Config::from_env() };
    let r = Reporter::silent();

    let mut inner = yunxin_core::Clip::new(
        yunxin_core::Id::from("inner_m"),
        yunxin_core::Source::Solid { color: yunxin_core::Color([40, 120, 200, 255]) },
        1_000_000,
        0,
        1_000_000,
    );
    let box_r = yunxin_core::MaskRegion { x: 0.2, y: 0.2, w: 0.4, h: 0.4, oval: true };
    inner.face_mask = Some(yunxin_core::FaceMask {
        from: 0,
        fps: 20.0,
        cell: 0.05,
        frames: vec![vec![box_r]; 20],
        ok: true,
        leaks: vec![],
        faces: true,
        picks: vec![],
    });
    let inner_track = yunxin_core::Track {
        clips: vec![inner],
        ..yunxin_core::Track::new(yunxin_core::Id::from("in_v"), yunxin_core::TrackKind::Video)
    };
    let mut outer = yunxin_core::Clip::new(
        yunxin_core::Id::from("comp_rev"),
        yunxin_core::Source::Compound { tracks: vec![inner_track] },
        0,
        0,
        2_000_000,
    );
    outer.reverse = true;
    let mut p = yunxin_core::Project::new(160, 120, yunxin_core::Fps::new(20, 1));
    p.tracks[0].clips = vec![outer];

    let visible_masks = |t| {
        yunxin_core::layers_at(&p, t)
            .iter()
            .flat_map(|l| &l.children)
            .filter(|c| !c.mosaic.is_empty())
            .count()
    };
    assert_eq!(visible_masks(950_000), 1);
    assert_eq!(visible_masks(1_000_000), 1);
    assert_eq!(visible_masks(1_050_000), 0);

    let export_one = |name: &str, t0: i64| {
        let out = dir.join(name);
        let mut opts = yunxin_export::ExportOptions::new(&out);
        opts.fps = Some(yunxin_core::Fps::new(20, 1));
        opts.audio = None;
        opts.range = Some((t0, t0 + 50_000));
        let res = yunxin_engine::out::export_project_checked(
            &p,
            &dir,
            &opts,
            yunxin_engine::out::FaceCheck::With(&cfg, None),
            &r,
        );
        (out, res)
    };

    let (out950, res950) = export_one("f950.mp4", 950_000);
    assert!(res950.is_err(), "950000us 存在可见打码必须拒绝");
    assert!(!out950.exists());

    let (out1000, res1000) = export_one("f1000.mp4", 1_000_000);
    assert!(res1000.is_err(), "切点 1000000us 存在可见打码必须拒绝，不能因左开右闭过滤漏掉");
    assert!(!out1000.exists());

    let (out1050, res1050) = export_one("f1050.mp4", 1_050_000);
    let ok1050 = res1050.expect("1050000us 无可见打码不应误拦");
    assert_eq!(ok1050.masked_count, 0);
    assert!(out1050.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

struct RedFaceDetector;

impl FaceDetector for RedFaceDetector {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        let mut red = 0usize;
        let mut total = 0usize;
        for y in (h / 4..h * 3 / 4).step_by(4) {
            for x in (w / 4..w * 3 / 4).step_by(4) {
                let p = (y * w + x) * 3;
                let (b, g, r) = (bgr[p], bgr[p + 1], bgr[p + 2]);
                if r > 180 && g < 80 && b < 80 {
                    red += 1;
                }
                total += 1;
            }
        }
        if total > 0 && red * 2 >= total {
            Ok(vec![FaceBox { x: 0.25, y: 0.25, w: 0.5, h: 0.5, conf: 0.95 }])
        } else {
            Ok(vec![])
        }
    }
}

#[test]
fn adjacent_unmasked_red_clip_never_false_triggers_and_last_masked_frame_catches_leak() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-adj-red-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = Config { speech_dir: None, face_model: None, ..Config::from_env() };
    let r = Reporter::silent();
    let gray = yunxin_core::Color([128, 128, 128, 255]);
    let red = yunxin_core::Color([255, 0, 0, 255]);

    let make_mask = |fps: f64, frames: usize| yunxin_core::FaceMask {
        from: 0,
        fps,
        cell: 0.05,
        frames: vec![vec![]; frames],
        ok: true,
        leaks: vec![],
        faces: true,
        picks: vec![],
    };

    for split in [1_100_000i64, 1_120_000, 1_130_000, 1_140_000] {
        let mut p = yunxin_core::Project::new(320, 240, yunxin_core::Fps::new(30, 1));
        let mut c1 = yunxin_core::Clip::new(yunxin_core::Id::from("gray"), yunxin_core::Source::Solid { color: gray }, 0, 0, split);
        c1.face_mask = Some(make_mask(30.0, 60));
        let c2 = yunxin_core::Clip::new(yunxin_core::Id::from("red"), yunxin_core::Source::Solid { color: red }, split, 0, 2_000_000 - split);
        p.tracks[0].clips = vec![c1, c2];

        let out = dir.join(format!("split_{split}.mp4"));
        let mut opts = yunxin_export::ExportOptions::new(&out);
        opts.fps = Some(yunxin_core::Fps::new(30, 1));
        opts.audio = None;
        let got = yunxin_engine::out::export_project_checked(
            &p,
            &dir,
            &opts,
            yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut RedFaceDetector)),
            &r,
        )
        .unwrap_or_else(|e| panic!("切点 {split}us 不应误读下一条红片段：{}", e.message));
        assert_eq!(got.masked_count, 1);
        assert!(out.exists());
    }

    let cases = [
        ("30", yunxin_core::Fps::new(30, 1)),
        ("ntsc", yunxin_core::Fps::new(30000, 1001)),
        ("120", yunxin_core::Fps::new(120, 1)),
    ];
    for (tag, fps) in cases {
        for (rtag, range) in [("full", None), ("range", Some((135_000i64, 1_500_000i64)))] {
            let mut p = yunxin_core::Project::new(320, 240, fps);
            let pre = yunxin_core::Clip::new(yunxin_core::Id::from("pre_red"), yunxin_core::Source::Solid { color: red }, 0, 0, 500_000);
            let mut mid = yunxin_core::Clip::new(yunxin_core::Id::from("mid_gray"), yunxin_core::Source::Solid { color: gray }, 500_000, 0, 620_000);
            mid.face_mask = Some(make_mask(fps.as_f64(), (fps.as_f64() * 2.0).ceil() as usize));
            let post = yunxin_core::Clip::new(yunxin_core::Id::from("post_red"), yunxin_core::Source::Solid { color: red }, 1_120_000, 0, 880_000);
            p.tracks[0].clips = vec![pre, mid, post];

            let out_ok = dir.join(format!("{tag}_{rtag}_ok.mp4"));
            let mut opts = yunxin_export::ExportOptions::new(&out_ok);
            opts.fps = Some(fps);
            opts.audio = None;
            opts.range = range;
            yunxin_engine::out::export_project_checked(
                &p,
                &dir,
                &opts,
                yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut RedFaceDetector)),
                &r,
            )
            .unwrap_or_else(|e| panic!("{tag}/{rtag} 前后相邻红段不应误报：{}", e.message));
            assert!(out_ok.exists());

            let start = range.map_or(0, |(a, _)| a);
            let mut last_t = None;
            for idx in 0..500i64 {
                let t = start + fps.time_of(idx);
                if t >= 1_120_000 {
                    break;
                }
                if t >= 500_000 {
                    last_t = Some(t);
                }
            }
            let last_t = last_t.expect("必有落入中段的导出帧");
            let mut p_leak = p.clone();
            let mut ov = yunxin_core::Track::new(yunxin_core::Id::from("ov"), yunxin_core::TrackKind::Video);
            let mut last_red = yunxin_core::Clip::new(yunxin_core::Id::from("last_red"), yunxin_core::Source::Solid { color: red }, last_t, 0, 500);
            last_red.face_mask = Some(make_mask(fps.as_f64(), 2));
            ov.clips.push(last_red);
            p_leak.tracks.push(ov);

            let out_bad = dir.join(format!("{tag}_{rtag}_leak.mp4"));
            let mut opts_bad = yunxin_export::ExportOptions::new(&out_bad);
            opts_bad.fps = Some(fps);
            opts_bad.audio = None;
            opts_bad.range = range;
            let err = yunxin_engine::out::export_project_checked(
                &p_leak,
                &dir,
                &opts_bad,
                yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut RedFaceDetector)),
                &r,
            )
            .err()
            .unwrap_or_else(|| panic!("{tag}/{rtag} 打码范围最后一帧 ({last_t}us) 变红必须拦截"));
            assert!(err.message.contains("还能认出脸"), "{tag}/{rtag}: {}", err.message);
            assert!(!out_bad.exists());

            if tag == "30" && rtag == "range" {
                let png_ok = dir.join("png_range_ok.zip");
                let mut po = yunxin_export::ExportOptions::new(&png_ok);
                po.fps = Some(fps);
                po.codec = yunxin_export::Codec::Png;
                po.container = yunxin_export::Container::Zip;
                po.audio = None;
                po.range = range;
                yunxin_engine::out::export_project_checked(
                    &p,
                    &dir,
                    &po,
                    yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut RedFaceDetector)),
                    &r,
                )
                .expect("PNG 区间导出相邻红段不应误报");
                assert!(png_ok.exists());

                let png_bad = dir.join("png_range_leak.zip");
                let mut po_bad = po.clone();
                po_bad.out = png_bad.clone();
                let perr = yunxin_engine::out::export_project_checked(
                    &p_leak,
                    &dir,
                    &po_bad,
                    yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut RedFaceDetector)),
                    &r,
                )
                .err()
                .expect("PNG 区间导出打码范围最后一帧变红必须拦截");
                assert!(perr.message.contains("还能认出脸"), "{}", perr.message);
                assert!(!png_bad.exists());
            }
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multi_span_export_recheck_merges_overlaps_skips_gaps_and_maps_relative_frames() {
    struct CountingRedDetector {
        calls: usize,
        close_calls: Vec<bool>,
        turned_at: Vec<usize>,
        cancel_after: Option<(usize, Reporter)>,
    }
    impl CountingRedDetector {
        fn new() -> Self {
            Self { calls: 0, close_calls: vec![], turned_at: vec![], cancel_after: None }
        }
    }
    impl FaceDetector for CountingRedDetector {
        fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> yunxin_core::Result<Vec<FaceBox>> {
            self.calls += 1;
            self.close_calls.push(close);
            if let Some((limit, ref r)) = self.cancel_after {
                if self.calls >= limit {
                    r.cancel();
                }
            }
            RedFaceDetector.detect(bgr, w, h, close)
        }
        fn detect_turned(&mut self, _bgr: &[u8], _w: usize, _h: usize) -> yunxin_core::Result<Vec<FaceBox>> {
            self.turned_at.push(self.calls - 1);
            Ok(vec![])
        }
    }

    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-multi-span-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = Config { speech_dir: None, face_model: None, ..Config::from_env() };
    let r = Reporter::silent();
    let fps = yunxin_core::Fps::new(30, 1);
    let gray = yunxin_core::Color([128, 128, 128, 255]);
    let red = yunxin_core::Color([255, 0, 0, 255]);
    let f = |n: i64| fps.time_of(n);
    let mask_of = |n: usize| yunxin_core::FaceMask {
        from: 0,
        fps: 30.0,
        cell: 0.05,
        frames: vec![vec![]; n],
        ok: true,
        leaks: vec![],
        faces: true,
        picks: vec![],
    };

    let mut p = yunxin_core::Project::new(160, 120, fps);
    let mut seg1 = yunxin_core::Clip::new(yunxin_core::Id::from("seg1"), yunxin_core::Source::Solid { color: gray }, 0, 0, f(20));
    seg1.face_mask = Some(mask_of(20));
    let mid_plain = yunxin_core::Clip::new(yunxin_core::Id::from("plain"), yunxin_core::Source::Solid { color: gray }, f(20), 0, f(30) - f(20));
    let mut seg3 = yunxin_core::Clip::new(yunxin_core::Id::from("seg3"), yunxin_core::Source::Solid { color: gray }, f(30), 0, f(45) - f(30));
    seg3.face_mask = Some(mask_of(15));
    let gap_red = yunxin_core::Clip::new(yunxin_core::Id::from("gap_red"), yunxin_core::Source::Solid { color: red }, f(45), 0, f(70) - f(45));
    let mut seg4 = yunxin_core::Clip::new(yunxin_core::Id::from("seg4"), yunxin_core::Source::Solid { color: gray }, f(70), 0, f(90) - f(70));
    seg4.face_mask = Some(mask_of(20));
    p.tracks[0].clips = vec![seg1, mid_plain, seg3, gap_red, seg4];

    let mut t2 = yunxin_core::Track::new(yunxin_core::Id::from("v2"), yunxin_core::TrackKind::Video);
    let mut seg2 = yunxin_core::Clip::new(yunxin_core::Id::from("seg2"), yunxin_core::Source::Solid { color: gray }, f(10), 0, f(30) - f(10));
    seg2.face_mask = Some(mask_of(20));
    t2.clips.push(seg2);
    p.tracks.push(t2);

    let out_ok = dir.join("multi_ok.mp4");
    let mut opts = yunxin_export::ExportOptions::new(&out_ok);
    opts.fps = Some(fps);
    opts.audio = None;
    let mut det = CountingRedDetector::new();
    let got = yunxin_engine::out::export_project_checked(
        &p,
        &dir,
        &opts,
        yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut det)),
        &r,
    )
    .expect("纯红空档跳过且目标段全灰应通过");
    assert_eq!(got.masked_count, 4);
    assert!(out_ok.exists());
    assert_eq!(det.calls, 65, "交叠区 [10,20) 不得重复检测，空档 [45,70) 不得送检，应正好 65 帧");
    assert!(det.close_calls[45], "跨空档进入 seg4 首帧必须重置 Looker（close=true）");
    assert!(det.turned_at.contains(&45), "跨空档进入 seg4 首帧必须触发 detect_turned");

    let mut p_leak = p.clone();
    let mut ov = yunxin_core::Track::new(yunxin_core::Id::from("ov"), yunxin_core::TrackKind::Video);
    for (id, at) in [("r15", f(15)), ("r89", f(89))] {
        let mut c = yunxin_core::Clip::new(yunxin_core::Id::from(id), yunxin_core::Source::Solid { color: red }, at, 0, 500);
        c.face_mask = Some(mask_of(1));
        ov.clips.push(c);
    }
    p_leak.tracks.push(ov);
    let out_leak = dir.join("multi_leak.mp4");
    let mut opts_leak = yunxin_export::ExportOptions::new(&out_leak);
    opts_leak.fps = Some(fps);
    opts_leak.audio = None;
    let mut det_leak = CountingRedDetector::new();
    let err = yunxin_engine::out::export_project_checked(
        &p_leak,
        &dir,
        &opts_leak,
        yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut det_leak)),
        &r,
    )
    .err()
    .expect("交叠帧与后段末帧染红必须拦截");
    assert_eq!(det_leak.calls, 65);
    assert!(err.message.contains("seg1 第 15 帧"), "{}", err.message);
    assert!(err.message.contains("seg2 第 5 帧"), "{}", err.message);
    assert!(err.message.contains("seg4 第 19 帧"), "{}", err.message);
    assert!(!out_leak.exists());

    let out_cancel = dir.join("multi_cancel.mp4");
    let mut opts_cancel = yunxin_export::ExportOptions::new(&out_cancel);
    opts_cancel.fps = Some(fps);
    opts_cancel.audio = None;
    let r_cancel = Reporter::silent();
    let mut det_cancel = CountingRedDetector::new();
    det_cancel.cancel_after = Some((5, r_cancel.clone()));
    let cerr = yunxin_engine::out::export_project_checked(
        &p,
        &dir,
        &opts_cancel,
        yunxin_engine::out::FaceCheck::With(&cfg, Some(&mut det_cancel)),
        &r_cancel,
    )
    .err()
    .expect("运行中取消必须中断导出");
    assert_eq!(cerr.code, yunxin_core::ErrorCode::Cancelled, "{}", cerr.message);
    assert!(det_cancel.calls <= 6, "取消后应立即停止复查，实际检测了 {} 帧", det_cancel.calls);
    assert!(!out_cancel.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn freeze_and_replaced_clips_keep_faces_hidden() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-freeze-mask-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let r = Reporter::silent();
    let mut s = Session::create(&dir, "定格打码", Config { speech_dir: None, ..Config::from_env() }).unwrap();
    make_stripe_video(&dir.join("assets/face.mp4"), 20, "2", "1");
    make_stripe_video(&dir.join("assets/other.mp4"), 20, "2", "1");
    s.place_videos(&["assets/face.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    s.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    let plate = Pick { at: 1_000_000, x: 0.02, y: 0.05, w: 0.2, h: 0.1 };
    s.mask_with(std::slice::from_ref(&id), Some(plate), Some(&mut CheckerFaceDetector), &r).unwrap();
    let spec = |out: &PathBuf| yunxin_engine::ExportSpec { out: Some(out.clone()), fps: Some(20), loudness: None, ..Default::default() };
    let fz_mosaic = |s: &Session| yunxin_core::layers_at(s.project(), 1_500_000).into_iter().find(|l| l.clip.as_str() == "fz").unwrap().mosaic;
    let fz_mask = |s: &Session| yunxin_core::query::find_clip(s.project(), &"fz".into()).unwrap().1.face_mask.clone();
    let both = |s: &Session| {
        let m = fz_mosaic(s);
        m.iter().any(|g| g.oval) && m.iter().any(|g| !g.oval)
    };
    let rects = |s: &Session| fz_mosaic(s).into_iter().filter(|g| !g.oval).collect::<Vec<_>>();

    s.apply(&[Op::Freeze { clip: id.clone(), at: 1_000_000, duration: 1_000_000, id: Some("fz".into()) }], "定格").unwrap();
    assert!(both(&s), "定格画面没带上打码：{:?}", fz_mosaic(&s));
    assert!(fz_mask(&s).unwrap().picks.iter().map(|q| q.at).eq([1_000_000]), "车牌框要钉在定格那一帧");
    let plate_box = rects(&s);
    let out = dir.join("freeze.mp4");
    s.export_with(&spec(&out), Some(&mut CheckerFaceDetector), &r).expect("定格打着码，应该导得出");
    assert!(out.exists());

    s.apply(&[Op::Set { clip: "fz".into(), path: "/face_mask/frames".into(), value: serde_json::json!([]) }], "丢了定格的打码").unwrap();
    let leak = dir.join("freeze-leak.mp4");
    let e = s.export_with(&spec(&leak), Some(&mut CheckerFaceDetector), &r).unwrap_err();
    assert!(e.message.contains("未覆盖") && e.message.contains("fz"), "{}", e.message);
    assert!(!leak.exists());
    s.apply(&[Op::Set { clip: "fz".into(), path: "/face_mask/frames".into(), value: serde_json::json!([[]]) }], "定格的码没盖住").unwrap();
    let e = s.export_with(&spec(&leak), Some(&mut CheckerFaceDetector), &r).unwrap_err();
    assert!(e.message.contains("还能认出脸"), "{}", e.message);
    assert!(!leak.exists());
    s.undo().unwrap();

    s.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    assert!(both(&s), "重新打码丢了定格上的脸或车牌：{:?}", fz_mosaic(&s));
    assert_eq!(rects(&s), plate_box, "重扫不能放大已有的车牌框");
    let once = fz_mask(&s).unwrap();
    assert!(once.faces && once.frames.len() == 1 && once.picks.len() == 1);
    let again = dir.join("freeze-again.mp4");
    s.export_with(&spec(&again), Some(&mut CheckerFaceDetector), &r).expect("重新打码以后应该导得出");
    s.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(fz_mask(&s).unwrap(), once, "重扫不能累积");

    let rep = s.mask_with(&["fz".into()], Some(Pick { at: 60_000_000, ..plate }), Some(&mut CheckerFaceDetector), &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    assert_eq!((fz_mask(&s).unwrap().picks.len(), rects(&s).len()), (1, 1), "同一处重框要换掉旧的");
    let rep = s.mask_with(&["fz".into()], Some(Pick { at: 0, x: 0.75, y: 0.8, w: 0.2, h: 0.1 }), Some(&mut CheckerFaceDetector), &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    let two = fz_mask(&s).unwrap();
    assert!(two.picks.len() == 2 && two.picks.iter().all(|q| q.at == 1_000_000), "{:?}", two.picks);
    assert_eq!(rects(&s).len(), 2);
    s.mask_faces_with(&["fz".into()], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(fz_mask(&s).unwrap(), two, "重扫不能放大、不能重复");
    s.unmask(&["fz".into()]).unwrap();
    assert!(fz_mask(&s).is_none() && fz_mosaic(&s).is_empty());
    s.undo().unwrap();
    assert_eq!(fz_mask(&s), Some(two));

    let old_rect = yunxin_core::MaskRegion { x: 0.05, y: 0.85, w: 0.3, h: 0.1, oval: false };
    let old = yunxin_core::FaceMask { from: 1_000_000, fps: 20.0, cell: 0.05, frames: vec![vec![old_rect]], ok: true, leaks: vec![], faces: true, picks: vec![] };
    s.apply(&[Op::Set { clip: "fz".into(), path: "/face_mask".into(), value: serde_json::to_value(&old).unwrap() }], "早先的定格").unwrap();
    let rep = s.mask_faces_with(&["fz".into()], &mut CheckerFaceDetector, &r).unwrap();
    assert!(rep.data["ok"] == true && rep.data["checked"] == true, "{}", rep.text());
    assert!(both(&s) && rects(&s) == vec![old_rect], "{:?}", fz_mosaic(&s));
    assert_eq!(fz_mask(&s).unwrap().picks.len(), 1);
    s.mask_with(&["fz".into()], Some(Pick { at: 500_000, x: 0.75, y: 0.8, w: 0.2, h: 0.1 }), Some(&mut CheckerFaceDetector), &r).unwrap();
    let after = rects(&s);
    assert!(after.len() == 2 && after.contains(&old_rect), "{after:?}");

    s.apply(&[Op::ReplaceSource { clip: id.clone(), source: yunxin_core::Source::Video { path: "assets/other.mp4".into(), duration: Some(2_000_000) } }], "换素材").unwrap();
    let m = yunxin_core::query::find_clip(s.project(), &id).unwrap().1.face_mask.clone().expect("换素材以后“要挡脸”还在");
    assert!(m.faces && m.frames.is_empty() && !m.ok);
    let before = s.project().clone();
    let e = s.apply(&[Op::ReplaceSource { clip: id.clone(), source: yunxin_core::Source::Image { path: "assets/p.png".into() } }], "换照片").unwrap_err();
    assert!(e.message.contains("先去掉这段的打码"), "{}", e.message);
    assert_eq!(s.project(), &before);
    let rep = dir.join("replaced.mp4");
    let e = s.export_with(&spec(&rep), Some(&mut CheckerFaceDetector), &r).unwrap_err();
    assert!(e.message.contains("未覆盖") && e.message.contains("重新扫描"), "{}", e.message);
    assert!(!rep.exists());
    s.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    s.export_with(&spec(&rep), Some(&mut CheckerFaceDetector), &r).expect("换素材后重新打码，应该导得出");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn freeze_masks_the_frame_it_shows() {
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-freeze-near-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let r = Reporter::silent();
    let mut s = Session::create(&dir, "定格取帧", Config { speech_dir: None, ..Config::from_env() }).unwrap();
    make_stripe_video(&dir.join("assets/one.mp4"), 30, "1", "eq(N,4)");
    s.place_videos(&["assets/one.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    let spec = |out: &PathBuf| yunxin_engine::ExportSpec { out: Some(out.clone()), fps: Some(30), loudness: None, ..Default::default() };
    let fz_mosaic = |s: &Session| yunxin_core::layers_at(s.project(), 620_000).into_iter().find(|l| l.clip.as_str() == "fz").unwrap().mosaic;
    let rep = s.mask_faces_with(&[], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    s.apply(&[Op::Freeze { clip: id, at: 120_000, duration: 1_000_000, id: Some("fz".into()) }], "定格").unwrap();
    assert!(!fz_mosaic(&s).is_empty(), "定格画面是第 4 帧，打码却按别的帧挡");
    let out = dir.join("freeze.mp4");
    s.export_with(&spec(&out), Some(&mut CheckerFaceDetector), &r).expect("先打码后定格，应该导得出");

    s.apply(&[Op::Set { clip: "fz".into(), path: "/face_mask".into(), value: serde_json::Value::Null }], "去掉打码").unwrap();
    let rep = s.mask_faces_with(&["fz".into()], &mut CheckerFaceDetector, &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    let m = yunxin_core::query::find_clip(s.project(), &"fz".into()).unwrap().1.face_mask.clone().unwrap();
    assert!(m.from == 120_000 && m.frames.len() == 1 && !m.frames[0].is_empty(), "{m:?}");
    assert!(!fz_mosaic(&s).is_empty());
    let again = dir.join("freeze-scan.mp4");
    s.export_with(&spec(&again), Some(&mut CheckerFaceDetector), &r).expect("直接扫定格以后应该导得出");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn freeze_box_entry_takes_the_source_moment() {
    use serde_json::json;
    let dir: PathBuf = std::env::temp_dir().join(format!("yx-engine-freeze-box-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let r = Reporter::silent();
    let mut s = Session::create(&dir, "定格框", Config { speech_dir: None, ..Config::from_env() }).unwrap();
    make_plain_video(&dir.join("assets/long.mp4"), 30, "4");
    s.place_videos(&["assets/long.mp4".into()]).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    s.apply(&[Op::Freeze { clip: id.clone(), at: 3_000_000, duration: 500_000, id: Some("fz".into()) }], "定格").unwrap();
    let bx = |x: f64| json!({ "x": x, "y": 0.62, "w": 0.26, "h": 0.16 });
    let fz_mask = |s: &Session| yunxin_core::query::find_clip(s.project(), &"fz".into()).unwrap().1.face_mask.clone().unwrap();

    let shot = s.run("yunxin.pic-frame", &json!({ "at": 3.2, "clips": ["fz"] }), &r).unwrap();
    assert_eq!((shot.data["clip"].as_str(), shot.data["at"].as_f64()), (Some("fz"), Some(3.0)), "{}", shot.text());
    assert!(shot.data["image"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));
    let rep = s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": ["fz"], "at": shot.data["at"], "box": bx(0.19) }), &r).unwrap();
    assert_eq!(rep.data["ok"], true, "{}", rep.text());
    assert_eq!((rep.data["picks"][0]["from"].as_i64(), rep.data["picks"][0]["to"].as_i64()), (Some(3_000_000), Some(3_500_000)), "{}", rep.data);
    assert!(rep.text().contains("fz 片子 3.00s–3.50s"), "{}", rep.text());
    s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": ["fz"], "at": 0.25, "box": bx(0.2) }), &r).unwrap();
    assert_eq!(fz_mask(&s).picks.len(), 1);
    s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": ["fz"], "at": 3.0, "box": bx(0.6) }), &r).unwrap();
    let m = fz_mask(&s);
    assert!(m.from == 3_000_000 && m.frames.len() == 1 && m.picks.len() == 2 && m.picks.iter().all(|q| q.at == 3_000_000), "{m:?}");
    let shot = s.run("yunxin.pic-frame", &json!({ "at": 3.2, "clips": ["fz"] }), &r).unwrap();
    assert_eq!(shot.data["masks"].as_array().map(Vec::len), Some(2), "截帧看得到这一帧挡着的两块");
    let bad = |s: &mut Session, clip: &str, at: f64| s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": [clip], "at": at, "box": bx(0.19) }), &r).unwrap_err().message;
    assert!(bad(&mut s, "fz", 1.5).contains("不在这个片段里"));
    assert!(bad(&mut s, id.as_str(), 3.5).contains("不在这个片段里"));
    assert_eq!(fz_mask(&s), m, "认不得的时刻一步不做");
    s.run("yunxin.pic-mask", &json!({ "kind": "box", "clips": [id.as_str()], "at": 1.0, "box": bx(0.19) }), &r).unwrap();

    let rects = |s: &Session| fz_mask(s).frames[0].iter().filter(|g| !g.oval).copied().collect::<Vec<_>>();
    let (cell, old) = (m.cell, rects(&s));
    s.mask_faces_with(&["fz".into()], &mut CheckerFaceDetector, &r).unwrap();
    assert!(fz_mask(&s).cell >= cell && rects(&s) == old, "扫脸以后格子 {} → {}", cell, fz_mask(&s).cell);
    let small = Pick { at: 0, x: 0.85, y: 0.05, w: 0.06, h: 0.05 };
    s.mask_with(&["fz".into()], Some(small), Some(&mut CheckerFaceDetector), &r).unwrap();
    assert!(fz_mask(&s).cell >= cell && rects(&s).len() == 3, "加小框以后格子 {} → {}", cell, fz_mask(&s).cell);
    s.unmask(&["fz".into()]).unwrap();
    s.mask_with(&["fz".into()], Some(small), None, &r).unwrap();
    assert!(fz_mask(&s).cell < cell, "去掉过打码，新框不该带旧的格子");
    let _ = std::fs::remove_dir_all(&dir);
}
