
#[path = "../tools/preview.rs"]
mod preview;

use yunxin_templates::frame::{frame, Env};
use yunxin_templates::layout::Ctx;
use yunxin_templates::make::{make, sets, Cue, MakeInput, MakeMedia};
use yunxin_templates::model::{Body, Kind, Len, Node, Template};

fn render(t: &Template, only: usize, secs: f64, fonts: &preview::Fonts, media: &[String], under: Option<String>) -> String {
    let mut svg = preview::Svg::new(fonts);
    for (i, p) in media.iter().enumerate() {
        svg.media.insert(i, p.clone());
    }
    let vars = t.themes[0].vars.clone();
    let env = Env { ctx: Ctx { stage: (1080.0, 1920.0), measure: fonts, font: "hei".into() }, vars: &vars };
    if let Some(p) = under {
        svg.media.insert(999, p);
        let mut n = Node { kind: Kind::Media { slot: 999, fit: Default::default() }, ..Default::default() };
        n.layout.width = Some(Len::px(1080.0));
        n.layout.height = Some(Len::px(1920.0));
        svg.layer(&frame(&n, 0.0, 1.0, &env));
    }
    let mut live: Vec<_> = t.clips.iter().enumerate().filter(|(i, c)| *i == only && c.start <= secs && secs < c.start + c.beats).map(|x| x.1).collect();
    live.sort_by(|a, b| b.track.cmp(&a.track).then(a.start.total_cmp(&b.start)));
    for c in live {
        if let Body::Layer { root } = &c.body {
            svg.layer(&frame(root, secs - c.start, c.beats, &env));
        }
    }
    svg.finish(1080.0, 1920.0, 360, 640)
}

fn photo(index: usize) -> MakeMedia {
    let p = preview::test_media::photo(index);
    MakeMedia { path: p.to_string_lossy().into_owned(), video: false, secs: 0.0, width: 240, height: 426 }
}

fn texts(kv: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

pub fn car_input() -> MakeInput {
    MakeInput {
        texts: texts(&[("name", "汉兰达 2026 款"), ("slogan", "七座大空间，一家人出游正好"), ("price", "398"), ("note", "押金可免，随时取车"), ("brand", "星河租车"), ("phone", "138 0000 0000"), ("address", "西安市雁塔区某某路 88 号")]),
        photos: vec![photo(0), photo(1), photo(2), photo(3)],
        points: ["七座大空间|一家人加行李坐得下", "省油|百公里六个油", "手续全", "车况透明", "价格实在", "随时能取", "免押金"].iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn 四套十三个配色() {
    let s = sets();
    assert_eq!(s.iter().map(|x| x.id).collect::<Vec<_>>(), ["product", "car", "promo", "talk"]);
    assert_eq!(s.iter().map(|x| x.themes.len()).sum::<usize>(), 13);
    assert!(s[1].fields.iter().any(|f| f[0] == "points"));
}

#[test]
fn 车辆介绍排镜头跟现版一样() {
    let m = make("car", "blue", &car_input()).unwrap();
    assert_eq!(m.shots, ["车辆-开场", "车辆-照片1", "车辆-照片2", "车辆-照片3", "车辆-卖点", "车辆-价格", "车辆-结尾"]);
    let lens: Vec<f64> = m.template.clips.iter().map(|c| c.beats).collect();
    assert_eq!(lens, [3.0, 2.8, 2.8, 2.8, 5.7, 3.6, 3.8]);
    assert_eq!(m.template.beats, 24.5);
    assert_eq!(m.media.len(), 4);
    assert!(m.template.fields.iter().any(|f| f.default == "汉兰达 2026 款"));
    assert!(m.missing.is_empty());
    let mut v = car_input();
    v.photos[1] = MakeMedia { path: "a.mp4".into(), video: true, secs: 1.4, ..Default::default() };
    let m = make("car", "blue", &v).unwrap();
    assert_eq!(m.media[1].secs, Some(1.4));
    assert_eq!(m.template.slots[1].speed, 0.5);
    assert!(make("car", "blue", &MakeInput::default()).unwrap_err().contains("车名"));
}

#[test]
fn 促销太短一起拉长() {
    let m = make("promo", "red", &MakeInput { texts: texts(&[("title", "双十二大促")]), ..Default::default() }).unwrap();
    assert_eq!(m.template.clips.iter().map(|c| c.beats).collect::<Vec<_>>(), [4.8, 5.2]);
    assert_eq!(m.missing.len(), 3);
}

#[test]
fn 口播包装放在视频上() {
    let input = MakeInput {
        texts: texts(&[("title", "租车千万别踩坑|这三条先看完"), ("person", "王师傅"), ("role", "干了二十年租车"), ("brand", "星河租车")]),
        keywords: vec![Cue { at: 14.0, text: "合同先看免责".into(), sub: String::new() }, Cue { at: 20.0, text: "取车拍视频".into(), sub: "四个角都拍".into() }],
        chapters: vec![Cue { at: 10.0, text: "第一条".into(), sub: String::new() }],
        from: 2.0,
        to: 32.0,
        ..Default::default()
    };
    let m = make("talk", "yellow", &input).unwrap();
    assert_eq!(m.start, 2.0);
    assert_eq!(m.shots, ["口播-标题", "口播-人名条", "口播-重点1", "口播-重点2", "口播-进度条", "口播-关注页"]);
    let c = &m.template.clips;
    assert_eq!((c[0].start, c[0].beats), (0.0, 3.2));
    assert_eq!((c[1].start, c[1].beats), (3.2, 3.4));
    assert_eq!((c[4].start, c[4].beats), (0.0, 30.0));
    assert_eq!(c[5].start, 30.0);
    assert_ne!(c[0].track, c[4].track);
    let mut bad = input.clone();
    bad.keywords[0].at = 40.0;
    assert!(make("talk", "yellow", &bad).is_err());
}

#[test]
fn 四套画出来() {
    let fonts = preview::Fonts::system(&preview::src_root());
    let fixed: Option<f64> = std::env::var("YX_T").ok().and_then(|v| v.parse().ok());
    let base = std::env::var_os("SHOTS").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("yx-make-shots-{}", std::process::id())));
    let dir_buf = match fixed { Some(t) => base.join(format!("t{t}")), None => base };
    let dir = dir_buf.as_path();
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let product = MakeInput {
        texts: texts(&[("name", "手工桂花糕"), ("tagline", "老师傅现做，每天限量"), ("price", "39.9元/盒"), ("cta", "点下方链接"), ("shop", "星河小铺"), ("phone", "138 0000 0000")]),
        photos: vec![photo(0), photo(1), photo(2)],
        points: ["不加防腐剂|当天做当天卖", "桂花是自己晒的", "软糯不粘牙"].iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let promo = MakeInput {
        texts: texts(&[("title", "双十二全场五折"), ("was", "398"), ("now", "199"), ("deadline", "12月12日"), ("button", "马上预订"), ("brand", "星河租车"), ("phone", "138 0000 0000")]),
        photos: vec![photo(0), photo(1), photo(2)],
        offers: ["满 300 减 50", "新客送洗车", "老客免押金"].iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let talk = MakeInput {
        texts: texts(&[("title", "租车千万别踩坑|这三条先看完"), ("person", "王师傅"), ("role", "干了二十年租车"), ("brand", "星河租车"), ("phone", "138 0000 0000")]),
        keywords: vec![Cue { at: 8.0, text: "合同先看免责".into(), sub: "免责条款一条条看".into() }],
        chapters: vec![Cue { at: 0.0, text: "开头".into(), sub: String::new() }, Cue { at: 6.0, text: "第一条".into(), sub: String::new() }],
        from: 0.0,
        to: 16.0,
        ..Default::default()
    };
    let mut plans = serde_json::Map::new();
    for (set, theme, input) in [("product", "fun", product), ("car", "blue", car_input()), ("promo", "red", promo), ("talk", "yellow", talk)] {
        plans.insert(set.into(), serde_json::json!({ "theme": theme, "shots": yunxin_templates::make::debug_plan(set, &input).unwrap() }));
        let m = make(set, theme, &input).unwrap();
        let paths: Vec<String> = m.media.iter().map(|x| x.path.clone()).collect();
        let under = (set == "talk").then(|| photo(3).path);
        for (i, c) in m.template.clips.iter().enumerate() {
            if fixed.is_some_and(|t| t >= c.beats) {
                continue;
            }
            let secs = c.start + fixed.unwrap_or_else(|| (c.beats * 0.7).min(2.0).min(c.beats - 0.3).max(0.0));
            let svg = render(&m.template, i, secs, &fonts, &paths, under.clone());
            let pm = preview::raster(&svg, &fonts);
            let first = pm.pixel(0, 0).unwrap();
            assert!(pm.pixels().iter().any(|p| *p != first), "{set} {} 是空的", c.name);
            pm.save_png(dir.join(format!("{set}-{i}.png"))).unwrap();
        }
    }
    std::fs::write(dir.join("plan.json"), serde_json::to_string_pretty(&plans).unwrap()).unwrap();
}

fn lowest(l: &yunxin_templates::frame::Layer, m: &yunxin_templates::frame::Mat, op: f32, cut: f32, low: &mut f32) {
    let o = op * l.opacity;
    if o < 0.05 {
        return;
    }
    let mm = yunxin_templates::frame::mul(m, &l.m);
    if let yunxin_templates::frame::Content::Text(t) = &l.content {
        let [x, y, w, h] = t.area;
        for (a, b) in [(x, y + h), (x + w, y + h)] {
            *low = low.max((mm[1] * a + mm[3] * b + mm[5]).min(cut));
        }
    }
    let bottom = |r: [f32; 4]| [(r[0], r[1] + r[3]), (r[0] + r[2], r[1] + r[3])].iter().map(|(a, b)| mm[1] * a + mm[3] * b + mm[5]).fold(f32::MIN, f32::max);
    let mut cut = if l.clip_children { cut.min(bottom([0.0, 0.0, l.w, l.h])) } else { cut };
    if let Some(yunxin_templates::frame::Shape2::Rect { rect, .. }) = &l.clip {
        cut = cut.min(bottom(*rect));
    }
    for k in &l.kids {
        lowest(k, &mm, o, cut, low);
    }
}

fn lowest_text(template: &str, params: &serde_json::Value, fonts: &preview::Fonts) -> f32 {
    let (tpl, inst) = yunxin_templates::source::resolve(template, params).unwrap();
    let env = Env { ctx: Ctx { stage: (tpl.stage.w, tpl.stage.h), measure: fonts, font: inst.vars.get("font").cloned().unwrap_or("hei".into()) }, vars: &inst.vars };
    let mut low: f32 = 0.0;
    for c in &inst.clips {
        if let yunxin_templates::PlacedBody::Layer { root } | yunxin_templates::PlacedBody::Media { root, .. } = &c.body {
            let len = c.dur as f64 / 1e6;
            let times: Vec<f64> = if template.starts_with("make:") { (0..(len * 10.0) as usize).map(|i| i as f64 / 10.0 + 0.05).collect() } else { vec![len * 0.6] };
            for at in times {
                lowest(&frame(root, at, len, &env), &yunxin_templates::frame::IDENTITY, 1.0, f32::MAX, &mut low);
            }
        }
    }
    low
}

#[test]
fn 开字幕时模板的字让出字幕那一条() {
    let fonts = preview::Fonts::system(&preview::src_root());
    let band = 1920.0 * yunxin_templates::instance::CAPTION_BAND.0;
    let product = MakeInput {
        texts: texts(&[("name", "手工桂花糕"), ("tagline", "老师傅现做，每天限量"), ("price", "39.9元/盒"), ("priceNote", "满两盒包邮"), ("cta", "点下方链接"), ("shop", "星河小铺"), ("phone", "138 0000 0000"), ("address", "西安市雁塔区某某路 88 号")]),
        photos: vec![photo(0), photo(1)],
        points: ["不加防腐剂|当天做当天卖", "桂花是自己晒的", "软糯不粘牙"].iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let promo = MakeInput {
        texts: texts(&[("title", "双十二全场五折"), ("was", "398"), ("now", "199"), ("deadline", "12月12日"), ("button", "马上预订"), ("brand", "星河租车"), ("phone", "138 0000 0000"), ("address", "西安市雁塔区某某路 88 号")]),
        photos: vec![photo(0), photo(1)],
        offers: ["满 300 减 50", "新客送洗车", "老客免押金"].iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    for (set, input) in [("product", product), ("car", car_input()), ("promo", promo)] {
        let p = |captions: bool| serde_json::json!({ "make": { "set": set, "theme": "", "input": input }, "captions": captions });
        let (off, on) = (lowest_text(&format!("make:{set}"), &p(false), &fonts), lowest_text(&format!("make:{set}"), &p(true), &fonts));
        assert!(off > band, "{set} 不开字幕时字本来就到 {off}（这个测试的输入不够低）");
        assert!(on <= band + 0.5, "{set} 开字幕后字还到 {on}，压到字幕那条（{band} 以下）");
    }
    for t in yunxin_templates::templates() {
        let media: Vec<serde_json::Value> = preview::sample_media(&t);
        let on = lowest_text(&t.id, &serde_json::json!({ "fill": { "media": media }, "captions": true }), &fonts);
        assert!(on <= band + 1.0, "{} 开字幕后字还到 {on}", t.id);
    }
}

#[test]
fn 横屏版() {
    use yunxin_templates::make::{make_with, Look};
    let input = car_input();
    let tall = make("car", "", &input).unwrap();
    let wide = make_with("car", "", &input, Look { wide: true, captions: true }).unwrap();
    assert_eq!((wide.template.stage.w, wide.template.stage.h), (1920.0, 1080.0));
    assert_eq!(wide.shots, tall.shots);
    assert_eq!(wide.template.beats, tall.template.beats);
    let p = serde_json::json!({ "make": { "set": "car", "theme": "", "input": input }, "wide": true });
    let (t, _) = yunxin_templates::source::resolve("make:car", &p).unwrap();
    assert_eq!(t.stage.w, 1920.0);
}
