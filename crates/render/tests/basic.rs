
use yunxin_render::*;

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}
fn close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    (0..4).all(|i| a[i].abs_diff(b[i]) <= tol)
}

#[test]
fn solid_over_and_blend_modes() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let (w, h) = (64, 32);
    let full = |col: [f32; 4]| Layer::new(Source::Solid(col), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
    let mut red = full([1.0, 0.0, 0.0, 1.0]);
    red.opacity = 0.5;
    let f = Frame::new(w, h).with(full([0.0, 0.0, 1.0, 1.0])).with(red);
    c.render(&f).unwrap();
    let out = c.read_rgba().unwrap();
    assert!(close(px(&out, w, 10, 10), [128, 0, 128, 255], 1), "{:?}", px(&out, w, 10, 10));

    let cb = [0.2f32, 0.6, 1.0];
    let cs = [0.7f32, 0.3, 0.5];
    let soft_d = |b: f32| if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
    type Formula = fn(f32, f32) -> f32;
    let cases: Vec<(BlendMode, Formula)> = vec![
        (BlendMode::Multiply, |b, s| b * s),
        (BlendMode::Screen, |b, s| b + s - b * s),
        (BlendMode::Overlay, |b, s| if b <= 0.5 { 2.0 * b * s } else { s + (2.0 * b - 1.0) - s * (2.0 * b - 1.0) }),
        (BlendMode::Darken, |b, s| b.min(s)),
        (BlendMode::Lighten, |b, s| b.max(s)),
        (BlendMode::Difference, |b, s| (b - s).abs()),
        (BlendMode::Exclusion, |b, s| b + s - 2.0 * b * s),
        (BlendMode::HardLight, |b, s| if s <= 0.5 { 2.0 * b * s } else { b + (2.0 * s - 1.0) - b * (2.0 * s - 1.0) }),
        (BlendMode::Add, |b, s| (b + s).min(1.0)),
        (BlendMode::ColorDodge, |b, s| if b == 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) }),
        (BlendMode::ColorBurn, |b, s| if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) }),
    ];
    for (mode, fun) in cases {
        let mut top = full([cs[0], cs[1], cs[2], 1.0]);
        top.blend = mode;
        c.render(&Frame::new(w, h).with(full([cb[0], cb[1], cb[2], 1.0])).with(top)).unwrap();
        let got = px(&c.read_rgba().unwrap(), w, 5, 5);
        let want = [0, 1, 2].map(|i| (fun(cb[i], cs[i]) * 255.0).round() as u8);
        assert!(close(got, [want[0], want[1], want[2], 255], 1), "{mode:?}: {got:?} vs {want:?}");
    }
    let mut top = full([cs[0], cs[1], cs[2], 1.0]);
    top.blend = BlendMode::SoftLight;
    c.render(&Frame::new(w, h).with(full([cb[0], cb[1], cb[2], 1.0])).with(top)).unwrap();
    let got = px(&c.read_rgba().unwrap(), w, 5, 5);
    let want = [0, 1, 2].map(|i| {
        let (b, s) = (cb[i], cs[i]);
        let v = if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else { b + (2.0 * s - 1.0) * (soft_d(b) - b) };
        (v * 255.0).round() as u8
    });
    assert!(close(got, [want[0], want[1], want[2], 255], 1), "soft-light {got:?} vs {want:?}");
}

#[test]
fn luts_and_nv12() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let (w, h) = (256u32, 4u32);
    let mut data = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            data.extend_from_slice(&[x as u8, (255 - x) as u8, (x / 2) as u8, 255]);
        }
    }
    let img = Image::from_rgba8(&gpu, w, h, &data, true);
    let id = Lut::identity(&gpu, 33);
    let mut inv = String::from("LUT_3D_SIZE 2\n");
    for b in 0..2 {
        for g in 0..2 {
            for r in 0..2 {
                inv += &format!("{} {} {}\n", 1 - r, 1 - g, 1 - b);
            }
        }
    }
    let inv = Lut::from_cube(&gpu, &inv).unwrap();
    let layer = |lut| {
        let mut l = Layer::new(Source::Image(&img), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
        l.lut = lut;
        l
    };
    c.render(&Frame::new(w, h).with(layer(None))).unwrap();
    let plain = c.read_rgba().unwrap();
    assert_eq!(plain, data, "原样画一张图应该一个像素都不差");
    c.render(&Frame::new(w, h).with(layer(Some((&id, 1.0))))).unwrap();
    let (avg, max, _) = harness::diff(&c.read_rgba().unwrap(), &data, 1);
    assert!(max <= 1, "恒等 LUT 改了颜色：平均 {avg} 最大 {max}");
    c.render(&Frame::new(w, h).with(layer(Some((&inv, 1.0))))).unwrap();
    let flipped: Vec<u8> = data.chunks_exact(4).flat_map(|p| [255 - p[0], 255 - p[1], 255 - p[2], 255]).collect();
    let (_, max, _) = harness::diff(&c.read_rgba().unwrap(), &flipped, 1);
    assert!(max <= 1, "反相 LUT 不对，最大差 {max}");

    let grey = Layer::new(Source::Solid([0.5, 0.5, 0.5, 1.0]), [8.0, 8.0], [4.0, 4.0]);
    c.render(&Frame::new(8, 8).with(grey)).unwrap();
    let nv = c.read_nv12().unwrap();
    assert_eq!(nv.len(), 8 * 8 * 3 / 2);
    assert!(nv[..64].iter().all(|&y| y.abs_diff(126) <= 1), "Y {:?}", &nv[..4]);
    assert!(nv[64..].iter().all(|&u| u.abs_diff(128) <= 1), "UV {:?}", &nv[64..68]);
    c.render(&Frame::new(8, 8)).unwrap();
    assert!(c.read_nv12().unwrap()[..64].iter().all(|&y| y == 16));
    let white = Layer::new(Source::Solid([1.0; 4]), [8.0, 8.0], [4.0, 4.0]);
    c.render(&Frame::new(8, 8).with(white)).unwrap();
    assert!(c.read_nv12().unwrap()[..64].iter().all(|&y| y == 235));
}

#[test]
fn clip_shapes_flip_and_layer_blur() {
    use yunxin_render_fx::Clip;
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let (w, h) = (200u32, 200u32);
    let base = || Layer::new(Source::Solid([1.0, 1.0, 1.0, 1.0]), [200.0, 200.0], [100.0, 100.0]);
    let mut l = base();
    l.clip = Some((Clip::Circle, 0.3));
    c.render(&Frame::new(w, h).with(l)).unwrap();
    let out = c.read_rgba().unwrap();
    assert_eq!(px(&out, w, 100, 100), [255, 255, 255, 255]);
    assert_eq!(px(&out, w, 5, 5), [0, 0, 0, 255]);
    let mut l = base();
    l.clip = Some((Clip::Doors, 0.5));
    c.render(&Frame::new(w, h).with(l)).unwrap();
    let out = c.read_rgba().unwrap();
    assert_eq!(px(&out, w, 100, 100)[0], 255);
    assert_eq!(px(&out, w, 20, 100)[0], 0);
    let mut l = base();
    l.rotate_y = 70.0;
    c.render(&Frame::new(w, h).with(l)).unwrap();
    let out = c.read_rgba().unwrap();
    let lit = (0..w).filter(|&x| px(&out, w, x, 100)[0] > 128).count();
    assert!(lit > 20 && lit < 120, "翻转后宽度 {lit}");
    let mut l = Layer::new(Source::Solid([1.0, 1.0, 1.0, 1.0]), [100.0, 100.0], [100.0, 100.0]);
    l.blur = 8.0;
    c.render(&Frame::new(w, h).with(l)).unwrap();
    let out = c.read_rgba().unwrap();
    let edge = px(&out, w, 50, 100)[0];
    assert!(edge > 90 && edge < 165, "模糊边缘 {edge}");
    assert!(px(&out, w, 100, 100)[0] > 250 && px(&out, w, 30, 100)[0] < 20);
}
