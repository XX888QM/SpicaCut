
use yunxin_core as core;
use yunxin_core::faces::FacePose;
use yunxin_render::reshape::{source_of, warps, Kind, Reshape, Reshaper, Warp};
use yunxin_render::*;

const SKIN: [u8; 3] = [232, 182, 150];
const EYE: [u8; 3] = [40, 30, 30];

fn face(k: f32) -> (u32, u32, Vec<u8>, FacePose) {
    let (w, h) = ((540.0 * k) as u32, (960.0 * k) as u32);
    let ell = |x: f32, y: f32, cx: f32, cy: f32, rx: f32, ry: f32| ((x - cx * k) / (rx * k)).powi(2) + ((y - cy * k) / (ry * k)).powi(2) <= 1.0;
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let stripe = if (x / (12.0 * k).max(1.0) as u32).is_multiple_of(2) { 90 } else { 150 };
            let mut c = [stripe, (stripe as u32 * 9 / 10) as u8, (40 + y * 160 / h) as u8];
            if ell(fx, fy, 270.0, 400.0, 100.0, 140.0) {
                c = SKIN;
            }
            for ex in [225.0, 315.0] {
                if ell(fx, fy, ex, 360.0, 16.0, 8.0) {
                    c = EYE;
                }
            }
            if ell(fx, fy, 270.0, 470.0, 30.0, 8.0) {
                c = [190, 60, 70];
            }
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let p = |x: f32, y: f32| [x / 540.0, y / 960.0];
    let pose = FacePose { eyes: [p(225.0, 360.0), p(315.0, 360.0)], nose: p(270.0, 410.0), mouth: [p(240.0, 470.0), p(300.0, 470.0)], bbox: [170.0 / 540.0, 260.0 / 960.0, 200.0 / 540.0, 280.0 / 960.0], weight: 1.0, mesh: vec![] };
    (w, h, px, pose)
}

fn read(gpu: &Gpu, img: &Image) -> Vec<u8> {
    let mut c = Compositor::new(gpu);
    let (w, h) = (img.width as f32, img.height as f32);
    c.render(&Frame::new(img.width, img.height).with(Layer::new(Source::Image(img), [w, h], [w / 2.0, h / 2.0]))).unwrap();
    c.read_rgba().unwrap()
}

fn moved_to(target: f32, y: f32, lo: f32, hi: f32, w: &[Warp]) -> f32 {
    let (mut a, mut b) = (lo, hi);
    for _ in 0..40 {
        let m = (a + b) / 2.0;
        if source_of([m, y], w)[0] < target {
            a = m;
        } else {
            b = m;
        }
    }
    (a + b) / 2.0
}

fn is(px: &[u8], w: u32, x: u32, y: u32, c: [u8; 3], tol: i32) -> bool {
    let i = ((y * w + x) * 4) as usize;
    (0..3).all(|j| (px[i + j] as i32 - c[j] as i32).abs() <= tol)
}
fn edge(px: &[u8], w: u32, y: u32, from: u32, step: i32, c: [u8; 3]) -> f32 {
    let mut x = from as i32;
    while !is(px, w, x as u32, y, c, 40) {
        x += step;
    }
    x as f32 + 0.5 - 0.5 * step as f32
}

#[test]
fn 大眼眼睛变宽_瘦脸脸颊往里收_远处一个像素都不变() {
    let gpu = Gpu::new().unwrap();
    let (w, h, px, pose) = face(1.0);
    let img = Image::from_rgba8(&gpu, w, h, &px, false);
    let before = read(&gpu, &img);
    let ws = warps(&[pose], [w as f32, h as f32], Reshape { slim: 1.0, eyes: 1.0 });
    assert_eq!(ws.iter().filter(|x| matches!(x.kind, Kind::Scale(_))).count(), 2);
    let mut r = Reshaper::new(&gpu);
    let out = r.warp(&gpu, "c1", &img, &ws);
    let after = read(&gpu, &out);

    let (l0, r0) = (edge(&before, w, 360, 225, -1, SKIN) , edge(&before, w, 360, 225, 1, SKIN));
    let (l1, r1) = (edge(&after, w, 360, 225, -1, SKIN), edge(&after, w, 360, 225, 1, SKIN));
    let (el, er) = (moved_to(l0, 360.5, 150.0, 225.0, &ws), moved_to(r0, 360.5, 225.0, 300.0, &ws));
    eprintln!("左眼宽 {:.1} → {:.1}（算的 {:.1}）", r0 - l0, r1 - l1, er - el);
    assert!((l1 - el).abs() <= 1.5 && (r1 - er).abs() <= 1.5, "眼睛的边 {l1} {r1}，算的 {el} {er}");
    assert!(r1 - l1 > (r0 - l0) * 1.1, "大眼拉满眼睛要宽一成以上");

    let pushes: Vec<&Warp> = ws.iter().filter(|x| matches!(x.kind, Kind::Push(_))).collect();
    let y = pushes[0].c[1].round() as u32;
    let (a0, b0) = (edge(&before, w, y, 20, 1, SKIN), edge(&before, w, y, 520, -1, SKIN));
    let (a1, b1) = (edge(&after, w, y, 20, 1, SKIN), edge(&after, w, y, 520, -1, SKIN));
    let (ea, eb) = (moved_to(a0, y as f32 + 0.5, 100.0, 270.0, &ws), moved_to(b0, y as f32 + 0.5, 270.0, 440.0, &ws));
    eprintln!("第 {y} 行脸宽 {:.1} → {:.1}（算的 {:.1}），左边往里 {:.1}，右边往里 {:.1}", b0 - a0, b1 - a1, eb - ea, a1 - a0, b0 - b1);
    assert!((a1 - ea).abs() <= 1.5 && (b1 - eb).abs() <= 1.5, "脸的边 {a1} {b1}，算的 {ea} {eb}");
    assert!(a1 - a0 >= 3.0 && b0 - b1 >= 3.0, "瘦脸拉满两边各往里收 3 像素以上");

    let mut far = 0;
    for yy in 0..h {
        for xx in 0..w {
            let p = [xx as f32 + 0.5, yy as f32 + 0.5];
            if source_of(p, &ws) == p {
                let i = ((yy * w + xx) * 4) as usize;
                assert_eq!(&before[i..i + 4], &after[i..i + 4], "({xx}, {yy}) 不该变");
                far += 1;
            }
        }
    }
    assert!(far > (w * h) as usize * 8 / 10, "变形只在脸上：{far}");
    let sheet: Vec<u8> = (0..h).flat_map(|yy| before[(yy * w * 4) as usize..((yy + 1) * w * 4) as usize].iter().chain(&after[(yy * w * 4) as usize..((yy + 1) * w * 4) as usize]).copied().collect::<Vec<_>>()).collect();
    let dir = std::env::temp_dir().join("yunxin-render-reshape");
    std::fs::create_dir_all(&dir).unwrap();
    yunxin_render::harness::write_png(&dir.join("假脸前后.png"), w * 2, h, &sheet).unwrap();
}

fn nv12(w: u32, h: u32, px: &[u8]) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; w * h * 3 / 2];
    let yuv = |i: usize| {
        let (r, g, b) = (px[i] as f32, px[i + 1] as f32, px[i + 2] as f32);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        (16.0 + y * 219.0 / 255.0, 128.0 + (b - y) / 1.8556 * 224.0 / 255.0, 128.0 + (r - y) / 1.5748 * 224.0 / 255.0)
    };
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = yuv((y * w + x) * 4).0.round() as u8;
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let (_, u, v) = yuv(((2 * y) * w + 2 * x) * 4);
            out[w * h + (y * w / 2 + x) * 2] = u.round() as u8;
            out[w * h + (y * w / 2 + x) * 2 + 1] = v.round() as u8;
        }
    }
    out
}

#[test]
fn nv12_一样挪_1080x1920_一秒能做几帧() {
    let gpu = Gpu::new().unwrap();
    let (w, h, px, pose) = face(2.0);
    let img = Image::from_nv12(&gpu, w, h, &nv12(w, h, &px), YuvMatrix::Bt709, false).unwrap();
    let before = read(&gpu, &img);
    let ws = warps(&[pose], [w as f32, h as f32], Reshape { slim: 1.0, eyes: 1.0 });
    let mut r = Reshaper::new(&gpu);
    let out = r.warp(&gpu, "c1", &img, &ws);
    let after = read(&gpu, &out);
    let (l0, r0) = (edge(&before, w, 720, 450, -1, SKIN), edge(&before, w, 720, 450, 1, SKIN));
    let (l1, r1) = (edge(&after, w, 720, 450, -1, SKIN), edge(&after, w, 720, 450, 1, SKIN));
    assert!(r1 - l1 > (r0 - l0) * 1.1, "NV12 眼睛也变宽：{} → {}", r0 - l0, r1 - l1);
    for (x0, y0) in [(0u32, 0u32), (0, h - 100)] {
        for yy in y0..y0 + 100 {
            let i = ((yy * w + x0) * 4) as usize;
            assert_eq!(&before[i..i + w as usize * 4], &after[i..i + w as usize * 4], "第 {yy} 行不该变");
        }
    }
    let n = 300;
    let t = std::time::Instant::now();
    for _ in 0..n {
        r.warp(&gpu, "c1", &img, &ws);
    }
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let fps = n as f64 / t.elapsed().as_secs_f64();
    eprintln!("1080×1920 NV12 美型这一步：{fps:.0} 帧/秒");
    assert!(fps > 120.0, "太慢：{fps:.0} 帧/秒");
}

#[test]
fn 从草稿一路画到像素_关了不变() {
    let gpu = Gpu::new().unwrap();
    let (w, h, px, pose) = face(1.0);
    let dir = std::env::temp_dir().join("yunxin-render-reshape-project");
    std::fs::create_dir_all(dir.join(".yunxin/faces")).unwrap();
    yunxin_render::harness::write_png(&dir.join("face.png"), w, h, &px).unwrap();
    let row: [f32; 15] = [pose.eyes[0][0], pose.eyes[0][1], pose.eyes[1][0], pose.eyes[1][1], pose.nose[0], pose.nose[1], pose.mouth[0][0], pose.mouth[0][1], pose.mouth[1][0], pose.mouth[1][1], pose.bbox[0], pose.bbox[1], pose.bbox[2], pose.bbox[3], 1.0];
    let frames = vec![format!("{row:?}"); 90].join(",");
    std::fs::write(dir.join(".yunxin/faces/f.json"), format!(r#"{{"spans":[{{"from":0,"fps":30.0,"count":90,"faces":[{{"start":0,"frames":[{frames}]}}]}}]}}"#)).unwrap();
    let project = |fx: &str| {
        let j = format!(r#"{{"version":1,"stage":{{"width":540,"height":960}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
            {{"id":"c1","start":0,"src_in":0,"src_out":3000000,"source":{{"type":"image","path":"face.png"}},"face_points":".yunxin/faces/f.json","visual":{{"effects":[{fx}]}}}}]}}]}}"#);
        core::Project::from_json(&j).unwrap()
    };
    let mut pr = ProjectRenderer::new(&gpu, yunxin_render_text::FontLib::new());
    let mut src = FileSources::new(&dir);
    let mut shot = |p: &core::Project| {
        pr.render_at(p, 1_000_000, (540, 960), &mut src).unwrap();
        pr.compositor().read_rgba().unwrap()
    };
    let off = shot(&project(""));
    let zero = shot(&project(r#"{"name":"reshape","params":{"slim":0,"eyes":0}}"#));
    assert_eq!(off, zero, "强度 0 跟没开一样");
    let on = shot(&project(r#"{"name":"reshape","params":{"slim":1,"eyes":1}}"#));
    let (l0, r0) = (edge(&off, w, 360, 225, -1, SKIN), edge(&off, w, 360, 225, 1, SKIN));
    let (l1, r1) = (edge(&on, w, 360, 225, -1, SKIN), edge(&on, w, 360, 225, 1, SKIN));
    assert!(r1 - l1 > (r0 - l0) * 1.1, "草稿里开了大眼，眼睛变宽：{} → {}", r0 - l0, r1 - l1);
}
