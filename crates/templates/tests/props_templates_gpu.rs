#![cfg(feature = "gpu")]

#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_render as gfx;
use yunxin_templates::gpu::TemplateRenderer;

mod common;

#[path = "../tools/preview.rs"]
mod preview;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

fn fonts_lib() -> yunxin_render_text::FontLib {
    test_fonts::system_fonts()
}

struct StillsAsVideo(PathBuf);
impl gfx::Sources for StillsAsVideo {
    fn frame(&mut self, gpu: &gfx::Gpu, l: &yunxin_core::Layer) -> Option<Arc<gfx::Image>> {
        let yunxin_core::Source::Video { path, .. } = &l.source else { return None };
        let full = self.0.join(path);
        let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"240\" height=\"426\"><image href=\"{}\" width=\"240\" height=\"426\" preserveAspectRatio=\"none\"/></svg>", full.display());
        let pm = yunxin_templates::gpu::raster(&svg)?;
        Some(Arc::new(gfx::Image::from_rgba8(gpu, 240, 426, pm.data(), true)))
    }
    fn image(&mut self, _: &gfx::Gpu, _: &str) -> Option<Arc<gfx::Image>> {
        None
    }
    fn text_file(&mut self, _: &str) -> Option<String> {
        None
    }
}

type Size = (u32, u32);

fn cpu_frame(fonts: &preview::Fonts, template: &str, params: &Value, dir: &Path, secs: f64, (w, h): Size) -> Vec<u8> {
    use yunxin_templates::frame::{frame, Env};
    let (tpl, inst) = yunxin_templates::source::resolve(template, params).unwrap();
    let mut svg = preview::Svg::new(fonts);
    for (i, m) in inst.slot_media.iter().enumerate() {
        if let Some(m) = m {
            svg.media.insert(i, dir.join(&m.path).to_string_lossy().into_owned());
        }
    }
    let env = Env { ctx: yunxin_templates::layout::Ctx { stage: (tpl.stage.w, tpl.stage.h), measure: fonts, font: "hei".into() }, vars: &inst.vars };
    let at = (secs * 1e6).round() as i64;
    let mut live: Vec<_> = inst.clips.iter().filter(|c| c.start <= at && at < c.start + c.dur).collect();
    live.sort_by_key(|c| (std::cmp::Reverse(c.track), c.start));
    for c in live {
        if let yunxin_templates::PlacedBody::Layer { root } | yunxin_templates::PlacedBody::Media { root, .. } = &c.body {
            svg.layer(&frame(root, (at - c.start) as f64 / 1e6, c.dur as f64 / 1e6, &env));
        }
    }
    preview::raster(&svg.finish(tpl.stage.w, tpl.stage.h, w, h), fonts).data().to_vec()
}

fn gpu_frame(gpu: &gfx::Gpu, r: &mut TemplateRenderer, template: &str, params: &Value, dir: &Path, secs: f64, (w, h): Size) -> Vec<u8> {
    let img = r.render("c1", template, params, (secs * 1e6).round() as i64, (w, h), &mut StillsAsVideo(dir.to_path_buf())).unwrap_or_else(|e| panic!("{template} 第 {secs} 秒 GPU 没画出来：{e}\n{params}"));
    let mut c = gfx::Compositor::new(gpu);
    c.render(&gfx::Frame::new(w, h).with(gfx::Layer::new(gfx::Source::Image(&img), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]))).unwrap();
    c.read_rgba().unwrap()
}

fn diff_skipping_cells_at_the_edge(a: &[u8], b: &[u8], (w, h): Size, skip: u32) -> f32 {
    let cell = |img: &[u8], cx: u32, cy: u32, k: usize| -> f32 {
        let mut s = 0u32;
        for y in cy * 5..cy * 5 + 5 {
            for x in cx * 5..cx * 5 + 5 {
                s += img[((y * w + x) * 4) as usize + k] as u32;
            }
        }
        s as f32 / 25.0
    };
    let mut s = 0.0;
    for cy in skip..h / 5 - skip {
        for cx in skip..w / 5 - skip {
            for k in 0..3 {
                s += (cell(a, cx, cy, k) - cell(b, cx, cy, k)).abs();
            }
        }
    }
    s / ((w / 5 - 2 * skip) * (h / 5 - 2 * skip) * 3) as f32
}

fn diff(a: &[u8], b: &[u8], size: Size) -> f32 {
    diff_skipping_cells_at_the_edge(a, b, size, 0)
}

fn diff_inside(a: &[u8], b: &[u8], size: Size) -> f32 {
    diff_skipping_cells_at_the_edge(a, b, size, 1)
}

fn row_brightness(img: &[u8], (w, _): Size, y: u32) -> f32 {
    (0..w).map(|x| { let i = ((y * w + x) * 4) as usize; img[i] as f32 + img[i + 1] as f32 + img[i + 2] as f32 }).sum::<f32>() / (3 * w) as f32
}

const PHOTOS: [&str; 5] = ["talker", "car_front", "car_side", "car_key", "juice"];

fn work_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yx-props-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    for (i, n) in PHOTOS.into_iter().enumerate() {
        std::fs::copy(preview::test_media::photo(i), dir.join(format!("assets/{n}.jpg"))).unwrap();
    }
    dir
}

fn maybe(r: &mut Rng, texts: &mut serde_json::Map<String, Value>, key: &str, pool: &[&str], p: f64) {
    if r.chance(p) {
        texts.insert(key.to_string(), json!(*r.pick(pool)));
    }
}

fn random_make(r: &mut Rng, dir: &Path) -> (&'static str, Value, bool) {
    let set = *r.pick(&["product", "car", "promo", "talk"]);
    let themes: Vec<&str> = yunxin_templates::make::sets().into_iter().find(|s| s.id == set).unwrap().themes.iter().map(|t| t.0).collect();
    let theme = if r.chance(0.2) { "" } else { *r.pick(&themes) };
    let mut photos = Vec::new();
    for _ in 0..r.below(5) {
        let n = *r.pick(&PHOTOS);
        let path = if r.chance(0.5) { format!("assets/{n}.jpg") } else { dir.join(format!("assets/{n}.jpg")).to_string_lossy().into_owned() };
        photos.push(if set == "promo" && r.chance(0.3) { json!({ "path": path, "video": true, "secs": 8.0 }) } else { json!({ "path": path, "width": 240, "height": 426 }) });
    }
    let mut texts = serde_json::Map::new();
    let mut input = json!({});
    match set {
        "product" => {
            texts.insert("name".into(), json!(*r.pick(&["汉兰达七座", "手工桂花糕", "保温杯"])));
            maybe(r, &mut texts, "tagline", &["一家人出游正好", "现做现发"], 0.7);
            maybe(r, &mut texts, "price", &["398元/天", "39.9元/盒", "¥198"], 0.8);
            maybe(r, &mut texts, "shop", &["星河租车"], 0.7);
            maybe(r, &mut texts, "phone", &["029-8888 8888"], 0.6);
            let n = r.below(4);
            input["points"] = json!(["七座大空间|行李也放得下", "省油|百公里六个油", "手续全"][..n]);
        }
        "car" => {
            texts.insert("name".into(), json!(*r.pick(&["汉兰达 2026 款", "宝马 5 系"])));
            maybe(r, &mut texts, "slogan", &["七座大空间", "商务接待"], 0.7);
            maybe(r, &mut texts, "price", &["398", "1,280"], 0.8);
            maybe(r, &mut texts, "note", &["押金可免"], 0.6);
            maybe(r, &mut texts, "brand", &["星河租车"], 0.7);
            maybe(r, &mut texts, "phone", &["138 0000 0000"], 0.6);
            let n = r.below(6);
            input["points"] = json!(["七座大空间|一家人坐得下", "省油", "手续全", "车况透明", "随时能取"][..n]);
        }
        "promo" => {
            texts.insert("title".into(), json!(*r.pick(&["开业大酬宾", "周年庆"])));
            maybe(r, &mut texts, "was", &["498"], 0.7);
            maybe(r, &mut texts, "now", &["398", "9.9"], 0.8);
            maybe(r, &mut texts, "deadline", &["12月31日"], 0.6);
            maybe(r, &mut texts, "button", &["马上预订"], 0.6);
            maybe(r, &mut texts, "brand", &["星河租车"], 0.7);
            maybe(r, &mut texts, "phone", &["029-8888 8888"], 0.6);
            let n = r.below(3);
            input["offers"] = json!(["新客首租八折", "满三天送一天"][..n]);
        }
        _ => {
            texts.insert("title".into(), json!(*r.pick(&["租车千万别踩坑|这三条先看完", "三句话说清楚"])));
            maybe(r, &mut texts, "person", &["王师傅"], 0.7);
            maybe(r, &mut texts, "role", &["干了二十年"], 0.5);
            maybe(r, &mut texts, "brand", &["星河租车"], 0.7);
            let to = *r.pick(&[10.0, 16.0, 30.0]);
            input["from"] = json!(0.0);
            input["to"] = json!(to);
            if r.chance(0.6) {
                input["keywords"] = json!([{ "at": 1.0 + r.unit() * (to - 3.0), "text": "合同先看免责" }]);
            }
            if r.chance(0.6) {
                input["chapters"] = json!([{ "at": 1.0 + r.unit() * (to - 3.0), "text": "第一条" }]);
            }
        }
    }
    input["texts"] = Value::Object(texts);
    if set != "talk" {
        input["photos"] = json!(photos);
    }
    let wide = r.chance(0.25);
    let captions = !wide && r.chance(0.3);
    (set, json!({ "make": { "set": set, "theme": theme, "input": input }, "wide": wide, "captions": captions }), wide)
}

#[test]
fn make_pages_at_slanted_wipe_moments_and_mid_page_look_the_same_on_gpu_as_on_cpu_for_random_inputs() {
    let Some(gpu) = common::test_gpu() else { return };
    let dir = work_dir("wipe");
    let fonts = preview::Fonts::system(&preview::src_root());
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), &dir);
    let (mut worst, mut frames, mut wipes) = ((0.0f32, String::new()), 0, 0);
    for seed in 1..=36u64 {
        let mut rng = Rng::new(seed ^ 0xB014);
        let (set, params, wide) = random_make(&mut rng, &dir);
        let size = if wide { (160, 90) } else { (90, 160) };
        let template = format!("make:{set}");
        let (tpl, _) = yunxin_templates::source::resolve(&template, &params).unwrap_or_else(|e| panic!("seed {seed}：{e}\n{params}"));
        for kind in 0..3 {
            let c = rng.pick(&tpl.clips);
            let dt = match kind {
                0 => 0.11,
                1 => c.beats - 0.11,
                _ => c.beats * rng.unit(),
            };
            let secs = c.start + dt.clamp(0.0, (c.beats - 0.001).max(0.0));
            let (a, b) = (cpu_frame(&fonts, &template, &params, &dir, secs, size), gpu_frame(&gpu, &mut r, &template, &params, &dir, secs, size));
            let d = diff(&a, &b, size);
            if d > worst.0 {
                worst = (d, format!("seed {seed} {} 第 {secs:.2} 秒", c.name));
            }
            assert!(d < 18.0, "seed {seed}：{} 第 {secs:.2} 秒（{}）GPU 画的跟 CPU 差太多：平均 {d:.1}/255（斜条画成竖条是 33 以上）\n{params}", c.name, ["进场 0.11 秒", "出场前 0.11 秒", "页中随机一刻"][kind]);
            frames += 1;
            wipes += (kind < 2) as usize;
        }
    }
    eprintln!("最大差：{:.1}/255（{}），共 {frames} 帧", worst.0, worst.1);
    assert!(frames == 108 && wipes == 72);
    let _ = std::fs::remove_dir_all(&dir);
}

fn recolors_its_media(c: &yunxin_templates::Clip) -> bool {
    let json = serde_json::to_string(&c.body).unwrap();
    json.contains("\"saturate\"") || json.contains("\"grayscale\"")
}

fn photo_and_video_fills(r: &mut Rng, dir: &Path) -> (&'static str, Value, Value) {
    let name = *r.pick(&PHOTOS);
    let abs = dir.join(format!("assets/{name}.jpg")).to_string_lossy().into_owned();
    let rel = format!("assets/{name}.jpg");
    let media = |video: bool, first_abs: bool| json!([{ "path": if first_abs { &abs } else { &rel }, "video": video, "secs": 600.0 }, { "path": if first_abs { &rel } else { &abs }, "video": video, "secs": 600.0 }]);
    let first_abs = r.chance(0.5);
    (name, json!({ "fill": { "media": media(false, first_abs) } }), json!({ "fill": { "media": media(true, !first_abs) } }))
}

fn dump_pair(a: &[u8], b: &[u8], size: Size, name: &str) {
    if let Ok(out) = std::env::var("YX_DUMP") {
        for (img, tag) in [(a, "photo"), (b, "video")] {
            let mut pm = resvg::tiny_skia::Pixmap::new(size.0, size.1).unwrap();
            pm.data_mut().copy_from_slice(img);
            pm.save_png(format!("{out}/{name}-{tag}.png")).unwrap();
        }
    }
}

#[test]
fn any_template_at_any_moment_draws_a_slot_the_same_shape_and_place_whether_it_holds_a_photo_or_the_same_picture_as_video() {
    let Some(gpu) = common::test_gpu() else { return };
    let dir = work_dir("slot");
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), &dir);
    let size = (90, 160);
    let (mut worst, mut frames, mut shows_media) = ((0.0f32, String::new()), 0, 0);
    let mut offenders: Vec<String> = Vec::new();
    for (n, t) in yunxin_templates::templates().into_iter().enumerate() {
        let mut rng = Rng::new(n as u64 + 0xB015);
        let (name, photo, video) = photo_and_video_fills(&mut rng, &dir);
        let empty = json!({});
        let total = t.beats * t.music.beat;
        let recolored: Vec<(f64, f64)> = t.clips.iter().filter(|c| recolors_its_media(c)).map(|c| (c.start * t.music.beat, (c.start + c.beats) * t.music.beat)).collect();
        let media_clips: Vec<&yunxin_templates::Clip> = t.clips.iter().filter(|c| c.name.starts_with("画面") && !recolors_its_media(c)).collect();
        assert!(!media_clips.is_empty(), "{}：没有叫「画面」的片段", t.id);
        for k in 0..3 {
            let mut secs = total * rng.unit() * 0.999;
            if k < 2 || recolored.iter().any(|(a, b)| *a <= secs && secs < *b) {
                let c = rng.pick(&media_clips);
                secs = (c.start + c.beats * (0.1 + 0.8 * rng.unit())) * t.music.beat;
            }
            if recolored.iter().any(|(a, b)| *a <= secs && secs < *b) {
                continue;
            }
            let a = gpu_frame(&gpu, &mut r, &t.id, &photo, &dir, secs, size);
            let b = gpu_frame(&gpu, &mut r, &t.id, &video, &dir, secs, size);
            let d = diff_inside(&a, &b, size);
            if d > worst.0 {
                worst = (d, format!("{} 第 {secs:.2} 秒", t.id));
            }
            if d >= 3.5 {
                offenders.push(format!("{} 第 {secs:.2} 秒（{name}）差 {d:.1}", t.id));
                dump_pair(&a, &b, size, &format!("{}-{secs:.2}", t.id));
            }
            frames += 1;
            shows_media += (diff_inside(&a, &gpu_frame(&gpu, &mut r, &t.id, &empty, &dir, secs, size), size) > 4.0) as usize;
        }
    }
    eprintln!("最大差：{:.1}/255（{}），共 {frames} 帧，其中 {shows_media} 帧看得出放了素材", worst.0, worst.1);
    assert!(offenders.is_empty(), "同一张图当视频放跟当照片放画得不一样（画面最外一圈 5 像素不算，平均差该在 3.5/255 以内；斜边框里视频按方框画是 6.5）：{offenders:?}");
    assert!(frames >= 80 && shows_media >= 60, "生成器偏了：{frames} 帧里只有 {shows_media} 帧看得出放了素材");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_slot_the_template_desaturates_has_the_same_colors_whether_it_holds_a_photo_or_the_same_picture_as_video() {
    let Some(gpu) = common::test_gpu() else { return };
    let dir = work_dir("tint");
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), &dir);
    let size = (90, 160);
    let mut offenders: Vec<String> = Vec::new();
    let mut frames = 0;
    for t in yunxin_templates::templates() {
        for c in t.clips.iter().filter(|c| recolors_its_media(c)) {
            for name in PHOTOS {
                let rel = format!("assets/{name}.jpg");
                let fill = |video: bool| json!({ "fill": { "media": [{ "path": rel, "video": video, "secs": 600.0 }] } });
                for part in [0.25, 0.5, 0.75] {
                    let secs = (c.start + c.beats * part) * t.music.beat;
                    let a = gpu_frame(&gpu, &mut r, &t.id, &fill(false), &dir, secs, size);
                    let b = gpu_frame(&gpu, &mut r, &t.id, &fill(true), &dir, secs, size);
                    let d = diff_inside(&a, &b, size);
                    if d >= 3.5 {
                        offenders.push(format!("{} {} 第 {secs:.2} 秒（{name}）差 {d:.1}", t.id, c.name));
                        dump_pair(&a, &b, size, &format!("{}-{name}-{part}", t.id));
                    }
                    frames += 1;
                }
            }
        }
    }
    assert!(frames >= 30, "没找到给素材降饱和或变灰的模板");
    assert!(offenders.is_empty(), "降饱和或变灰的那一格，同一张图当视频放跟当照片放颜色不一样（平均差该在 3.5/255 以内）：{offenders:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_outermost_pixel_row_of_a_small_output_is_drawn_like_the_rows_next_to_it() {
    let Some(gpu) = common::test_gpu() else { return };
    let dir = work_dir("edge");
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), &dir);
    let photo = json!({ "fill": { "media": [{ "path": "assets/car_front.jpg" }] } });
    let mut offenders: Vec<String> = Vec::new();
    for size in [(90, 160), (180, 320), (360, 640), (540, 960)] {
        for (id, secs) in [("burn", 6.29), ("burn", 1.0), ("salon", 7.0)] {
            let a = gpu_frame(&gpu, &mut r, id, &photo, &dir, secs, size);
            let (last, inner) = (row_brightness(&a, size, size.1 - 1), row_brightness(&a, size, size.1 - 4));
            if (last - inner).abs() > 25.0 {
                offenders.push(format!("{id} 第 {secs} 秒 输出 {}×{}：最底一行亮度 {last:.0}，往里第 4 行 {inner:.0}", size.0, size.1));
            }
        }
    }
    assert!(offenders.is_empty(), "小尺寸输出时最底一行跟里面差一大截（照片、渐变在这几处都是平的，不该差这么多）：{offenders:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
