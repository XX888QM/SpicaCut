
use serde_json::json;
use std::path::PathBuf;
use yunxin_core::{Clip, Id, Op, Reporter, Source};
use yunxin_engine::{Config, Session};

#[test]
fn 导出别的剪辑软件的工程_放导出文件夹_不覆盖_打码明说() {
    let d = std::env::temp_dir().join(format!("yx-nle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut s = Session::create(&d, "探店", Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    let r = Reporter::silent();
    let v = Clip::new(Id::default(), Source::Video { path: "a.mp4".into(), duration: Some(3_000_000) }, 0, 0, 2_000_000);
    let id = s.apply(&[Op::AddClip { track: "t1".into(), clip: v }], "放").unwrap()[0].clone();

    for (name, ext, app) in [("yunxin.export-premiere", "xml", "Premiere"), ("yunxin.export-fcpxml", "fcpxml", "Final Cut"), ("yunxin.export-otio", "otio", "OpenTimelineIO")] {
        let got = s.run(name, &json!({}), &r).unwrap();
        let file = PathBuf::from(got.data["file"].as_str().unwrap());
        assert_eq!(file.extension().unwrap(), ext);
        assert!(file.starts_with(d.join("导出")) && file.is_file(), "{}", got.text());
        assert!(got.text().contains(app) && got.text().contains("怎么打开"), "{}", got.text());
        let again = s.run(name, &json!({}), &r).unwrap();
        assert!(again.data["file"].as_str().unwrap().ends_with(&format!(" (2).{ext}")), "{}", again.data);
        assert!(s.run(name, &json!({ "path": file }), &r).unwrap_err().message.contains("已经有了"));
    }

    s.apply(&[Op::Set { clip: id, path: "/face_mask".into(), value: json!({ "from": 0, "fps": 30.0, "cell": 0.05, "frames": [], "ok": true }) }], "打码").unwrap();
    let e = s.run("yunxin.export-premiere", &json!({ "path": d.join("给的.xml"), "collect": true }), &r).unwrap_err();
    assert!(e.message.contains("打了码") && e.message.contains("露脸") && e.message.contains("原视频") && e.message.contains("用户自己点头"), "{}", e.message);
    assert!(!d.join("给的.xml").exists(), "没点头不能写出工程");
    let got = s.run("yunxin.export-premiere", &json!({ "path": d.join("给的.xml"), "masks_ok": true }), &r).unwrap();
    assert!(got.lines[0].starts_with("✗ 打码带不过去"), "{}", got.text());
    assert!(got.data["left_out"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("打码")));
    assert!(d.join("给的.xml").is_file());
    drop(s);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 工程参数从功能入口传到文件且不改原草稿() {
    let d = std::env::temp_dir().join(format!("yx-nle-options-{}", std::process::id()));
    let mut s = Session::create(&d, "测试工程", Config { home: Some(d.join("home")), ..Config::from_env() }).unwrap();
    let r = Reporter::silent();
    s.apply(&[Op::AddTimeline { name: Some("第二条".into()), id: None }], "添加时间线").unwrap();
    let before = s.project().clone();
    for (name, file) in [("yunxin.export-premiere", "多条.xml"), ("yunxin.export-fcpxml", "多条.fcpxml"), ("yunxin.export-jianying", "多条草稿")] {
        let target = d.join(file);
        let input = json!({"path":target, "fps":29.97, "collect":true, "stems":true, "timelines":true, "render":false});
        let result = s.run(name, &input, &r).unwrap();
        assert!(!result.text().contains("导的是眼前这条"));
        if target.is_dir() {
            let draft: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(target.join("draft_info.json")).unwrap()).unwrap();
            assert!((draft["fps"].as_f64().unwrap() - 29.97).abs() < 0.001);
            assert!(target.join("Timelines/project.json").is_file());
        } else {
            let xml = std::fs::read_to_string(target).unwrap();
            assert_eq!(xml.matches("<sequence ").count(), 2);
            assert!(xml.contains("1001/30000s") || xml.contains("<ntsc>TRUE</ntsc>"));
        }
        assert!(s.run(name, &json!({"path": "relative"}), &r).is_err());
        assert!(s.run(name, &json!({"fps": 0}), &r).is_err());
    }
    assert!(s.run("yunxin.export-otio", &json!({"timelines":true}), &r).is_err());
    assert_eq!(s.project(), &before);
    drop(s);
    std::fs::remove_dir_all(d).unwrap();
}
