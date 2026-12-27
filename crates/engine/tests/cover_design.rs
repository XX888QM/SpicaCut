
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::{Color, CoverBackground, CoverDesign, CoverLayer, Op, Reporter, Source, TextContent, TextStyle};
use yunxin_engine::{cover, Config, Session};

fn fresh(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-cover-design-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d, name, Config { speech_dir: None, library_dir: None, face_model: None, ..Config::from_env() }).unwrap();
    (s, d)
}

fn ff(out: &Path, input: &str, extra: &[&str]) {
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", input]).args(extra);
    if out.extension().is_some_and(|e| e == "mp4") {
        c.args(["-t", "3", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"]);
    } else {
        c.args(["-frames:v", "1"]);
    }
    assert!(c.arg(out).status().unwrap().success(), "ffmpeg 造不出 {}", out.display());
}

fn pixels(f: &Path) -> (usize, usize, Vec<u8>) {
    let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0"]).arg(f).output().unwrap();
    let t = String::from_utf8_lossy(&o.stdout);
    let (w, h) = t.trim().split_once(',').unwrap();
    let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
    let px = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(f).args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"]).output().unwrap().stdout;
    assert_eq!(px.len(), w * h * 4, "{} 读不全", f.display());
    (w, h, px)
}

fn white_box((w, h, px): &(usize, usize, Vec<u8>)) -> Option<(usize, usize, usize, usize)> {
    let mut b: Option<(usize, usize, usize, usize)> = None;
    for y in 0..*h {
        for x in 0..*w {
            let p = &px[(y * w + x) * 4..];
            if p[0] > 200 && p[1] > 200 && p[2] > 200 {
                b = Some(b.map_or((x, y, x, y), |(l, t, r, d)| (l.min(x), t.min(y), r.max(x), d.max(y))));
            }
        }
    }
    b
}

fn at((w, _, px): &(usize, usize, Vec<u8>), x: usize, y: usize) -> [u8; 3] {
    let i = (y * w + x) * 4;
    [px[i], px[i + 1], px[i + 2]]
}

fn mean_luma((_, _, px): &(usize, usize, Vec<u8>)) -> f64 {
    px.chunks_exact(4).map(|p| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64).sum::<f64>() / (px.len() / 4) as f64
}

fn words(text: &str, size: f64) -> Source {
    Source::Text(Box::new(TextContent { text: text.into(), style: TextStyle { size, weight: 900, ..Default::default() }, word_art: None, ..Default::default() }))
}

fn design(w: u32, h: u32, background: CoverBackground, layers: Vec<CoverLayer>) -> CoverDesign {
    CoverDesign { width: w, height: h, background, crop: None, adjust: Default::default(), layers }
}

fn layer(source: Source, x: f64, y: f64, scale: f64) -> CoverLayer {
    CoverLayer { source: Some(source), subject: None, x, y, scale }
}

const BLUE: CoverBackground = CoverBackground::Color { color: Color([0x20, 0x40, 0xc0, 0xff]) };

fn draw(s: &Session, d: &CoverDesign, name: &str) -> (cover::Drawn, (usize, usize, Vec<u8>)) {
    let out = s.dir.join(format!("{name}.png"));
    let got = cover::draw(s.project(), &s.dir, d, &out, None, &s.config.font_dirs).unwrap();
    if let Some(dir) = std::env::var_os("YX_COVER_SHOTS") {
        let _ = std::fs::copy(&out, Path::new(&dir).join(format!("{}-{name}.png", s.project().name)));
    }
    (got, pixels(&out))
}

#[test]
fn 字能挪能缩放_画出来跟着变() {
    let (s, dir) = fresh("move");
    let mut d = design(360, 480, BLUE, vec![layer(words("封面", 60.0), 0.25, 0.25, 1.0)]);
    let (got, img) = draw(&s, &d, "a");
    let (l, t, r, b) = white_box(&img).expect("字画出来了");
    let (cx, cy) = ((l + r) as f64 / 2.0, (t + b) as f64 / 2.0);
    assert!((cx - 90.0).abs() < 12.0 && (cy - 120.0).abs() < 12.0, "字的中心在 (0.25, 0.25)：{cx},{cy}");
    let q = got.boxes[0].expect("给了字的框");
    let (qx, qy) = ((q[0][0] + q[2][0]) as f64 / 2.0, (q[0][1] + q[2][1]) as f64 / 2.0);
    assert!((qx - cx).abs() < 8.0 && (qy - cy).abs() < 8.0, "框跟画出来的字对得上：{q:?} vs {cx},{cy}");
    let w1 = (r - l) as f64;
    let q1 = q[1][0] - q[0][0];

    d.layers[0].x = 0.7;
    d.layers[0].y = 0.75;
    let (_, img) = draw(&s, &d, "b");
    let (l, t, r, b) = white_box(&img).unwrap();
    assert!((((l + r) as f64 / 2.0) - 252.0).abs() < 12.0 && (((t + b) as f64 / 2.0) - 360.0).abs() < 12.0, "挪到 (0.7, 0.75)：{l},{t},{r},{b}");

    d.layers[0].scale = 2.0;
    let (got, img) = draw(&s, &d, "c");
    let (l, _, r, _) = white_box(&img).unwrap();
    let ratio = (r - l) as f64 / w1;
    assert!((ratio - 2.0).abs() < 0.2, "放大两倍，字宽也两倍：{ratio}");
    let q = got.boxes[0].unwrap();
    assert!(((q[1][0] - q[0][0]) / q1 - 2.0).abs() < 0.05, "框也跟着大两倍：{q:?}");

    d.layers[0].scale = 0.0;
    assert!(cover::draw(s.project(), &s.dir, &d, &s.dir.join("x.png"), None, &[]).is_err());
    d.layers[0] = CoverLayer { source: Some(Source::Image { path: "a.png".into() }), subject: None, x: 0.5, y: 0.5, scale: 1.0 };
    assert!(cover::check(&d).is_err(), "层只能是文字、贴纸或主体");
    let bad = design(360, 480, CoverBackground::Image { path: "/etc/hosts".into() }, vec![]);
    assert!(cover::check(&bad).is_err(), "底图要在草稿里");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 每层字体颜色描边_贴纸_正文() {
    let (s, dir) = fresh("style");
    let mut red = TextStyle { size: 70.0, weight: 900, fill: yunxin_core::Paint::Solid(Color([0xff, 0x20, 0x20, 0xff])), ..Default::default() };
    red.strokes = vec![yunxin_core::Stroke { color: Color::WHITE, width: 0.12 }];
    let d = design(
        480,
        480,
        BLUE,
        vec![
            layer(Source::Text(Box::new(TextContent { text: "标题".into(), style: red, word_art: None, ..Default::default() })), 0.5, 0.25, 1.0),
            layer(words("正文第一行", 28.0), 0.5, 0.6, 1.0),
            layer(Source::Sticker { name: "check".into() }, 0.5, 0.85, 0.2),
        ],
    );
    let (got, img) = draw(&s, &d, "s");
    let reds = img.2.chunks_exact(4).filter(|p| p[0] > 200 && p[1] < 90 && p[2] < 90).count();
    assert!(reds > 400, "标题是红字：{reds}");
    assert!(got.boxes.iter().all(Option::is_some), "三层都画出来了：{:?}", got.boxes);
    let st = got.boxes[2].unwrap();
    assert!(((st[0][1] + st[2][1]) / 2.0 - 408.0).abs() < 4.0 && (st[1][0] - st[0][0] - 96.0).abs() < 4.0, "贴纸中心在 0.85 高、占短边的 0.2：{st:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 老封面换成文档_画出来跟原来一样() {
    let (mut s, dir) = fresh("old");
    let v = s.dir.join("assets/片.mp4");
    ff(&v, "testsrc2=size=360x640:rate=30", &[]);
    s.place_videos(&["assets/片.mp4".to_string()]).unwrap();
    s.apply(&[Op::SetProject { path: "/cover".into(), value: json!({ "at": 1_000_000, "text": "老封面的字", "sub": "副标题", "style": "pop" }) }], "做封面").unwrap();
    let p = s.project().clone();
    let old = s.dir.join("old.png");
    cover::export(&p, &s.dir, 1_000_000, &cover::CoverText::of(&p), &old, &s.config.font_dirs, None).unwrap();
    let (designs, main) = cover::designs_of(&p, &mut cover::fonts_of(&s.config.font_dirs)).unwrap();
    assert_eq!((designs.len(), main), (1, 0));
    assert_eq!((designs[0].width, designs[0].height, designs[0].layers.len()), (p.stage.width, p.stage.height, 2));
    assert_eq!(designs[0].background, CoverBackground::Frame { at: 1_000_000 });
    let (_, new) = draw(&s, &designs[0], "new");
    let old = pixels(&old);
    let diff = old.2.iter().zip(&new.2).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / old.2.len() as f64;
    assert!(diff < 2.5, "老封面换成文档，画出来差不多一模一样：平均差 {diff}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 底图_本地图片_调亮_裁剪_纯色() {
    let (s, dir) = fresh("bg");
    ff(&s.dir.join("assets/两色.png"), "color=c=red:s=100x100", &["-vf", "pad=200:100:0:0:color=green"]);
    let pic = CoverBackground::Image { path: "assets/两色.png".into() };
    let mut d = design(128, 128, pic, vec![]);
    let (got, img) = draw(&s, &d, "fill");
    assert_eq!(got.picture.as_ref().map(|p| p.1), Some((200, 100)));
    let g = at(&img, 96, 64);
    assert!(g[1] > 100 && g[0] < 60, "铺满时 x=96 是绿的：{g:?}");
    d.crop = Some([0.0, 0.0, 256.0, 128.0]);
    let (_, img) = draw(&s, &d, "crop");
    let r = at(&img, 96, 64);
    assert!(r[0] > 200 && r[1] < 60, "靠左摆以后 x=96 是红的：{r:?}");
    ff(&s.dir.join("assets/灰.png"), "color=c=0x606060:s=160x160", &[]);
    let mut g = design(128, 128, CoverBackground::Image { path: "assets/灰.png".into() }, vec![]);
    let (_, img) = draw(&s, &g, "gray");
    let dark = mean_luma(&img);
    g.adjust.brightness = 0.5;
    let (_, img) = draw(&s, &g, "bright");
    assert!(mean_luma(&img) > dark * 1.3, "调亮了：{} → {}", dark, mean_luma(&img));
    let (got, img) = draw(&s, &design(128, 128, CoverBackground::Color { color: Color([0xff, 0xd6, 0x0a, 0xff]) }, vec![]), "color");
    assert!(got.picture.is_none());
    let c = at(&img, 10, 120);
    assert!(c[0] > 240 && c[1] > 200 && c[2] < 40, "纯色底：{c:?}");
    let linear = design(128, 128, CoverBackground::Gradient { preset: 1 }, vec![]);
    let (_, img) = draw(&s, &linear, "gradient");
    assert!(at(&img, 120, 120)[1] > at(&img, 8, 8)[1] + 70, "橙黄渐变由左上到右下");
    let radial = design(128, 128, CoverBackground::Gradient { preset: 5 }, vec![]);
    let (_, img) = draw(&s, &radial, "radial");
    assert!(at(&img, 38, 38)[1] > at(&img, 120, 120)[1] + 100, "径向渐变左上三成位置最亮");
    assert!(cover::check(&design(128, 128, CoverBackground::Gradient { preset: 6 }, vec![])).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 抠出来的主体盖住下面的字() {
    let (s, dir) = fresh("subject");
    ff(&s.dir.join("assets/绿.png"), "color=c=green:s=256x256", &[]);
    let matte = ".yunxin/matte/假/still.png";
    std::fs::create_dir_all(s.dir.join(".yunxin/matte/假")).unwrap();
    ff(&s.dir.join(matte), "color=c=white:s=128x256", &["-vf", "pad=256:256:0:0:color=black,format=gray"]);
    let bg = CoverBackground::Image { path: "assets/绿.png".into() };
    let text = layer(words("挡住挡住", 60.0), 0.5, 0.5, 1.0);
    let subject = CoverLayer { source: None, subject: Some(matte.into()), x: 0.5, y: 0.5, scale: 1.0 };
    let (_, below) = draw(&s, &design(256, 256, bg.clone(), vec![subject.clone(), text.clone()]), "under");
    let (got, above) = draw(&s, &design(256, 256, bg, vec![text, subject]), "over");
    let whites = |img: &(usize, usize, Vec<u8>), x0: usize, x1: usize| (0..256).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| at(img, x, y).iter().all(|c| *c > 200)).count();
    assert!(whites(&below, 20, 108) > 100 && whites(&below, 148, 236) > 100, "主体在字下面：两边都看得到字");
    assert!(whites(&above, 20, 108) < 10, "主体盖在字上面：左半（留下的主体）把字挡住了，{}", whites(&above, 20, 108));
    assert!(whites(&above, 148, 236) > 100, "右半没主体，字照样看得到");
    assert!(got.boxes[1].is_some(), "主体那层也有框");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 存封面_一步撤销_每种比例一张_每条时间线各是各的() {
    let (mut s, dir) = fresh("save");
    ff(&s.dir.join("assets/片.mp4"), "testsrc2=size=360x640:rate=30", &[]);
    s.place_videos(&["assets/片.mp4".to_string()]).unwrap();
    let r = Reporter::silent();
    let tall = design(1080, 1440, CoverBackground::Frame { at: 500_000 }, vec![layer(words("标题", 120.0), 0.5, 0.3, 1.0)]);
    let square = design(1080, 1080, CoverBackground::Color { color: Color([0x11, 0x11, 0x11, 0xff]) }, vec![layer(words("方的", 120.0), 0.5, 0.5, 1.0)]);
    let got = s.run("yunxin.cover-save", &json!({ "cover": { "designs": [tall, square], "main": 1 } }), &r).unwrap();
    let c = s.project().cover.clone().unwrap();
    assert_eq!((c.designs.len(), c.main), (2, Some(1)));
    assert_eq!(cover::design_for(s.project(), None), Some(&square));
    assert_eq!(cover::design_for(s.project(), Some((320, 180))), Some(&square));
    assert_eq!(cover::design_for(s.project(), Some((300, 400))), Some(&tall));
    let other = s.abs("横图.png");
    cover::export_design(s.project(), &s.dir, &square, &other, Some((320, 180)), &s.config.font_dirs).unwrap();
    let img = pixels(&other);
    assert_eq!((img.0, img.1), (320, 180));
    assert!(white_box(&img).is_some(), "按指定尺寸另存时主封面的文字还在");
    let plain = design(128, 128, BLUE, vec![]);
    cover::export_design(s.project(), &s.dir, &plain, &other, Some((129, 65)), &s.config.font_dirs).unwrap();
    let img = pixels(&other);
    assert_eq!((img.0, img.1), (129, 65), "只有纯色的封面也可以另存自定义尺寸");
    let image = c.image.clone().unwrap();
    assert!(image.starts_with("封面/") && image.contains("-1x1-") && s.abs(&image).is_file(), "{image}");
    let exports: Vec<PathBuf> = got.data["exports"].as_array().unwrap().iter().map(|x| PathBuf::from(x.as_str().unwrap())).collect();
    assert!(exports.iter().all(|f| f.is_file()));
    assert!(exports[0].to_string_lossy().ends_with("save-封面-3x4.jpg") && exports[1].to_string_lossy().ends_with("save-封面-1x1.jpg"), "{exports:?}");
    let (w, h, _) = pixels(&exports[0]);
    assert_eq!((w, h), (1080, 1440));
    s.undo().unwrap();
    assert!(s.project().cover.is_none(), "一步撤销");
    let old = std::fs::read(&exports[1]).unwrap();
    let bad = design(300, 400, CoverBackground::Image { path: "assets/不存在.png".into() }, vec![]);
    let changed = design(1080, 1080, BLUE, vec![]);
    assert!(s.run("yunxin.cover-save", &json!({ "cover": { "designs": [changed, bad] } }), &r).is_err());
    assert!(std::fs::read(&exports[1]).unwrap() == old, "后面一张出错，前一张旧成品不动");
    assert!(s.run("yunxin.cover-save", &json!({ "cover": { "designs": [] } }), &r).is_err());
    assert!(s.run("yunxin.cover-save", &json!({ "cover": { "designs": [design(10, 10, BLUE, vec![])] } }), &r).is_err());
    assert!(s.run("yunxin.cover-save", &json!({ "cover": { "designs": [square, design(360, 360, BLUE, vec![])] } }), &r).is_err());
    assert!(s.project().cover.is_none());

    let one = s.run("yunxin.cover-auto", &json!({}), &r).unwrap();
    s.run("yunxin.timeline-copy", &json!({ "name": "竖版" }), &r).unwrap();
    let two = s.run("yunxin.cover-auto", &json!({}), &r).unwrap();
    let (f1, f2) = (PathBuf::from(one.data["image"].as_str().unwrap()), PathBuf::from(two.data["image"].as_str().unwrap()));
    assert_ne!(f1, f2, "两条时间线的封面是两个文件");
    assert!(f2.to_string_lossy().ends_with("save-竖版-封面.jpg"), "{}", f2.display());
    assert!(f1.is_file() && f2.is_file());
    let mut p = s.project().clone();
    p.timelines[0].name = "同/名".into();
    p.timelines[1].name = "同:名".into();
    let first = cover::file_head(&p);
    p.timelines.swap(0, 1);
    let (a, b) = p.timelines.split_at_mut(1);
    std::mem::swap(&mut a[0].body, &mut b[0].body);
    assert_ne!(first, cover::file_head(&p), "清理后同名的两条时间线也要分开");
    let before = s.project().cover.clone();
    let dry = s.run("yunxin.cover-auto", &json!({ "save": false }), &r).unwrap();
    assert!(dry.data["image"].is_null() && dry.data["title"].is_string());
    assert_eq!(s.project().cover, before);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn 封面自管目录逐层拒绝链接_草稿外缓存不清理() {
    use std::os::unix::fs::symlink;
    let (mut s, dir) = fresh("links");
    ff(&dir.join("assets/片.mp4"), "testsrc2=size=128x128:rate=10", &[]);
    s.place_videos(&["assets/片.mp4".to_string()]).unwrap();
    let draft = dir.join("模拟草稿");
    let outer = dir.join("草稿外");
    std::fs::create_dir(&draft).unwrap();
    std::fs::create_dir(&outer).unwrap();
    for i in 0..10 {
        std::fs::write(outer.join(format!("frame-{i:016x}.png")), b"keep").unwrap();
    }
    let frame = design(128, 128, CoverBackground::Frame { at: 0 }, vec![]);
    let gradient = design(128, 128, CoverBackground::Gradient { preset: 0 }, vec![]);
    for name in [".yunxin", ".yunxin/cover"] {
        let link = draft.join(name);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(&outer, &link).unwrap();
        for d in [&frame, &gradient] {
            assert!(cover::picture_of(s.project(), &draft, d, &[]).is_err());
        }
        std::fs::remove_file(link).unwrap();
        assert_eq!(std::fs::read_dir(&outer).unwrap().count(), 10);
    }
    let r = Reporter::silent();
    for name in ["封面", "导出"] {
        let link = dir.join(name);
        if link.is_dir() { std::fs::remove_dir(&link).unwrap(); }
        symlink(&outer, &link).unwrap();
        assert!(s.run("yunxin.cover-save", &json!({"cover":{"designs":[gradient]}}), &r).is_err());
        std::fs::remove_file(link).unwrap();
        assert!(s.project().cover.is_none());
        assert_eq!(std::fs::read_dir(&outer).unwrap().count(), 10);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 导出第二张写失败_原图不动_本次文件都撤掉_重试重名顺延() {
    let (mut s, dir) = fresh("rollback");
    let r = Reporter::silent();
    let output = dir.join("导出");
    std::fs::create_dir_all(&output).unwrap();
    let old = output.join("rollback-封面-1x1.jpg");
    std::fs::write(&old, b"keep").unwrap();
    let blocked = output.join("rollback-封面-3x4.jpg");
    std::fs::create_dir(&blocked).unwrap();
    let input = json!({"cover":{"designs":[design(128, 128, BLUE, vec![]), design(96, 128, BLUE, vec![])]}});
    assert!(s.run("yunxin.cover-save", &input, &r).is_err());
    assert!(s.project().cover.is_none());
    assert_eq!(std::fs::read(&old).unwrap(), b"keep");
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 2);
    assert_eq!(std::fs::read_dir(dir.join("封面")).unwrap().count(), 0);
    std::fs::remove_dir(blocked).unwrap();
    let saved = s.run("yunxin.cover-save", &input, &r).unwrap();
    assert_eq!(std::fs::read(old).unwrap(), b"keep");
    assert!(saved.data["exports"][0].as_str().unwrap().ends_with("rollback-封面-1x1 (2).jpg"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cover_sticker_blocks_outside_hidden_and_video_paths() {
    let (mut s, dir) = fresh("sticker-sec");
    let r = Reporter::silent();
    for bad in [
        "/etc/passwd",
        "/tmp/secret.png",
        "../x.png",
        "a/../b.png",
        "a\\..\\b.png",
        "C:\\x.png",
        ".yunxin/cover/x.png",
        "assets/.secret.png",
        "",
        ".",
        "./assets/a.png",
    ] {
        let d = design(360, 480, BLUE, vec![layer(Source::Sticker { name: bad.into() }, 0.5, 0.5, 0.5)]);
        assert!(cover::check(&d).is_err(), "{bad}");
        let input = json!({ "cover": { "designs": [d] } });
        assert!(s.run("yunxin.cover-save", &input, &r).is_err(), "{bad}");
    }
    for bad_bg in ["/etc/passwd", "../secret.png"] {
        let bg = json!({ "background": { "type": "image", "path": bad_bg } });
        assert!(s.run("yunxin.cover-subject", &bg, &r).is_err(), "{bad_bg}");
    }

    ff(&s.dir.join("assets/raw.mp4"), "color=c=red:s=128x128:r=10", &[]);
    let vid_sticker = design(360, 480, BLUE, vec![layer(Source::Sticker { name: "assets/raw.mp4".into() }, 0.5, 0.5, 0.5)]);
    assert!(cover::check(&vid_sticker).is_ok());
    let err = s.run("yunxin.cover-save", &json!({ "cover": { "designs": [vid_sticker] } }), &r).unwrap_err();
    assert!(err.message.contains("要是图片"), "{}", err.message);

    #[cfg(unix)]
    {
        let outer = std::env::temp_dir().join(format!("yx-cover-outer-secret-{}.png", std::process::id()));
        ff(&outer, "color=c=red:s=64x64", &[]);
        let link = s.dir.join("assets/escape.png");
        std::os::unix::fs::symlink(&outer, &link).unwrap();
        let sym_sticker = design(360, 480, BLUE, vec![layer(Source::Sticker { name: "assets/escape.png".into() }, 0.5, 0.5, 0.5)]);
        let err = cover::draw(s.project(), &s.dir, &sym_sticker, &s.dir.join("sym.png"), None, &[]).unwrap_err();
        assert!(err.message.contains("不在草稿里"), "{}", err.message);
        let _ = std::fs::remove_file(&outer);
    }

    ff(&s.dir.join("assets/logo.png"), "color=c=yellow:s=64x64", &[]);
    let ok = design(360, 480, BLUE, vec![
        layer(Source::Sticker { name: "check".into() }, 0.3, 0.5, 0.2),
        layer(Source::Sticker { name: "assets/logo.png".into() }, 0.7, 0.5, 0.2),
    ]);
    assert!(cover::check(&ok).is_ok());
    assert!(yunxin_engine::inputs::check("yunxin.cover-save", &json!({ "cover": { "designs": [ok.clone()] } })).is_empty());
    s.run("yunxin.cover-save", &json!({ "cover": { "designs": [ok] } }), &r).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

fn put_picture(s: &mut Session, path: &str, masked: bool) {
    let mut c = yunxin_core::Clip::new("pic".into(), Source::Image { path: path.into() }, 0, 0, 1_000_000);
    c.face_mask = masked.then(|| yunxin_core::FaceMask { faces: true, ok: true, fps: 30.0, cell: 0.05, frames: vec![vec![]; 30], ..Default::default() });
    let track = s.project().tracks[0].id.clone();
    s.apply(&[Op::AddClip { track, clip: c }], "放").unwrap();
}

fn cover_from(s: &Session, path: &str) -> yunxin_core::Result<cover::Drawn> {
    let d = design(128, 128, CoverBackground::Image { path: path.into() }, vec![]);
    cover::draw(s.project(), &s.dir, &d, &s.dir.join("out.png"), None, &[])
}

#[test]
fn 打过码的照片原图不能当封面底图或图层() {
    let (mut s, dir) = fresh("masked-original");
    ff(&s.dir.join("assets/人.png"), "color=c=red:s=64x64", &[]);
    put_picture(&mut s, "assets/人.png", true);
    let err = cover_from(&s, "assets/人.png").unwrap_err();
    assert!(err.message.contains("打过码"), "{}", err.message);
    assert!(!s.dir.join("out.png").exists());
    let d = design(128, 128, BLUE, vec![layer(Source::Sticker { name: "assets/人.png".into() }, 0.5, 0.5, 0.5)]);
    let err = cover::draw(s.project(), &s.dir, &d, &s.dir.join("out.png"), None, &[]).unwrap_err();
    assert!(err.message.contains("打过码"), "{}", err.message);
    s.run("yunxin.timeline-new", &json!({}), &Reporter::silent()).unwrap();
    let err = cover_from(&s, "assets/人.png").unwrap_err();
    assert!(err.message.contains("打过码"), "{}", err.message);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 打码片段用绝对路径_封面用相对路径_仍然拒绝() {
    let (mut s, dir) = fresh("masked-absolute");
    ff(&s.dir.join("assets/人.png"), "color=c=red:s=64x64", &[]);
    let abs = s.dir.join("assets/人.png").display().to_string();
    put_picture(&mut s, &abs, true);
    let err = cover_from(&s, "assets/./人.png").unwrap_err();
    assert!(err.message.contains("打过码"), "{}", err.message);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn 没打码的同一张图和打码片段之外的图照常做封面() {
    let (mut s, dir) = fresh("unmasked-original");
    ff(&s.dir.join("assets/人.png"), "color=c=red:s=64x64", &[]);
    put_picture(&mut s, "assets/人.png", false);
    cover_from(&s, "assets/人.png").unwrap();
    let (mut s2, dir2) = fresh("masked-other");
    ff(&s2.dir.join("assets/人.png"), "color=c=red:s=64x64", &[]);
    ff(&s2.dir.join("assets/景.png"), "color=c=green:s=64x64", &[]);
    put_picture(&mut s2, "assets/人.png", true);
    cover_from(&s2, "assets/景.png").unwrap();
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(dir2);
}
