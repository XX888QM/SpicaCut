use serde_json::{json, Value};
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

fn rgb(image: &[u8], x: usize, y: usize) -> [u8; 3] {
    let i = (128 * y + x) * 4;
    image[i..i + 3].try_into().unwrap()
}

#[test]
fn four_corner_radii_match_their_individual_roundings_with_a_mask() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let mut draw = |radius, radii| {
        let mut layer = Layer::new(Source::Solid([1.0; 4]), [128.0; 2], [64.0; 2]);
        layer.corner_radius = radius;
        layer.look.corner_radii = radii;
        layer.mask = Some(Mask { invert: true, ..Mask::new(MaskShape::Rect) });
        c.render(&Frame::new(128, 128).with(layer)).unwrap();
        c.read_rgba().unwrap()
    };
    let radii = [0.0, 0.125, 0.25, 0.5];
    let mixed = draw(0.0, Some(radii));
    assert_eq!(rgb(&mixed, 64, 64), [0; 3]);
    for ((x, y), r) in [(0, 0), (64, 0), (64, 64), (0, 64)].into_iter().zip(radii) {
        let expected = draw(r, None);
        for j in y..y + 64 {
            for i in x..x + 64 {
                assert_eq!(rgb(&mixed, i, j), rgb(&expected, i, j), "({i},{j}) r={r}");
            }
        }
    }
    assert_eq!(mixed, draw(0.0, Some(radii)));
}

#[test]
fn stroke_mask_fade_and_shadows() {
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    let mut draw = |mut visual: Value| {
        visual["transform"] = json!({"scale_x":0.5,"scale_y":0.5});
        let p = core::Project::from_json(&json!({"version":1,"stage":{"width":128,"height":128},"tracks":[{"id":"t","kind":"video","main":true,"clips":[
            {"id":"c","start":0,"src_in":0,"src_out":1_000_000,"source":{"type":"solid","color":"#fff"},"visual":visual}
        ]}]}).to_string()).unwrap();
        r.render_at(&p, 0, (128, 128), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let red = [255, 0, 0];
    let white = [255; 3];
    let black = [0; 3];
    for (pos, first) in [("inside", 32), ("center", 30), ("outside", 28)] {
        let img = draw(json!({"stroke":{"color":"#f00","width":8,"position":pos}}));
        for x in 26..39 {
            let expect = if (first..first + 4).contains(&x) { red } else if x < 32 { black } else { white };
            assert_eq!(rgb(&img, x, 64), expect, "{pos} x={x}");
        }
    }
    for (style, gap) in [("dashed", 74), ("dotted", 68)] {
        let img = draw(json!({"stroke":{"color":"#f00","width":8,"style":style}}));
        assert!(rgb(&img, 64, 33)[1] < 100, "{style} 没画线");
        assert!(rgb(&img, gap, 33)[1] > 200, "{style} 没有间隔");
    }
    let outline = draw(json!({"mask":{"shape":"ellipse","w":0.5,"h":0.5},"mask_stroke":{"color":"#f00","width":8,"position":"outside"}}));
    assert_eq!(rgb(&outline, 46, 64), red);
    assert_eq!(rgb(&outline, 50, 64), white);
    assert_eq!(rgb(&outline, 46, 46), black);
    let faded = draw(json!({"fade":{"left":true,"bottom":true,"size":25}}));
    assert!((110..150).contains(&rgb(&faded, 40, 64)[0]));
    assert!(rgb(&faded, 40, 88)[0] < 80);
    assert_eq!(rgb(&faded, 94, 33), white);
    let inner = draw(json!({"inner_shadow":{"color":"#f00","x":8,"spread":4}}));
    assert_eq!(rgb(&inner, 37, 64), red);
    assert_eq!(rgb(&inner, 39, 64), white);
    assert_eq!(rgb(&inner, 31, 64), black);
    let shadow = draw(json!({"shadow":{"color":"#f00","x":12},"mask":{"shape":"ellipse","w":1.0,"h":1.0}}));
    assert_eq!(rgb(&shadow, 100, 64), red);
    assert_eq!(rgb(&shadow, 100, 36), black, "投影必须沿蒙版");
    let soft = draw(json!({"shadow":{"color":"#f00","x":12,"blur":6}}));
    assert!((60..180).contains(&rgb(&soft, 102, 64)[0]));
}

#[test]
fn clip_fill_and_glass_are_different() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let pixels = (0..128 * 64).flat_map(|i| if i % 128 < 64 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect::<Vec<_>>();
    let image = Image::from_rgba8(&gpu, 128, 64, &pixels, false);
    let mut draw = |fill: Value, glass: bool| {
        let l = core::Layer { source: core::Source::Image { path: "a.png".into() }, visual: serde_json::from_value(json!({"fill":fill})).unwrap(), ..Default::default() };
        let mut frame = Frame::new(128, 128).with(core_adapter::layer(&l, Source::Image(&image), [128.0; 2], None));
        if glass {
            let over = core::Layer { visual: serde_json::from_value(json!({"backdrop_blur":6,"transform":{"scale_x":0.5,"scale_y":0.5}})).unwrap(), ..Default::default() };
            frame.layers.push(core_adapter::layer(&over, Source::Solid([0.0; 4]), [128.0; 2], None));
        }
        c.render(&frame).unwrap();
        c.read_rgba().unwrap()
    };
    let plain = draw(Value::Null, false);
    assert_eq!(rgb(&plain, 10, 8), [0; 3]);
    let color = draw(json!({"type":"color","color":"#0f0"}), false);
    assert_eq!(rgb(&color, 10, 8), [0, 255, 0]);
    assert_eq!(rgb(&color, 10, 64), [255, 0, 0]);
    let cover = draw(json!({"type":"cover"}), false);
    assert_eq!(rgb(&cover, 10, 8), [255, 0, 0]);
    let blur = draw(json!({"type":"blur"}), false);
    assert!((150..215).contains(&rgb(&blur, 10, 8)[0]), "模糊铺底应压暗");
    assert!((80..180).contains(&rgb(&blur, 63, 8)[0]));
    assert_eq!(rgb(&blur, 63, 64), [255, 0, 0]);
    let glass = draw(json!({"type":"cover"}), true);
    assert!((80..180).contains(&rgb(&glass, 63, 64)[0]));
    assert_eq!(rgb(&glass, 63, 8), rgb(&cover, 63, 8), "背景模糊不能越过片段框");
    assert_eq!(draw(Value::Null, false), plain, "去掉背景要恢复原来的画面");

    for slot in 0..4 {
        let mut b = c.begin(128, 128, &Background::Color([0.0; 4]), 0).unwrap();
        b.layer(&Layer::new(Source::Image(&image), [256.0, 128.0], [64.0; 2]));
        let over = core::Layer { visual: serde_json::from_value(json!({"backdrop_blur":6,"transform":{"scale_x":0.5,"scale_y":0.5}})).unwrap(), ..Default::default() };
        let (t, v) = b.isolated(slot, &[core_adapter::layer(&over, Source::Solid([0.0; 4]), [128.0; 2], None)]);
        b.overlay(&t, &v, 1.0, BlendMode::Normal);
        b.finish();
        let expected = if slot == 2 { &cover } else { &glass };
        assert_eq!(rgb(&c.read_rgba().unwrap(), 63, 64), rgb(expected, 63, 64), "独立画布 {slot}");
    }

    let masked = core::Layer {
        source: core::Source::Image { path: "a.png".into() },
        visual: core::Visual { fill: Some(core::ClipFill::Blur), ..Default::default() },
        mosaic: vec![core::MaskRegion { x: 0.0, y: 0.0, w: 0.8, h: 1.0, oval: false }],
        mosaic_cell: 0.35,
        ..Default::default()
    };
    c.render(&Frame::new(128, 128).with(core_adapter::layer(&masked, Source::Image(&image), [128.0; 2], None))).unwrap();
    let protected = c.read_rgba().unwrap();
    assert!(rgb(&protected, 63, 8)[0] + 50 < rgb(&blur, 63, 8)[0], "打码没有作用在片段铺底上");
}
