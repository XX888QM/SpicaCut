use yunxin_render::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (input, output) = (std::path::Path::new(&args[1]), std::path::Path::new(&args[2]));
    let (w, h, data) = harness::read_image_any(input).unwrap();
    let gpu = Gpu::new().unwrap();
    let img = Image::from_rgba8(&gpu, w, h, &data, false);
    let mut c = Compositor::new(&gpu);
    let mut sheet = vec![0u8; (w * 3 * h * 4) as usize];
    for (k, b) in [None, Some(Beauty::default()), Some(Beauty { smooth: 1.0, whiten: 1.0, sharpen: 0.0 })].into_iter().enumerate() {
        let mut l = Layer::new(Source::Image(&img), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
        l.beauty = b;
        c.render(&Frame::new(w, h).with(l)).unwrap();
        let px = c.read_rgba().unwrap();
        for y in 0..h as usize {
            let row = &px[y * w as usize * 4..(y + 1) * w as usize * 4];
            let at = (y * 3 * w as usize + k * w as usize) * 4;
            sheet[at..at + row.len()].copy_from_slice(row);
        }
    }
    harness::write_png(output, w * 3, h, &sheet).unwrap();
}
