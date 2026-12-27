
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 320;
const H: u32 = 240;

fn project(extra: &str) -> core::Project {
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"c1","name":"口播","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"image","path":"pattern.png"}}{extra}}}]}}]}}"##
    );
    core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn missing_matte_or_faces_draws_plain_and_warns() {
    let dir = std::env::temp_dir().join("yunxin-render-missing");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png"), dir.join("pattern.png")).unwrap();
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(&dir);
    let mut draw = |r: &mut ProjectRenderer, p: &core::Project| {
        r.render_at(p, 0, (W, H), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let plain = draw(&mut r, &project(""));
    assert!(r.warnings().is_empty());

    let cut = project(r#","matte":[{"from":0,"to":1000000,"file":".yunxin/matte/没了.mp4"}],"visual":{"effects":[{"name":"cutout","params":{"softness":0.3}}]}"#);
    assert_eq!(draw(&mut r, &cut), plain, "遮罩找不到时应该照原样画");
    assert_eq!(r.warnings(), ["『口播』的抠像数据找不到了，这次没抠"]);

    let face = project(r#","face_points":".yunxin/faces/没了.json","visual":{"effects":[{"name":"reshape","params":{"slim":0.4,"eyes":0.3}}]}"#);
    assert_eq!(draw(&mut r, &face), plain, "关键点找不到时应该照原样画");
    assert_eq!(r.warnings(), ["『口播』的人脸数据找不到了，这次没做美型"]);

    assert_eq!(draw(&mut r, &project(r#","visual":{"effects":[{"name":"cutout","params":{"softness":0.3}}]}"#)), plain);
    assert!(r.warnings().is_empty(), "{:?}", r.warnings());
    draw(&mut r, &project(r#","matte":[{"from":0,"to":1000000,"file":".yunxin/matte/没了.mp4"}]"#));
    assert!(r.warnings().is_empty(), "{:?}", r.warnings());
}
