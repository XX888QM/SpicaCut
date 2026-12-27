
use std::path::Path;
use yunxin_render::*;

pub fn pattern(gpu: &Gpu) -> Image {
    let (w, h, d) = harness::read_png(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/pattern.png")).unwrap();
    Image::from_rgba8(gpu, w, h, &d, false)
}

pub fn nv12_frame(gpu: &Gpu, w: u32, h: u32) -> Image {
    let mut d = vec![0u8; (w * h * 3 / 2) as usize];
    for y in 0..h {
        for x in 0..w {
            d[(y * w + x) as usize] = (16 + (x * 219 / w)) as u8;
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let i = (w * h + y * w + x * 2) as usize;
            d[i] = (16 + y * 224 / (h / 2)) as u8;
            d[i + 1] = (240 - x * 224 / (w / 2)) as u8;
        }
    }
    Image::from_nv12(gpu, w, h, &d, YuvMatrix::Bt709, false).unwrap()
}

pub fn warm_lut(gpu: &Gpu) -> Lut {
    let mut s = String::from("LUT_3D_SIZE 17\n");
    for b in 0..17 {
        for g in 0..17 {
            for r in 0..17 {
                let (r, g, b) = (r as f32 / 16.0, g as f32 / 16.0, b as f32 / 16.0);
                s += &format!("{} {} {}\n", (r * 1.15).min(1.0), g, b * 0.85);
            }
        }
    }
    Lut::from_cube(gpu, &s).unwrap()
}

#[test]
fn self_golden_scene() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let pat = pattern(&gpu);
    let vid = nv12_frame(&gpu, 320, 180);
    let lut = warm_lut(&gpu);
    let (w, h) = (360u32, 640u32);
    let mut f = Frame::new(w, h);
    f.background = Background::Image { image: &pat, blur: 12.0, regions: Vec::new(), adjust: Adjust::default(), lut: None };
    let mut l = Layer::new(Source::Image(&vid), [360.0, 202.5], [180.0, 200.0]);
    l.lut = Some((&lut, 0.8));
    l.adjust = Adjust { contrast: 0.3, saturation: 0.2, exposure: 0.1, vignette: 0.6, sharpen: 0.5, ..Default::default() };
    l.regions.push(Region { rect: [0.05, 0.1, 0.3, 0.4], ellipse: false, feather: 0.0, kind: RegionKind::Mosaic(16.0) });
    l.regions.push(Region { rect: [0.6, 0.3, 0.3, 0.5], ellipse: true, feather: 0.05, kind: RegionKind::Blur(8.0) });
    f.layers.push(l);
    let shapes = [
        (MaskShape::Star, 70.0, 0.0, false),
        (MaskShape::Heart, 180.0, 0.08, false),
        (MaskShape::Rect, 290.0, 0.04, true),
    ];
    for (shape, x, feather, invert) in shapes {
        let mut l = Layer::new(Source::Image(&pat), [100.0, 100.0], [x, 400.0]);
        l.fit = Fit::Cover;
        l.mask = Some(Mask { w: 0.9, h: 0.9, feather, invert, radius: 0.15, rotation: 10.0, ..Mask::new(shape) });
        l.adjust = Adjust { temperature: -0.5, tint: 0.3, highlights: -0.5, shadows: 0.5, ..Default::default() };
        f.layers.push(l);
    }
    let mut l = Layer::new(Source::Image(&pat), [160.0, 120.0], [180.0, 540.0]);
    l.rotation = -12.0;
    l.flip_h = true;
    l.anchor = [-40.0, 0.0];
    l.scale = [1.2, 0.9];
    l.crop = [0.1, 0.0, 0.05, 0.2];
    l.adjust.grain = 0.5;
    f.layers.push(l);
    let mut l = Layer::new(Source::Solid([0.2, 0.1, 0.4, 1.0]), [300.0, 40.0], [180.0, 610.0]);
    l.blend = BlendMode::Add;
    l.corner_radius = 0.5;
    f.layers.push(l);
    f.seed = 7;

    c.render(&f).unwrap();
    let got = c.read_rgba().unwrap();
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/self_scene.png");
    let out = std::env::temp_dir().join("yunxin-render-test");
    std::fs::create_dir_all(&out).unwrap();
    harness::write_png(&out.join("self_scene.png"), w, h, &got).unwrap();
    if std::env::var_os("YUNXIN_UPDATE_GOLDEN").is_some() || !golden.exists() {
        harness::write_png(&golden, w, h, &got).unwrap();
        println!("金图已写：{}", golden.display());
        return;
    }
    let (_, _, want) = harness::read_png(&golden).unwrap();
    let (avg, max, bad) = harness::diff(&got, &want, 2);
    println!("对金图：平均差 {avg:.3}，最大 {max}，差 >2 级 {:.3}%", bad * 100.0);
    assert!(avg < 0.05 && bad < 0.001, "画面跟金图不一样了：平均 {avg} 最大 {max} 超差 {bad}");

    c.render(&f).unwrap();
    assert_eq!(c.read_rgba().unwrap(), got);
}
