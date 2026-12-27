
use std::fs;
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, Fps, Project, Source, SECOND};
use yunxin_draft_out::{custom_draft_path, drafts_root_in, export_jianying};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-draft-out-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn writes_the_draft_folder_whole_and_never_over_something() {
    let dir = scratch("export");
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.tracks[0].clips.push(Clip::new("c1".into(), Source::Video { path: "素材/没有这个.mp4".into(), duration: Some(5 * SECOND) }, 0, 0, 3 * SECOND));
    let out = dir.join("剪映草稿").join("我的片子");
    let report = export_jianying(&p, &dir, &out, None).unwrap();
    assert_eq!(report.folder, out);
    let read = |f: &str| -> serde_json::Value { serde_json::from_str(&fs::read_to_string(out.join(f)).unwrap()).unwrap() };
    let (info, meta) = (read("draft_info.json"), read("draft_meta_info.json"));
    assert_eq!(info, read("draft_content.json"), "Windows 读 draft_content.json，同一份");
    assert_eq!(meta["draft_name"], "我的片子");
    assert_eq!(meta["draft_fold_path"], out.display().to_string());
    assert_eq!(meta["draft_id"], info["id"]);
    let path = info["materials"]["videos"][0]["path"].as_str().unwrap();
    assert_eq!(Path::new(path), dir.join("素材/没有这个.mp4"));
    assert!(report.left_out.iter().any(|l| l.contains("素材文件读不到")), "{:?}", report.left_out);
    let left: Vec<_> = fs::read_dir(out.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["我的片子"]);
    let err = export_jianying(&p, &dir, &out, None).unwrap_err();
    assert!(err.message.contains("已经有东西"), "{}", err.message);
    let empty = dir.join("空的");
    fs::create_dir_all(&empty).unwrap();
    export_jianying(&p, &dir, &empty, None).unwrap();
    assert!(empty.join("draft_info.json").is_file());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn drafts_folder_custom_then_default() {
    let user = scratch("root").join("User Data");
    let default = user.join("Projects").join("com.lveditor.draft");
    assert_eq!(drafts_root_in(&user), None, "都没有");
    fs::create_dir_all(&default).unwrap();
    assert_eq!(drafts_root_in(&user), Some(default.clone()));
    let custom = user.parent().unwrap().join("剪映草稿");
    fs::create_dir_all(user.join("Config")).unwrap();
    fs::write(user.join("Config/globalSetting"), format!("currentCachePath=/x\r\ncurrentCustomDraftPath={}\r\nother=1\r\n", custom.display())).unwrap();
    assert_eq!(drafts_root_in(&user), Some(default.clone()));
    fs::create_dir_all(&custom).unwrap();
    assert_eq!(drafts_root_in(&user), Some(custom));
    fs::remove_dir_all(user.parent().unwrap()).unwrap();
}

#[test]
fn custom_drafts_folder_qt_quotes_and_escapes() {
    let cases = [
        (r#""/drafts/Film, cut; take=2""#, "/drafts/Film, cut; take=2"),
        (r"D:\\Film Cuts\\Drafts", r"D:\Film Cuts\Drafts"),
        (r"/drafts/\x8349\x7a3f\xd83c\xdfac", "/drafts/草稿🎬"),
        (r#""/drafts/Film \"One\"""#, r#"/drafts/Film "One""#),
    ];
    for (value, path) in cases {
        assert_eq!(custom_draft_path(&format!("[General]\ncurrentCustomDraftPath={value}\n")).as_deref(), Some(path), "{value}");
    }
    let s = "\u{feff}[Other]\r\ncurrentCustomDraftPath=/wrong\r\n[General]\r\n; currentCustomDraftPath=/comment\r\n  currentCustomDraftPath = \"/drafts/Film Cuts\"  \r\n[Later]\r\ncurrentCustomDraftPath=/later\r\n";
    assert_eq!(custom_draft_path(s).as_deref(), Some("/drafts/Film Cuts"));
    assert_eq!(custom_draft_path("[Other]\ncurrentCustomDraftPath=/wrong\n"), None);
    for value in ["", "\"\""] {
        assert_eq!(custom_draft_path(&format!("[General]\ncurrentCustomDraftPath={value}\n")), None);
    }
}

#[test]
fn reads_real_media_sizes() {
    let Ok(tools) = yunxin_media::Tools::locate(None) else {
        eprintln!("没有 ffmpeg，跳过");
        return;
    };
    let dir = scratch("real");
    let make = |args: &str, out: &str| {
        let ok = std::process::Command::new(&tools.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
            .args(args.split(' '))
            .arg(dir.join(out))
            .status()
            .unwrap();
        assert!(ok.success(), "{out}");
    };
    make("-f lavfi -i testsrc=size=360x640:rate=30:duration=1 -f lavfi -i sine=duration=1 -shortest -pix_fmt yuv420p", "v.mp4");
    make("-f lavfi -i testsrc=size=200x100 -frames:v 1", "p.png");
    make("-f lavfi -i sine=duration=2", "s.wav");
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.tracks[0].clips.push(Clip::new("c1".into(), Source::Video { path: "v.mp4".into(), duration: None }, 0, 0, SECOND));
    p.tracks[0].clips.push(Clip::new("c2".into(), Source::Image { path: "p.png".into() }, SECOND, 0, SECOND));
    p.tracks.push(yunxin_core::Track {
        clips: vec![Clip::new("c3".into(), Source::Audio { path: "s.wav".into(), duration: None, stream: None }, 0, 0, 2 * SECOND)],
        ..yunxin_core::Track::new("t2".into(), yunxin_core::TrackKind::Audio)
    });
    let out = dir.join("真素材");
    let report = export_jianying(&p, &dir, &out, tools.ffmpeg.parent()).unwrap();
    assert!(report.left_out.is_empty() && report.changed.is_empty(), "{report:?}");
    let info: serde_json::Value = serde_json::from_str(&fs::read_to_string(out.join("draft_info.json")).unwrap()).unwrap();
    let v = &info["materials"]["videos"];
    assert_eq!((v[0]["width"].as_i64(), v[0]["height"].as_i64(), v[0]["type"].as_str()), (Some(360), Some(640), Some("video")));
    assert!((v[0]["duration"].as_i64().unwrap() - SECOND).abs() < 50_000, "{}", v[0]["duration"]);
    assert_eq!((v[1]["width"].as_i64(), v[1]["height"].as_i64(), v[1]["type"].as_str()), (Some(200), Some(100), Some("photo")));
    assert!((info["materials"]["audios"][0]["duration"].as_i64().unwrap() - 2 * SECOND).abs() < 50_000);
    assert_eq!(info["tracks"][0]["segments"][0]["volume"], 1, "视频自己有声音");
    fs::remove_dir_all(&dir).unwrap();
}
