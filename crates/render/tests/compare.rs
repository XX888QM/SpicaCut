
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 320;
const H: u32 = 240;

fn project(c: &str, d: &str) -> core::Project {
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H}}},"tracks":[
          {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"c","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"image","path":"pattern.png"}},"visual":{c}}}]}},
          {{"id":"t2","kind":"video","clips":[{{"id":"d","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"image","path":"pattern.png"}},"visual":{d}}}]}}]}}"##
    );
    core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn compare_skips_grading_only_while_on() {
    let dir = std::env::temp_dir().join("yunxin-render-compare");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png"), dir.join("pattern.png")).unwrap();
    let small = r#""transform":{"scale_x":0.4,"scale_y":0.4,"rotation":10}"#;
    let graded = r#"{"filter":{"name":"ink","intensity":1},"adjust":{"hue":90,"contrast":0.4},"effects":[{"name":"beauty","params":{"smooth":1,"whiten":1}}]}"#;
    let graded_small = format!(r#"{{{small},"filter":{{"name":"ink","intensity":1}}}}"#);
    let p = project(graded, &graded_small);
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(&dir);
    let mut draw = |r: &mut ProjectRenderer, p: &core::Project| {
        r.render_at(p, 0, (W, H), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let normal = draw(&mut r, &p);
    r.set_compare(Some(Compare::All));
    assert_eq!(draw(&mut r, &p), draw(&mut ProjectRenderer::new(&gpu, FontLib::new()), &project("{}", &format!("{{{small}}}"))), "全部对比时还画了调色");
    r.set_compare(Some(Compare::Clip(core::Id::from("c"))));
    assert_eq!(draw(&mut r, &p), draw(&mut ProjectRenderer::new(&gpu, FontLib::new()), &project("{}", &graded_small)), "只对比 c 时不对");
    r.set_compare(None);
    assert_eq!(draw(&mut r, &p), normal, "关了对比还不是原来的样子");
    assert_eq!(draw(&mut ProjectRenderer::new(&gpu, FontLib::new()), &p), normal, "新渲染器默认不该开对比");
    assert_ne!(normal, draw(&mut ProjectRenderer::new(&gpu, FontLib::new()), &project("{}", &format!("{{{small}}}"))), "测试的调色没起作用");
}

#[test]
fn filter_layer_grades_only_lower_tracks_and_respects_time_and_strength() {
    let mut p = core::Project::from_json(
        r##"{"version":1,"stage":{"width":320,"height":240},"tracks":[
        {"id":"main","kind":"video","main":true,"clips":[{"id":"a","start":0,"src_out":2000000,"source":{"type":"solid","color":"#FF0000"}}]},
        {"id":"pip","kind":"video","clips":[{"id":"b","start":0,"src_out":2000000,"source":{"type":"solid","color":"#00FF00"},"visual":{"transform":{"scale_x":0.55,"scale_y":0.55}}}]},
        {"id":"fx","kind":"effect","clips":[{"id":"filter","start":0,"src_out":1000000,"source":{"type":"effect","name":"filter_layer"},"visual":{"filter":{"name":"ink","intensity":1}}}]},
        {"id":"top","kind":"video","clips":[{"id":"c","start":0,"src_out":2000000,"source":{"type":"solid","color":"#0000FF"},"visual":{"transform":{"scale_x":0.2,"scale_y":0.2}}}]}
        ]}"##,
    )
    .unwrap();
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    let mut draw = |project: &core::Project, t| {
        r.render_at(project, t, (W, H), &mut src).unwrap();
        let bytes = r.compositor().read_rgba().unwrap();
        [15, 95, 160].map(|x| {
            let i = ((W * H / 2 + x) * 4) as usize;
            [bytes[i], bytes[i + 1], bytes[i + 2]]
        })
    };
    let plain = draw(&p, 1_500_000);
    let graded = draw(&p, 500_000);
    assert_ne!(plain[0], graded[0]);
    assert_ne!(plain[1], graded[1]);
    assert_eq!(plain[2], graded[2]);
    p.tracks[2].clips[0].visual.filter.as_mut().unwrap().intensity = 0.0;
    assert_eq!(draw(&p, 500_000), plain);
}
