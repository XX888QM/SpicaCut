
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const G: u8 = 150;
const W: u32 = 120;
const H: u32 = 200;

fn assert_flat(rgba: &[u8], what: &str) {
    let at = |x: u32, y: u32| rgba[((y * W + x) * 4) as usize];
    let mid = at(W / 2, H / 2);
    assert!(mid.abs_diff(G) <= 2, "{what}：中间 {mid}");
    for x in 0..W {
        for y in [0, 1, H - 2, H - 1] {
            assert!(at(x, y).abs_diff(mid) <= 2, "{what}：({x},{y}) 是 {}，中间 {mid}", at(x, y));
        }
    }
    for y in 0..H {
        for x in [0, 1, W - 2, W - 1] {
            assert!(at(x, y).abs_diff(mid) <= 2, "{what}：({x},{y}) 是 {}，中间 {mid}", at(x, y));
        }
    }
}

#[test]
fn blur_keeps_edges() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let g = G as f32 / 255.0;
    let full = || Layer::new(Source::Solid([g, g, g, 1.0]), [W as f32, H as f32], [W as f32 / 2.0, H as f32 / 2.0]);

    for sigma in [2.0, 9.0, 40.0] {
        let mut l = full();
        l.blur = sigma;
        c.render(&Frame::new(W, H).with(l)).unwrap();
        assert_flat(&c.read_rgba().unwrap(), &format!("整层模糊 σ={sigma}"));
    }
    let grey = Image::from_rgba8(&gpu, 64, 48, &[G, G, G, 255].repeat(64 * 48), true);
    let mut f = Frame::new(W, H);
    f.background = Background::Image { image: &grey, blur: 30.0, regions: Vec::new(), adjust: Adjust::default(), lut: None };
    c.render(&f).unwrap();
    assert_flat(&c.read_rgba().unwrap(), "模糊背景");
    for kind in [RegionKind::Blur(25.0), RegionKind::Mosaic(16.0)] {
        let mut l = full();
        l.regions.push(Region { rect: [0.0, 0.0, 1.0, 1.0], ellipse: false, feather: 0.0, kind });
        c.render(&Frame::new(W, H).with(l)).unwrap();
        assert_flat(&c.read_rgba().unwrap(), &format!("打码 {kind:?}"));
    }
}

#[test]
fn blurry_transitions_keep_edges() {
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    let mut skipped = 0;
    for kind in ["soft", "blur", "zoom-in", "zoom-out", "jolt", "through", "whirl", "rotate"] {
        let json = format!(
            r##"{{"version":1,"stage":{{"width":{W},"height":{H}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
              {{"id":"a","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"#969696"}}}},
              {{"id":"b","start":2000000,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"#969696"}},"transition":{{"kind":"{kind}","duration":800000}}}}]}}]}}"##
        );
        let p = core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"));
        let tr = yunxin_render_fx::transitions::find(kind).unwrap();
        for k in [0.15, 0.5, 0.85] {
            let t = 2_000_000 - 400_000 + (800_000.0 * k) as i64;
            r.render_at(&p, t, (W, H), &mut src).unwrap();
            let f = r.compositor().read_rgba().unwrap();
            let fr = yunxin_render_fx::transitions::frame(tr, k as f32);
            let covers = |s: &yunxin_render_fx::LayerState| !s.visible || (s.scale >= 1.0 && s.rotate.abs() < 1e-3 && s.tx == 0.0 && s.ty == 0.0);
            if covers(&fr.a) && covers(&fr.b) && (fr.a.visible && fr.a.opacity >= 0.999 || fr.b.visible && fr.b.opacity >= 0.999) {
                assert_flat(&f, &format!("转场 {kind} 进度 {k}"));
            } else {
                skipped += 1;
            }
        }
    }
    assert!(skipped <= 18, "查到的太少：24 个里跳过 {skipped}");
}
