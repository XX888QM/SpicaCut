
use std::path::PathBuf;
use std::process::Command;
use yunxin_core::Project;
use yunxin_export::*;

fn draft() -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-export-missing-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240", "-frames:v", "1"]).arg(d.join("a.png")).status().unwrap().success();
    assert!(ok);
    d
}

fn project(image: &str, extra: &str) -> Project {
    Project::from_json(&format!(
        r#"{{"version":1,"stage":{{"width":320,"height":240,"fps":{{"num":30,"den":1}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"c1","name":"口播","start":0,"src_in":0,"src_out":500000,"source":{{"type":"image","path":"{image}"}}{extra}}}]}}]}}"#
    ))
    .unwrap_or_else(|e| panic!("{e}"))
}

const CUT: &str = r#","matte":[{"from":0,"to":500000,"file":".yunxin/matte/没了.mp4"}],"visual":{"effects":[{"name":"cutout","params":{"softness":0.3}}]}"#;
const FACE: &str = r#","face_points":".yunxin/faces/没了.json","visual":{"effects":[{"name":"reshape","params":{"slim":0.4,"eyes":0.3}}]}"#;

#[test]
fn missing_matte_or_faces_still_exports_with_a_warning() {
    let d = draft();
    let cover = d.join("封面.png");
    let w = match export_cover_full(&project("a.png", CUT), &d, 0, "", &cover, &[], None) {
        Err(ExportError::Invalid(e)) if e.contains("显卡") => return,
        other => other.unwrap_or_else(|e| panic!("封面导不出来：{e}")),
    };
    assert!(cover.exists());
    assert_eq!(w, ["『口播』的抠像数据找不到了，这次没抠"]);
    let w = export_cover_full(&project("a.png", FACE), &d, 0, "", &cover, &[], None).unwrap();
    assert_eq!(w, ["『口播』的人脸数据找不到了，这次没做美型"]);

    let mut o = ExportOptions::new(d.join("成片.mp4"));
    o.audio = None;
    let done = export_project_full(&project("a.png", CUT), &d, &o, &Reporter::silent()).unwrap();
    assert!(done.file.exists());
    assert_eq!(done.warnings, ["『口播』的抠像数据找不到了，这次没抠"]);

    let e = export_cover_full(&project("没有这张图.png", ""), &d, 0, "", &d.join("坏.png"), &[], None).unwrap_err();
    assert!(e.to_string().contains("画不出来"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}
