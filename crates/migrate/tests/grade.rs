
use std::path::Path;
use yunxin_core::{HslBand, Project, Wheel};
use yunxin_migrate::convert::{convert, MediaInfo, Options};
use yunxin_migrate::film::parse_film;
use yunxin_migrate::report::Level;

#[test]
fn hsl_curves_wheels_come_over() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grade");
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.clone(), out_dir: dir, ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((1920.0, 1080.0)) });
    let imp = convert(&film, &opts, &mut probe);
    let p = Project::from_json(&imp.project.to_json()).unwrap_or_else(|e| panic!("core 不认：{}", e.message));
    let clips = &p.tracks.iter().find(|t| t.main).unwrap().clips;
    let v = &clips[0].visual;
    assert_eq!(v.hsl.red, HslBand { hue: 0.4, saturation: 0.2, lightness: 0.0 });
    assert_eq!(v.hsl.orange, HslBand { hue: 0.0, saturation: -0.3, lightness: 0.15 });
    assert_eq!(v.hsl.blue, HslBand { hue: -0.5, saturation: 0.0, lightness: -0.2 });
    assert!(v.hsl.green.is_plain() && v.hsl.magenta.is_plain());
    assert_eq!(v.curves.master, vec![[0.0, 0.05], [0.3, 0.25], [0.7, 0.78], [1.0, 1.0]]);
    assert_eq!(v.curves.red, vec![[0.0, 0.0], [0.5, 0.56], [1.0, 1.0]]);
    assert!(v.curves.green.is_empty() && v.curves.blue.is_empty());
    assert_eq!(v.wheels.shadows, Wheel { r: -0.1, g: -0.05, b: 0.2, level: -0.24 });
    assert_eq!(v.wheels.midtones, Wheel { r: 0.05, g: 0.0, b: -0.05, level: 0.08 });
    assert_eq!(v.wheels.highlights, Wheel { r: 0.0, g: 0.0, b: 0.0, level: -0.24 });
    assert_eq!(v.lut.as_deref(), Some("looks/luts/warm.cube"));
    assert_eq!(clips[1].visual.lut, None);
    let text = imp.report.to_text("grade");
    for want in ["曝光、色温、色调、对比度、饱和度新版这次没带过来", "白色、黑色两档", "in-sony-slog3.ctf", "looks/shot-gone.ctf 读不到"] {
        assert!(text.contains(want), "报告里没说「{want}」：\n{text}");
    }
    assert!(imp.report.count(Level::丢失) >= 4);
}
