
use yunxin_core::Project;
use yunxin_media::Tools;
use yunxin_preview::{FrameSource, GpuContext, ProjectSource, Want};
use yunxin_render_text::FontLib;

#[test]
fn missing_matte_goes_into_status_not_a_failed_frame() {
    let (Ok(tools), Ok(ctx)) = (Tools::locate(None), GpuContext::new()) else { return };
    let dir = std::env::temp_dir().join(format!("yx-preview-missing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(std::process::Command::new(&tools.ffmpeg).args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240", "-frames:v", "1"]).arg(dir.join("a.png")).status().unwrap().success());
    let project = |extra: &str| {
        Project::from_json(&format!(
            r#"{{"version":1,"stage":{{"width":320,"height":240}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
              {{"id":"c1","name":"口播","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"image","path":"a.png"}}{extra}}}]}}]}}"#
        ))
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let ps = ProjectSource::new(&ctx, tools, FontLib::new);
    ps.set_project(project(r#","matte":[{"from":0,"to":1000000,"file":".yunxin/matte/没了.mp4"}],"visual":{"effects":[{"name":"cutout","params":{"softness":0.3}}]}"#), Some(&dir));
    assert!(ps.frame_at(100_000, Want::Still, 320, 240).is_ok(), "帧应该照出");
    assert_eq!(ps.last_error().as_deref(), Some("『口播』的抠像数据找不到了，这次没抠"));
    ps.set_project(project(r#","face_points":".yunxin/faces/没了.json","visual":{"effects":[{"name":"reshape","params":{"slim":0.4}}]}"#), Some(&dir));
    assert!(ps.frame_at(100_000, Want::Still, 320, 240).is_ok());
    assert_eq!(ps.last_error().as_deref(), Some("『口播』的人脸数据找不到了，这次没做美型"));
    ps.set_project(project(""), Some(&dir));
    ps.frame_at(100_000, Want::Still, 320, 240).unwrap();
    assert_eq!(ps.last_error(), None);
    let _ = std::fs::remove_dir_all(&dir);
}
