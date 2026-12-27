
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, Project, Source, Speed, TrackKind};
use yunxin_migrate::convert::{convert, Imported, MediaInfo, Options};
use yunxin_migrate::film::parse_film;
use yunxin_migrate::report::Level;

mod common;
use common::fixture;

fn import(dir: &Path) -> Imported {
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.to_path_buf(), out_dir: dir.to_path_buf(), ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((320.0, 240.0)) });
    let imp = convert(&film, &opts, &mut probe);
    Project::from_json(&imp.project.to_json()).unwrap_or_else(|e| panic!("core 不认：{}", e.message));
    imp
}

fn made<'a>(p: &'a Project, set: &str) -> Vec<&'a Clip> {
    p.tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(&c.source, Source::Template { template, .. } if *template == format!("make:{set}"))).collect()
}

fn params(c: &Clip) -> &Value {
    match &c.source {
        Source::Template { params, .. } => params,
        _ => unreachable!(),
    }
}

fn texts(c: &Clip) -> &Value {
    &params(c)["make"]["input"]["texts"]
}

fn nothing_lost(imp: &Imported) {
    let text = imp.report.to_text("x");
    assert_eq!(imp.report.count(Level::丢失), 0, "{text}");
    assert!(imp.project.tracks.iter().flat_map(|t| &t.clips).all(|c| !matches!(&c.source, Source::Template { template, .. } if template.starts_with("page:"))));
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

fn scratch(name: &str, tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yx-migrate-make-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&fixture(name), &dir);
    dir
}

fn page_file(dir: &Path, label: &str) -> PathBuf {
    let pages = dir.join("assets/云鑫/模板");
    std::fs::read_dir(&pages).unwrap().map(|e| e.unwrap().path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with(&format!("{label}-"))).unwrap()
}

#[test]
fn 口播包装_标题人名重点进度条关注页都带过来() {
    let imp = import(&fixture("make/talk"));
    nothing_lost(&imp);
    let p = &imp.project;
    let c = made(p, "talk");
    assert_eq!(c.len(), 1);
    let c = c[0];
    let t = p.tracks.iter().find(|t| t.clips.iter().any(|x| x.id == c.id)).unwrap();
    assert_eq!((t.kind, t.name.as_str()), (TrackKind::Text, "口播包装"));
    assert_eq!((c.start, c.len(), c.name.as_str()), (0, 33_800_000, "口播包装"));
    let x = &params(c)["make"];
    assert_eq!((x["set"].as_str(), x["theme"].as_str()), (Some("talk"), Some("blue")));
    assert_eq!(
        texts(c),
        &json!({ "title": "三分钟看懂租车", "sub": "新手也不踩坑", "person": "王经理", "role": "星河租车店长", "brand": "星河租车", "phone": "029-8888 6666", "address": "西安市雁塔区", "closing": "关注我，租车不踩坑" })
    );
    let i = &x["input"];
    assert_eq!(i["keywords"], json!([{ "at": 6.0, "text": "提前三天预定", "sub": "车多价低" }, { "at": 12.0, "text": "准新车", "sub": "" }, { "at": 18.5, "text": "押金全退", "sub": "还车当天" }]));
    assert_eq!(i["chapters"].as_array().unwrap().iter().map(|c| (c["at"].as_f64().unwrap(), c["text"].as_str().unwrap())).collect::<Vec<_>>(), vec![(0.0, "开场"), (10.0, "怎么订"), (20.0, "怎么还")]);
    assert_eq!((i["from"].as_f64(), i["to"].as_f64(), i["tail"].as_f64()), (Some(0.0), Some(30.0), Some(30.0)));
    assert!(params(c).get("captions").is_none() && params(c).get("wide").is_none());
    assert!(p.tracks.iter().flat_map(|t| &t.clips).any(|x| matches!(&x.source, Source::Video { path, .. } if path.ends_with("talk.mp4"))));
    let text = imp.report.to_text("x");
    assert!(text.contains("口播包装带过来了（标题、人名条、重点 3 条、进度条、关注页），样子按新版的画，跟原来略有不同"), "{text}");
    assert!(!text.contains("原来第"), "{text}");
}

#[test]
fn 真实草稿_进度条改过结束时间也认() {
    let imp = import(&fixture("real"));
    nothing_lost(&imp);
    let c = made(&imp.project, "talk")[0];
    let i = &params(c)["make"]["input"];
    assert_eq!(texts(c), &json!({ "title": "租车省钱看这里", "sub": "提前预定，取还车有讲究" }));
    assert_eq!(i["keywords"].as_array().unwrap().iter().map(|k| k["at"].as_f64().unwrap()).collect::<Vec<_>>(), vec![9.058, 12.06, 15.05, 18.25, 21.137]);
    assert_eq!(i["chapters"].as_array().unwrap().iter().map(|c| c["text"].as_str().unwrap()).collect::<Vec<_>>(), vec!["开场", "提前预定", "取车还车"]);
    assert_eq!((i["to"].as_f64(), i["end"].as_bool()), (Some(24.975), Some(false)));
    assert_eq!(c.len(), 24_975_000);
    let text = imp.report.to_text("x");
    assert!(text.contains("进度条在现版里改过结束时间（29.695 秒改成 24.975 秒"), "{text}");
}

#[test]
fn 产品介绍_照片里有视频() {
    let dir = fixture("make/product");
    let imp = import(&dir);
    nothing_lost(&imp);
    let p = &imp.project;
    let c = made(p, "product");
    assert_eq!(c.len(), 1);
    let c = c[0];
    assert!(p.tracks.iter().find(|t| t.main).unwrap().clips.iter().any(|x| x.id == c.id));
    assert_eq!((c.start, c.len(), c.name.as_str()), (0, 22_600_000, "产品介绍"));
    assert!(p.tracks.iter().flat_map(|t| &t.clips).all(|x| !matches!(&x.source, Source::Video { .. })));
    let i = &params(c)["make"]["input"];
    let abs = std::fs::canonicalize(&dir).unwrap().join("assets");
    let photos: Vec<(String, bool)> = i["photos"].as_array().unwrap().iter().map(|m| (m["path"].as_str().unwrap().to_string(), m["video"].as_bool().unwrap())).collect();
    let want: Vec<(String, bool)> = [("p1.jpg", false), ("p2.jpg", false), ("clip.mp4", true), ("p3.jpg", false)].iter().map(|(f, v)| (abs.join(f).display().to_string(), *v)).collect();
    assert_eq!(photos, want, "素材写完整路径、顺序不变");
    assert_eq!(i["points"], json!(["桂花现摘|每天清晨采", "不加防腐剂", "软糯不粘牙", "独立包装", "顺丰包邮"]));
    assert_eq!(texts(c), &json!({ "name": "手工桂花糕", "tagline": "老师傅现做，一口回到小时候", "price": "39.9元/盒", "priceNote": "两盒起包邮", "cta": "点下方链接", "shop": "星河小铺", "phone": "138 0000 0000", "address": "西安市碑林区" }));
    assert_eq!(params(c)["make"]["theme"], "black");
    assert!(imp.report.to_text("x").contains("产品介绍带过来了（7 个镜头：开场、照片1、照片2、照片3、卖点、价格、结尾）"));
}

#[test]
fn 车辆介绍_横屏草稿出横屏版() {
    let imp = import(&fixture("make/car"));
    nothing_lost(&imp);
    assert_eq!((imp.project.stage.width, imp.project.stage.height), (1920, 1080));
    let c = made(&imp.project, "car")[0];
    assert_eq!(params(c)["wide"], true);
    assert_eq!(texts(c)["closing"], "想开就来");
    assert_eq!(c.len(), 19_800_000);
}

#[test]
fn 活动促销_有字幕时让出字幕那条() {
    let dir = fixture("make/promo");
    let imp = import(&dir);
    nothing_lost(&imp);
    let c = made(&imp.project, "promo")[0];
    assert_eq!(params(c)["captions"], true);
    let i = &params(c)["make"]["input"];
    let names: Vec<String> = i["photos"].as_array().unwrap().iter().map(|m| Path::new(m["path"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["p1.jpg", "p2.jpg", "p3.jpg", "p4.jpg"]);
    assert_eq!(i["offers"], json!(["全场八折", "新客送洗车", "满三天送一天"]));
    assert_eq!((texts(c)["was"].as_str(), texts(c)["now"].as_str(), texts(c)["deadline"].as_str()), (Some("398"), Some("298"), Some("12月31日")));
}

#[test]
fn 配过音的_放慢和结尾多停照样带过来() {
    let imp = import(&fixture("make/promo-voice"));
    nothing_lost(&imp);
    let c = made(&imp.project, "promo");
    assert_eq!(c.len(), 2, "片子一段 + 结尾多停一段");
    let (main, hold) = (c[0], c[1]);
    let Speed::Constant(s) = main.speed else { panic!("没放慢") };
    assert!((s - 1.0 / 1.4).abs() < 1e-3, "{s}");
    assert_eq!(hold.source, main.source);
    assert_eq!((hold.start, hold.src_out), (main.end(), main.src_out));
    assert!(hold.name.ends_with("（结尾多停）"));
    assert!((hold.end() - 22_500_000).abs() < 20_000, "{}", hold.end());
    let text = imp.report.to_text("x");
    assert!(text.contains("活动促销跟着配音放慢到 0.71 倍") && text.contains("最后一页多停"), "{text}");
}

#[test]
fn 网页改过的页不换() {
    let dir = scratch("make/talk", "edited");
    let f = page_file(&dir, "口播-标题");
    let html = std::fs::read_to_string(&f).unwrap().replace("</style>", ".t1{color:red}</style>");
    std::fs::write(&f, html).unwrap();
    let imp = import(&dir);
    let text = imp.report.to_text("x");
    assert!(text.contains("口播包装没带过来：『口播-标题』网页文件改过"), "{text}");
    assert!(text.contains("没带过来：网页页面『口播-标题』（第 0 秒起，长 3.2 秒）"), "{text}");
    let c = made(&imp.project, "talk")[0];
    assert!(texts(c).get("title").is_none());
    assert!(text.contains("口播包装带过来了（人名条、重点 3 条、进度条、关注页）"), "{text}");
    let dir = scratch("make/product", "edited");
    let f = page_file(&dir, "产品-价格");
    let html = std::fs::read_to_string(&f).unwrap().replace("39.9", "29.9");
    std::fs::write(&f, html).unwrap();
    let imp = import(&dir);
    let text = imp.report.to_text("x");
    assert!(made(&imp.project, "product").is_empty());
    assert!(text.contains("产品介绍没带过来：『产品-价格』网页文件改过"), "{text}");
    assert_eq!(text.matches("没带过来：网页页面『产品-").count(), 7, "{text}");
    let dir = scratch("make/promo", "moved");
    let film = std::fs::read_to_string(dir.join("film.html")).unwrap().replacen("<iframe id=\"促销-价格\"", "<iframe style=\"left: 100px\" id=\"促销-价格\"", 1);
    std::fs::write(dir.join("film.html"), film).unwrap();
    let imp = import(&dir);
    assert!(made(&imp.project, "promo").is_empty());
    assert!(imp.report.to_text("x").contains("『促销-价格』片段上加过位置、样式或者停用了"));
}

#[test]
fn 面板改过的字带过去_改过的颜色报告里说() {
    let dir = scratch("make/talk", "props");
    let film = std::fs::read_to_string(dir.join("film.html")).unwrap();
    let old = r#"overrides='[{"at":":root","style":{"--clip-length":"2.6s"}}]'"#;
    let new = r##"overrides='[{"at":":root","style":{"--clip-length":"2.6s","--acc":"#ff0000"}},{"at":".kw","text":"押金秒退"}]'"##;
    assert!(film.contains(old));
    std::fs::write(dir.join("film.html"), film.replacen(old, new, 1)).unwrap();
    let imp = import(&dir);
    let c = made(&imp.project, "talk")[0];
    assert_eq!(params(c)["fill"]["texts"], json!({ "s3.kw": "押金秒退" }));
    yunxin_templates::source::resolve("make:talk", params(c)).unwrap();
    let text = imp.report.to_text("x");
    assert!(text.contains("口播包装改过的颜色没带过来（主色 #ff0000），按原配色『蓝白』画"), "{text}");
}

#[test]
fn 现版里删掉一个重点词也认() {
    let dir = scratch("make/talk", "nokey2");
    let film = std::fs::read_to_string(dir.join("film.html")).unwrap();
    let film: String = film.lines().filter(|l| !l.contains("id=\"口播-重点2\"")).map(|l| format!("{l}\n")).collect();
    std::fs::write(dir.join("film.html"), film).unwrap();
    let imp = import(&dir);
    nothing_lost(&imp);
    let i = &params(made(&imp.project, "talk")[0])["make"]["input"];
    assert_eq!(i["keywords"].as_array().unwrap().iter().map(|k| k["text"].as_str().unwrap()).collect::<Vec<_>>(), ["提前三天预定", "押金全退"]);
    let text = imp.report.to_text("x");
    assert!(text.contains("口播包装带过来了（标题、人名条、重点 2 条、进度条、关注页）"), "{text}");
}

#[test]
fn 没有进度条的口播包装按视频算从哪到哪() {
    let dir = scratch("make/talk", "nobar");
    let film = std::fs::read_to_string(dir.join("film.html")).unwrap();
    let film: String = film.lines().filter(|l| !l.contains("口播-进度条")).map(|l| format!("{l}\n")).collect();
    std::fs::write(dir.join("film.html"), film).unwrap();
    let imp = import(&dir);
    nothing_lost(&imp);
    let i = &params(made(&imp.project, "talk")[0])["make"]["input"];
    assert_eq!((i["from"].as_f64(), i["to"].as_f64(), i["bar"].as_bool()), (Some(0.0), Some(30.0), Some(false)));
}


mod render {
    use super::*;
    use yunxin_render as gfx;

    fn fonts() -> yunxin_render_text::FontLib {
        test_fonts::system_fonts()
    }

    pub fn frame(gpu: &gfx::Gpu, p: &Project, dir: &Path, t: f64, out: (u32, u32)) -> Vec<u8> {
        let mut pr = gfx::ProjectRenderer::new(gpu, fonts());
        let mut src = yunxin_templates::gpu::TemplateSources::new(gfx::FileSources::new(dir), gpu, fonts(), dir, out);
        pr.render_at(p, (t * 1e6) as i64, out, &mut src).unwrap();
        assert!(src.error.is_none(), "画不全：{:?}", src.error);
        pr.compositor().read_rgba().unwrap()
    }

    pub fn retitle(p: &Project, field: &str, to: &str) -> Project {
        let mut p = p.clone();
        for c in p.tracks.iter_mut().flat_map(|t| t.clips.iter_mut()) {
            if let Source::Template { template, params, .. } = &mut c.source {
                if template.starts_with("make:") {
                    params["fill"]["texts"][field] = json!(to);
                }
            }
        }
        p
    }

    pub fn gpu() -> Option<gfx::Gpu> {
        gfx::Gpu::new().ok()
    }
}

const SHOTS: [(&str, f64, &str, &str); 6] = [
    ("make/talk", 1.6, "s1.t1", "完全换掉的字"),
    ("real", 1.6, "s1.t1", "完全换掉的字"),
    ("make/product", 1.6, "s1.name", "别的名字"),
    ("make/car", 1.6, "s1.name", "别的车名"),
    ("make/promo", 1.6, "s1.tt", "别的活动"),
    ("make/promo-voice", 1.6, "s1.tt", "别的活动"),
];

fn size(p: &Project) -> (u32, u32) {
    if p.stage.width > p.stage.height {
        (480, 270)
    } else {
        (270, 480)
    }
}

#[test]
fn 迁移出来的模板片段画得出来_标题有字() {
    let Some(gpu) = render::gpu() else { return };
    for (name, t, field, other) in SHOTS {
        let dir = fixture(name);
        let p = import(&dir).project;
        let out = size(&p);
        let a = render::frame(&gpu, &p, &dir, t, out);
        let lit = a.chunks(4).filter(|px| px[0] as u32 + px[1] as u32 + px[2] as u32 > 60).count();
        let colors: std::collections::BTreeSet<[u8; 3]> = a.chunks(4).map(|px| [px[0] & 0xf0, px[1] & 0xf0, px[2] & 0xf0]).collect();
        let n = (out.0 * out.1) as usize;
        assert!(lit * 100 > n * 3 && colors.len() > 8, "{name} 第 {t} 秒是空的：亮 {lit}/{n}，{} 种颜色", colors.len());
        let b = render::frame(&gpu, &render::retitle(&p, field, other), &dir, t, out);
        let ink = a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| (0..3).any(|i| (x[i] as i32 - y[i] as i32).abs() > 60)).count();
        assert!(ink * 1000 > n * 3, "{name} 的标题（{field}）没画出来：换字以后只变了 {ink} 个像素");
    }
}

#[test]
#[ignore]
fn 存对照帧() {
    let Some(gpu) = render::gpu() else { return };
    let out_dir = PathBuf::from(std::env::var("YX_SHOTS").expect("YX_SHOTS=<文件夹>"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut list = Vec::new();
    let more = [("real", 10.0), ("make/talk", 32.0), ("make/product", 4.5), ("make/product", 12.5), ("make/car", 13.5), ("make/promo", 5.0), ("make/promo-voice", 20.0)];
    for (name, t) in SHOTS.iter().map(|s| (s.0, s.1)).chain(more) {
        let dir = fixture(name);
        let p = import(&dir).project;
        let (w, h) = if p.stage.width > p.stage.height { (960, 540) } else { (540, 960) };
        let png = out_dir.join(format!("new-{}-{t}.png", name.replace('/', "-")));
        yunxin_render::harness::write_png(&png, w, h, &render::frame(&gpu, &p, &dir, t, (w, h))).unwrap();
        list.push(json!({ "name": name, "dir": dir, "t": t, "w": w, "h": h, "new": png }));
    }
    std::fs::write(out_dir.join("new.json"), serde_json::to_string_pretty(&list).unwrap()).unwrap();
}
