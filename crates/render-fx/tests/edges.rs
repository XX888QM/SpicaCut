
use yunxin_render_fx::{anims, effects, gpu::Gpu, transitions, EffectParams, FxRenderer, LayerState};

const G: u8 = 150;
const W: u32 = 120;
const H: u32 = 200;

fn assert_flat(rgba: &[u8], what: &str) {
    let at = |x: u32, y: u32| rgba[((y * W + x) * 4) as usize];
    let mid = at(W / 2, H / 2);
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

fn assert_rows_flat(rgba: &[u8], what: &str) {
    let at = |x: u32, y: u32| rgba[((y * W + x) * 4) as usize];
    for y in 0..H {
        let mid = at(W / 2, y);
        for x in [0, 1, W - 2, W - 1] {
            assert!(at(x, y).abs_diff(mid) <= 2, "{what}：({x},{y}) 是 {}，这一行中间 {mid}", at(x, y));
        }
    }
}

fn covers(s: &LayerState) -> bool {
    !s.visible || (s.scale >= 1.0 && s.rotate.abs() < 1e-3 && s.rotate_y.abs() < 1e-3 && s.tx == 0.0 && s.ty == 0.0 && s.clip == yunxin_render_fx::Clip::None)
}

#[test]
fn blur_and_shift_keep_edges() {
    let Ok(gpu) = Gpu::new() else { return eprintln!("没有 GPU，跳过") };
    let fx = FxRenderer::new(&gpu.device, yunxin_render_fx::gpu::FORMAT);
    let grey = gpu.upload(W, H, &[G, G, G, 255].repeat((W * H) as usize));
    let v = grey.create_view(&Default::default());
    let draw = |f: &dyn Fn(&mut wgpu::CommandEncoder, &wgpu::TextureView)| {
        let target = gpu.texture(W, H);
        let tv = target.create_view(&Default::default());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        f(&mut enc, &tv);
        gpu.queue.submit([enc.finish()]);
        gpu.download(&target)
    };
    let mut checked = 0;

    for sigma in [2.0, 9.0, 40.0] {
        let s = LayerState { blur: sigma, ..Default::default() };
        assert_flat(&draw(&|enc, o| fx.layer(enc, &s, &v, o, (W, H))), &format!("整层模糊 σ={sigma}"));
    }
    for a in anims::ANIMS {
        for k in [0.2, 0.5, 0.8] {
            let s = a.motion.at(k);
            if s.blur > 0.0 && covers(&s) {
                assert_flat(&draw(&|enc, o| fx.layer(enc, &s, &v, o, (W, H))), &format!("动画 {} {k}", a.id));
                checked += 1;
            }
        }
    }
    for tr in transitions::TRANSITIONS.iter().filter(|t| !matches!(t.kind, transitions::Kind::Page(_) | transitions::Kind::Special(9 | 11))) {
        for k in [0.15, 0.5, 0.85] {
            let f = transitions::frame(tr, k);
            let opaque = (f.a.visible && f.a.opacity >= 0.999 && covers(&f.a)) || (f.b.visible && f.b.opacity >= 0.999 && covers(&f.b));
            if covers(&f.a) && covers(&f.b) && opaque {
                let img = draw(&|enc, o| fx.transition(enc, tr, k, 0, &v, &v, o, (W, H)));
                let what = format!("转场 {} 进度 {k}", tr.id);
                if tr.id == "glitch-rgb" { assert_rows_flat(&img, &what) } else { assert_flat(&img, &what) }
                checked += 1;
            }
        }
    }
    for e in effects::EFFECTS.iter().filter(|e| e.distort && e.id != "vignette-pulse") {
        for t in [0.3, 1.1, 2.7] {
            assert_flat(&draw(&|enc, o| fx.effect(enc, e, t, &EffectParams::default(), None, &v, o, (W, H))), &format!("特效 {} {t}s", e.id));
            checked += 1;
        }
    }
    assert!(checked > 20, "查得太少：{checked}");
}
