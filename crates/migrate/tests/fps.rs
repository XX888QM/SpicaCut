
use std::path::{Path, PathBuf};
use yunxin_core::time::Fps;
use yunxin_core::model::MotionBlur;
use yunxin_core::Project;
use yunxin_migrate::convert::{convert, old_fps, old_motion_blur, MediaInfo, Options};
use yunxin_migrate::film::parse_film;

fn import(dir: &Path) -> (Project, Vec<String>) {
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.to_path_buf(), out_dir: dir.to_path_buf(), ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((1080.0, 1920.0)) });
    let imp = convert(&film, &opts, &mut probe);
    let p = Project::from_json(&imp.project.to_json()).unwrap_or_else(|e| panic!("core 不认：{}", e.message));
    (p, imp.report.items.into_iter().map(|i| i.msg).collect())
}

fn fixture(rate: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fps").join(rate)
}

#[test]
fn 帧率照现版草稿带过来() {
    for (rate, want) in [("24", Fps::new(24, 1)), ("25", Fps::new(25, 1)), ("29.97", Fps::new(30000, 1001))] {
        let (p, report) = import(&fixture(rate));
        assert_eq!(p.stage.fps, want, "{rate} 帧的旧草稿");
        assert!(!report.iter().any(|m| m.contains("帧率")), "{rate}：帧率带过来了，报告不该再说帧率：{report:?}");
    }
    let f = Fps::new(30000, 1001);
    assert_eq!((f.frame_us(), f.time_of(30000)), (33_367, 1_001_000_000));
}

#[test]
fn 十档都认_写错的和没写的用三十帧并说清楚() {
    let t = std::env::temp_dir().join(format!("yx-migrate-fps-{}", std::process::id()));
    std::fs::create_dir_all(t.join(".openfilm")).unwrap();
    std::fs::copy(fixture("25").join("film.html"), t.join("film.html")).unwrap();
    let set = |v: &str| std::fs::write(t.join(".openfilm/settings.json"), format!("{{\n  \"fps\": {v}\n}}\n")).unwrap();
    for (v, num, den) in [
        ("23.976", 24000, 1001),
        ("48", 48, 1),
        ("50", 50, 1),
        ("59.94", 60000, 1001),
        ("60", 60, 1),
        ("120", 120, 1),
        ("29.97002997", 30000, 1001),
    ] {
        set(v);
        assert_eq!(old_fps(&t).map(|x| x.1), Some(Fps::new(num, den)), "{v}");
    }
    for bad in [Some("31"), Some("\"30\""), None] {
        match bad {
            Some(v) => set(v),
            None => std::fs::remove_file(t.join(".openfilm/settings.json")).unwrap(),
        }
        let (p, report) = import(&t);
        assert_eq!(p.stage.fps, Fps::new(30, 1), "{bad:?}");
        assert!(report.iter().any(|m| m.contains("没定帧率") && m.contains("30 帧")), "{bad:?}：{report:?}");
    }
    let _ = std::fs::remove_dir_all(&t);
}

#[test]
fn 运动模糊开着的才带过来() {
    let t = std::env::temp_dir().join(format!("yx-migrate-blur-{}", std::process::id()));
    std::fs::create_dir_all(t.join(".openfilm")).unwrap();
    std::fs::copy(fixture("25").join("film.html"), t.join("film.html")).unwrap();
    let set = |blur: &str| std::fs::write(t.join(".openfilm/settings.json"), format!("{{\n  \"fps\": 25,\n  \"motionBlur\": {blur}\n}}\n")).unwrap();
    set(r#"{ "enabled": true, "samples": 16, "shutter": 0.75 }"#);
    let (p, _) = import(&t);
    assert_eq!(p.stage.motion_blur, Some(MotionBlur { samples: 16, shutter: 0.75 }));
    assert_eq!(p.stage.fps, Fps::new(25, 1), "帧率照样带");
    for off in [r#"{ "enabled": false, "samples": 16, "shutter": 0.5 }"#, r#"{ "enabled": true, "samples": 100, "shutter": 0.5 }"#, r#"{ "enabled": true, "samples": 8.5, "shutter": 0.5 }"#, r#"{ "enabled": true, "samples": 8, "shutter": 2 }"#, r#"{ "enabled": "yes", "samples": 8, "shutter": 0.5 }"#, "null"] {
        set(off);
        assert_eq!(old_motion_blur(&t), None, "{off}");
        assert_eq!(import(&t).0.stage.motion_blur, None, "{off}");
    }
    std::fs::remove_file(t.join(".openfilm/settings.json")).unwrap();
    assert_eq!(import(&t).0.stage.motion_blur, None, "没有设置文件");
    let _ = std::fs::remove_dir_all(&t);
}
