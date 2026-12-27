use std::time::Instant;
use yunxin_render::*;

fn main() {
    let gpu = Gpu::new().unwrap();
    let mut c = Compositor::new(&gpu);
    let (w, h) = (1080u32, 1920u32);
    let mut nv = vec![128u8; (w * h * 3 / 2) as usize];
    for (i, v) in nv[..(w * h) as usize].iter_mut().enumerate() {
        *v = (16 + (i % w as usize) * 219 / w as usize) as u8;
    }
    let video = Image::from_nv12(&gpu, w, h, &nv, YuvMatrix::Bt709, false).unwrap();
    let pip_data: Vec<u8> = (0..1280 * 720).flat_map(|i| [(i % 256) as u8, (i / 1280 % 256) as u8, 128, 255]).collect();
    let pip = Image::from_rgba8(&gpu, 1280, 720, &pip_data, true);
    let text_data: Vec<u8> = (0..1000 * 200).flat_map(|i| if (i / 7) % 3 == 0 { [200, 200, 200, 200] } else { [0, 0, 0, 0] }).collect();
    let text = Image::from_rgba8(&gpu, 1000, 200, &text_data, true);
    let mut cube = String::from("LUT_3D_SIZE 33\n");
    for b in 0..33 {
        for g in 0..33 {
            for r in 0..33 {
                cube += &format!("{} {} {}\n", (r as f32 / 32.0).powf(0.9), g as f32 / 32.0, (b as f32 / 32.0).powf(1.1));
            }
        }
    }
    let lut = Lut::from_cube(&gpu, &cube).unwrap();

    let frame = |seed: u32| {
        let mut f = Frame::new(w, h);
        f.seed = seed;
        let mut v = Layer::new(Source::Image(&video), [1080.0, 1920.0], [540.0, 960.0]);
        v.lut = Some((&lut, 1.0));
        v.adjust = Adjust { contrast: 0.2, saturation: 0.1, temperature: 0.2, ..Default::default() };
        f.layers.push(v);
        let mut p = Layer::new(Source::Image(&pip), [960.0, 540.0], [540.0, 700.0]);
        p.mask = Some(Mask { feather: 0.1, w: 0.9, h: 0.9, ..Mask::new(MaskShape::Ellipse) });
        p.rotation = 5.0;
        f.layers.push(p);
        f.layers.push(Layer::new(Source::Image(&text), [1000.0, 200.0], [540.0, 1600.0]));
        f
    };
    let wait = |g: &Gpu| g.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    for i in 0..20 {
        c.render(&frame(i)).unwrap();
    }
    wait(&gpu);
    let n = 600;
    let t = Instant::now();
    for i in 0..n {
        c.render(&frame(i)).unwrap();
    }
    wait(&gpu);
    let only = n as f64 / t.elapsed().as_secs_f64();
    let n2 = 300;
    let t = Instant::now();
    for i in 0..n2 {
        video.write_nv12(&gpu, &nv).unwrap();
        c.render(&frame(i)).unwrap();
        let _ = c.read_nv12().unwrap();
    }
    let nv12 = n2 as f64 / t.elapsed().as_secs_f64();
    let t = Instant::now();
    for i in 0..n2 {
        c.render(&frame(i)).unwrap();
        let _ = c.read_rgba().unwrap();
    }
    let rgba = n2 as f64 / t.elapsed().as_secs_f64();
    println!("1080×1920，3 层 + LUT + 蒙版：");
    println!("  只合成（留在 GPU，给预览）：{only:.0} 帧/秒");
    println!("  上传 NV12 视频帧 + 合成 + 读回 NV12（给编码器）：{nv12:.0} 帧/秒");
    println!("  合成 + 读回 RGBA：{rgba:.0} 帧/秒");

    let mut skin = vec![0u8; (w * h * 3 / 2) as usize];
    for (i, v) in skin[..(w * h) as usize].iter_mut().enumerate() {
        *v = 160 + (i * 7919 % 31) as u8;
    }
    for p in skin[(w * h) as usize..].chunks_exact_mut(2) {
        p.copy_from_slice(&[112, 151]);
    }
    let face = Image::from_nv12(&gpu, w, h, &skin, YuvMatrix::Bt709, false).unwrap();
    let max = Beauty { smooth: 1.0, whiten: 1.0, sharpen: 0.0 };
    let key = Some(ChromaKey::default());
    println!("1080×1920 一层视频（每帧上传 NV12 + 合成，留在 GPU）：");
    let fx = |blur: f32, glow: f32, hue: f32| (blur, glow, Adjust { hue, grayscale: (hue != 0.0) as u8 as f32, invert: 0.0, ..Default::default() });
    let plain = fx(0.0, 0.0, 0.0);
    for (name, chroma_key, beauty, (blur, glow, adjust)) in [
        ("都不开", None, None, plain),
        ("色度抠图", key, None, plain),
        ("美颜默认", None, Some(Beauty::default()), plain),
        ("美颜拉满", None, Some(max), plain),
        ("抠图 + 美颜拉满", key, Some(max), plain),
        ("色相 + 黑白", None, None, fx(0.0, 0.0, 90.0)),
        ("模糊 8", None, None, fx(8.0, 0.0, 0.0)),
        ("模糊 40", None, None, fx(40.0, 0.0, 0.0)),
        ("发光 8", None, None, fx(0.0, 8.0, 0.0)),
        ("发光 40", None, None, fx(0.0, 40.0, 0.0)),
        ("模糊 20 + 发光 20", None, None, fx(20.0, 20.0, 0.0)),
    ] {
        let mut l = Layer::new(Source::Image(&face), [1080.0, 1920.0], [540.0, 960.0]);
        l.chroma_key = chroma_key;
        l.beauty = beauty;
        (l.blur, l.glow, l.adjust) = (blur, glow, adjust);
        let one = |seed| Frame { seed, ..Frame::new(w, h) }.with(l.clone());
        for i in 0..20 {
            c.render(&one(i)).unwrap();
        }
        wait(&gpu);
        let t = Instant::now();
        for i in 0..n {
            face.write_nv12(&gpu, &skin).unwrap();
            c.render(&one(i)).unwrap();
        }
        wait(&gpu);
        println!("  {name}：{:.0} 帧/秒", n as f64 / t.elapsed().as_secs_f64());
    }
}
