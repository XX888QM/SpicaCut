
use yunxin_render_fx::{anims, effects, filters, gpu::Gpu, transitions, EffectParams, FxRenderer, Grade, LayerState};

const N: u32 = 64;

fn picture(seed: u32) -> Vec<u8> {
    let mut v = Vec::new();
    for y in 0..N {
        for x in 0..N {
            v.extend_from_slice(&[(x * 4) as u8, (y * 4) as u8, (((x / 8 + y / 8 + seed) % 2) * 200 + 30) as u8, 255]);
        }
    }
    v
}

struct T {
    gpu: Gpu,
    fx: FxRenderer,
}

impl T {
    fn new() -> Option<T> {
        let gpu = Gpu::new().map_err(|e| eprintln!("跳过：{e}")).ok()?;
        let fx = FxRenderer::new(&gpu.device, yunxin_render_fx::gpu::FORMAT);
        Some(T { gpu, fx })
    }
    fn draw(&self, f: impl FnOnce(&FxRenderer, &mut wgpu::CommandEncoder, &wgpu::TextureView)) -> Vec<u8> {
        let target = self.gpu.texture(N, N);
        let view = target.create_view(&Default::default());
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        f(&self.fx, &mut enc, &view);
        self.gpu.queue.submit([enc.finish()]);
        self.gpu.download(&target)
    }
}

fn max_diff(a: &[u8], b: &[u8]) -> u8 {
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

#[test]
fn transitions_start_at_a_and_end_at_b() {
    let Some(t) = T::new() else { return };
    let (pa, pb) = (picture(0), picture(1));
    let (ta, tb) = (t.gpu.upload(N, N, &pa), t.gpu.upload(N, N, &pb));
    let (va, vb) = (ta.create_view(&Default::default()), tb.create_view(&Default::default()));
    for tr in transitions::TRANSITIONS {
        let at = |p| t.draw(|fx, enc, v| fx.transition(enc, tr, p, 0, &va, &vb, v, (N, N)));
        assert!(max_diff(&at(0.0), &pa) <= 2, "{} 开头不是前一个镜头", tr.id);
        assert!(max_diff(&at(1.0), &pb) <= 2, "{} 结尾不是后一个镜头", tr.id);
        let mid = at(0.5);
        assert!(max_diff(&mid, &pa) > 10 || max_diff(&mid, &pb) > 10, "{} 中间没动静", tr.id);
    }
}

#[test]
fn layer_clip_endpoints_on_a_wide_frame() {
    use yunxin_render_fx::Clip;
    let Some(t) = T::new() else { return };
    let (w, h) = (117, 39);
    let input = t.gpu.upload(w, h, &vec![255; (4 * w * h) as usize]);
    let view = input.create_view(&Default::default());
    let target = t.gpu.texture(w, h);
    let output = target.create_view(&Default::default());
    for (clip, clip_k, want) in [(Clip::Star, 2.6, 255), (Clip::Blinds, 0.0, 0), (Clip::Doors, 0.0, 0)] {
        let mut enc = t.gpu.device.create_command_encoder(&Default::default());
        t.fx.layer(&mut enc, &LayerState { clip, clip_k, ..Default::default() }, &view, &output, (w, h));
        t.gpu.queue.submit([enc.finish()]);
        assert!(t.gpu.download(&target).iter().all(|x| *x == want), "{clip:?} k={clip_k}");
    }
}

#[test]
fn effects_are_deterministic_and_respect_intensity() {
    let Some(t) = T::new() else { return };
    let p = picture(0);
    let tex = t.gpu.upload(N, N, &p);
    let v = tex.create_view(&Default::default());
    for e in effects::EFFECTS {
        let shot = |time: f32, params: EffectParams| t.draw(|fx, enc, out| fx.effect(enc, e, time, &params, None, &v, out, (N, N)));
        let a = shot(1.37, EffectParams::default());
        assert_eq!(a, shot(1.37, EffectParams::default()), "{} 同一时刻两次不一样", e.id);
        let off = shot(1.37, EffectParams { intensity: 0.0, ..Default::default() });
        assert!(max_diff(&off, &p) <= 1, "{} 强度 0 还改了画面", e.id);
    }
    let snow = effects::find("snow").unwrap();
    let s0 = t.draw(|fx, enc, out| fx.effect(enc, snow, 2.0, &EffectParams::default(), None, &v, out, (N, N)));
    let s1 = t.draw(|fx, enc, out| fx.effect(enc, snow, 2.0, &EffectParams { seed: 5, ..Default::default() }, None, &v, out, (N, N)));
    assert_ne!(s0, s1);
}

#[test]
fn gpu_grade_matches_cpu() {
    let Some(t) = T::new() else { return };
    let p = picture(0);
    let tex = t.gpu.upload(N, N, &p);
    let v = tex.create_view(&Default::default());
    let grades = filters::FILTERS.iter().map(|f| Grade::filter(f, 0.8)).chain(filters::LOOKS.iter().map(|l| Grade::look(l, 1.0)));
    for g in grades {
        let out = t.draw(|fx, enc, o| fx.grade(enc, &g, &v, o, (N, N)));
        for (src, dst) in p.chunks(4).zip(out.chunks(4)) {
            let want = g.apply([src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0]);
            for c in 0..3 {
                assert!((want[c] * 255.0 - dst[c] as f32).abs() <= 2.0, "{:?} {:?} {:?}", src, dst, want);
            }
        }
    }
}

#[test]
fn still_layer_is_untouched_and_anims_move() {
    let Some(t) = T::new() else { return };
    let p = picture(0);
    let tex = t.gpu.upload(N, N, &p);
    let v = tex.create_view(&Default::default());
    let same = t.draw(|fx, enc, o| fx.layer(enc, &LayerState::default(), &v, o, (N, N)));
    assert!(max_diff(&same, &p) <= 1);
    for a in anims::ANIMS {
        let s = a.motion.at(0.5);
        let out = t.draw(|fx, enc, o| fx.layer(enc, &s, &v, o, (N, N)));
        assert!(out.chunks(4).all(|px| px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]), "{} 不是预乘", a.id);
    }
    let mut enc = t.gpu.device.create_command_encoder(&Default::default());
    let target = t.gpu.texture(N, N);
    let tv = target.create_view(&Default::default());
    assert!(t.fx.filter_named(&mut enc, "look-cinema", 1.0, 0.5, &v, &tv, (N, N)));
    assert!(t.fx.filter_named(&mut enc, "filters/yx-cream", 1.0, 0.0, &v, &tv, (N, N)));
    assert!(!t.fx.filter_named(&mut enc, "没有这个", 1.0, 0.0, &v, &tv, (N, N)));
    t.gpu.queue.submit([enc.finish()]);
}
