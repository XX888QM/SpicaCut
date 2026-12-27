
#[path = "../tools/preview.rs"]
mod preview;

use preview::{raster, src_root, template_svg, Fonts};

#[test]
fn 周末开车去哪玩开头画得出路牌() {
    let fonts = Fonts::system(&src_root());
    let t = yunxin_templates::templates().into_iter().find(|t| t.id == "road").unwrap();
    let svg = template_svg(&t, 1.5, &fonts, 270, 480);
    assert!(svg.contains("说走就走"));
    let pm = raster(&svg, &fonts);
    let px = pm.pixel(40, 70).unwrap();
    let (r, g, b) = (px.red(), px.green(), px.blue());
    assert!(g > r + 40 && g > b + 20, "路牌不是绿的：{r},{g},{b}");
    let first = pm.pixel(0, 0).unwrap();
    assert!(pm.pixels().iter().any(|p| *p != first));
}

#[test]
fn 贴纸的_svg_都读得了() {
    let fonts = Fonts::system(&src_root());
    for s in yunxin_templates::stickers() {
        let pm = raster(&s.svg.replacen("<svg ", "<svg width=\"64\" height=\"64\" ", 1), &fonts);
        assert!(pm.pixels().iter().any(|p| p.alpha() > 0), "{} 什么都没画", s.id);
    }
}

#[test]
fn 空位画现版那幅画() {
    use yunxin_templates::frame::{frame, Env};
    use yunxin_templates::layout::Ctx;
    let fonts = Fonts::system(&src_root());
    let t = yunxin_templates::templates().into_iter().find(|t| t.id == "road").unwrap();
    let inst = t.instantiate(&Default::default()).unwrap();
    let env = Env { ctx: Ctx { stage: (1080.0, 1920.0), measure: &fonts, font: "hei".into() }, vars: &inst.vars };
    let c = inst.clips.iter().find(|c| matches!(c.body, yunxin_templates::PlacedBody::Media { .. })).unwrap();
    let yunxin_templates::PlacedBody::Media { root, path: None, .. } = &c.body else { panic!("空位应该没有照片") };
    let mut svg = preview::Svg::new(&fonts);
    svg.placeholder = t.placeholder.iter().filter_map(|c| c.rgba()).collect();
    svg.layer(&frame(root, 0.5, c.dur as f64 / 1e6, &env));
    let doc = svg.finish(1080.0, 1920.0, 270, 480);
    assert_eq!(doc.matches("<circle").count(), 3, "空位要画两个圆一个圈");
    let pm = raster(&doc, &fonts);
    let mut seen = std::collections::HashSet::new();
    for p in pm.pixels() {
        seen.insert((p.red() / 8, p.green() / 8, p.blue() / 8));
    }
    assert!(seen.len() > 4, "空位只有 {} 种颜色", seen.len());
}
