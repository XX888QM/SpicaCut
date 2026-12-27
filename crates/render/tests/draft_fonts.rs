
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use serde_json::json;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 360;
const H: u32 = 640;

fn project(family: &str, fonts: serde_json::Value) -> core::Project {
    let family = json!(family);
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H},"background":{{"type":"color","color":"#202020"}}}},"tracks":[
          {{"id":"t1","kind":"text","clips":[{{"id":"c1","start":0,"src_in":0,"src_out":1000000,
            "source":{{"type":"text","text":"新店开业","style":{{"size":72,"font":{family}}}}}}}]}}],"fonts":{fonts}}}"##
    );
    core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn draft_fonts_are_drawn_and_missing_ones_warn() {
    let path = test_fonts::alternate();
    let family = FontLib::new().load_file(&path).unwrap().remove(0);
    let file = format!("assets/fonts/草稿字体.{}", path.extension().unwrap().to_str().unwrap());
    let dir = std::env::temp_dir().join(format!("yunxin-render-draft-fonts-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("assets/fonts")).unwrap();
    std::fs::copy(&path, dir.join(&file)).unwrap();
    let base = || {
        let mut f = FontLib::new();
        f.load_file(test_fonts::primary()).unwrap();
        f
    };
    let gpu = Gpu::new().unwrap();
    let mut src = FileSources::new(&dir);
    let mut draw = |p: &core::Project| {
        let mut r = ProjectRenderer::new(&gpu, base());
        r.render_at(p, 500_000, (W, H), &mut src).unwrap();
        (r.compositor().read_rgba().unwrap(), r.warnings().to_vec())
    };
    let (plain, w0) = draw(&project(&family, json!([])));
    assert!(w0.is_empty(), "{w0:?}");
    assert!(plain.chunks(4).filter(|p| p[0] > 200).count() > 500, "字画出来了");
    let (own, w1) = draw(&project(&family, json!([{"family": family, "file": file}])));
    assert!(w1.is_empty(), "{w1:?}");
    let differ = own.chunks(4).zip(plain.chunks(4)).filter(|(a, b)| a[0].abs_diff(b[0]) > 40).count();
    assert!(differ > 300, "草稿带的字体要真用上（只差 {differ} 个点）");
    let (lost, w2) = draw(&project(&family, json!([{"family": family, "file":"assets/fonts/没了.ttf"}])));
    assert_eq!(lost, plain, "找不到就用默认字体画");
    assert!(w2.len() == 1 && w2[0].contains(&family) && w2[0].contains("找不到"), "{w2:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
