
use image::{imageops, RgbaImage};
use std::path::{Path, PathBuf};
use yunxin_render_fx::{anims, effects, filters, gpu::Gpu, transitions, EffectParams, FxRenderer, Grade};

const S: u32 = 300;
const BIG: u32 = 720;

fn lib_dir() -> PathBuf {
    std::env::var_os("YUNXIN_LIBRARY").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/library"))
}

fn cover(path: &Path, w: u32, h: u32) -> RgbaImage {
    let img = image::open(path).unwrap_or_else(|e| panic!("读不了 {}: {e}", path.display())).to_rgba8();
    let k = (w as f32 / img.width() as f32).max(h as f32 / img.height() as f32);
    let (sw, sh) = ((img.width() as f32 * k).ceil() as u32, (img.height() as f32 * k).ceil() as u32);
    let big = imageops::resize(&img, sw.max(w), sh.max(h), imageops::FilterType::Triangle);
    imageops::crop_imm(&big, (big.width() - w) / 2, (big.height() - h) / 2, w, h).to_image()
}

fn on_black(px: Vec<u8>, w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::from_raw(w, h, px).expect("尺寸对");
    for p in img.pixels_mut() {
        p.0[3] = 255;
    }
    img
}

fn strip(tiles: &[RgbaImage]) -> RgbaImage {
    let gap = 6;
    let (w, h) = (tiles[0].width(), tiles[0].height());
    let mut out = RgbaImage::from_pixel(tiles.len() as u32 * (w + gap) - gap, h, image::Rgba([40, 40, 40, 255]));
    for (i, t) in tiles.iter().enumerate() {
        imageops::overlay(&mut out, t, (i as u32 * (w + gap)) as i64, 0);
    }
    out
}

fn grid(rows: &[RgbaImage]) -> RgbaImage {
    let gap = 6;
    let w = rows.iter().map(|r| r.width()).max().unwrap_or(1);
    let h: u32 = rows.iter().map(|r| r.height() + gap).sum();
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([40, 40, 40, 255]));
    let mut y = 0;
    for r in rows {
        imageops::overlay(&mut out, r, 0, y as i64);
        y += r.height() + gap;
    }
    out
}

fn diff(a: &RgbaImage, b: &RgbaImage) -> f32 {
    let mut s = 0u64;
    for (p, q) in a.pixels().zip(b.pixels()) {
        for c in 0..3 {
            s += (p.0[c] as i32 - q.0[c] as i32).unsigned_abs() as u64;
        }
    }
    s as f32 / (a.width() * a.height() * 3) as f32
}

fn poster(id: &str) -> Option<RgbaImage> {
    let p = lib_dir().join(id).join("poster.jpg");
    p.exists().then(|| cover(&p, S, S))
}

struct Ctx {
    gpu: Gpu,
    fx: FxRenderer,
    out: PathBuf,
}

impl Ctx {
    fn run(&self, w: u32, h: u32, draw: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView)) -> RgbaImage {
        let target = self.gpu.texture(w, h);
        let view = target.create_view(&Default::default());
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        draw(&mut enc, &view);
        self.gpu.queue.submit([enc.finish()]);
        on_black(self.gpu.download(&target), w, h)
    }
    fn run_small(&self, draw: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView)) -> RgbaImage {
        imageops::resize(&self.run(BIG, BIG, draw), S, S, imageops::FilterType::Triangle)
    }
    fn save(&self, rel: &str, img: &RgbaImage) {
        let p = self.out.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        img.save(&p).unwrap();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let catalog = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog.json");
    std::fs::write(&catalog, yunxin_render_fx::catalog::catalog_json()).unwrap();
    if args.iter().any(|a| a == "--catalog") {
        println!("写好 {}", catalog.display());
        return;
    }
    let only = |id: &str| args.is_empty() || args.iter().any(|a| a == id);
    let gpu = Gpu::new().expect("要 GPU");
    let fx = FxRenderer::new(&gpu.device, yunxin_render_fx::gpu::FORMAT);
    let ctx = Ctx { gpu, fx, out: Path::new(env!("CARGO_MANIFEST_DIR")).join("sheets") };
    let samples = lib_dir().join("samples");
    let (a, b) = if samples.join("fruit.jpg").is_file() && samples.join("sea.jpg").is_file() {
        (samples.join("fruit.jpg"), samples.join("sea.jpg"))
    } else {
        let mocks = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/ui/src/api/mock-media");
        (mocks.join("t5.jpg"), mocks.join("t6.jpg"))
    };
    let fruit = cover(&a, BIG, BIG);
    let sea = cover(&b, BIG, BIG);
    let up = |img: &RgbaImage| ctx.gpu.upload(img.width(), img.height(), img.as_raw());
    let (ta, tb) = (up(&fruit), up(&sea));
    let (va, vb) = (ta.create_view(&Default::default()), tb.create_view(&Default::default()));

    for tr in transitions::TRANSITIONS.iter().filter(|t| only(t.id)) {
        let shot = |p: f32| ctx.run_small(|enc, v| ctx.fx.transition(enc, tr, p, 0, &va, &vb, v, (BIG, BIG)));
        let mine = shot(transitions::poster_progress(tr));
        let mut tiles = Vec::new();
        let old = poster(&format!("transitions/yx-{}", tr.id));
        if let Some(o) = &old {
            println!("转场 {:12} {:6} 跟现版差 {:5.1}", tr.id, tr.name, diff(o, &mine));
            tiles.push(o.clone());
        } else {
            println!("转场 {:12} {:6} （现版没有，剪映补的）", tr.id, tr.name);
        }
        tiles.push(mine);
        for p in [0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9] {
            tiles.push(shot(p));
        }
        ctx.save(&format!("transitions/{}.png", tr.id), &strip(&tiles));
    }

    let dark = |img: &RgbaImage| {
        let mut d = img.clone();
        for p in d.pixels_mut() {
            for (c, k) in [6.0f32, 10.0, 20.0].iter().enumerate() {
                p.0[c] = (p.0[c] as f32 * 0.5 + k * 0.5).round() as u8;
            }
        }
        d
    };
    let tsd = up(&dark(&sea));
    let vsd = tsd.create_view(&Default::default());
    for e in effects::EFFECTS.iter().filter(|e| only(e.id)) {
        let bg = if e.poster.1 { &vsd } else { &va };
        let shot = |t: f32| ctx.run_small(|enc, v| ctx.fx.effect(enc, e, t, &EffectParams::default(), None, bg, v, (BIG, BIG)));
        let mine = shot(e.poster.0);
        let mut tiles = Vec::new();
        if let Some(o) = poster(&format!("effects/yx-{}", e.id)) {
            println!("特效 {:14} {:8} 跟现版差 {:5.1}", e.id, e.name, diff(&o, &mine));
            tiles.push(o);
        } else {
            println!("特效 {:14} {:8} （现版没有缩略图）", e.id, e.name);
        }
        tiles.push(mine);
        for t in [0.5, 1.0, 1.5, 2.0, 2.5, 3.0] {
            tiles.push(shot(t));
        }
        ctx.save(&format!("effects/{}.png", e.id), &strip(&tiles));
    }

    if only("filters") || args.is_empty() {
        let s = 200;
        let f2 = cover(&a, s, s);
        let s2 = cover(&b, s, s);
        let (tf, ts) = (up(&f2), up(&s2));
        let (vf, vs) = (tf.create_view(&Default::default()), ts.create_view(&Default::default()));
        let mut rows = Vec::new();
        for f in filters::FILTERS {
            let g = Grade::filter(f, 1.0);
            let a = ctx.run(s, s, |enc, v| ctx.fx.grade(enc, &g, &vf, v, (s, s)));
            let b = ctx.run(s, s, |enc, v| ctx.fx.grade(enc, &g, &vs, v, (s, s)));
            rows.push(strip(&[f2.clone(), a, s2.clone(), b]));
        }
        ctx.save("filters/all.png", &grid(&rows));
        let mut rows = Vec::new();
        for l in filters::LOOKS {
            let a = ctx.run(s, s, |enc, v| {
                ctx.fx.filter_named(enc, l.id, 1.0, 1.0, &vf, v, (s, s));
            });
            let b = ctx.run(s, s, |enc, v| {
                ctx.fx.filter_named(enc, l.id, 1.0, 1.0, &vs, v, (s, s));
            });
            rows.push(strip(&[f2.clone(), a, s2.clone(), b]));
        }
        ctx.save("filters/looks.png", &grid(&rows));
        println!("滤镜、风格 → sheets/filters/");
    }

    if only("anims") || args.is_empty() {
        let s = 150;
        let f2 = cover(&a, s, s);
        let tf = up(&f2);
        let vf = tf.create_view(&Default::default());
        let mut rows = Vec::new();
        for a in anims::ANIMS {
            let tiles: Vec<_> = (0..9).map(|i| {
                let st = a.motion.at(i as f32 / 8.0);
                ctx.run(s, s, |enc, v| ctx.fx.layer(enc, &st, &vf, v, (s, s)))
            }).collect();
            rows.push(strip(&tiles));
        }
        ctx.save("anims/all.png", &grid(&rows));
        println!("片段动画 → sheets/anims/all.png（行序同 anims::ANIMS）");
    }
}
