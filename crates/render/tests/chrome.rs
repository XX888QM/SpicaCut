
use std::path::Path;
use yunxin_render::*;

const W: u32 = 360;
const H: u32 = 640;
const BG: [f32; 4] = [32.0 / 255.0, 48.0 / 255.0, 64.0 / 255.0, 1.0];

fn css<'a>(src: Source<'a>, l: f32, t: f32, w: f32, h: f32) -> Layer<'a> {
    Layer::new(src, [w, h], [l + w / 2.0, t + h / 2.0])
}
fn rgb(r: u8, g: u8, b: u8) -> Source<'static> {
    Source::Solid([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
}

fn compare(c: &mut Compositor, frame: &Frame, name: &str, max_avg: f64, max_bad: f64) {
    c.render(frame).unwrap();
    let got = c.read_rgba().unwrap();
    let dir = std::env::temp_dir().join("yunxin-render-test");
    std::fs::create_dir_all(&dir).unwrap();
    harness::write_png(&dir.join(format!("{name}.png")), W, H, &got).unwrap();
    let (_, _, want) = harness::read_png(&Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/chrome_{name}.png"))).unwrap();
    let (avg, max, bad) = harness::diff(&got, &want, 8);
    println!("{name}：对 Chrome 逐像素平均差 {avg:.3} 级，最大 {max}，差 >8 级的像素 {:.2}%", bad * 100.0);
    let (savg, smax, sbad) = harness::diff_smoothed(&got, &want, W, H, 8);
    println!("{name}：3×3 平均后 平均差 {savg:.3} 级，最大 {smax}，差 >8 级的像素 {:.2}%", sbad * 100.0);
    assert!(avg <= max_avg && sbad <= max_bad, "{name} 跟浏览器差太多：平均 {avg}，超差像素 {sbad}");
}

#[test]
fn matches_chrome() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let (pw, ph, data) = harness::read_png(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png")).unwrap();
    let pat = Image::from_rgba8(&gpu, pw, ph, &data, false);
    let img = Source::Image(&pat);

    let mut f = Frame::new(W, H);
    f.background = Background::Color(BG);
    f.layers.push(css(img, 20.0, 20.0, 320.0, 240.0));
    let mut l = css(rgb(255, 128, 64), 0.0, 80.0, 360.0, 50.0);
    l.blend = BlendMode::Multiply;
    f.layers.push(l);
    let mut l = css(rgb(64, 128, 255), 0.0, 150.0, 360.0, 50.0);
    l.blend = BlendMode::Screen;
    f.layers.push(l);
    let mut l = css(rgb(200, 60, 120), 30.0, 210.0, 300.0, 40.0);
    l.blend = BlendMode::Overlay;
    l.opacity = 0.6;
    f.layers.push(l);
    let mut l = css(img, 30.0, 290.0, 200.0, 200.0);
    l.fit = Fit::Cover;
    l.corner_radius = 30.0 / 200.0;
    l.opacity = 0.8;
    f.layers.push(l);
    let mut l = css(img, 250.0, 290.0, 100.0, 200.0);
    l.fit = Fit::Contain;
    f.layers.push(l);
    let mut l = css(img, 150.0, 470.0, 160.0, 120.0);
    l.rotation = 20.0;
    f.layers.push(l);
    let mut l = css(rgb(30, 220, 90), 10.0, 600.0, 340.0, 30.0);
    l.blend = BlendMode::SoftLight;
    f.layers.push(l);
    compare(&mut c, &f, "css_basic", 0.6, 0.02);

    let mut f = Frame::new(W, H);
    f.background = Background::Color(BG);
    let mut l = css(img, 20.0, 20.0, 320.0, 240.0);
    l.mask = Some(Mask { x: 0.1, rotation: 30.0, feather: 0.2, ..Mask::new(MaskShape::Linear) });
    f.layers.push(l);
    let mut l = css(img, 20.0, 270.0, 320.0, 160.0);
    l.mask = Some(Mask { y: 0.1, rotation: -15.0, h: 0.3, feather: 0.1, ..Mask::new(MaskShape::Mirror) });
    f.layers.push(l);
    let mut l = css(img, 40.0, 440.0, 280.0, 190.0);
    l.mask = Some(Mask { x: -0.1, y: 0.05, w: 0.6, h: 0.7, feather: 0.15, ..Mask::new(MaskShape::Ellipse) });
    l.adjust.brightness = 0.3;
    f.layers.push(l);
    compare(&mut c, &f, "css_mask", 0.6, 0.02);
}
