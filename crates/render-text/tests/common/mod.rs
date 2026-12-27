#![allow(dead_code)]
use yunxin_render_text::*;

pub mod test_fonts;
pub use test_fonts::fonts;

pub fn engine() -> TextEngine {
    TextEngine::new(fonts())
}

pub fn frame(w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).unwrap();
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let y = (i as u32 / w) as f32 / h as f32;
        let x = (i as u32 % w) as f32 / w as f32;
        let r = (60.0 + 140.0 * y) as u8;
        let g = (90.0 + 80.0 * x) as u8;
        let b = (140.0 - 60.0 * y) as u8;
        *px = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    }
    pm
}

pub fn place(frame: &mut Pixmap, d: &Drawn, cx: f32, cy: f32) {
    let b = d.block;
    let t = Transform::from_translate(cx + b.dx, cy + b.dy)
        .pre_rotate(b.rotate)
        .pre_scale(b.sx, b.sy)
        .pre_translate(-d.anchor.0, -d.anchor.1);
    let paint = tiny_skia::PixmapPaint { opacity: b.opacity, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
    frame.draw_pixmap(0, 0, d.image.as_ref().as_ref(), &paint, t, None);
}

pub fn golden(name: &str, pm: &Pixmap) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let path = dir.join(format!("{name}.png"));
    if test_fonts::reference() && (std::env::var_os("UPDATE_GOLDEN").is_some() || !path.exists()) {
        pm.save_png(&path).unwrap();
        return;
    }
    let want = Pixmap::load_png(&path).unwrap();
    assert_eq!((want.width(), want.height()), (pm.width(), pm.height()), "{name} 大小变了");
    let (a, b) = (want.data(), pm.data());
    if !test_fonts::reference() {
        let bg = frame(pm.width(), pm.height());
        test_fonts::assert_text_coverage(name, pm.width(), bg.data(), a, b);
        return;
    }
    let diff: u64 = a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum();
    let bad = a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| p.abs_diff(*q) > 24)).count();
    let mean = diff as f64 / a.len() as f64;
    if mean > 0.05 || bad > 50 {
        let out = dir.join(format!("{name}.actual.png"));
        pm.save_png(&out).unwrap();
        panic!("{name} 跟标准图不一样：平均差 {mean:.3}，明显不同的像素 {bad} 个，实际结果在 {}", out.display());
    }
}
