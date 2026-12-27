
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use std::sync::Arc;
use yunxin_render as gfx;
use yunxin_templates::gpu::{TemplateRenderer, TextMeasure};
use yunxin_templates::layout::Measure;

mod common;

fn fonts_lib() -> yunxin_render_text::FontLib {
    test_fonts::system_fonts()
}

struct NoMedia;
impl gfx::Sources for NoMedia {
    fn frame(&mut self, _: &gfx::Gpu, _: &yunxin_core::Layer) -> Option<Arc<gfx::Image>> {
        None
    }
    fn image(&mut self, _: &gfx::Gpu, _: &str) -> Option<Arc<gfx::Image>> {
        None
    }
    fn text_file(&mut self, _: &str) -> Option<String> {
        None
    }
}

#[test]
fn 周末开车去哪玩在合成器里画得出路牌() {
    let Some(gpu) = common::test_gpu() else { return };
    let t = yunxin_templates::templates().into_iter().find(|t| t.id == "road").unwrap();
    let media: Vec<serde_json::Value> = preview::sample_media(&t);
    let params = serde_json::json!({ "fill": { "media": media } });
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), preview::src_root());
    let img = r.render("c1", "road", &params, 1_500_000, (270, 480), &mut NoMedia).unwrap();
    assert_eq!((img.width, img.height), (270, 480));
    let mut c = gfx::Compositor::new(&gpu);
    let frame = gfx::Frame::new(270, 480).with(gfx::Layer::new(gfx::Source::Image(&img), [270.0, 480.0], [135.0, 240.0]));
    c.render(&frame).unwrap();
    let px = c.read_rgba().unwrap();
    let at = |x: usize, y: usize| &px[(y * 270 + x) * 4..(y * 270 + x) * 4 + 3];
    let p = at(40, 70);
    assert!(p[1] as i32 > p[0] as i32 + 40 && p[1] as i32 > p[2] as i32 + 20, "路牌不是绿的：{p:?}");
    let img2 = r.render("c1", "road", &params, 1_500_000, (270, 480), &mut NoMedia).unwrap();
    let mut c2 = gfx::Compositor::new(&gpu);
    c2.render(&gfx::Frame::new(270, 480).with(gfx::Layer::new(gfx::Source::Image(&img2), [270.0, 480.0], [135.0, 240.0]))).unwrap();
    assert_eq!(c2.read_rgba().unwrap(), px);
    assert!(r.sticker("yx-arrow", 0.5, 64).is_some());
    assert!(r.sticker("没有这个", 1.0, 64).is_none());
}

#[test]
fn 用文字引擎量字() {
    let e = std::cell::RefCell::new(yunxin_render_text::TextEngine::new(fonts_lib()));
    let w = std::cell::RefCell::new(Default::default());
    let m = TextMeasure::new(&e, &w);
    let a = m.width("hei", 600, "说走就走", 100.0);
    assert!((380.0..=420.0).contains(&a), "四个汉字应该约 400 宽：{a}");
    let (asc, desc) = m.metrics("hei", 600);
    assert!(asc > 0.5 && asc < 1.0 && (asc + desc - 1.0).abs() < 1e-3);
}

#[path = "../tools/preview.rs"]
mod preview;

struct StillsAsVideo(std::path::PathBuf);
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

const W: u32 = 90;
const H: u32 = 160;

fn cpu_frame(fonts: &preview::Fonts, template: &str, params: &serde_json::Value, dir: &std::path::Path, secs: f64) -> Vec<u8> {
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
    preview::raster(&svg.finish(tpl.stage.w, tpl.stage.h, W, H), fonts).data().to_vec()
}

fn gpu_frame(gpu: &gfx::Gpu, r: &mut TemplateRenderer, template: &str, params: &serde_json::Value, dir: &std::path::Path, secs: f64) -> Vec<u8> {
    let img = r.render("c1", template, params, (secs * 1e6).round() as i64, (W, H), &mut StillsAsVideo(dir.to_path_buf())).unwrap();
    let mut c = gfx::Compositor::new(gpu);
    c.render(&gfx::Frame::new(W, H).with(gfx::Layer::new(gfx::Source::Image(&img), [W as f32, H as f32], [W as f32 / 2.0, H as f32 / 2.0]))).unwrap();
    c.read_rgba().unwrap()
}

fn diff(a: &[u8], b: &[u8]) -> f32 {
    let cell = |img: &[u8], cx: u32, cy: u32, k: usize| -> f32 {
        let mut s = 0u32;
        for y in cy * 5..cy * 5 + 5 {
            for x in cx * 5..cx * 5 + 5 {
                s += img[((y * W + x) * 4) as usize + k] as u32;
            }
        }
        s as f32 / 25.0
    };
    let mut s = 0.0;
    for cy in 0..H / 5 {
        for cx in 0..W / 5 {
            for k in 0..3 {
                s += (cell(a, cx, cy, k) - cell(b, cx, cy, k)).abs();
            }
        }
    }
    s / (W / 5 * H / 5 * 3) as f32
}

fn make_inputs(dir: &std::path::Path) -> Vec<(&'static str, serde_json::Value)> {
    use serde_json::json;
    let rel = |n: &str| json!({ "path": format!("assets/{n}.jpg"), "width": 240, "height": 426 });
    let abs = |n: &str| json!({ "path": dir.join(format!("assets/{n}.jpg")).to_string_lossy(), "width": 240, "height": 426 });
    vec![
        ("product", json!({ "texts": { "name": "汉兰达七座", "tagline": "一家人出游正好", "price": "398元/天", "shop": "星河租车", "phone": "029-8888 8888" },
            "photos": [rel("talker"), abs("car_front"), rel("juice")], "points": ["七座大空间|行李也放得下", "省油|百公里六个油", "手续全"] })),
        ("car", json!({ "texts": { "name": "汉兰达 2026 款", "slogan": "七座大空间", "price": "398", "note": "押金可免", "brand": "星河租车", "phone": "138 0000 0000" },
            "photos": [abs("car_front"), rel("car_side"), rel("car_key")], "points": ["七座大空间|一家人坐得下", "省油", "手续全", "车况透明", "随时能取"] })),
        ("promo", json!({ "texts": { "title": "开业大酬宾", "was": "498", "now": "398", "deadline": "12月31日", "button": "马上预订", "brand": "星河租车", "phone": "029-8888 8888" },
            "photos": [rel("car_side"), { "path": "assets/talker.jpg", "video": true, "secs": 8.0 }], "offers": ["新客首租八折", "满三天送一天"] })),
        ("talk", json!({ "texts": { "title": "租车千万别踩坑|这三条先看完", "person": "王师傅", "role": "干了二十年", "brand": "星河租车" },
            "keywords": [{ "at": 8.0, "text": "合同先看免责" }], "chapters": [{ "at": 6.0, "text": "第一条" }], "from": 0.0, "to": 16.0 })),
    ]
}

#[test]
fn 一键成片转场处_gpu_跟_cpu_一样() {
    let Some(gpu) = common::test_gpu() else { return };
    let dir = std::env::temp_dir().join(format!("yx-a16-make-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    for (i, n) in ["talker", "car_front", "car_side", "car_key", "juice"].into_iter().enumerate() {
        std::fs::copy(preview::test_media::photo(i), dir.join(format!("assets/{n}.jpg"))).unwrap();
    }
    let fonts = preview::Fonts::system(&preview::src_root());
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), &dir);
    let mut worst = (0.0f32, String::new());
    for (set, input) in make_inputs(&dir) {
        let params = serde_json::json!({ "make": { "set": set, "theme": "", "input": input } });
        let template = format!("make:{set}");
        let (tpl, _) = yunxin_templates::source::resolve(&template, &params).unwrap();
        for c in &tpl.clips {
            for dt in [0.11, c.beats * 0.5, c.beats - 0.11] {
                let secs = c.start + dt;
                let (a, b) = (cpu_frame(&fonts, &template, &params, &dir, secs), gpu_frame(&gpu, &mut r, &template, &params, &dir, secs));
                let d = diff(&a, &b);
                if let Ok(out) = std::env::var("YX_DUMP") {
                    for (img, tag) in [(&a, "cpu"), (&b, "gpu")] {
                        let mut pm = resvg::tiny_skia::Pixmap::new(W, H).unwrap();
                        pm.data_mut().copy_from_slice(img);
                        pm.save_png(format!("{out}/{set}-{secs:.2}-{tag}.png")).unwrap();
                    }
                }
                if std::env::var("YX_DUMP").is_ok() {
                    eprintln!("{set} {} {secs:.2}: {d:.1}", c.name);
                }
                if d > worst.0 {
                    worst = (d, format!("{} {secs:.2} 秒", c.name));
                }
                assert!(d < 18.0, "{} 第 {secs:.2} 秒 GPU 跟 CPU 差太多：平均 {d:.1}/255", c.name);
            }
        }
    }
    eprintln!("最大差：{:.1}/255（{}）", worst.0, worst.1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn 斜边框里的视频跟照片一样裁() {
    let Some(gpu) = common::test_gpu() else { return };
    let dir = std::env::temp_dir().join(format!("yx-a16-hero-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::copy(preview::test_media::photo(2), dir.join("assets/car_side.jpg")).unwrap();
    let abs = dir.join("assets/car_side.jpg").to_string_lossy().into_owned();
    let fonts = preview::Fonts::system(&preview::src_root());
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), &dir);
    let one = |video: bool, path: &str| serde_json::json!({ "path": path, "video": video, "secs": 20.0 });
    let mut worst: f32 = 0.0;
    for secs in [1.5, 4.0] {
        let photo = serde_json::json!({ "fill": { "media": [one(false, "assets/car_side.jpg"), one(false, &abs)] } });
        let video = serde_json::json!({ "fill": { "media": [one(true, &abs), one(true, "assets/car_side.jpg")] } });
        let (a, b) = (gpu_frame(&gpu, &mut r, "hero", &photo, &dir, secs), gpu_frame(&gpu, &mut r, "hero", &video, &dir, secs));
        assert!(diff(&a, &cpu_frame(&fonts, "hero", &photo, &dir, secs)) < 12.0, "第 {secs} 秒照片没读到");
        worst = worst.max(diff(&a, &b));
        if let Ok(out) = std::env::var("YX_DUMP") {
            for (img, tag) in [(&a, "photo"), (&b, "video")] {
                let mut pm = resvg::tiny_skia::Pixmap::new(W, H).unwrap();
                pm.data_mut().copy_from_slice(img);
                pm.save_png(format!("{out}/hero-{secs}-{tag}.png")).unwrap();
            }
        }
    }
    assert!(worst < 3.5, "斜边框里视频跟照片裁得不一样：差 {worst:.1}/255");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn 取景和藏层_导出画面真变了() {
    let Some(gpu) = common::test_gpu() else { return };
    let dir = std::env::temp_dir().join(format!("yx-g2-frame-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::copy(preview::test_media::photo(2), dir.join("assets/car_side.jpg")).unwrap();
    let mut r = TemplateRenderer::new(&gpu, fonts_lib(), &dir);
    let media = |video: bool| serde_json::json!([{ "path": "assets/car_side.jpg", "video": video, "secs": 20.0 }]);
    let framing = serde_json::json!({ "0": { "x": 0.0, "y": 0.0, "zoom": 2.5 } });
    let draw = |r: &mut TemplateRenderer, fill: serde_json::Value| gpu_frame(&gpu, r, "road", &serde_json::json!({ "fill": fill }), &dir, 1.5);
    let photo = draw(&mut r, serde_json::json!({ "media": media(false) }));
    let photo_framed = draw(&mut r, serde_json::json!({ "media": media(false), "frames": framing }));
    let video = draw(&mut r, serde_json::json!({ "media": media(true) }));
    let video_framed = draw(&mut r, serde_json::json!({ "media": media(true), "frames": framing }));
    let tpl = yunxin_templates::templates().into_iter().find(|t| t.id == "road").unwrap();
    let layer = |name: &str| tpl.clips.iter().position(|c| c.name == name).unwrap();
    let no_photo = draw(&mut r, serde_json::json!({ "media": media(false), "hide": [layer("画面 1")] }));
    let no_title = draw(&mut r, serde_json::json!({ "media": media(false), "hide": [layer("文字·大标题")] }));
    let d = |a: &[u8], b: &[u8]| diff(a, b);
    let (framed, same, vframed, hid_photo, hid_title) = (d(&photo, &photo_framed), d(&photo_framed, &video_framed), d(&video, &video_framed), d(&photo, &no_photo), d(&photo, &no_title));
    eprintln!("取景前后 {framed:.1}，照片和视频同样取景 {same:.1}，视频取景前后 {vframed:.1}，藏照片 {hid_photo:.1}，藏标题 {hid_title:.1}");
    if let Ok(out) = std::env::var("YX_DUMP") {
        for (img, tag) in [(&photo, "photo"), (&photo_framed, "photo-framed"), (&video, "video"), (&video_framed, "video-framed"), (&no_photo, "no-photo"), (&no_title, "no-title")] {
            let mut pm = resvg::tiny_skia::Pixmap::new(W, H).unwrap();
            pm.data_mut().copy_from_slice(img);
            pm.save_png(format!("{out}/road-{tag}.png")).unwrap();
        }
    }
    assert!(framed > 4.0, "照片取景以后画面没变：{framed:.1}");
    assert!(vframed > 4.0, "视频取景以后画面没变：{vframed:.1}");
    assert!(same < 3.5, "同样的取景，照片和视频取得不一样：{same:.1}");
    assert!(hid_photo > 4.0, "藏了画面 1，照片还在：{hid_photo:.1}");
    assert!(hid_title > 0.5, "藏了大标题，字还在：{hid_title:.1}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn 取景和藏层_真core收下_存盘重开还在_一步撤销() {
    use serde_json::json;
    use yunxin_core as core;
    let media = json!([{ "path": "a.jpg", "video": false }]);
    let mut p = core::Project::new(1080, 1920, core::time::Fps::new(30, 1));
    p.tracks[0].clips.push(core::Clip::new("t".into(), core::Source::Template { template: "burn".into(), params: json!({ "fill": { "media": media } }), duration: None }, 0, 0, 12_000_000));
    let mut ed = core::Editor::new(p);
    let params = json!({ "fill": { "media": media, "frames": { "1": { "fit": "contain", "x": 0.0, "y": 0.5, "zoom": 2.0 } }, "hide": [7, 17] } });
    ed.apply(&[core::Op::Set { clip: "t".into(), path: "/source/params".into(), value: params.clone() }], "取景").unwrap();
    let back = core::Project::from_json(&ed.project.to_json()).unwrap();
    let core::Source::Template { template, params: got, .. } = &back.tracks[0].clips[0].source else { panic!("模板片段没了") };
    assert_eq!(got, &params, "存盘重开以后取景、藏层不一样了");
    let (t, inst) = yunxin_templates::source::resolve(template, got).unwrap();
    assert_eq!((inst.clips.len(), inst.frames[&1].zoom), (t.clips.len() - 2, 2.0));
    ed.undo().unwrap();
    let core::Source::Template { params: undone, .. } = &ed.project.tracks[0].clips[0].source else { unreachable!() };
    assert_eq!(undone, &json!({ "fill": { "media": media } }), "撤销没回到原样");
}

struct Clock(std::rc::Rc<std::cell::RefCell<Vec<(String, i64)>>>);
fn clock_rgb(us: i64) -> [u8; 3] {
    let ms = us / 1000;
    [(ms / 40 % 256) as u8, (ms / 10240 % 256) as u8, 77]
}
impl gfx::Sources for Clock {
    fn frame(&mut self, gpu: &gfx::Gpu, l: &yunxin_core::Layer) -> Option<Arc<gfx::Image>> {
        let yunxin_core::Source::Video { path, .. } = &l.source else { return None };
        self.0.borrow_mut().push((path.clone(), l.source_time));
        let [r, g, b] = clock_rgb(l.source_time);
        let px: Vec<u8> = (0..64 * 36).flat_map(|_| [r, g, b, 255]).collect();
        Some(Arc::new(gfx::Image::from_rgba8(gpu, 64, 36, &px, true)))
    }
    fn image(&mut self, _: &gfx::Gpu, _: &str) -> Option<Arc<gfx::Image>> {
        None
    }
    fn text_file(&mut self, _: &str) -> Option<String> {
        None
    }
}

fn draw_template(gpu: &gfx::Gpu, template: &str, params: &serde_json::Value, t: i64) -> (Vec<u8>, Vec<(String, i64)>) {
    use gfx::Sources as _;
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut src = yunxin_templates::gpu::TemplateSources::new(Clock(asked.clone()), gpu, fonts_lib(), preview::src_root(), (W, H));
    let layer = yunxin_core::Layer { clip: yunxin_core::Id("c1".into()), source: yunxin_core::Source::Template { template: template.into(), params: params.clone(), duration: None }, source_time: t, ..Default::default() };
    let img = src.frame(gpu, &layer).unwrap_or_else(|| panic!("{template} 没画出来：{:?}", src.error));
    let mut c = gfx::Compositor::new(gpu);
    c.render(&gfx::Frame::new(W, H).with(gfx::Layer::new(gfx::Source::Image(&img), [W as f32, H as f32], [W as f32 / 2.0, H as f32 / 2.0]))).unwrap();
    let out = c.read_rgba().unwrap();
    let asked = asked.borrow().clone();
    (out, asked)
}

fn shows_frame(rgba: &[u8], us: i64) -> usize {
    let [r, g, b] = clock_rgb(us);
    rgba.chunks(4).filter(|p| (p[0] as i32 - r as i32).abs() <= 4 && (p[1] as i32 - g as i32).abs() <= 4 && (p[2] as i32 - b as i32).abs() <= 4).count()
}

#[test]
fn 视频起点_画的是素材对应那一秒_不设跟以前一样() {
    let Some(gpu) = common::test_gpu() else { return };
    let media = serde_json::json!([{ "path": "v.mp4", "video": true, "secs": 30.0 }, { "path": "a.jpg", "video": false }]);
    let with = |starts: serde_json::Value| serde_json::json!({ "fill": { "media": media, "starts": starts } });
    let (plain, a0) = draw_template(&gpu, "burn", &serde_json::json!({ "fill": { "media": media } }), 1_700_000);
    let (started, a1) = draw_template(&gpu, "burn", &with(serde_json::json!({ "0": 12.5 })), 1_700_000);
    assert_eq!(a0, vec![("v.mp4".to_string(), 1_700_000)], "没设起点：从头放（跟改之前一样）");
    assert_eq!(a1, vec![("v.mp4".to_string(), 14_200_000)], "设了起点：要素材第 12.5 + 1.7 秒那一帧");
    let (n0, n1) = (shows_frame(&started, 14_200_000), shows_frame(&started, 1_700_000));
    eprintln!("画面里第 14.2 秒那一帧的颜色 {n0} 个像素，第 1.7 秒的 {n1} 个");
    assert!(n0 >= 30 && n1 == 0, "画出来的不是素材第 14.2 秒那一帧：{n0} / {n1}");
    assert!(shows_frame(&plain, 1_700_000) >= 30, "没设起点画的该是第 1.7 秒那一帧");
    assert_eq!(draw_template(&gpu, "burn", &with(serde_json::json!({ "0": 12.5 })), 11_000_000).1, vec![("v.mp4".to_string(), 2_000_000)]);
    for (id, m, t, want) in [("burn", media.clone(), 500_000, Some(500_000)), ("burn", media.clone(), 11_000_000, Some(2_000_000)), ("burn", media.clone(), 6_500_000, None),
        ("road", serde_json::json!([{ "path": "w.mp4", "video": true, "secs": 3.0 }]), 6_500_000, Some(1_500_000)), ("road", serde_json::json!([{ "path": "w.mp4", "video": true, "secs": 3.0 }]), 11_000_000, Some(0))] {
        let (a, asked) = draw_template(&gpu, id, &serde_json::json!({ "fill": { "media": m } }), t);
        let (b, _) = draw_template(&gpu, id, &serde_json::json!({ "fill": { "media": m, "starts": {} } }), t);
        assert!(a == b, "{id} 第 {t}：没设起点跟空的 starts 画得不一样");
        assert_eq!(asked.first().map(|x| x.1), want, "{id} 第 {t} 微秒要的帧变了");
    }
    let input = serde_json::json!({ "texts": { "title": "开业大酬宾", "was": "498", "now": "398", "deadline": "12月31日", "button": "马上预订", "brand": "星河租车", "phone": "029-8888 8888" },
        "photos": [{ "path": "assets/car_side.jpg", "width": 240, "height": 426 }, { "path": "assets/talker.mp4", "video": true, "secs": 60.0 }], "offers": ["新客首租八折", "满三天送一天"] });
    let make = |starts: serde_json::Value| serde_json::json!({ "make": { "set": "promo", "theme": "", "input": input }, "fill": { "starts": starts } });
    let (tpl, inst) = yunxin_templates::source::resolve("make:promo", &make(serde_json::json!({}))).unwrap();
    let k = inst.slot_media.iter().position(|m| m.as_ref().is_some_and(|m| m.video)).unwrap();
    let s = &tpl.slots[k];
    let at = ((s.start + s.beats * 0.5) * inst.beat * 1e6) as i64;
    let local = ((at - (s.start * inst.beat * 1e6) as i64) as f64 * s.speed) as i64;
    let (_, asked0) = draw_template(&gpu, "make:promo", &make(serde_json::json!({})), at);
    let (_, asked1) = draw_template(&gpu, "make:promo", &make(serde_json::json!({ k.to_string(): 20.0 })), at);
    assert!(asked0.iter().any(|x| x.1 == local), "一键成片没设起点：{asked0:?}，该要 {local}");
    assert!(asked1.iter().any(|x| x.1 == local + 20_000_000), "一键成片设了起点：{asked1:?}，该要 {}", local + 20_000_000);
    let mut promo = make(serde_json::json!({ k.to_string(): 2.6 }));
    promo["make"]["input"]["photos"][k]["secs"] = serde_json::json!(10.0);
    for (at, want) in [(5_000_000, 4_400_000), (8_800_000, 8_200_000)] {
        let (_, asked) = draw_template(&gpu, "make:promo", &promo, at);
        assert_eq!(asked, [("assets/talker.mp4".to_string(), want)]);
    }
}
