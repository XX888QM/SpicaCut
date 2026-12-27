
mod preview;

#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use preview::{raster, src_root, Fonts};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_render as gfx;
use yunxin_templates::frame::{frame, Env};
use yunxin_templates::layout::Ctx;
use yunxin_templates::make::{sets, Cue, MakeInput, MakeMedia};
use yunxin_templates::model::{Kind, Len, Node};
use yunxin_templates::{PlacedBody, Us};

fn photo(index: usize) -> MakeMedia {
    let p = preview::test_media::photo(index);
    MakeMedia { path: p.to_string_lossy().into_owned(), video: false, secs: 0.0, width: 240, height: 426 }
}

fn texts(kv: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn inputs() -> Vec<(&'static str, MakeInput)> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    vec![
        ("product", MakeInput {
            texts: texts(&[("name", "汉兰达七座"), ("tagline", "一家人出游正好"), ("price", "398元/天"), ("shop", "星河租车"), ("phone", "029-8888 8888"), ("cta", "点下方链接")]),
            photos: vec![photo(3), photo(0), photo(2)],
            points: s(&["七座大空间|行李也放得下", "省油|百公里六个油", "手续全"]),
            ..Default::default()
        }),
        ("car", MakeInput {
            texts: texts(&[("name", "汉兰达 2026 款"), ("slogan", "七座大空间，一家人出游正好"), ("price", "398"), ("note", "押金可免，随时取车"), ("brand", "星河租车"), ("phone", "138 0000 0000"), ("address", "西安市雁塔区某某路 88 号")]),
            photos: vec![photo(0), photo(1), photo(2), photo(3)],
            points: s(&["七座大空间|一家人加行李坐得下", "省油|百公里六个油", "手续全", "车况透明", "价格实在", "随时能取", "免押金"]),
            ..Default::default()
        }),
        ("promo", MakeInput {
            texts: texts(&[("title", "开业大酬宾"), ("was", "498"), ("now", "398"), ("deadline", "12月31日"), ("button", "马上预订"), ("brand", "星河租车"), ("phone", "029-8888 8888")]),
            photos: vec![photo(1), photo(3)],
            offers: s(&["新客首租八折", "满三天送一天"]),
            ..Default::default()
        }),
        ("talk", MakeInput {
            texts: texts(&[("title", "租车千万别踩坑|这三条先看完"), ("person", "王师傅"), ("role", "干了二十年租车"), ("brand", "星河租车"), ("phone", "138 0000 0000")]),
            keywords: vec![Cue { at: 8.0, text: "合同先看免责".into(), sub: "免责条款一条条看".into() }],
            chapters: vec![Cue { at: 0.0, text: "开头".into(), sub: String::new() }, Cue { at: 6.0, text: "第一条".into(), sub: String::new() }],
            from: 0.0,
            to: 16.0,
            ..Default::default()
        }),
    ]
}

fn extreme(dir: &Path) -> (MakeMedia, MakeMedia) {
    let make = |name: &str, crop: &str, w: u32, h: u32| {
        let out = dir.join(format!("{name}.jpg"));
        if !out.exists() {
            let src = preview::test_media::photo(1);
            let ok = std::process::Command::new("ffmpeg").args(["-y", "-v", "error", "-i"]).arg(&src).args(["-vf", crop]).arg(&out).status().map(|s| s.success()).unwrap_or(false);
            assert!(ok, "ffmpeg 裁不了照片");
        }
        MakeMedia { path: out.to_string_lossy().into_owned(), video: false, secs: 0.0, width: w, height: h }
    };
    (make("wide", "scale=724:1086,crop=723:60:0:600:exact=1", 723, 60), make("tall", "scale=724:1086,crop=60:1085:330:0:exact=1", 60, 1085))
}

fn odd_inputs(dir: &Path) -> Vec<(String, &'static str, MakeInput)> {
    let (wide, tall) = extreme(dir);
    let base: HashMap<&str, MakeInput> = inputs().into_iter().collect();
    let mut out = Vec::new();
    for set in ["product", "car", "promo"] {
        let b = base[set].clone();
        out.push((format!("{set}-一张照片"), set, MakeInput { photos: vec![b.photos[0].clone()], ..b.clone() }));
        out.push((format!("{set}-极宽极高"), set, MakeInput { photos: vec![wide.clone(), tall.clone(), photo(2)], ..b.clone() }));
        let mut v = b.photos.clone();
        v[0] = MakeMedia { video: true, secs: 1.5, ..v[0].clone() };
        if v.len() > 1 {
            v[1] = MakeMedia { video: true, secs: 8.0, ..v[1].clone() };
        }
        out.push((format!("{set}-视频放照片位"), set, MakeInput { photos: v, ..b.clone() }));
        let mut long = b.clone();
        for k in ["name", "title", "tagline", "slogan", "shop", "brand", "cta", "button"] {
            if long.texts.contains_key(k) {
                long.texts.insert(k.into(), "这是一个特别特别长的标题用来看会不会挤出画面或者盖住别的东西".into());
            }
        }
        long.points = long.points.iter().map(|p| format!("{p}，后面再加一大串说明文字看看会不会挤出去")).collect();
        long.offers = long.offers.iter().map(|p| format!("{p}，后面再加一大串说明文字看看会不会挤出去")).collect();
        out.push((format!("{set}-超长标题"), set, long));
        let keep = ["name", "title"];
        out.push((format!("{set}-只填必填"), set, MakeInput { texts: b.texts.iter().filter(|(k, _)| keep.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect(), photos: vec![], ..Default::default() }));
    }
    let t = base["talk"].clone();
    out.push(("talk-只填标题".into(), "talk", MakeInput { texts: texts(&[("title", "就一个标题")]), from: 0.0, to: 9.0, ..Default::default() }));
    out.push(("talk-超长".into(), "talk", MakeInput { texts: texts(&[("title", "这是一个特别特别长的标题用来看会不会挤出画面|副标题也写得特别特别长看看"), ("person", "一个名字特别长的人"), ("role", "身份也写得特别特别长看看会不会挤出去")]), ..t }));
    out
}

fn media_src(dir: &Path) -> StillsAsVideo {
    StillsAsVideo { cache: HashMap::new(), dir: dir.to_path_buf() }
}

struct StillsAsVideo {
    cache: HashMap<String, Arc<gfx::Image>>,
    dir: PathBuf,
}

fn load_image(gpu: &gfx::Gpu, path: &Path) -> Option<Arc<gfx::Image>> {
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"720\" height=\"720\"><image href=\"{}\" width=\"720\" height=\"720\" preserveAspectRatio=\"none\"/></svg>", path.display());
    let opt = resvg::usvg::Options { resources_dir: None, ..Default::default() };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt).ok()?;
    let mut pm = resvg::tiny_skia::Pixmap::new(720, 720)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pm.as_mut());
    Some(Arc::new(gfx::Image::from_rgba8(gpu, 720, 720, pm.data(), true)))
}

impl gfx::Sources for StillsAsVideo {
    fn frame(&mut self, gpu: &gfx::Gpu, l: &yunxin_core::Layer) -> Option<Arc<gfx::Image>> {
        let yunxin_core::Source::Video { path, .. } = &l.source else { return None };
        let full = if Path::new(path).is_absolute() { PathBuf::from(path) } else { self.dir.join(path) };
        let key = full.to_string_lossy().into_owned();
        if let Some(i) = self.cache.get(&key) {
            return Some(i.clone());
        }
        let img = load_image(gpu, &full)?;
        self.cache.insert(key, img.clone());
        Some(img)
    }
    fn image(&mut self, _: &gfx::Gpu, _: &str) -> Option<Arc<gfx::Image>> {
        None
    }
    fn text_file(&mut self, _: &str) -> Option<String> {
        None
    }
}

fn gpu_fonts() -> yunxin_render_text::FontLib {
    test_fonts::system_fonts()
}

struct Job {
    template: String,
    params: serde_json::Value,
    stage: (f32, f32),
    under: Option<PathBuf>,
}

fn gpu_png(r: &mut yunxin_templates::gpu::TemplateRenderer, gpu: &gfx::Gpu, media: &mut StillsAsVideo, job: &Job, secs: f64, out: (u32, u32), file: &Path) {
    let t: Us = (secs * 1e6).round() as Us;
    let img = r.render("c1", &job.template, &job.params, t, out, media).unwrap_or_else(|e| panic!("{}：{e}", job.template));
    let mut c = gfx::Compositor::new(gpu);
    let mut f = gfx::Frame::new(out.0, out.1);
    let under = job.under.as_ref().and_then(|p| load_image(gpu, p));
    if let Some(u) = &under {
        let mut l = gfx::Layer::new(gfx::Source::Image(u), [out.0 as f32, out.1 as f32], [out.0 as f32 / 2.0, out.1 as f32 / 2.0]);
        l.fit = gfx::Fit::Cover;
        f.layers.push(l);
    }
    f.layers.push(gfx::Layer::new(gfx::Source::Image(&img), [img.width as f32, img.height as f32], [out.0 as f32 / 2.0, out.1 as f32 / 2.0]));
    c.render(&f).unwrap();
    let px = c.read_rgba().unwrap();
    let mut pm = resvg::tiny_skia::Pixmap::new(out.0, out.1).unwrap();
    pm.data_mut().copy_from_slice(&px);
    if job.params["captions"] == true && out.1 > out.0 {
        caption(&mut pm);
    }
    pm.save_png(file).unwrap();
}

fn caption(pm: &mut resvg::tiny_skia::Pixmap) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let (a, b) = yunxin_templates::instance::CAPTION_BAND;
    let fs = h * 0.026;
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><rect x=\"0\" y=\"{}\" width=\"{w}\" height=\"{}\" fill=\"none\" stroke=\"#00e5ff\" stroke-width=\"1\" stroke-dasharray=\"4 3\"/><text x=\"{}\" y=\"{}\" font-family=\"PingFang SC, Hiragino Sans GB\" font-weight=\"600\" font-size=\"{fs}\" fill=\"#fff\" stroke=\"#000\" stroke-width=\"{}\" paint-order=\"stroke\" text-anchor=\"middle\">配音字幕放在这一条里</text></svg>",
        h * a, h * (b - a), w / 2.0, h * (a + b) / 2.0 + fs * 0.35, fs * 0.18
    );
    static DB: std::sync::OnceLock<Arc<resvg::usvg::fontdb::Database>> = std::sync::OnceLock::new();
    let db = DB.get_or_init(|| {
        let mut d = resvg::usvg::fontdb::Database::new();
        d.load_system_fonts();
        Arc::new(d)
    });
    let opt = resvg::usvg::Options { fontdb: db.clone(), ..Default::default() };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt).unwrap();
    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pm.as_mut());
}

fn cpu_png(fonts: &Fonts, job: &Job, secs: f64, out: (u32, u32), file: &Path) {
    let (tpl, inst) = yunxin_templates::source::resolve(&job.template, &job.params).unwrap();
    let mut svg = preview::Svg::new(fonts);
    for (i, m) in inst.slot_media.iter().enumerate() {
        if let Some(m) = m {
            svg.media.insert(i, m.path.clone());
        }
    }
    let env = Env { ctx: Ctx { stage: (tpl.stage.w, tpl.stage.h), measure: fonts, font: "hei".into() }, vars: &inst.vars };
    if let Some(p) = &job.under {
        svg.media.insert(999, p.to_string_lossy().into_owned());
        let mut n = Node { kind: Kind::Media { slot: 999, fit: Default::default() }, ..Default::default() };
        n.layout.width = Some(Len::px(tpl.stage.w));
        n.layout.height = Some(Len::px(tpl.stage.h));
        svg.layer(&frame(&n, 0.0, 1.0, &env));
    }
    let at: Us = (secs * 1e6).round() as Us;
    let mut live: Vec<_> = inst.clips.iter().filter(|c| c.start <= at && at < c.start + c.dur).collect();
    live.sort_by_key(|c| (std::cmp::Reverse(c.track), c.start));
    for c in live {
        if let PlacedBody::Layer { root } | PlacedBody::Media { root, .. } = &c.body {
            svg.layer(&frame(root, (at - c.start) as f64 / 1e6, c.dur as f64 / 1e6, &env));
        }
    }
    raster(&svg.finish(tpl.stage.w, tpl.stage.h, out.0, out.1), fonts).save_png(file).unwrap();
}

fn grid(cells: &[(PathBuf, String)], cols: usize, cw: u32, ch: u32, out: &Path, fonts: &Fonts) {
    let rows = cells.len().div_ceil(cols.max(1));
    let lab = 26;
    let (w, h) = (cols as u32 * cw, rows as u32 * (ch + lab));
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#222\"/>");
    for (i, (p, label)) in cells.iter().enumerate() {
        let (x, y) = ((i % cols) as u32 * cw, (i / cols) as u32 * (ch + lab));
        if p.exists() {
            let _ = write!(s, "<image href=\"{}\" x=\"{}\" y=\"{y}\" width=\"{}\" height=\"{ch}\" preserveAspectRatio=\"xMidYMid meet\"/>", p.display(), x + 2, cw - 4);
        }
        let _ = write!(s, "<text x=\"{}\" y=\"{}\" font-family=\"Hiragino Sans GB\" font-size=\"15\" fill=\"#fff\" text-anchor=\"middle\">{}</text>", x + cw / 2, y + ch + 18, label.replace('&', "&amp;").replace('<', "&lt;"));
    }
    s += "</svg>";
    raster(&s, fonts).save_png(out).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = PathBuf::from(args.first().expect("要给出图文件夹"));
    let mode = args.get(1).map(String::as_str).unwrap_or("all");
    let only = args.get(2).cloned();
    let captions = std::env::var("YX_CAPTIONS").is_ok();
    let wide = std::env::var("YX_WIDE").is_ok();
    let cells = dir.join("cells");
    std::fs::create_dir_all(&cells).unwrap();
    let fonts = Fonts::system(&src_root());
    let gpu = gfx::Gpu::new().expect("要有显卡");
    let mut r = yunxin_templates::gpu::TemplateRenderer::new(&gpu, gpu_fonts(), &dir);
    let mut media = StillsAsVideo { cache: HashMap::new(), dir: dir.clone() };
    let talker = preview::test_media::photo(3);
    if mode == "fps" {
        let mut jobs: Vec<(String, Job, f64)> = Vec::new();
        for id in ["road", "spring", "hero"] {
            let t = yunxin_templates::templates().into_iter().find(|t| t.id == id).unwrap();
            let media: Vec<serde_json::Value> = preview::sample_media(&t);
            jobs.push((id.into(), Job { template: id.into(), params: serde_json::json!({ "fill": { "media": media } }), stage: (1080.0, 1920.0), under: None }, t.beats * t.music.beat));
        }
        for (set, input) in inputs().into_iter().filter(|(s, _)| *s == "car") {
            let m = yunxin_templates::make::make(set, "", &input).unwrap();
            jobs.push((format!("make:{set}"), Job { template: format!("make:{set}"), params: serde_json::json!({ "make": { "set": set, "theme": "", "input": input } }), stage: (1080.0, 1920.0), under: None }, m.template.beats));
        }
        let out = (1080u32, 1920u32);
        let mut report = String::new();
        for (name, job, secs) in &jobs {
            let mut r = yunxin_templates::gpu::TemplateRenderer::new(&gpu, gpu_fonts(), &dir);
            let mut media = media_src(&dir);
            let mut c = gfx::Compositor::new(&gpu);
            let n = (secs * 30.0).floor() as usize;
            let mut pass = |r: &mut yunxin_templates::gpu::TemplateRenderer| {
                let t0 = std::time::Instant::now();
                for i in 0..n {
                    let img = r.render("c1", &job.template, &job.params, (i as f64 / 30.0 * 1e6) as Us, out, &mut media).unwrap();
                    c.render(&gfx::Frame::new(out.0, out.1).with(gfx::Layer::new(gfx::Source::Image(&img), [out.0 as f32, out.1 as f32], [out.0 as f32 / 2.0, out.1 as f32 / 2.0]))).unwrap();
                    let _ = c.read_rgba().unwrap();
                }
                n as f64 / t0.elapsed().as_secs_f64()
            };
            let (a, b) = (pass(&mut r), pass(&mut r));
            let line = format!("{name}：{n} 帧 1080×1920，第一遍 {a:.0} fps，第二遍 {b:.0} fps\n");
            print!("{line}");
            report += &line;
        }
        std::fs::write(dir.join("帧率.txt"), report).unwrap();
        return;
    }
    if mode == "lib" {
        let mut tiles = Vec::new();
        for t in yunxin_templates::templates() {
            if only.as_ref().is_some_and(|o| !t.id.starts_with(o.as_str())) {
                continue;
            }
            let empty = std::env::var("YX_EMPTY").is_ok();
            let media: Vec<serde_json::Value> = if empty { vec![] } else { preview::sample_media(&t) };
            let job = Job { template: t.id.clone(), params: serde_json::json!({ "fill": { "media": media }, "captions": captions }), stage: (t.stage.w, t.stage.h), under: None };
            let total = t.beats * t.music.beat;
            let times = if empty { vec![t.cover * t.music.beat, total * 0.3, total * 0.55, total * 0.8] } else { vec![t.cover * t.music.beat, total * 0.75] };
            let times: Vec<f64> = std::env::var("YX_AT").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(times);
            for (k, secs) in times.into_iter().enumerate() {
                let g = cells.join(format!("lib-{}-{k}{}{}.png", t.id, if captions { "-cap" } else { "" }, if empty { "-empty" } else { "" }));
                gpu_png(&mut r, &gpu, &mut media_src(&dir), &job, secs, (360, 640), &g);
                tiles.push((g, format!("{} {}", t.id, t.name)));
            }
        }
        let empty = if std::env::var("YX_EMPTY").is_ok() { "-空位" } else { "" };
        grid(&tiles, if empty.is_empty() { 10 } else { 12 }, 216, 384, &dir.join(format!("总览-模板{}{empty}.png", if captions { "-字幕" } else { "" })), &fonts);
        return;
    }
    let mut cases: Vec<(String, &'static str, String, MakeInput)> = Vec::new();
    match mode {
        "odd" => {
            for (name, set, input) in odd_inputs(&dir) {
                let theme = sets().into_iter().find(|s| s.id == set).unwrap().themes[0].0.to_string();
                cases.push((name, set, theme, input));
            }
        }
        _ => {
            for (set, input) in inputs() {
                for (theme, _) in sets().into_iter().find(|s| s.id == set).unwrap().themes {
                    cases.push((format!("{set}-{theme}"), set, theme.to_string(), input.clone()));
                }
            }
        }
    }
    let mut overview = Vec::new();
    for (name, set, theme, input) in cases {
        if only.as_ref().is_some_and(|o| !name.starts_with(o.as_str())) {
            continue;
        }
        let m = match yunxin_templates::make::make_with(set, &theme, &input, yunxin_templates::make::Look { wide, captions }) {
            Ok(m) => m,
            Err(e) => {
                println!("{name}：排不出来：{e}");
                continue;
            }
        };
        let params = serde_json::json!({ "make": { "set": set, "theme": theme, "input": input }, "captions": captions, "wide": wide });
        let job = Job { template: format!("make:{set}"), params, stage: (m.template.stage.w, m.template.stage.h), under: (set == "talk").then(|| talker.clone()) };
        let out = if job.stage.0 > job.stage.1 { (640, 360) } else { (360, 640) };
        {
            let plan = serde_json::json!({ set: { "theme": theme, "shots": yunxin_templates::make::debug_plan(set, &input).unwrap() } });
            std::fs::write(dir.join(format!("plan-{name}.json")), serde_json::to_string_pretty(&plan).unwrap()).unwrap();
        }
        let mut row_cpu = Vec::new();
        let mut row_gpu = Vec::new();
        for (i, c) in m.template.clips.iter().enumerate() {
            let len = c.beats;
            let times: Vec<f64> = match mode {
                "all" => vec![0.12, 0.45, len * 0.5, len - 0.15],
                _ => vec![(len * 0.7).min(2.0).min(len - 0.3).max(0.0)],
            };
            let times: Vec<f64> = std::env::var("YX_AT").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(times);
            for (k, dt) in times.iter().enumerate() {
                let secs = c.start + dt.clamp(0.0, len - 0.01);
                let label = format!("{} {:.2}s", c.name, dt);
                let g = cells.join(format!("{name}-{i}-{k}-gpu.png"));
                gpu_png(&mut r, &gpu, &mut media, &job, secs, out, &g);
                row_gpu.push((g.clone(), label.clone()));
                if mode == "all" {
                    let p = cells.join(format!("{name}-{i}-{k}-cpu.png"));
                    cpu_png(&fonts, &job, secs, out, &p);
                    row_cpu.push((p, label.clone()));
                }
                if mode != "all" {
                    let old = cells.join(format!("{name}-{i}-{k}-old.png"));
                    if old.exists() {
                        overview.push((old, format!("现版 {}", c.name)));
                    }
                    overview.push((g, format!("{name} {}", c.name)));
                }
            }
        }
        if mode == "all" {
            let n = row_gpu.len();
            let mut all = Vec::new();
            for (k, (g, label)) in row_gpu.iter().enumerate() {
                let stem = g.file_name().unwrap().to_string_lossy().replace("-gpu.png", "");
                all.push((cells.join(format!("{stem}-old.png")), format!("现版 {label}")));
                all.push((row_cpu[k].0.clone(), "CPU".into()));
                all.push((g.clone(), "GPU".into()));
            }
            let _ = n;
            grid(&all, 12, out.0 / 2, out.1 / 2, &dir.join(format!("{name}.png")), &fonts);
        }
        println!("{name}：{} 页", m.template.clips.len());
    }
    if !overview.is_empty() {
        let cols = if mode == "odd" { 8 } else { 7 };
        let tag = format!("{mode}{}{}", if captions { "-字幕" } else { "" }, if wide { "-横屏" } else { "" });
        let (cw, ch) = if wide { (384, 216) } else { (216, 384) };
        grid(&overview, if wide { 5 } else { cols }, cw, ch, &dir.join(format!("总览-{tag}.png")), &fonts);
    }
}
