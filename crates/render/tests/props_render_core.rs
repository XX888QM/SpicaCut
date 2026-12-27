
use yunxin_core as core;
use yunxin_render::core_adapter;
use yunxin_render::css_filter;
use yunxin_render::grading::Grading;
use yunxin_render::reshape::{self, Reshape};
use yunxin_render::*;
use yunxin_render_text::FontLib;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() >> 11) as f32 / (1u64 << 53) as f32 * (hi - lo)
    }
    fn d(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next() >> 11) as f64 / (1u64 << 53) as f64 * (hi - lo)
    }
}

fn gpu() -> Option<Gpu> {
    Gpu::new().map_err(|e| eprintln!("没有 GPU，跳过：{e}")).ok()
}

fn to8(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 255.0).round()
}

fn paint(c: &mut Compositor, w: u32, h: u32, bg: [f32; 4], layers: Vec<Layer>) -> Vec<u8> {
    let mut f = Frame::new(w, h);
    f.background = Background::Color(bg);
    f.layers = layers;
    c.render(&f).unwrap();
    c.read_rgba().unwrap()
}

fn solid_full(w: u32, h: u32, color: [f32; 4]) -> Layer<'static> {
    Layer::new(Source::Solid(color), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0])
}

fn px(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2], img[i + 3]]
}

#[test]
fn opacity_is_linear_and_zero_draws_nothing() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (6, 4);
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed);
        let bg = [r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0), 1.0];
        let fg = [r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0), if seed % 3 == 0 { r.f(0.0, 1.0) } else { 1.0 }];
        let o = match seed % 7 {
            0 => 0.0,
            1 => 1.0,
            _ => r.f(0.0, 1.0),
        };
        let mut l = solid_full(w, h, fg);
        l.opacity = o;
        let img = paint(&mut c, w, h, bg, vec![l]);
        let k = o * fg[3];
        for ch in 0..3 {
            let want = to8(bg[ch] * (1.0 - k) + fg[ch] * k);
            let got = img[ch] as f32;
            assert!((got - want).abs() <= 2.5, "seed {seed}：底 {bg:?} 层 {fg:?} 不透明度 {o}：通道 {ch} 想要 {want} 实得 {got}");
        }
        if o == 0.0 {
            for ch in 0..3 {
                assert!(img[ch].abs_diff(to8(bg[ch]) as u8) <= 1, "seed {seed}：不透明度 0 还是动了底 {bg:?} → {:?}", &img[..3]);
            }
        }
        assert_eq!(img[3], 255, "seed {seed}：不透明底上叠完 alpha 不是 255");
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    let mut o = c;
    if n < 0.0 {
        o = o.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 {
        o = o.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    o
}
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color(c.map(|v| v + d))
}
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|a, b| c[*a].total_cmp(&c[*b]));
    let (mn, md, mx) = (idx[0], idx[1], idx[2]);
    let mut o = [0.0; 3];
    if c[mx] > c[mn] {
        o[md] = (c[md] - c[mn]) * s / (c[mx] - c[mn]);
        o[mx] = s;
    }
    o
}

fn blend_ref(mode: BlendMode, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
    let sep = |f: &dyn Fn(f32, f32) -> f32| [f(cb[0], cs[0]), f(cb[1], cs[1]), f(cb[2], cs[2])];
    let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { let s2 = 2.0 * s - 1.0; b + s2 - b * s2 };
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => sep(&|b, s| b * s),
        BlendMode::Screen => sep(&|b, s| b + s - b * s),
        BlendMode::Overlay => sep(&|b, s| hard(s, b)),
        BlendMode::Darken => sep(&|b, s| b.min(s)),
        BlendMode::Lighten => sep(&|b, s| b.max(s)),
        BlendMode::ColorDodge => sep(&|b, s| if b == 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) }),
        BlendMode::ColorBurn => sep(&|b, s| if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) }),
        BlendMode::HardLight => sep(&|b, s| hard(b, s)),
        BlendMode::SoftLight => sep(&|b, s| {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }),
        BlendMode::Difference => sep(&|b, s| (b - s).abs()),
        BlendMode::Exclusion => sep(&|b, s| b + s - 2.0 * b * s),
        BlendMode::Add => sep(&|b, s| (b + s).min(1.0)),
        BlendMode::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        BlendMode::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        BlendMode::Color => set_lum(cs, lum(cb)),
        BlendMode::Luminosity => set_lum(cb, lum(cs)),
    }
}

const ALL_BLENDS: [BlendMode; 17] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::HardLight,
    BlendMode::SoftLight,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Add,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
];

#[test]
fn blend_modes_match_the_w3c_formulas() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (4, 4);
    let mut worst = 0f32;
    for mode in ALL_BLENDS {
        for seed in 1..=30u64 {
            let mut r = Rng::new(seed * 31 + mode as u64);
            let cb = [r.f(0.1, 0.9), r.f(0.1, 0.9), r.f(0.1, 0.9)];
            let cs = [r.f(0.1, 0.9), r.f(0.1, 0.9), r.f(0.1, 0.9)];
            let o = if seed % 4 == 0 { 1.0 } else { r.f(0.2, 1.0) };
            let mut l = solid_full(w, h, [cs[0], cs[1], cs[2], 1.0]);
            l.blend = mode;
            l.opacity = o;
            let img = paint(&mut c, w, h, [cb[0], cb[1], cb[2], 1.0], vec![l]);
            let b = blend_ref(mode, cb, cs);
            for ch in 0..3 {
                let want = if mode == BlendMode::Add { to8(cb[ch] + o * cs[ch]) } else { to8(cb[ch] * (1.0 - o) + b[ch] * o) };
                let got = img[ch] as f32;
                worst = worst.max((got - want).abs());
                assert!((got - want).abs() <= 4.0, "{mode:?} seed {seed}：下层 {cb:?} 上层 {cs:?} 不透明度 {o}：通道 {ch} 公式 {want} 实得 {got}");
            }
        }
    }
    eprintln!("混合模式和公式最多差 {worst}");
}

#[derive(Clone, Copy)]
struct Geo {
    size: [f32; 2],
    center: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    anchor: [f32; 2],
    flip: [bool; 2],
    crop: [f32; 4],
    radius: f32,
}

fn to_box(g: &Geo, p: [f32; 2]) -> [f32; 2] {
    let u = [p[0] - g.center[0] - g.anchor[0], p[1] - g.center[1] - g.anchor[1]];
    let (s, c) = g.rotation.to_radians().sin_cos();
    let rot = [c * u[0] + s * u[1], -s * u[0] + c * u[1]];
    let sc = [rot[0] / g.scale[0], rot[1] / g.scale[1]];
    let q = [g.anchor[0] + sc[0], g.anchor[1] + sc[1]];
    [if g.flip[0] { -q[0] } else { q[0] }, if g.flip[1] { -q[1] } else { q[1] }]
}

fn inside(g: &Geo, q: [f32; 2]) -> bool {
    let (hx, hy) = (g.size[0] / 2.0, g.size[1] / 2.0);
    let (x0, y0, x1, y1) = (-hx + g.crop[0] * g.size[0], -hy + g.crop[1] * g.size[1], hx - g.crop[2] * g.size[0], hy - g.crop[3] * g.size[1]);
    if q[0] < x0 || q[0] > x1 || q[1] < y0 || q[1] > y1 {
        return false;
    }
    if g.radius > 0.0 {
        let rr = (g.radius * g.size[0].min(g.size[1])).min(hx.min(hy));
        let (dx, dy) = ((q[0].abs() - (hx - rr)).max(0.0), (q[1].abs() - (hy - rr)).max(0.0));
        return dx * dx + dy * dy <= rr * rr;
    }
    true
}

fn compare_shape(img: &[u8], w: u32, h: u32, g: &Geo, margin: f32, level: f32) -> (u32, Vec<String>) {
    let margin = margin * (1.0 / g.scale[0].min(g.scale[1])).max(1.0);
    let mut checked = 0;
    let mut bad = Vec::new();
    let offs: Vec<f32> = (0..5).map(|i| -margin + margin * 0.5 * i as f32).collect();
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut ins = 0;
            let mut tot = 0;
            for dy in &offs {
                for dx in &offs {
                    tot += 1;
                    ins += inside(g, to_box(g, [cx + dx, cy + dy])) as i32;
                }
            }
            if ins != 0 && ins != tot {
                continue;
            }
            checked += 1;
            let v = px(img, w, x, y)[0];
            let want_in = ins == tot;
            if (want_in && (v as f32 - level).abs() > 4.0) || (!want_in && v > 5) {
                bad.push(format!("({x},{y}) 公式说{}里面，画出来 {v}", if want_in { "在" } else { "不在" }));
            }
        }
    }
    (checked, bad)
}

fn random_geo(r: &mut Rng, w: u32, h: u32) -> Geo {
    let size = [r.f(8.0, w as f32), r.f(8.0, h as f32)];
    Geo {
        size,
        center: [r.f(0.2 * w as f32, 0.8 * w as f32), r.f(0.2 * h as f32, 0.8 * h as f32)],
        scale: [r.f(0.3, 1.6), r.f(0.3, 1.6)],
        rotation: if r.range(0, 3) == 0 { 0.0 } else { r.f(-190.0, 190.0) },
        anchor: [r.f(-20.0, 20.0), r.f(-20.0, 20.0)],
        flip: [r.range(0, 1) == 1, r.range(0, 1) == 1],
        crop: [0.0; 4],
        radius: 0.0,
    }
}

fn layer_of(g: &Geo) -> Layer<'static> {
    let mut l = Layer::new(Source::Solid([1.0, 1.0, 1.0, 1.0]), g.size, g.center);
    l.scale = g.scale;
    l.rotation = g.rotation;
    l.anchor = g.anchor;
    l.flip_h = g.flip[0];
    l.flip_v = g.flip[1];
    l.crop = g.crop;
    l.corner_radius = g.radius;
    l
}

#[test]
fn transform_footprint_matches_the_geometry() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (72, 56);
    let (mut checked, mut seen_in, mut seen_out) = (0, 0, 0);
    for seed in 1..=250u64 {
        let mut r = Rng::new(seed);
        let g = random_geo(&mut r, w, h);
        let img = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![layer_of(&g)]);
        let (n, bad) = compare_shape(&img, w, h, &g, 1.5, 255.0);
        checked += n;
        assert!(bad.is_empty(), "seed {seed}：框 {:?} 中心 {:?} 缩放 {:?} 旋转 {} 锚点 {:?} 镜像 {:?}：{} 个像素不对，例如 {:?}", g.size, g.center, g.scale, g.rotation, g.anchor, g.flip, bad.len(), &bad[..bad.len().min(3)]);
        seen_in += img.chunks(4).filter(|p| p[0] > 250).count();
        seen_out += img.chunks(4).filter(|p| p[0] < 5).count();
    }
    assert!(checked > 250 * 72 * 56 / 2 && seen_in > 20_000 && seen_out > 20_000, "查得太少：{checked} {seen_in} {seen_out}");
}

#[test]
fn crop_hides_exactly_the_cropped_part() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (72, 56);
    let mut empties = 0;
    for seed in 1..=250u64 {
        let mut r = Rng::new(seed + 7000);
        let mut g = random_geo(&mut r, w, h);
        g.flip = [false, false];
        g.crop = [r.f(0.0, 0.6), r.f(0.0, 0.6), r.f(0.0, 0.6), r.f(0.0, 0.6)];
        let aa = 1.0 / g.scale[0].min(g.scale[1]);
        if (1.0 - g.crop[0] - g.crop[2]) * g.size[0] < 3.0 * aa {
            g.crop[2] = 1.0 - g.crop[0] + 4.0 * aa / g.size[0];
        }
        if (1.0 - g.crop[1] - g.crop[3]) * g.size[1] < 3.0 * aa {
            g.crop[3] = 1.0 - g.crop[1] + 4.0 * aa / g.size[1];
        }
        if seed % 5 == 0 {
            g.crop[0] = r.f(0.5, 1.0);
            g.crop[2] = 1.0 - g.crop[0] + 4.0 * aa / g.size[0] + r.f(0.0, 0.3);
            empties += 1;
        }
        let img = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![layer_of(&g)]);
        let (_, bad) = compare_shape(&img, w, h, &g, 1.5, 255.0);
        assert!(bad.is_empty(), "seed {seed}：框 {:?} 中心 {:?} 缩放 {:?} 旋转 {} 裁剪 {:?}：{} 个像素不对，例如 {:?}", g.size, g.center, g.scale, g.rotation, g.crop, bad.len(), &bad[..bad.len().min(3)]);
        if g.crop[0] + g.crop[2] >= 1.0 {
            assert!(img.chunks(4).all(|p| p[0] < 5), "seed {seed}：裁剪 {:?} 左右加起来 ≥ 1，应该全黑", g.crop);
        }
    }
    assert!(empties >= 40);
}

#[test]
fn a_hairline_sliver_left_by_crop_is_not_drawn_brighter_than_its_area() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (40, 40);
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let width_px = r.f(-0.2, 0.2);
        let size = [r.f(20.0, 30.0), r.f(20.0, 30.0)];
        let keep = width_px / size[0];
        let left = r.f(0.1, 0.6);
        let mut g = Geo { size, center: [20.3, 20.7], scale: [1.0, 1.0], rotation: 0.0, anchor: [0.0, 0.0], flip: [false, false], crop: [left, 0.0, 1.0 - left - keep, 0.0], radius: 0.0 };
        g.crop[2] = 1.0 - left - keep;
        let img = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![layer_of(&g)]);
        let mass: f32 = img.chunks(4).map(|p| p[0] as f32 / 255.0).sum();
        let area = width_px.max(0.0) * size[1];
        assert!(mass >= area * 0.875 - 0.05, "seed {seed}：面积 {area:.2}，总亮度 {mass:.2}");
        assert!(mass <= area * 1.125 + 0.05, "seed {seed}：缝宽 {width_px} 像素、高 {} 像素，真实面积 {area:.2}，画出来亮度总量 {mass:.2}", size[1]);
    }
    for axis in 0..2 {
        for width in [0.0, 0.125, 0.875] {
            let mut l = Layer::new(Source::Solid([1.0; 4]), [20.0; 2], [20.5; 2]);
            l.scale = [0.75; 2];
            l.scale[axis] = 1.5;
            l.crop[axis] = 0.5 - width / 60.0;
            l.crop[axis + 2] = l.crop[axis];
            let img = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![l]);
            let mass: f32 = img.chunks(4).map(|p| p[0] as f32 / 255.0).sum();
            assert!((mass - width * 15.0).abs() < 0.04, "axis={axis} width={width} mass={mass}");
        }
    }
    for center in [[20.0, 20.5], [20.5, 20.5]] {
        for rotation in [45.0, -45.0, 30.0, 75.0, 89.999] {
            let mut l = Layer::new(Source::Solid([1.0; 4]), [20.0; 2], center);
            l.rotation = rotation;
            l.crop = [0.5 - 0.125 / 40.0, 0.0, 0.5 - 0.125 / 40.0, 0.0];
            let img = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![l]);
            let mass: f32 = img.chunks(4).map(|p| p[0] as f32 / 255.0).sum();
            assert!((mass - 2.5).abs() < 0.1, "center={center:?} rotation={rotation} mass={mass}");
        }
    }
}

#[test]
fn corner_radius_cuts_exactly_the_rounded_rectangle() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (72, 56);
    for seed in 1..=250u64 {
        let mut r = Rng::new(seed + 9000);
        let mut g = random_geo(&mut r, w, h);
        g.flip = [false, false];
        let s = r.f(0.5, 1.5);
        g.scale = [s, s];
        g.radius = if seed % 6 == 0 { 0.5 } else { r.f(0.0, 0.5) };
        let img = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![layer_of(&g)]);
        let (_, bad) = compare_shape(&img, w, h, &g, 2.0, 255.0);
        assert!(bad.is_empty(), "seed {seed}：框 {:?} 缩放 {s} 旋转 {} 圆角 {}：{} 个像素不对，例如 {:?}", g.size, g.rotation, g.radius, bad.len(), &bad[..bad.len().min(3)]);
    }
}

fn assert_flat(img: &[u8], w: u32, h: u32, want: [u8; 3], why: &str) {
    for y in 0..h {
        for x in 0..w {
            let p = px(img, w, x, y);
            for ch in 0..3 {
                assert!(p[ch].abs_diff(want[ch]) <= 2, "{why}：({x},{y}) 通道 {ch} 是 {}，应该是 {}", p[ch], want[ch]);
            }
        }
    }
}

#[test]
fn blur_of_a_flat_fill_never_darkens_any_pixel() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    for seed in 1..=70u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(16, 90) as u32, r.range(16, 90) as u32);
        let col = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
        let f = col.map(|v| v as f32 / 255.0);
        let sigma = if seed % 4 == 0 { r.f(40.0, 90.0) } else { r.f(0.0, 40.0) };
        let why = format!("seed {seed} {w}×{h} 颜色 {col:?} σ={sigma}");
        let mut l = solid_full(w, h, [f[0], f[1], f[2], 1.0]);
        l.blur = sigma;
        assert_flat(&paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![l]), w, h, col, &format!("{why} 整层模糊"));
        let data: Vec<u8> = [col[0], col[1], col[2], 255].repeat(16 * 12);
        let img = Image::from_rgba8(&gpu, 16, 12, &data, true);
        let mut fr = Frame::new(w, h);
        fr.background = Background::Image { image: &img, blur: sigma, regions: Vec::new(), adjust: Adjust::default(), lut: None };
        c.render(&fr).unwrap();
        assert_flat(&c.read_rgba().unwrap(), w, h, col, &format!("{why} 模糊背景"));
        for kind in [RegionKind::Blur(sigma.max(1.0)), RegionKind::Mosaic(r.f(2.0, 40.0))] {
            let mut l = solid_full(w, h, [f[0], f[1], f[2], 1.0]);
            l.regions.push(Region { rect: [0.0, 0.0, 1.0, 1.0], ellipse: false, feather: 0.0, kind });
            assert_flat(&paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![l]), w, h, col, &format!("{why} 打码 {kind:?}"));
        }
    }
}

#[test]
fn every_core_adjust_field_reaches_the_compositor_layer() {
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed);
        let k = if seed % 4 == 0 { 1.0 } else { r.f(0.25, 4.0) };
        let mut l = core::Layer::default();
        let a = &mut l.visual.adjust;
        let vals: Vec<f64> = (0..14).map(|_| r.d(-1.0, 1.0)).collect();
        a.brightness = vals[0];
        a.contrast = vals[1];
        a.saturation = vals[2];
        a.exposure = vals[3];
        a.highlights = vals[4];
        a.shadows = vals[5];
        a.temperature = vals[6];
        a.tint = vals[7];
        a.sharpen = vals[8];
        a.vignette = vals[9];
        a.grain = vals[10];
        a.hue = r.d(-360.0, 360.0);
        a.grayscale = vals[11];
        a.invert = vals[12];
        a.blur = r.d(-5.0, 60.0);
        a.glow = r.d(-5.0, 60.0);
        let (hue, blur, glow) = (a.hue, a.blur, a.glow);
        let out = core_adapter::layer_scaled(&l, Source::Solid([0.5; 4]), [100.0, 100.0], k, None);
        let ad = out.adjust;
        let got = [ad.brightness, ad.contrast, ad.saturation, ad.exposure, ad.highlights, ad.shadows, ad.temperature, ad.tint, ad.sharpen, ad.vignette, ad.grain, ad.grayscale, ad.invert];
        for i in 0..13 {
            assert_eq!(got[i], vals[i] as f32, "seed {seed}：调节第 {i} 项没原样带过去");
        }
        assert_eq!(ad.hue, hue as f32, "seed {seed}：色相");
        assert_eq!(out.blur, blur.max(0.0) as f32 * k, "seed {seed}：模糊 {blur} k={k}");
        assert_eq!(out.glow, glow.max(0.0) as f32 * k, "seed {seed}：发光 {glow} k={k}");
    }
}

#[test]
fn hue_grayscale_invert_match_the_css_filter_formulas() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut moved = 0;
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let col = [r.f(0.05, 0.95), r.f(0.05, 0.95), r.f(0.05, 0.95)];
        let (name, v) = match seed % 3 {
            0 => ("hue-rotate", r.f(-540.0, 540.0)),
            1 => ("grayscale", r.f(0.0, 1.0)),
            _ => ("invert", r.f(0.0, 1.0)),
        };
        let mut l = solid_full(4, 4, [col[0], col[1], col[2], 1.0]);
        match name {
            "hue-rotate" => l.adjust.hue = v,
            "grayscale" => l.adjust.grayscale = v,
            _ => l.adjust.invert = v,
        }
        let img = paint(&mut c, 4, 4, [0.0, 0.0, 0.0, 1.0], vec![l]);
        let want = css_filter::apply(&[(name.to_string(), v as f64)], col.map(|x| x as f64));
        for ch in 0..3 {
            let (w8, g8) = (to8(want[ch] as f32), img[ch] as f32);
            assert!((w8 - g8).abs() <= 4.0, "seed {seed}：{name}({v}) 在 {col:?}：公式 {want:?} 通道 {ch} 想要 {w8} 实得 {g8}");
        }
        if (0..3).any(|ch| (to8(col[ch]) - img[ch] as f32).abs() > 6.0) {
            moved += 1;
        }
    }
    assert!(moved > 150, "画出来跟没调一样的太多：只有 {moved} 组真的变了");
}

fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    y.copysign(x)
}

#[test]
fn layer_blur_is_a_gaussian_edge() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (128u32, 8u32);
    let mut data = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            let v = if x < w / 2 { 0 } else { 255 };
            data.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let img = Image::from_rgba8(&gpu, w, h, &data, true);
    let phi = |z: f32| 0.5 * (1.0 + erf(z / std::f32::consts::SQRT_2));
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let sigma = r.f(2.0, 14.0);
        let mut l = Layer::new(Source::Image(&img), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
        l.blur = sigma;
        let out = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![l]);
        for x in (0..w).step_by(3) {
            let d = x as f32 + 0.5 - (w / 2) as f32;
            let want = 255.0 * phi(d / sigma);
            let got = px(&out, w, x, h / 2)[0] as f32;
            assert!((got - want).abs() <= 14.0, "seed {seed} σ={sigma}：x={x}（离分界 {d}）想要 {want:.0} 实得 {got}");
        }
        if sigma * 4.0 < 64.0 {
            assert!(px(&out, w, w - 1, h / 2)[0] >= 250, "seed {seed} σ={sigma}：最右一格被压暗成 {}", px(&out, w, w - 1, h / 2)[0]);
            assert!(px(&out, w, 0, h / 2)[0] <= 5);
        }
    }
}

#[test]
fn glow_only_adds_light_near_highlights() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (w, h) = (96u32, 64u32);
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let (bx0, by0) = (r.range(8, 40) as u32, r.range(8, 30) as u32);
        let (bx1, by1) = (bx0 + r.range(10, 30) as u32, by0 + r.range(8, 20) as u32);
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let v = if (bx0..bx1).contains(&x) && (by0..by1).contains(&y) { 255 } else { 40 };
                data.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let img = Image::from_rgba8(&gpu, w, h, &data, true);
        let sigma = r.f(2.0, 6.0);
        let mk = |glow: f32| {
            let mut l = Layer::new(Source::Image(&img), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
            l.glow = glow;
            l
        };
        let base = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![mk(0.0)]);
        let lit = paint(&mut c, w, h, [0.0, 0.0, 0.0, 1.0], vec![mk(sigma)]);
        let mut lifted = 0;
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (px(&base, w, x, y)[0] as i32, px(&lit, w, x, y)[0] as i32);
                assert!(b >= a - 1, "seed {seed} σ={sigma}：({x},{y}) 发光后变暗 {a} → {b}");
                let dx = (bx0 as f32 - x as f32).max(x as f32 - (bx1 - 1) as f32).max(0.0);
                let dy = (by0 as f32 - y as f32).max(y as f32 - (by1 - 1) as f32).max(0.0);
                let dist = dx.hypot(dy);
                if dist > 5.0 * sigma + 2.0 {
                    assert!((b - a).abs() <= 1, "seed {seed} σ={sigma}：({x},{y}) 离亮区 {dist:.0} 像素还变了 {a} → {b}");
                }
                if dist > 0.0 && dist < sigma && b > a + 3 {
                    lifted += 1;
                }
            }
        }
        assert!(lifted > 5, "seed {seed} σ={sigma}：亮区旁边没亮起来（{lifted}）");
    }
}

#[test]
fn blur_fill_keeps_a_floor_and_carries_the_main_clips_mask() {
    let Some(gpu) = gpu() else { return };
    let img = Image::from_rgba8(&gpu, 16, 9, &[10u8, 20, 30, 255].repeat(16 * 9), true);
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let stage = [r.f(16.0, 4000.0), r.f(16.0, 4000.0)];
        let amount = match seed % 6 {
            0 => 0.0,
            1 => 1.0,
            2 => r.d(-2.0, 0.0),
            3 => r.d(1.0, 5.0),
            _ => r.d(0.0, 1.0),
        };
        let n = r.range(0, 5) as usize;
        let mut main = core::Layer::default();
        main.mosaic_cell = if seed % 5 == 0 { 0.0 } else { r.d(0.001, 0.5) };
        main.mosaic = (0..n).map(|_| core::MaskRegion { x: r.d(0.0, 1.0), y: r.d(0.0, 1.0), w: r.d(0.0, 1.0), h: r.d(0.0, 1.0), oval: r.range(0, 1) == 1 }).collect();
        let bg = core_adapter::background(&core::Background::Blur { amount }, stage, Some(&img), Some(&main), None);
        let Background::Image { blur, regions, .. } = bg else { panic!("seed {seed}：模糊背景没出图") };
        let want = (amount as f32).clamp(core_adapter::MIN_FILL_BLUR, 1.0) * stage[0].min(stage[1]) * 0.05;
        assert!((blur - want).abs() <= 1e-3 * want.max(1.0), "seed {seed}：amount={amount} 舞台 {stage:?} σ 想要 {want} 实得 {blur}");
        assert!(blur >= core_adapter::MIN_FILL_BLUR * stage[0].min(stage[1]) * 0.05 - 1e-3, "seed {seed}：σ {blur} 低于下限");
        if main.mosaic_cell <= 0.0 {
            assert!(regions.is_empty(), "seed {seed}：格子 ≤ 0 还给了 {} 个打码区域", regions.len());
        } else {
            assert_eq!(regions.len(), n, "seed {seed}：打码框 {n} 个，铺底里 {} 个", regions.len());
            let cover_w = 16.0 * (stage[0] / 16.0).max(stage[1] / 9.0);
            for (reg, m) in regions.iter().zip(&main.mosaic) {
                assert_eq!(reg.rect, [m.x as f32, m.y as f32, m.w as f32, m.h as f32], "seed {seed}");
                assert_eq!(reg.ellipse, m.oval);
                let RegionKind::Mosaic(cell) = reg.kind else { panic!("seed {seed}：铺底里的打码不是马赛克") };
                assert!((cell - (main.mosaic_cell as f32 * cover_w).max(2.0)).abs() <= 1e-3 * cell.max(1.0), "seed {seed}：格子 {cell}");
            }
        }
        let alone = core_adapter::background(&core::Background::Blur { amount }, stage, Some(&img), None, None);
        let Background::Image { regions, adjust, .. } = alone else { panic!() };
        assert!(regions.is_empty() && adjust == Adjust::default(), "seed {seed}");
    }
    assert!(matches!(core_adapter::background(&core::Background::Blur { amount: 0.5 }, [10.0, 10.0], None, None, None), Background::Color(c) if c == [0.0, 0.0, 0.0, 1.0]));
}

#[test]
fn mask_shows_up_in_the_blurred_backdrop_only_near_the_box() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (iw, ih) = (64u32, 64u32);
    for seed in 1..=40u64 {
        let mut r = Rng::new(seed);
        let cell = 8;
        let tiles: Vec<u8> = (0..(iw / cell) * (ih / cell)).map(|_| if r.range(0, 1) == 1 { 240 } else { 15 }).collect();
        let data: Vec<u8> = (0..iw * ih).flat_map(|i| [tiles[(((i / iw) / cell) * (iw / cell) + (i % iw) / cell) as usize]; 3].into_iter().chain([255])).collect();
        let img = Image::from_rgba8(&gpu, iw, ih, &data, true);
        let (sw, sh) = (96u32, 96u32);
        let amount = if seed % 3 == 0 { 0.0 } else { r.d(0.0, 1.0) };
        let (bx, by, bw, bh) = (r.d(0.1, 0.5), r.d(0.1, 0.5), r.d(0.2, 0.4), r.d(0.2, 0.4));
        let mut draw = |mosaic: bool| {
            let mut main = core::Layer::default();
            if mosaic {
                main.mosaic_cell = 0.5;
                main.mosaic = vec![core::MaskRegion { x: bx, y: by, w: bw, h: bh, oval: false }];
            }
            let bg = core_adapter::background(&core::Background::Blur { amount }, [sw as f32, sh as f32], Some(&img), Some(&main), None);
            let mut f = Frame::new(sw, sh);
            f.background = bg;
            c.render(&f).unwrap();
            c.read_rgba().unwrap()
        };
        let (open, masked) = (draw(false), draw(true));
        let sigma = (amount as f32).clamp(core_adapter::MIN_FILL_BLUR, 1.0) * sw as f32 * 0.05;
        let (x0, x1, y0, y1) = (bx as f32 * sw as f32, (bx + bw) as f32 * sw as f32, by as f32 * sh as f32, (by + bh) as f32 * sh as f32);
        let (mut near_diff, mut near_n) = (0.0f64, 0);
        for y in 0..sh {
            for x in 0..sw {
                let dx = (x0 - x as f32 - 0.5).max(x as f32 + 0.5 - x1).max(0.0);
                let dy = (y0 - y as f32 - 0.5).max(y as f32 + 0.5 - y1).max(0.0);
                let dist = dx.hypot(dy);
                let (a, b) = (px(&open, sw, x, y)[0] as i32, px(&masked, sw, x, y)[0] as i32);
                if dist > 4.0 * sigma + 2.0 {
                    assert_eq!(a, b, "seed {seed}：({x},{y}) 离打码框 {dist:.0} 像素（σ={sigma:.1}）还不一样 {a} vs {b}");
                } else if dist == 0.0 {
                    near_diff += (a - b).abs() as f64;
                    near_n += 1;
                }
            }
        }
        assert!(near_n > 0 && near_diff / near_n as f64 > 2.0, "seed {seed}：框里平均只差 {:.2}，铺底里没打上码", near_diff / near_n.max(1) as f64);
    }
}

fn two_clip_project(l1: i64, l2: i64, d: i64, s1: i64, s2: i64, ca: &str, cb: &str, kind: &str) -> core::Project {
    let json = format!(
        r##"{{"version":1,"stage":{{"width":16,"height":16}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"a","start":0,"src_in":{s1},"src_out":{},"source":{{"type":"solid","color":"{ca}"}}}},
          {{"id":"b","start":{l1},"src_in":{s2},"src_out":{},"source":{{"type":"solid","color":"{cb}"}},"transition":{{"kind":"{kind}","duration":{d}}}}}]}}]}}"##,
        s1 + l1,
        s2 + l2
    );
    core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}\n{json}"))
}

#[test]
fn transition_window_layers_have_consistent_local_len_and_progress() {
    use core::query::TransitionSide;
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let l1 = r.range(400_000, 5_000_000);
        let l2 = r.range(400_000, 5_000_000);
        let d = r.range(2, l1.min(l2));
        let (s1, s2) = (r.range(0, 3_000_000), r.range(0, 3_000_000));
        let p = two_clip_project(l1, l2, d, s1, s2, "#ff0000", "#0000ff", "dissolve");
        let (wa, wb) = (l1 - d / 2, l1 + (d - d / 2));
        let t = match seed % 5 {
            0 => wa,
            1 => wb - 1,
            2 => l1,
            _ => r.range(wa, wb - 1),
        };
        let ls = core::layers_at(&p, t);
        let why = format!("seed {seed} l1={l1} l2={l2} d={d} src_in=({s1},{s2}) t={t}");
        assert_eq!(ls.len(), 2, "{why}：窗口里应该两层，实际 {}", ls.len());
        let (a, b) = (ls.iter().find(|x| x.clip.0 == "a").unwrap(), ls.iter().find(|x| x.clip.0 == "b").unwrap());
        assert_eq!((a.local, a.len), (t, l1), "{why}：前一段 local/len");
        assert_eq!((b.local, b.len), (t - l1, l2), "{why}：后一段 local/len");
        let (ta, tb) = (a.transition.as_ref().expect(&why), b.transition.as_ref().expect(&why));
        let prog = (t - wa) as f64 / d as f64;
        assert_eq!((ta.side, tb.side), (TransitionSide::Outgoing, TransitionSide::Incoming), "{why}");
        assert_eq!((ta.other.0.as_str(), tb.other.0.as_str()), ("b", "a"), "{why}");
        assert!((ta.progress - prog).abs() < 1e-12 && (tb.progress - prog).abs() < 1e-12 && (0.0..1.0).contains(&prog), "{why}：进度 {} {} 应该 {prog}", ta.progress, tb.progress);
        let before = core::layers_at(&p, wa - 1);
        let after = core::layers_at(&p, wb);
        if wa > 0 {
            assert!(before.len() == 1 && before[0].clip.0 == "a" && before[0].transition.is_none(), "{why}：窗口前一刻");
        }
        if wb < l1 + l2 {
            assert!(after.len() == 1 && after[0].clip.0 == "b" && after[0].transition.is_none(), "{why}：窗口后一刻");
        }
    }
}

#[test]
fn dissolve_window_blends_by_the_reported_progress() {
    let Some(gpu) = gpu() else { return };
    let mut rend = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    for seed in 1..=120u64 {
        let mut r = Rng::new(seed);
        let (l1, l2) = (r.range(500_000, 3_000_000), r.range(500_000, 3_000_000));
        let d = r.range(100_000, l1.min(l2));
        let ca = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
        let cb = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let p = two_clip_project(l1, l2, d, r.range(0, 1_000_000), r.range(0, 1_000_000), &hex(ca), &hex(cb), "dissolve");
        let (wa, wb) = (l1 - d / 2, l1 + (d - d / 2));
        let t = if seed % 4 == 0 { wa } else { r.range(wa, wb - 1) };
        let prog = (t - wa) as f32 / d as f32;
        rend.render_at(&p, t, (16, 16), &mut src).unwrap();
        let img = rend.compositor().read_rgba().unwrap();
        let got = px(&img, 16, 8, 8);
        for ch in 0..3 {
            let want = ca[ch] as f32 * (1.0 - prog) + cb[ch] as f32 * prog;
            assert!((got[ch] as f32 - want).abs() <= 3.0, "seed {seed} l1={l1} d={d} t={t} 进度 {prog}：{ca:?}→{cb:?} 通道 {ch} 想要 {want:.1} 实得 {}", got[ch]);
        }
        if wa > 0 {
            rend.render_at(&p, wa - 1, (16, 16), &mut src).unwrap();
            let g = px(&rend.compositor().read_rgba().unwrap(), 16, 8, 8);
            assert!((0..3).all(|i| g[i].abs_diff(ca[i]) <= 2), "seed {seed}：窗口前应该是纯 {ca:?}，实得 {g:?}");
        }
        if wb < l1 + l2 {
            rend.render_at(&p, wb, (16, 16), &mut src).unwrap();
            let g = px(&rend.compositor().read_rgba().unwrap(), 16, 8, 8);
            assert!((0..3).all(|i| g[i].abs_diff(cb[i]) <= 2), "seed {seed}：窗口后应该是纯 {cb:?}，实得 {g:?}");
        }
    }
}

#[test]
fn effect_clip_frame_depends_only_on_its_local_time() {
    let Some(gpu) = gpu() else { return };
    let mut rend = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    let build = |shift: i64, name: &str| {
        let json = format!(
            r##"{{"version":1,"stage":{{"width":48,"height":48}},"tracks":[
              {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"v","start":0,"src_in":0,"src_out":{},"source":{{"type":"solid","color":"#203040"}}}}]}},
              {{"id":"t2","kind":"effect","clips":[{{"id":"e","start":{shift},"src_in":0,"src_out":3000000,"source":{{"type":"effect","name":"{name}"}}}}]}}]}}"##,
            shift + 4_000_000
        );
        core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"))
    };
    for (i, name) in ["snow", "bokeh", "fireflies", "leak", "shake", "rgb-split", "vignette-pulse", "rain"].iter().enumerate() {
        for seed in 1..=4u64 {
            let mut r = Rng::new(seed + 10 * i as u64);
            let local = r.range(0, 2_900_000);
            let shift = r.range(1, 1_000_000);
            let mut frames = Vec::new();
            for s in [0, shift] {
                let p = build(s, name);
                rend.render_at(&p, s + local, (48, 48), &mut src).unwrap();
                frames.push(rend.compositor().read_rgba().unwrap());
            }
            assert_eq!(frames[0], frames[1], "特效 {name}：local={local} 往后挪 {shift} 微秒画出来不一样");
        }
    }
}

fn plain_visual() -> core::Visual {
    core::Visual::default()
}

fn knobs() -> Vec<(String, Box<dyn Fn(&mut core::Visual, f64)>)> {
    let mut v: Vec<(String, Box<dyn Fn(&mut core::Visual, f64)>)> = Vec::new();
    for (zi, zn) in ["shadows", "midtones", "highlights"].iter().enumerate() {
        for (ci, cn) in ["r", "g", "b", "level"].iter().enumerate() {
            v.push((
                format!("色轮 {zn}.{cn}"),
                Box::new(move |vis, x| {
                    let w = match zi {
                        0 => &mut vis.wheels.shadows,
                        1 => &mut vis.wheels.midtones,
                        _ => &mut vis.wheels.highlights,
                    };
                    match ci {
                        0 => w.r = x,
                        1 => w.g = x,
                        2 => w.b = x,
                        _ => w.level = x,
                    }
                }),
            ));
        }
    }
    for (bi, bn) in core::Hsl::NAMES.iter().enumerate() {
        for (ki, kn) in ["hue", "saturation", "lightness"].iter().enumerate() {
            v.push((
                format!("HSL {bn}.{kn}"),
                Box::new(move |vis, x| {
                    let b = match bi {
                        0 => &mut vis.hsl.red,
                        1 => &mut vis.hsl.orange,
                        2 => &mut vis.hsl.yellow,
                        3 => &mut vis.hsl.green,
                        4 => &mut vis.hsl.cyan,
                        5 => &mut vis.hsl.blue,
                        6 => &mut vis.hsl.purple,
                        _ => &mut vis.hsl.magenta,
                    };
                    match ki {
                        0 => b.hue = x,
                        1 => b.saturation = x,
                        _ => b.lightness = x,
                    }
                }),
            ));
        }
    }
    for (ci, cn) in ["master", "red", "green", "blue"].iter().enumerate() {
        v.push((
            format!("曲线 {cn}"),
            Box::new(move |vis, x| {
                let pts = vec![[0.5, (0.5 + 0.3 * x).clamp(0.0, 1.0)]];
                match ci {
                    0 => vis.curves.master = pts,
                    1 => vis.curves.red = pts,
                    2 => vis.curves.green = pts,
                    _ => vis.curves.blue = pts,
                }
            }),
        ));
    }
    v.push(("白色 whites".into(), Box::new(|vis, x| vis.adjust.whites = x)));
    v.push(("黑色 blacks".into(), Box::new(|vis, x| vis.adjust.blacks = x)));
    v.push(("光感 brilliance".into(), Box::new(|vis, x| vis.adjust.brilliance = x)));
    v.push(("自然饱和度 vibrance".into(), Box::new(|vis, x| vis.adjust.vibrance = x)));
    v.push(("褪色 fade".into(), Box::new(|vis, x| vis.adjust.fade = x.abs())));
    v
}

fn lattice(n: u32) -> Vec<[f64; 3]> {
    let k = (n - 1) as f64;
    let mut out = Vec::new();
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                out.push([r as f64 / k, g as f64 / k, b as f64 / k]);
            }
        }
    }
    out
}

#[test]
fn every_grading_knob_changes_some_colour_and_zero_changes_none() {
    let grid = lattice(9);
    let mut n = 0;
    for (name, set) in knobs() {
        for x in [0.5, -0.5, 1.0, -1.0, 0.2, -0.2] {
            let mut v = plain_visual();
            set(&mut v, x);
            let g = Grading::of(&v).unwrap_or_else(|| panic!("{name} = {x}：没烤出调色"));
            let moved = grid.iter().map(|c| g.apply(*c)).zip(&grid).map(|(o, c)| (0..3).map(|i| (o[i] - c[i]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
            let base = {
                let id = Grading::of(&plain_visual());
                assert!(id.is_none());
                0.0
            };
            let _ = base;
            let round_trip = grid.iter().map(|c| yunxin_render::grading::from_working(yunxin_render::grading::to_working(*c)).iter().zip(c).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
            assert!(moved > 0.004 + round_trip, "{name} = {x}：9³ 个颜色里最多只动了 {moved:.5}（往返误差 {round_trip:.5}）");
            n += 1;
        }
        let mut z = plain_visual();
        set(&mut z, 0.0);
        if !name.starts_with("曲线") {
            assert!(Grading::of(&z).is_none(), "{name} = 0 还是烤出了调色");
        }
    }
    assert_eq!(n, knobs().len() * 6, "查了 {n}");
}

fn random_visual(r: &mut Rng, wild: bool) -> core::Visual {
    let mut v = plain_visual();
    let span = if wild { 3.0 } else { 0.9 };
    let on = |r: &mut Rng| r.range(0, 2) > 0;
    for w in [&mut v.wheels.shadows, &mut v.wheels.midtones, &mut v.wheels.highlights] {
        if on(r) {
            w.r = r.d(-span, span);
            w.g = r.d(-span, span);
            w.b = r.d(-span, span);
            w.level = r.d(-span, span);
        }
    }
    for b in [&mut v.hsl.red, &mut v.hsl.orange, &mut v.hsl.yellow, &mut v.hsl.green, &mut v.hsl.cyan, &mut v.hsl.blue, &mut v.hsl.purple, &mut v.hsl.magenta] {
        if on(r) {
            let s = if wild { 3.0 } else { 1.0 };
            b.hue = r.d(-s, s);
            b.saturation = r.d(-s, s);
            b.lightness = r.d(-s, s);
        }
    }
    let curve = |r: &mut Rng| -> Vec<[f64; 2]> {
        let n = r.range(1, 5);
        (0..n).map(|_| [r.d(if wild { -0.5 } else { 0.0 }, if wild { 1.5 } else { 1.0 }), r.d(if wild { -0.5 } else { 0.0 }, if wild { 1.5 } else { 1.0 })]).collect()
    };
    if on(r) {
        v.curves.master = curve(r);
    }
    if on(r) {
        v.curves.red = curve(r);
    }
    if on(r) {
        v.curves.green = curve(r);
    }
    if on(r) {
        v.curves.blue = curve(r);
    }
    let a = &mut v.adjust;
    if on(r) {
        a.whites = r.d(-span, span);
        a.blacks = r.d(-span, span);
        a.brilliance = r.d(-span, span);
    }
    if on(r) {
        a.vibrance = r.d(-span, span);
    }
    if on(r) {
        a.fade = r.d(if wild { -2.0 } else { 0.0 }, if wild { 3.0 } else { 1.0 });
    }
    v
}

#[test]
fn grading_tables_are_finite_and_agree_with_pointwise_apply() {
    for seed in 1..=900u64 {
        let mut r = Rng::new(seed);
        let wild = seed % 3 == 0;
        let v = random_visual(&mut r, wild);
        let Some(g) = Grading::of(&v) else { continue };
        let n = [2u32, 5, 9][r.range(0, 2) as usize];
        let t = g.table(n);
        assert_eq!(t.len(), (n * n * n) as usize, "seed {seed}");
        let pts = lattice(n);
        for (i, (row, c)) in t.iter().zip(&pts).enumerate() {
            assert!(row.iter().all(|x| x.is_finite()), "seed {seed} wild={wild} n={n} 格点 {i} {c:?} → {row:?} 不是有限数");
            let direct = g.apply(*c);
            for ch in 0..3 {
                assert!((direct[ch] - row[ch] as f64).abs() < 1e-5, "seed {seed} n={n} 格点 {i}：表 {row:?} 单点 {direct:?}");
            }
        }
        let again = Grading::of(&v).unwrap().table(n);
        assert_eq!(t, again, "seed {seed}：同一份输入两次烤出来不一样");
        let c = [r.d(0.0, 1.0), r.d(0.0, 1.0), r.d(0.0, 1.0)];
        let o = g.apply(c);
        assert!(o.iter().all(|x| x.is_finite()), "seed {seed}：{c:?} → {o:?}");
    }
}

#[test]
fn hsl_hue_and_saturation_leave_neutral_greys_neutral() {
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed);
        let mut v = plain_visual();
        for b in [&mut v.hsl.red, &mut v.hsl.orange, &mut v.hsl.yellow, &mut v.hsl.green, &mut v.hsl.cyan, &mut v.hsl.blue, &mut v.hsl.purple, &mut v.hsl.magenta] {
            b.hue = r.d(-1.0, 1.0);
            b.saturation = r.d(-1.0, 1.0);
        }
        let g = Grading::of(&v).expect("有旋钮");
        for k in 0..=16 {
            let y = k as f64 / 16.0;
            let o = g.apply([y, y, y]);
            let spread = o[0].max(o[1]).max(o[2]) - o[0].min(o[1]).min(o[2]);
            assert!(spread < 2e-3, "seed {seed}：灰 {y} 被 HSL 染成了 {o:?}");
            assert!((o[1] - y).abs() < 2e-3, "seed {seed}：灰 {y} 的亮度被 HSL 色相/饱和度改成了 {o:?}");
        }
    }
}

#[test]
fn monotone_curves_keep_grey_ramps_monotone() {
    let mut used = 0;
    for seed in 1..=600u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 5) as usize;
        let mut xs: Vec<f64> = (0..n).map(|_| r.d(0.05, 0.95)).collect();
        let mut ys: Vec<f64> = (0..n).map(|_| r.d(0.0, 1.0)).collect();
        xs.sort_by(|a, b| a.total_cmp(b));
        ys.sort_by(|a, b| a.total_cmp(b));
        let pts: Vec<[f64; 2]> = xs.iter().zip(&ys).map(|(x, y)| [*x, *y]).collect();
        let which = r.range(0, 3);
        let mut v = plain_visual();
        match which {
            0 => v.curves.master = pts.clone(),
            1 => v.curves.red = pts.clone(),
            2 => v.curves.green = pts.clone(),
            _ => v.curves.blue = pts.clone(),
        }
        let Some(g) = Grading::of(&v) else { continue };
        used += 1;
        let mut prev = [f64::NEG_INFINITY; 3];
        for k in 0..=200 {
            let y = k as f64 / 200.0;
            let o = g.apply_working([y, y, y]);
            for ch in 0..3 {
                assert!(o[ch] >= prev[ch] - 1e-6, "seed {seed} 曲线 {which} {pts:?}：通道 {ch} 在 {y} 处往回走 {} → {}", prev[ch], o[ch]);
            }
            prev = o;
            if which > 0 {
                let other: Vec<usize> = (0..3).filter(|c| *c != (which - 1) as usize).collect();
                for c in other {
                    assert!((o[c] - y).abs() < 1e-9, "seed {seed}：只动 {which} 号通道的曲线，通道 {c} 却变了 {y} → {}", o[c]);
                }
            }
        }
    }
    assert!(used > 450, "真正烤出调色的只有 {used} 组");
}

#[test]
fn level_style_knobs_keep_grey_ramps_monotone_and_neutral() {
    let mut worst = 0f64;
    for seed in 1..=1200u64 {
        let mut r = Rng::new(seed);
        let mut v = plain_visual();
        let mut desc = Vec::new();
        for (name, w) in [("暗部", &mut v.wheels.shadows), ("中间调", &mut v.wheels.midtones), ("亮部", &mut v.wheels.highlights)] {
            if r.range(0, 1) == 1 {
                w.level = r.d(-0.8, 0.8);
                desc.push(format!("{name}.level={:.3}", w.level));
            }
        }
        if r.range(0, 1) == 1 {
            v.adjust.whites = r.d(-1.0, 1.0);
            desc.push(format!("whites={:.3}", v.adjust.whites));
        }
        if r.range(0, 1) == 1 {
            v.adjust.blacks = r.d(-1.0, 1.0);
            desc.push(format!("blacks={:.3}", v.adjust.blacks));
        }
        if r.range(0, 1) == 1 {
            v.adjust.brilliance = r.d(-1.0, 1.0);
            desc.push(format!("brilliance={:.3}", v.adjust.brilliance));
        }
        let Some(g) = Grading::of(&v) else { continue };
        let mut prev = f64::NEG_INFINITY;
        for k in 0..=400 {
            let y = k as f64 / 400.0;
            let o = g.apply([y, y, y]);
            assert!(o.iter().all(|x| x.is_finite()), "seed {seed} {desc:?}：{y} → {o:?}");
            worst = worst.max(prev - o[0]);
            assert!(o[0] >= prev - 2e-3, "seed {seed} {desc:?}：灰阶在 {y} 处往回走 {prev} → {}", o[0]);
            assert!((o[0] - o[1]).abs() < 1e-3 && (o[1] - o[2]).abs() < 1e-3, "seed {seed} {desc:?}：灰 {y} 被染成 {o:?}");
            prev = o[0];
        }
    }
    eprintln!("灰阶最大回退 {worst:.2e}");
}

fn face(r: &mut Rng, size: [f32; 2]) -> yunxin_core::faces::FacePose {
    let s = r.f(0.08, 0.45);
    let (cx, cy) = (r.f(0.2, 0.8), r.f(0.25, 0.75));
    let tilt = if r.range(0, 3) == 0 { r.f(-35.0, 35.0) } else { r.f(-8.0, 8.0) }.to_radians();
    let (st, ct) = tilt.sin_cos();
    let aspect = size[0] / size[1];
    let to_img = |dx: f32, dy: f32| -> [f32; 2] {
        let (rx, ry) = (ct * dx - st * dy, st * dx + ct * dy);
        [(cx + rx * s / aspect).clamp(0.0, 1.0), (cy + ry * s).clamp(0.0, 1.0)]
    };
    let weight = match r.range(0, 5) {
        0 => 0.0,
        1 => 1.0,
        _ => r.f(0.0, 1.0),
    };
    yunxin_core::faces::FacePose {
        eyes: [to_img(-0.22, -0.12), to_img(0.22, -0.12)],
        nose: to_img(0.0, 0.05),
        mouth: [to_img(-0.14, 0.22), to_img(0.14, 0.22)],
        bbox: [(cx - 0.4 * s / aspect).clamp(0.0, 1.0), (cy - 0.5 * s).clamp(0.0, 1.0), 0.8 * s / aspect, 1.0 * s],
        weight,
        mesh: Vec::new(),
    }
}

#[test]
fn reshape_warps_are_well_formed_and_bounded() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let size = [r.f(120.0, 3000.0), r.f(120.0, 3000.0)];
        let n = r.range(0, 10) as usize;
        let poses: Vec<_> = (0..n).map(|_| face(&mut r, size)).collect();
        let s = Reshape { slim: if seed % 5 == 0 { 0.0 } else { r.f(0.0, 1.0) }, eyes: if seed % 7 == 0 { 0.0 } else { r.f(0.0, 1.0) } };
        let ws = reshape::warps(&poses, size, s);
        let live = poses.iter().filter(|p| p.weight > 0.001).count().min(8);
        assert!(ws.len() <= 4 * live, "seed {seed}：{live} 张有效的脸出了 {} 块", ws.len());
        for w in &ws {
            let why = format!("seed {seed} 强度 {s:?} 图 {size:?}：{w:?}");
            assert!(w.c.iter().chain(&w.axis).chain(&w.r).all(|x| x.is_finite()), "{why}");
            assert!(w.r.iter().all(|x| *x > 0.0), "{why}：半轴不是正数");
            let len = w.axis[0].hypot(w.axis[1]);
            assert!((len - 1.0).abs() < 1e-3, "{why}：方向不是单位向量 {len}");
            match w.kind {
                reshape::Kind::Scale(a) => {
                    assert!(s.eyes > 0.0, "{why}：大眼强度 0 还出了放大块");
                    assert!((0.0..=reshape::EYES_MAX * s.eyes + 1e-6).contains(&a), "{why}：放大量 {a}");
                }
                reshape::Kind::Push(m) => {
                    assert!(s.slim > 0.0, "{why}：瘦脸强度 0 还出了推块");
                    let d = w.r[0] / 0.5;
                    assert!(m[0].hypot(m[1]) <= reshape::SLIM_MAX * d * s.slim + 1e-3, "{why}：推了 {m:?}，两眼距离 {d}");
                }
            }
        }
        let zero = reshape::warps(&poses, size, Reshape { slim: 0.0, eyes: 0.0 });
        assert!(zero.is_empty(), "seed {seed}：强度都是 0 还出了 {} 块", zero.len());
    }
}

#[test]
fn reshape_displacement_is_local_bounded_and_never_folds() {
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed);
        let size = [r.f(200.0, 2000.0), r.f(200.0, 2000.0)];
        let n = r.range(1, 3) as usize;
        let poses: Vec<_> = (0..n).map(|_| face(&mut r, size)).collect();
        let s = Reshape { slim: if seed % 4 == 0 { 1.0 } else { r.f(0.0, 1.0) }, eyes: if seed % 4 == 1 { 1.0 } else { r.f(0.0, 1.0) } };
        let ws = reshape::warps(&poses, size, s);
        let bound: f32 = ws
            .iter()
            .map(|w| match w.kind {
                reshape::Kind::Scale(a) => a * w.r[0].max(w.r[1]).max(w.r[2]),
                reshape::Kind::Push(m) => m[0].hypot(m[1]),
            })
            .sum();
        let outside = |p: [f32; 2]| {
            ws.iter().all(|w| {
                let d = [p[0] - w.c[0], p[1] - w.c[1]];
                let x = d[0] * w.axis[0] + d[1] * w.axis[1];
                let y = -d[0] * w.axis[1] + d[1] * w.axis[0];
                let rx = if x >= 0.0 { w.r[0] } else { w.r[1] };
                (x / rx).powi(2) + (y / w.r[2]).powi(2) >= 1.0
            })
        };
        for _ in 0..400 {
            let p = [r.f(-0.1, 1.1) * size[0], r.f(-0.1, 1.1) * size[1]];
            let q = reshape::source_of(p, &ws);
            assert!(q[0].is_finite() && q[1].is_finite(), "seed {seed}：{p:?} → {q:?}");
            if outside(p) {
                assert_eq!(q, p, "seed {seed}：椭圆外的 {p:?} 被挪到了 {q:?}");
            }
            let disp = (q[0] - p[0]).hypot(q[1] - p[1]);
            assert!(disp <= bound + 1e-2, "seed {seed}：{p:?} 位移 {disp} 超过各块总上限 {bound}");
            let h = 0.5;
            let fx = |a: [f32; 2]| reshape::source_of(a, &ws);
            let (xr, xl, yd, yu) = (fx([p[0] + h, p[1]]), fx([p[0] - h, p[1]]), fx([p[0], p[1] + h]), fx([p[0], p[1] - h]));
            let (a, b, c, d) = ((xr[0] - xl[0]) / (2.0 * h), (yd[0] - yu[0]) / (2.0 * h), (xr[1] - xl[1]) / (2.0 * h), (yd[1] - yu[1]) / (2.0 * h));
            let det = a * d - b * c;
            assert!(det > 0.05, "seed {seed}：{p:?} 处雅可比行列式 {det}（映射折叠了），强度 {s:?}");
        }
        for w in &ws {
            for k in 0..60 {
                let t = k as f32 / 60.0 * std::f32::consts::TAU;
                let (ex, ey) = (t.cos(), t.sin());
                let rx = if ex >= 0.0 { w.r[0] } else { w.r[1] };
                let local = [ex * rx, ey * w.r[2]];
                let at = |scale: f32| {
                    let l = [local[0] * scale, local[1] * scale];
                    [w.c[0] + l[0] * w.axis[0] - l[1] * w.axis[1], w.c[1] + l[0] * w.axis[1] + l[1] * w.axis[0]]
                };
                let inner = at(0.995);
                let one = ws.len() == 1;
                if one {
                    let q = reshape::source_of(inner, &ws);
                    assert!((q[0] - inner[0]).hypot(q[1] - inner[1]) < 0.02 * bound.max(1.0), "seed {seed}：椭圆边内侧的位移 {} 没有收到 0", (q[0] - inner[0]).hypot(q[1] - inner[1]));
                }
            }
        }
    }
}

#[test]
fn reshape_strengths_clamp_and_default() {
    assert_eq!(Reshape::of(&[]), None);
    assert_eq!(Reshape::of(&[core::EffectRef { name: "beauty".into(), params: Default::default() }]), None);
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let mut params = std::collections::BTreeMap::new();
        let (mut slim, mut eyes) = (None, None);
        if r.range(0, 1) == 1 {
            let v = [f64::from(r.f(-5.0, 5.0)), 0.0, 1.0, -0.0, 7.0][r.range(0, 4) as usize];
            params.insert("slim".to_string(), v);
            slim = Some(v);
        }
        if r.range(0, 1) == 1 {
            let v = [f64::from(r.f(-5.0, 5.0)), 0.0, 1.0, -9.0][r.range(0, 3) as usize];
            params.insert("eyes".to_string(), v);
            eyes = Some(v);
        }
        let first = core::EffectRef { name: "reshape".into(), params };
        let second = core::EffectRef { name: "reshape".into(), params: [("slim".to_string(), 0.99)].into() };
        let got = Reshape::of(&[core::EffectRef { name: "beauty".into(), params: Default::default() }, first.clone(), second]).expect("有 reshape");
        let d = Reshape::default();
        assert_eq!(got.slim, slim.map_or(d.slim, |v| (v as f32).clamp(0.0, 1.0)), "seed {seed}");
        assert_eq!(got.eyes, eyes.map_or(d.eyes, |v| (v as f32).clamp(0.0, 1.0)), "seed {seed}");
        assert!((0.0..=1.0).contains(&got.slim) && (0.0..=1.0).contains(&got.eyes));
    }
}

#[test]
fn face_look_values_stay_inside_the_core_field_ranges() {
    use yunxin_render::face::Look;
    let specs = core::fields::EFFECTS;
    let field = |l: &Look, k: &str| -> f32 {
        match k {
            "smooth" => l.smooth,
            "whiten" => l.whiten,
            "texture" => l.texture,
            "blemish" => l.blemish,
            "even" => l.even,
            "highlights" => l.highlights,
            "warm" => l.warm,
            "rosy" => l.rosy,
            "detail" => l.detail,
            "dark_circles" => l.dark_circles,
            "eye_bright" => l.eye_bright,
            "teeth" => l.teeth,
            "lip" => l.lip,
            "blush" => l.blush,
            "shadow" => l.shadow,
            "slim" => l.slim,
            "eyes" => l.eyes,
            "jaw" => l.jaw,
            "chin" => l.chin,
            "nose" => l.nose,
            _ => f32::NAN,
        }
    };
    let mapped = ["smooth", "whiten", "texture", "blemish", "even", "highlights", "warm", "rosy", "detail", "dark_circles", "eye_bright", "teeth", "lip", "blush", "shadow", "slim", "eyes", "jaw", "chin", "nose"];
    let mut checked = 0;
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let mut effects = Vec::new();
        for name in ["beauty", "reshape"] {
            if r.range(0, 3) == 0 {
                continue;
            }
            let spec = specs.iter().find(|s| s.0 == name).unwrap();
            let mut params = std::collections::BTreeMap::new();
            for p in spec.2 {
                if p.0.ends_with("_rgb") || r.range(0, 2) == 0 {
                    continue;
                }
                let v = match r.range(0, 5) {
                    0 => -1e300,
                    1 => p.2 - 3.0,
                    2 => p.3 + 3.0,
                    3 => p.2,
                    _ => r.d(p.2, p.3),
                };
                params.insert(p.0.to_string(), v);
            }
            effects.push(core::EffectRef { name: name.to_string(), params });
        }
        let look = Look::of(&effects);
        if effects.is_empty() {
            assert!(look.is_none(), "seed {seed}");
            continue;
        }
        let look = look.expect("开着至少一个");
        if look.needs_mesh() {
            assert!(look.any(), "seed {seed}：needs_mesh 为真 any 却为假");
        }
        for e in &effects {
            let spec = specs.iter().find(|s| s.0 == e.name).unwrap();
            for p in spec.2 {
                if !mapped.contains(&p.0) {
                    continue;
                }
                let v = field(&look, p.0);
                assert!(v.is_finite(), "seed {seed}：{} 的 {} 不是有限数 {v} （输入 {:?}）", e.name, p.0, e.params.get(p.0));
                assert!(v >= p.2 as f32 - 1e-6 && v <= p.3 as f32 + 1e-6, "seed {seed}：{} 的 {} = {v} 超出 core 写的范围 {}–{}（输入 {:?}）", e.name, p.0, p.2, p.3, e.params.get(p.0));
                if !e.params.contains_key(p.0) {
                    assert!((v - p.4 as f32).abs() < 1e-6, "seed {seed}：{} 的 {} 没写时应该是默认 {}，实得 {v}", e.name, p.0, p.4);
                }
                checked += 1;
            }
        }
        for c in look.lip_rgb.iter().chain(&look.blush_rgb).chain(&look.shadow_rgb) {
            assert!((0.0..=1.0).contains(c), "seed {seed}：颜色分量 {c}");
        }
    }
    assert!(checked > 10_000);
}

#[test]
fn motion_blur_sample_times_are_ordered_symmetric_and_bounded() {
    use yunxin_render::motion_blur;
    assert!(motion_blur::times(0, core::Fps { num: 30, den: 1 }, None, None).is_empty());
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let t = r.range(-5_000_000, 600_000_000);
        let rate = core::Fps { num: [24, 25, 30, 60, 120, 0, 30000][r.range(0, 6) as usize], den: [1, 1, 1001, 0][r.range(0, 3) as usize] };
        let samples = [0u32, 1, 2, 3, 8, 64, 65, 1000][r.range(0, 7) as usize];
        let shutter = [f64::NAN, -1.0, 0.0, 0.5, 1.0, 3.0, f64::INFINITY, r.d(0.0, 1.0)][r.range(0, 7) as usize];
        let cap = [None, Some(0u32), Some(1), Some(4), Some(200)][r.range(0, 4) as usize];
        let mb = core::MotionBlur { samples, shutter };
        let ts = motion_blur::times(t, rate, Some(&mb), cap);
        let why = format!("seed {seed} t={t} 帧率 {}/{} samples={samples} shutter={shutter} cap={cap:?} → {ts:?}", rate.num, rate.den);
        let sh = if shutter.is_finite() { shutter.clamp(0.0, 1.0) } else { 0.0 };
        if samples < 2 || sh <= 0.0 || rate.num == 0 || rate.den == 0 {
            assert!(ts.is_empty(), "{why}");
            continue;
        }
        let want_n = samples.clamp(2, 64).min(cap.unwrap_or(64).max(2)) as usize;
        assert_eq!(ts.len(), want_n, "{why}");
        assert!(ts.windows(2).all(|w| w[0] <= w[1]), "{why}：没按先后排");
        let frame = 1e6 * rate.den as f64 / rate.num as f64;
        let half = sh * frame / 2.0;
        assert!(((ts[0] - t) as f64 + half).abs() <= 1.0, "{why}：第一个应该在左端 {}", -half);
        assert!(ts.iter().all(|x| ((*x - t) as f64) >= -half - 1.0 && ((*x - t) as f64) < half + 1.0), "{why}：有时刻出了快门范围 ±{half}");
        let mean = ts.iter().map(|x| (*x - t) as f64).sum::<f64>() / ts.len() as f64;
        let want_mean = -sh * frame / (2.0 * ts.len() as f64);
        assert!((mean - want_mean).abs() <= 1.0 + 1e-6 * frame, "{why}：平均偏移 {mean} 应该 {want_mean}");
    }
}

#[test]
fn motion_blur_sample_layers_only_borrow_the_moving_fields() {
    use yunxin_render::motion_blur;
    let mk = |r: &mut Rng| {
        let mut l = Layer::new(Source::Solid([r.f(0.0, 1.0); 4]), [r.f(1.0, 100.0), r.f(1.0, 100.0)], [r.f(0.0, 100.0), r.f(0.0, 100.0)]);
        l.scale = [r.f(0.1, 3.0), r.f(0.1, 3.0)];
        l.rotation = r.f(-180.0, 180.0);
        l.anchor = [r.f(-5.0, 5.0), r.f(-5.0, 5.0)];
        l.opacity = r.f(0.0, 1.0);
        l.crop = [r.f(0.0, 0.3), r.f(0.0, 0.3), r.f(0.0, 0.3), r.f(0.0, 0.3)];
        l.blur = r.f(0.0, 20.0);
        l.rotate_y = r.f(-60.0, 60.0);
        l.corner_radius = r.f(0.0, 0.5);
        l.glow = r.f(0.0, 10.0);
        l.adjust.exposure = r.f(-1.0, 1.0);
        l
    };
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let (base, s) = (mk(&mut r), mk(&mut r));
        let mixed = motion_blur::at_sample(&base, &s);
        assert_eq!(motion_blur::moved(&mixed, &base), motion_blur::moved(&s, &base), "seed {seed}");
        assert!(!motion_blur::moved(&base, &base), "seed {seed}");
        assert_eq!(mixed.corner_radius, base.corner_radius, "seed {seed}：圆角不该跟着采样走");
        assert_eq!(mixed.glow, base.glow);
        assert_eq!(mixed.adjust, base.adjust);
        let same = motion_blur::at_sample(&base, &base);
        assert!(!motion_blur::moved(&same, &base), "seed {seed}");
        let mut t = base.clone();
        match seed % 8 {
            0 => t.center[0] += 0.5,
            1 => t.scale[1] *= 1.01,
            2 => t.rotation += 0.01,
            3 => t.anchor[0] += 0.1,
            4 => t.opacity = (t.opacity + 0.01) % 1.0,
            5 => t.crop[2] += 0.01,
            6 => t.rotate_y += 0.5,
            _ => t.blur += 0.5,
        }
        assert!(motion_blur::moved(&t, &base), "seed {seed}：第 {} 项变了 moved 却是假", seed % 8);
        let mut one: Vec<(&str, Layer)> = Vec::new();
        let tweak = |name: &'static str, f: &dyn Fn(&mut Layer)| {
            let mut l = base.clone();
            f(&mut l);
            (name, l)
        };
        one.push(tweak("center", &|l| l.center[1] += 3.0));
        one.push(tweak("scale", &|l| l.scale[0] += 0.5));
        one.push(tweak("rotation", &|l| l.rotation += 5.0));
        one.push(tweak("anchor", &|l| l.anchor[1] += 2.0));
        one.push(tweak("opacity", &|l| l.opacity = (l.opacity + 0.4) % 1.0));
        one.push(tweak("crop", &|l| l.crop[0] += 0.1));
        one.push(tweak("mask", &|l| l.mask = Some(Mask::new(MaskShape::Ellipse))));
        one.push(tweak("clip", &|l| l.clip = Some((yunxin_render_fx::layer::Clip::Circle, 0.5))));
        one.push(tweak("rotate_y", &|l| l.rotate_y += 7.0));
        one.push(tweak("blur", &|l| l.blur += 3.0));
        for (name, s) in &one {
            let mixed = motion_blur::at_sample(&base, s);
            assert!(motion_blur::moved(&mixed, &base), "seed {seed}：只有 {name} 不同，at_sample 没把它借过来");
            assert!(!motion_blur::moved(&mixed, s), "seed {seed}：只有 {name} 不同，借过来的结果跟采样那层还有差别");
        }
        let still = [tweak("corner_radius", &|l| l.corner_radius = 0.4 - l.corner_radius * 0.5), tweak("glow", &|l| l.glow += 4.0), tweak("adjust", &|l| l.adjust.exposure += 0.3), tweak("flip_h", &|l| l.flip_h = !l.flip_h)];
        for (name, s) in &still {
            let mixed = motion_blur::at_sample(&base, s);
            assert!(!motion_blur::moved(&mixed, &base) && !motion_blur::moved(s, &base), "seed {seed}：{name} 不是会动的项，却被算成动了");
            assert_eq!((mixed.corner_radius, mixed.glow, mixed.adjust, mixed.flip_h), (base.corner_radius, base.glow, base.adjust, base.flip_h), "seed {seed}：{name} 不该跟着采样走");
        }
    }
}

#[test]
fn css_filter_chain_stays_in_range_and_has_fixed_points() {
    let names = ["brightness", "contrast", "saturate", "hue-rotate", "grayscale", "sepia", "invert", "未知"];
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let c = [r.d(0.0, 1.0), r.d(0.0, 1.0), r.d(0.0, 1.0)];
        let n = r.range(0, 5) as usize;
        let chain: Vec<(String, f64)> = (0..n).map(|_| (names[r.range(0, 7) as usize].to_string(), if r.range(0, 4) == 0 { r.d(-3.0, 8.0) } else { r.d(0.0, 2.0) })).collect();
        let o = css_filter::apply(&chain, c);
        assert!(o.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x)), "seed {seed}：{chain:?} 在 {c:?} → {o:?}");
        assert_eq!(css_filter::apply(&[("未知".into(), 3.0)], c), c, "seed {seed}");
        for (name, id) in [("brightness", 1.0), ("contrast", 1.0), ("saturate", 1.0), ("hue-rotate", 0.0), ("hue-rotate", 360.0), ("grayscale", 0.0), ("sepia", 0.0), ("invert", 0.0)] {
            let o = css_filter::apply(&[(name.into(), id)], c);
            for i in 0..3 {
                assert!((o[i] - c[i]).abs() < 2e-3, "seed {seed}：{name}({id}) 应该不变 {c:?} → {o:?}");
            }
        }
        let y = c[0];
        let grey = [y, y, y];
        for (name, a) in [("hue-rotate", r.d(-720.0, 720.0)), ("saturate", r.d(0.0, 3.0)), ("grayscale", r.d(0.0, 1.0))] {
            let o = css_filter::apply(&[(name.into(), a)], grey);
            for i in 0..3 {
                assert!((o[i] - y).abs() < 5e-3, "seed {seed}：灰 {y} 过 {name}({a}) 变成了 {o:?}");
            }
        }
        let twice = css_filter::apply(&[("invert".into(), 1.0), ("invert".into(), 1.0)], c);
        for i in 0..3 {
            assert!((twice[i] - c[i]).abs() < 1e-9, "seed {seed}");
        }
        let g = css_filter::apply(&[("grayscale".into(), 1.0)], c);
        assert!((g[0] - g[1]).abs() < 1e-9 && (g[1] - g[2]).abs() < 1e-9, "seed {seed}：grayscale(1) 后 {g:?}");
        assert_eq!(css_filter::apply(&[("brightness".into(), 0.0)], c), [0.0; 3]);
        let k = css_filter::apply(&[("contrast".into(), 0.0)], c);
        assert!(k.iter().all(|x| (x - 0.5).abs() < 1e-12), "seed {seed}");
    }
}

fn cube_text(r: &mut Rng, n: u32, table: &[[f32; 3]], dmin: [f32; 3], dmax: [f32; 3]) -> String {
    let nl = if r.range(0, 1) == 1 { "\r\n" } else { "\n" };
    let mut s = String::new();
    if r.range(0, 1) == 1 {
        s += &format!("TITLE \"随便 {}\"{nl}", r.range(0, 99));
    }
    if r.range(0, 1) == 1 {
        s += &format!("# 注释 LUT_3D_SIZE 99{nl}{nl}");
    }
    s += &format!("LUT_3D_SIZE {n}{nl}");
    if dmin != [0.0; 3] || dmax != [1.0; 3] || r.range(0, 1) == 1 {
        s += &format!("DOMAIN_MIN {:?} {:?} {:?}{nl}DOMAIN_MAX {:?} {:?} {:?}{nl}", dmin[0], dmin[1], dmin[2], dmax[0], dmax[1], dmax[2]);
    }
    for row in table {
        let sep = if r.range(0, 3) == 0 { "   " } else { " " };
        s += &format!("{:?}{sep}{:?}{sep}{:?}{}{nl}", row[0], row[1], row[2], if r.range(0, 5) == 0 { " # 行尾 0.1 0.2 0.3" } else { "" });
        if r.range(0, 9) == 0 {
            s += nl;
        }
    }
    s
}

#[test]
fn cube_files_round_trip_and_garbage_never_panics() {
    use yunxin_render::lut::{identity_data, parse_cube};
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let n = r.range(2, 7) as u32;
        let table: Vec<[f32; 3]> = (0..n * n * n).map(|_| [r.f(-0.5, 1.5), r.f(0.0, 1.0), r.f(0.0, 1.0)]).collect();
        let (dmin, dmax) = if seed % 3 == 0 { ([r.f(-1.0, 0.0); 3], [r.f(0.5, 4.0); 3]) } else { ([0.0; 3], [1.0; 3]) };
        let text = cube_text(&mut r, n, &table, dmin, dmax);
        let d = parse_cube(&text).unwrap_or_else(|e| panic!("seed {seed}：{e}\n{text}"));
        assert_eq!((d.size, d.domain_min, d.domain_max), (n, dmin, dmax), "seed {seed}");
        assert_eq!(d.table, table, "seed {seed}：颜色行没原样回来");
        let lines: Vec<&str> = text.lines().collect();
        let mut cut = text.clone();
        if let Some(i) = (0..lines.len()).rev().find(|i| lines[*i].starts_with(|c: char| c.is_ascii_digit() || c == '-')) {
            cut = lines[..i].join("\n");
        }
        assert!(parse_cube(&cut).is_err(), "seed {seed}：少一行颜色应该报错");
        assert!(parse_cube(&format!("{text}\n0.1 0.2 0.3\n")).is_err(), "seed {seed}：多一行颜色应该报错");
        let one_d: String = text.lines().map(|l| if l.starts_with("LUT_3D_SIZE") { l.replace("3D", "1D") } else { l.to_string() }).collect::<Vec<_>>().join("\n");
        assert!(parse_cube(&one_d).is_err(), "seed {seed}：1D 应该报错");
        let bytes: Vec<char> = text.chars().collect();
        let mut m = bytes.clone();
        for _ in 0..r.range(1, 6) {
            let i = r.range(0, m.len() as i64 - 1) as usize;
            match r.range(0, 4) {
                0 => m[i] = ['9', '-', '.', 'e', ' ', '#', '\n', '\u{0}', '中', 'n', 'a'][r.range(0, 10) as usize],
                1 => {
                    m.remove(i);
                }
                2 => m.insert(i, ['9', ' ', '\n', '-'][r.range(0, 3) as usize]),
                3 => m.truncate(i.max(1)),
                _ => m.extend(['x', ' ', '1']),
            }
            if m.is_empty() {
                m.push('0');
            }
        }
        let mutated: String = m.into_iter().collect();
        if let Ok(d) = parse_cube(&mutated) {
            assert!((2..=256).contains(&d.size) && d.table.len() == (d.size * d.size * d.size) as usize, "seed {seed}：成功了但表长不对：{mutated:?}");
            assert!((0..3).all(|c| d.domain_max[c] > d.domain_min[c]), "seed {seed}：成功了但定义域反了：{mutated:?}");
        }
    }
    assert!(parse_cube("LUT_3D_SIZE 1\n0 0 0\n").is_err() && parse_cube("LUT_3D_SIZE 257\n").is_err() && parse_cube("").is_err());
    assert!(parse_cube(&format!("LUT_3D_SIZE 2\nDOMAIN_MIN 1 0 0\nDOMAIN_MAX 1 1 1\n{}", "0 0 0\n".repeat(8))).is_err(), "定义域上下限相等应该报错");
    assert_eq!(parse_cube(&format!("LUT_3D_SIZE 3\n{}", identity_data(3).table.iter().map(|c| format!("{} {} {}\n", c[0], c[1], c[2])).collect::<String>())).unwrap(), identity_data(3));
}

#[test]
fn cube_files_with_non_finite_numbers_are_rejected() {
    use yunxin_render::lut::parse_cube;
    let rows = "0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    for (case, text) in [
        ("DOMAIN_MIN 里有 nan", format!("LUT_3D_SIZE 2\nDOMAIN_MIN nan 0 0\n{rows}")),
        ("DOMAIN_MAX 里有 nan", format!("LUT_3D_SIZE 2\nDOMAIN_MAX 1 nan 1\n{rows}")),
        ("颜色行里有 -inf", format!("LUT_3D_SIZE 2\n-inf 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n")),
    ] {
        assert!(parse_cube(&text).is_err(), "{case}");
    }
    for row in ["NaN 1 1", "0 +inf 1", "1 1 1e40", "nan 0 0 0"] {
        assert!(parse_cube(&format!("LUT_3D_SIZE 2\n{row}\n{rows}")).is_err(), "{row}");
        assert!(parse_cube(&format!("LUT_3D_SIZE 2\n{}", rows.replacen("0 0 0", row, 1))).is_err(), "{row}");
    }
}

#[test]
fn blurry_transitions_keep_every_pixel_when_the_picture_is_flat() {
    use yunxin_render_fx::{layer::Clip, transitions};
    let Some(gpu) = gpu() else { return };
    let mut rend = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    let (w, h) = (60u32, 100u32);
    let covers = |s: &yunxin_render_fx::LayerState| {
        !s.visible || (s.scale >= 1.0 && s.rotate.abs() < 1e-3 && s.rotate_y.abs() < 1e-3 && s.tx == 0.0 && s.ty == 0.0 && s.clip == Clip::None && (s.brightness - 1.0).abs() < 1e-3 && (s.saturate - 1.0).abs() < 1e-3)
    };
    let mut checked = 0;
    for tr in transitions::TRANSITIONS.iter().filter(|t| !matches!(t.kind, transitions::Kind::Page(_) | transitions::Kind::Special(_) | transitions::Kind::Dip(_))) {
        for seed in 1..=40u64 {
            let mut r = Rng::new(seed + 100);
            let p = if seed <= 3 { [0.0f32, 0.5, 0.999][seed as usize - 1] } else { r.f(0.0, 1.0) };
            let f = transitions::frame(tr, p);
            let opaque = (f.a.visible && f.a.opacity >= 0.999 && covers(&f.a)) || (f.b.visible && f.b.opacity >= 0.999 && covers(&f.b));
            if !(covers(&f.a) && covers(&f.b) && opaque) {
                continue;
            }
            let grey = r.range(20, 235) as u8;
            let hex = format!("#{grey:02x}{grey:02x}{grey:02x}");
            let d = 800_000i64;
            let json = format!(
                r##"{{"version":1,"stage":{{"width":{w},"height":{h}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
                  {{"id":"a","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"{hex}"}}}},
                  {{"id":"b","start":2000000,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"{hex}"}},"transition":{{"kind":"{}","duration":{d}}}}}]}}]}}"##,
                tr.id
            );
            let proj = core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"));
            let t = 2_000_000 - d / 2 + (d as f32 * p) as i64;
            rend.render_at(&proj, t, (w, h), &mut src).unwrap();
            let img = rend.compositor().read_rgba().unwrap();
            for y in 0..h {
                for x in 0..w {
                    if tr.id == "glitch-rgb" {
                        continue;
                    }
                    let v = px(&img, w, x, y)[0];
                    assert!(v.abs_diff(grey) <= 3, "转场 {} 进度 {p}：({x},{y}) 是 {v}，纯灰 {grey}", tr.id);
                }
            }
            checked += 1;
        }
    }
    assert!(checked >= 120, "查到的太少：{checked}");
}

#[test]
fn adapter_maps_geometry_from_the_core_layer() {
    let Some(gpu) = gpu() else { return };
    for seed in 1..=1200u64 {
        let mut r = Rng::new(seed);
        let out = [r.f(16.0, 4000.0), r.f(16.0, 4000.0)];
        let k = if seed % 3 == 0 { 1.0 } else { r.f(0.25, 4.0) };
        let (iw, ih) = (r.range(1, 300) as u32, r.range(1, 300) as u32);
        let mut l = core::Layer::default();
        let t = &mut l.visual.transform;
        t.x = r.d(-3000.0, 3000.0);
        t.y = r.d(-3000.0, 3000.0);
        t.scale_x = r.d(0.1, 4.0);
        t.scale_y = r.d(0.1, 4.0);
        t.rotation = r.d(-400.0, 400.0);
        t.flip_h = r.range(0, 1) == 1;
        t.flip_v = r.range(0, 1) == 1;
        l.visual.crop = core::Crop { left: r.d(-0.5, 1.5), top: r.d(-0.5, 1.5), right: r.d(-0.5, 1.5), bottom: r.d(-0.5, 1.5) };
        l.visual.corner_radius = r.d(0.0, 0.5);
        l.visual.opacity = r.d(0.0, 1.0);
        let cover = seed % 2 == 0;
        if cover {
            l.visual.fill = Some(core::ClipFill::Cover);
        }
        let blend = [core::BlendMode::Normal, core::BlendMode::Multiply, core::BlendMode::Screen, core::BlendMode::Add, core::BlendMode::Luminosity][r.range(0, 4) as usize];
        l.visual.blend = blend;
        let (x, y, sx, sy, rot, fh, fv, cr, op) = (t.x, t.y, t.scale_x, t.scale_y, t.rotation, t.flip_h, t.flip_v, l.visual.corner_radius, l.visual.opacity);
        let crop = [l.visual.crop.left, l.visual.crop.top, l.visual.crop.right, l.visual.crop.bottom];
        let img = Image::from_rgba8(&gpu, iw, ih, &vec![128u8; (iw * ih * 4) as usize], true);
        l.source = core::Source::Image { path: "a.png".into() };
        let solid = seed % 5 == 0;
        let src = if solid { Source::Solid([0.5; 4]) } else { Source::Image(&img) };
        let o = core_adapter::layer_scaled(&l, src, out, k, None);
        let why = format!("seed {seed} 舞台 {out:?} k={k} 图 {iw}×{ih} cover={cover} solid={solid}");
        let (ws, hs) = (out[0], out[1]);
        if solid {
            assert_eq!(o.size, out, "{why}：纯色层的框应该是整个舞台");
        } else {
            let (sx2, sy2) = (ws / iw as f32, hs / ih as f32);
            let s = if cover { sx2.max(sy2) } else { sx2.min(sy2) };
            assert!((o.size[0] - iw as f32 * s).abs() <= 1e-3 * ws && (o.size[1] - ih as f32 * s).abs() <= 1e-3 * hs, "{why}：框 {:?}", o.size);
            let ratio = (o.size[0] / o.size[1]) / (iw as f32 / ih as f32);
            assert!((ratio - 1.0).abs() < 1e-3, "{why}：宽高比变了 {ratio}");
            if cover {
                assert!(o.size[0] >= ws * (1.0 - 1e-4) && o.size[1] >= hs * (1.0 - 1e-4), "{why}：cover 没铺满舞台 {:?}", o.size);
            } else {
                assert!(o.size[0] <= ws * (1.0 + 1e-4) && o.size[1] <= hs * (1.0 + 1e-4), "{why}：contain 超出舞台 {:?}", o.size);
            }
        }
        assert_eq!(o.center, [ws / 2.0 + x as f32 * k, hs / 2.0 + y as f32 * k], "{why}：中心");
        assert_eq!((o.scale, o.rotation, o.flip_h, o.flip_v), ([sx as f32, sy as f32], rot as f32, fh, fv), "{why}");
        assert_eq!(o.crop, crop.map(|c| (c as f32).clamp(0.0, 1.0)), "{why}：裁剪没夹到 0–1");
        assert_eq!((o.corner_radius, o.opacity), (cr as f32, op as f32), "{why}");
        assert_eq!(o.blend, match blend {
            core::BlendMode::Normal => BlendMode::Normal,
            core::BlendMode::Multiply => BlendMode::Multiply,
            core::BlendMode::Screen => BlendMode::Screen,
            core::BlendMode::Add => BlendMode::Add,
            _ => BlendMode::Luminosity,
        }, "{why}：混合模式");
    }
}

fn solid_project(w: u32, h: u32, visual: &str, extra: &str) -> core::Project {
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{w},"height":{h}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"a","start":0,"src_in":0,"src_out":4000000,"source":{{"type":"solid","color":"#ffffff"}},"visual":{visual}{extra}}}]}}]}}"##
    );
    core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}\n{json}"))
}

#[test]
fn selection_quad_matches_the_closed_form() {
    let Some(gpu) = gpu() else { return };
    let mut rend = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(16, 1920) as u32, r.range(16, 1080) as u32);
        let (x, y) = (r.d(-300.0, 300.0), r.d(-300.0, 300.0));
        let (sx, sy) = (r.d(0.2, 3.0), r.d(0.2, 3.0));
        let rot = if seed % 4 == 0 { 0.0 } else { r.d(-360.0, 360.0) };
        let visual = format!(r#"{{"transform":{{"x":{x},"y":{y},"scale_x":{sx},"scale_y":{sy},"rotation":{rot}}}}}"#);
        let p = solid_project(w, h, &visual, "");
        let q = rend.quads_at(&p, 100_000, &mut src);
        assert_eq!(q.len(), 1, "seed {seed}");
        let (s, c) = (rot as f32).to_radians().sin_cos();
        let center = [w as f32 / 2.0 + x as f32, h as f32 / 2.0 + y as f32];
        let half = [w as f32 / 2.0 * sx as f32, h as f32 / 2.0 * sy as f32];
        for (i, (hx, hy)) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().enumerate() {
            let (dx, dy) = (hx * half[0], hy * half[1]);
            let want = [center[0] + c * dx - s * dy, center[1] + s * dx + c * dy];
            let got = q[0].1[i];
            let tol = 0.05 + 1e-5 * w.max(h) as f32;
            assert!((got[0] - want[0]).abs() <= tol && (got[1] - want[1]).abs() <= tol, "seed {seed} {w}×{h} 位移 ({x},{y}) 缩放 ({sx},{sy}) 旋转 {rot}：第 {i} 个角 想要 {want:?} 实得 {got:?}");
        }
    }
}

#[test]
fn animation_footprints_match_the_fx_state() {
    use yunxin_render_fx::anims::{self, Slot};
    let Some(gpu) = gpu() else { return };
    let mut rend = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    let mut c = 0;
    let mut by_kind = std::collections::BTreeSet::new();
    let (w, h) = (64u32, 48u32);
    for a in anims::ANIMS {
        for seed in 1..=10u64 {
            let mut r = Rng::new(seed * 7 + 3);
            let dur = r.range(300_000, 2_000_000);
            let len = 4_000_000i64;
            let slot = match a.slot {
                Slot::In => "in",
                Slot::Out => "out",
                Slot::Loop => "loop",
            };
            let t = match a.slot {
                Slot::In => r.range(0, dur - 1),
                Slot::Out => len - dur + r.range(0, dur - 1),
                Slot::Loop => r.range(0, len - 1),
            };
            let visual = format!(r#"{{"anim":{{"{slot}":{{"name":"{}","duration":{dur}}}}}}}"#, a.id);
            let p = solid_project(w, h, &visual, "");
            let layers = core::layers_at(&p, t);
            assert_eq!(layers.len(), 1);
            let named: Vec<(&str, f32)> = layers[0].anims.iter().map(|x| (x.name.as_str(), x.progress as f32)).collect();
            assert_eq!(named.len(), 1, "动画 {} t={t}：core 报了 {} 个动画", a.id, named.len());
            let s = anims::combined(named);
            let simple = s.blur == 0.0 && s.rotate_y == 0.0 && (s.brightness - 1.0).abs() < 1e-4 && (s.saturate - 1.0).abs() < 1e-4 && s.clip == yunxin_render_fx::layer::Clip::None;
            if !simple || s.scale < 0.15 {
                continue;
            }
            rend.render_at(&p, t, (w, h), &mut src).unwrap();
            let img = rend.compositor().read_rgba().unwrap();
            let g = Geo { size: [w as f32, h as f32], center: [w as f32 / 2.0 + s.tx * w as f32, h as f32 / 2.0 + s.ty * h as f32], scale: [s.scale, s.scale], rotation: s.rotate, anchor: [0.0, 0.0], flip: [false, false], crop: [0.0; 4], radius: 0.0 };
            let (n, bad) = compare_shape(&img, w, h, &g, 1.5, 255.0 * s.opacity);
            assert!(bad.is_empty(), "动画 {} {slot} t={t} 进度 {:?} 状态 {s:?}：{} 个像素不对，例如 {:?}", a.id, layers[0].anims[0].progress, bad.len(), &bad[..bad.len().min(3)]);
            c += n;
            by_kind.insert(a.id);
        }
    }
    assert!(c > 30_000 && by_kind.len() >= 30, "查到的太少：{c} 个像素、{} 个动画", by_kind.len());
}

#[test]
fn every_transition_starts_on_the_front_clip_and_ends_on_the_next() {
    use yunxin_render_fx::transitions::TRANSITIONS;
    let Some(gpu) = gpu() else { return };
    let mut rend = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    for tr in TRANSITIONS {
        for seed in 1..=6u64 {
            let mut r = Rng::new(seed * 13 + 1);
            let ca = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
            let cb = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
            let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
            let (l1, l2) = (r.range(1_500_000, 3_000_000), r.range(1_500_000, 3_000_000));
            let d = r.range(200_000, 1_200_000);
            let p = two_clip_project(l1, l2, d, 0, 0, &hex(ca), &hex(cb), tr.id);
            let (wa, wb) = (l1 - d / 2, l1 + (d - d / 2));
            rend.render_at(&p, wa, (48, 48), &mut src).unwrap();
            let first = rend.compositor().read_rgba().unwrap();
            rend.render_at(&p, wb - 1, (48, 48), &mut src).unwrap();
            let last = rend.compositor().read_rgba().unwrap();
            for (img, want, what) in [(&first, ca, "第一刻"), (&last, cb, "最后一刻")] {
                for y in (0..48).step_by(7) {
                    for x in (0..48).step_by(5) {
                        let g = px(img, 48, x, y);
                        assert!((0..3).all(|i| g[i].abs_diff(want[i]) <= 3), "转场 {} {what}：({x},{y}) 是 {g:?}，应该是纯 {want:?}（窗口 {wa}–{wb}，时长 {d}）", tr.id);
                    }
                }
            }
        }
    }
}

#[test]
fn a_reused_compositor_draws_exactly_what_a_fresh_one_does() {
    let Some(gpu) = gpu() else { return };
    let mut shared = Compositor::new(&gpu);
    let sizes = [(17u32, 13u32), (32, 32), (64, 40), (33, 64), (48, 30)];
    let pattern: Vec<u8> = (0..24 * 20).flat_map(|i| [(i * 37 % 256) as u8, (i * 91 % 256) as u8, ((i / 24) * 12 % 256) as u8, 255]).collect();
    let img = Image::from_rgba8(&gpu, 24, 20, &pattern, true);
    let build = |r: &mut Rng, w: u32, h: u32| -> Frame {
        let mut f = Frame::new(w, h);
        f.seed = r.range(0, 1000) as u32;
        f.background = if r.range(0, 2) == 0 { Background::Image { image: &img, blur: r.f(0.0, 8.0), regions: Vec::new(), adjust: Adjust::default(), lut: None } } else { Background::Color([r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0), 1.0]) };
        for _ in 0..r.range(1, 3) {
            let src = if r.range(0, 1) == 0 { Source::Solid([r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.3, 1.0)]) } else { Source::Image(&img) };
            let mut l = Layer::new(src, [r.f(6.0, w as f32), r.f(6.0, h as f32)], [r.f(0.0, w as f32), r.f(0.0, h as f32)]);
            l.scale = [r.f(0.4, 1.5), r.f(0.4, 1.5)];
            l.rotation = r.f(-90.0, 90.0);
            l.opacity = r.f(0.3, 1.0);
            l.blend = ALL_BLENDS[r.range(0, 16) as usize];
            l.crop = [r.f(0.0, 0.2), r.f(0.0, 0.2), r.f(0.0, 0.2), r.f(0.0, 0.2)];
            l.corner_radius = if r.range(0, 1) == 0 { r.f(0.0, 0.5) } else { 0.0 };
            if r.range(0, 2) == 0 {
                l.blur = r.f(0.0, 5.0);
            }
            if r.range(0, 3) == 0 {
                l.glow = r.f(1.0, 5.0);
            }
            if r.range(0, 2) == 0 {
                l.adjust = Adjust { exposure: r.f(-0.5, 0.5), contrast: r.f(-0.5, 0.5), saturation: r.f(-0.5, 0.5), hue: r.f(-180.0, 180.0), grayscale: r.f(0.0, 1.0), invert: r.f(0.0, 0.5), vignette: r.f(0.0, 0.5), grain: r.f(0.0, 0.5), sharpen: r.f(0.0, 0.5), ..Default::default() };
            }
            if r.range(0, 3) == 0 {
                l.mask = Some(Mask::new(MaskShape::Ellipse));
            }
            if r.range(0, 3) == 0 {
                l.regions.push(Region { rect: [0.1, 0.1, 0.5, 0.5], ellipse: false, feather: 0.0, kind: if r.range(0, 1) == 0 { RegionKind::Mosaic(4.0) } else { RegionKind::Blur(2.0) } });
            }
            f.layers.push(l);
        }
        f
    };
    for seed in 1..=30u64 {
        let (w, h) = sizes[(seed % 5) as usize];
        let mut r = Rng::new(seed);
        let frame = build(&mut r, w, h);
        let mut fresh = Compositor::new(&gpu);
        fresh.render(&frame).unwrap();
        let want = fresh.read_rgba().unwrap();
        let mut r2 = Rng::new(seed * 1000 + 7);
        let (nw, nh) = sizes[((seed + 2) % 5) as usize];
        let noise = build(&mut r2, nw, nh);
        shared.render(&noise).unwrap();
        shared.render(&frame).unwrap();
        let got = shared.read_rgba().unwrap();
        assert_eq!(got, want, "seed {seed}：{w}×{h} 旧合成器画出来的跟新的不一样");
        shared.render(&frame).unwrap();
        assert_eq!(shared.read_rgba().unwrap(), want, "seed {seed}：同一帧连画两遍不一样");
    }
}

const CLIPS: [(yunxin_render_fx::layer::Clip, f32); 8] = [
    (yunxin_render_fx::layer::Clip::Circle, 0.75),
    (yunxin_render_fx::layer::Clip::Diamond, 1.0),
    (yunxin_render_fx::layer::Clip::Star, 2.6),
    (yunxin_render_fx::layer::Clip::Slash, 1.0),
    (yunxin_render_fx::layer::Clip::Blinds, 1.02),
    (yunxin_render_fx::layer::Clip::Clock, 1.0),
    (yunxin_render_fx::layer::Clip::Doors, 1.0),
    (yunxin_render_fx::layer::Clip::Wipe, 1.0),
];

fn clipped_area(c: &mut Compositor, w: u32, h: u32, clip: yunxin_render_fx::layer::Clip, k: f32) -> (f32, u8) {
    let mut l = solid_full(w, h, [1.0; 4]);
    l.clip = Some((clip, k));
    let img = paint(c, w, h, [0.0, 0.0, 0.0, 1.0], vec![l]);
    let sum: f32 = img.chunks(4).map(|p| p[0] as f32 / 255.0).sum();
    (sum / (w * h) as f32, img.chunks(4).map(|p| p[0]).min().unwrap_or(0))
}

#[test]
fn clip_shapes_grow_monotonically_and_cover_the_frame_at_full_size() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let sizes = [(48u32, 48u32), (64, 36), (36, 64), (72, 36), (40, 30)];
    for (clip, full) in CLIPS {
        for (w, h) in sizes {
            let mut prev = 0.0;
            for i in 0..=20 {
                let k = full * i as f32 / 20.0;
                let (area, _) = clipped_area(&mut c, w, h, clip, k);
                assert!(area >= prev - 0.01, "{clip:?} {w}×{h}：k={k} 面积 {area:.3} 比前一个 {prev:.3} 小");
                prev = area;
            }
            let (area, min) = clipped_area(&mut c, w, h, clip, full);
            assert!(min >= 250 && area > 0.995, "{clip:?} {w}×{h}：大小 {full}（说明里的“盖满”）面积只有 {area:.4}，最暗的像素 {min}");
        }
    }
}

#[test]
fn every_core_effect_parameter_is_read_by_the_renderer() {
    use yunxin_render::face::Look;
    assert!(core::fields::NOT_DRAWN.is_empty() && core::fields::EFFECTS_NOT_DRAWN.is_empty(), "又有字段写了不画：{:?} {:?}", core::fields::NOT_DRAWN, core::fields::EFFECTS_NOT_DRAWN);
    let signature = |e: &core::EffectRef| {
        let mut l = core::Layer::default();
        l.visual.effects = vec![e.clone()];
        let out = core_adapter::layer_scaled(&l, Source::Solid([0.5; 4]), [100.0, 100.0], 1.0, None);
        format!("{:?}|{:?}|{:?}|{:?}|{:?}", out.chroma_key, out.beauty, Reshape::of(&l.visual.effects), Look::of(&l.visual.effects), core_adapter::cutout_softness(&l.visual))
    };
    let mut n = 0;
    for (name, _, params) in core::fields::EFFECTS {
        for (key, _, lo, hi, def) in params.iter() {
            if *name == "cutout" && *key != "softness" {
                continue;
            }
            let base = signature(&core::EffectRef { name: name.to_string(), params: Default::default() });
            let moved = [*lo, *hi, (*lo + *hi) / 2.0, *def * 0.5 + 0.1].iter().filter(|v| (**v - *def).abs() > 1e-9).any(|v| signature(&core::EffectRef { name: name.to_string(), params: [(key.to_string(), *v)].into() }) != base);
            assert!(moved, "效果 {name} 的参数 {key}：改了值，render 读出来的东西一点没变（没人读它）");
            n += 1;
        }
    }
    assert!(n >= 25, "查了 {n}");
}

#[test]
fn clip_shapes_cover_ultra_wide_frames_at_full_size() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut failures = Vec::new();
    for (clip, full) in CLIPS {
        for (w, h) in [(84u32, 36u32), (235, 100), (96, 36), (108, 36), (120, 40)] {
            let (area, min) = clipped_area(&mut c, w, h, clip, full);
            if min < 250 {
                failures.push(format!("{clip:?} {w}×{h}：面积 {area:.4}，最暗像素 {min}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn clip_shapes_at_size_zero_draw_nothing() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut failures = Vec::new();
    for (clip, _) in CLIPS {
        for (w, h) in [(48u32, 48u32), (64, 36), (36, 64), (40, 30), (18, 36), (45, 80)] {
            let (area, _) = clipped_area(&mut c, w, h, clip, 0.0);
            if area != 0.0 {
                failures.push(format!("{clip:?} {w}×{h}：大小 0 还画出了 {area:.3} 的面积"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
