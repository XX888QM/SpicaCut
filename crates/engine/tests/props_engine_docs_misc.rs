
use serde_json::json;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use yunxin_core::{Clip, Color, CoverBackground, CoverDesign, CoverLayer, Id, Op, Project, Reporter, Source, TextContent, TextStyle, Track, TrackKind, Us};
use yunxin_engine::{cover, slides, Config, Session};


struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo) as u64 + 1) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize].clone()
    }
    fn f64(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next() >> 11) as f64 / (1u64 << 53) as f64 * (hi - lo)
    }
    fn text(&mut self, pool: &[&str], max: u64) -> String {
        (0..self.below(max + 1)).map(|_| self.pick(pool)).collect()
    }
}

fn root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-misc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn session(d: &Path, name: &str) -> Session {
    Session::create(&d.join("草稿"), name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap()
}

const NASTY: [&str; 24] = ["a", "测", "封", "&", "<", ">", "\"", "'", "/", "\\", ":", ".", "..", " ", "\t", "\n", "\r", "\u{1}", "\u{7f}", "\u{85}", "😀", "\u{fffd}", "*?|", "第"];


fn even(n: f64) -> u32 {
    (((n / 2.0).round() * 2.0) as u32).max(2)
}

#[test]
fn slides_size_for_两边偶数_不超4096_短边对_形状对() {
    let mut stages: Vec<(u32, u32)> = (1..=24).flat_map(|w| (1..=24).map(move |h| (w, h))).collect();
    stages.extend([(1080, 1920), (1920, 1080), (3840, 2160), (1, 10_000), (10_000, 1), (4096, 4096), (1080, 1440), (1440, 1080), (720, 1280), (5000, 3000), (4095, 4097), (u32::MAX, 1)]);
    let mut n = 0u64;
    for &(sw, sh) in &stages {
        for short in 64..=4096u32 {
            let (w, h) = slides::size_for((sw, sh), short);
            n += 1;
            let ctx = || format!("画面 {sw}×{sh}、短边 {short} → {w}×{h}");
            assert!(w % 2 == 0 && h % 2 == 0 && w >= 2 && h >= 2 && w.max(h) <= 4096, "{}", ctx());
            assert!(w.min(h) == even(short as f64) || w.max(h) >= 4094, "{}：短边不对", ctx());
            let err = (w as f64 * sh as f64 - h as f64 * sw as f64).abs();
            if w.min(h) > 2 {
                assert!(err <= 2.0 * (sw as f64 + sh as f64), "{}：形状不对（{err}）", ctx());
            }
        }
    }
    assert_eq!(n, stages.len() as u64 * 4033);
}

#[test]
fn slides_format_认得的正好是all里的() {
    let all: Vec<slides::Format> = slides::Format::ALL.iter().map(|s| slides::Format::parse(s).unwrap()).collect();
    for (i, a) in all.iter().enumerate() {
        assert!(all[..i].iter().all(|b| b != a), "两个名字认成了同一种：{:?}", slides::Format::ALL);
    }
    for s in slides::Format::ALL {
        for bad in [s.to_uppercase(), format!(" {s}"), format!("{s} "), format!(".{s}"), s[..s.len() - 1].to_string()] {
            assert_eq!(slides::Format::parse(&bad), None, "{bad:?} 不该认");
        }
    }
    for bad in ["", "jpeg", "gif", "webp", "mp4", "ppt", "key", "tif"] {
        assert_eq!(slides::Format::parse(bad), None, "{bad:?} 不该认");
    }
}

fn random_project(g: &mut Rng) -> Project {
    let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
    p.tracks.clear();
    let mut k = 0;
    for t in 0..g.range(1, 4) {
        let kind = g.pick(&[TrackKind::Video, TrackKind::Text, TrackKind::Sticker, TrackKind::Audio]);
        let mut track = Track::new(Id(format!("t{t}")), kind);
        track.main = t == 0;
        track.hidden = g.chance(15);
        let mut at: Us = g.pick(&[0, 0, 33_333, 1_000_000]);
        for _ in 0..g.range(0, 6) {
            let len = g.pick(&[1, 999, 1_500, 33_333, 400_000, 1_000_000, 5_000_000]);
            let src = match kind {
                TrackKind::Audio => Source::Audio { path: format!("a{k}.wav"), duration: Some(60_000_000), stream: None },
                TrackKind::Text => Source::Text(Box::new(TextContent { text: format!("字{k}"), ..Default::default() })),
                TrackKind::Sticker => Source::Sticker { name: format!("贴{k}") },
                _ => Source::Image { path: format!("i{k}.png") },
            };
            let mut c = Clip::new(Id(format!("c{k}")), src, at, 0, len);
            c.name = format!("片段{k}");
            c.disabled = g.chance(10);
            k += 1;
            at += len + g.pick(&[0, 0, 1, 200_000]);
            track.clips.push(c);
        }
        p.tracks.push(track);
    }
    p
}

#[test]
fn slides_moments_时刻都在片子里_页名是那一刻在放的片段() {
    let mut g = Rng::new(3100);
    for case in 0..400 {
        let p = random_project(&mut g);
        let len = yunxin_core::duration(&p);
        let end = (len - 1_000).max(0);
        let at: Option<Vec<f64>> = g.chance(40).then(|| (0..g.range(0, 6)).map(|_| g.f64(0.0, len as f64 / 1e6 + 2.0)).collect());
        let got = slides::moments(&p, at.as_deref());
        let shown: Vec<&Clip> = p.tracks.iter().filter(|t| !t.hidden && matches!(t.kind, TrackKind::Video | TrackKind::Text | TrackKind::Sticker)).flat_map(|t| &t.clips).filter(|c| !c.disabled).collect();
        let ctx = format!("第 {case} 组（种子 3100）片长 {len}，at={at:?}，画面片段 {:?}，挑到 {got:?}", shown.iter().map(|c| (&c.name, c.start, c.end())).collect::<Vec<_>>());
        match at.as_ref().filter(|a| !a.is_empty()) {
            Some(a) => assert_eq!(got.len(), a.len(), "{ctx}"),
            None => assert!(!got.is_empty() && got.len() <= slides::MAX_SCENES, "{ctx}"),
        }
        for (t, label) in &got {
            assert!(*t >= 0 && *t < len.max(1), "{ctx}：{t} 不在片子里");
            if label.is_empty() || at.as_ref().is_some_and(|a| !a.is_empty()) {
                assert!(*t <= end, "{ctx}：{t} 超过 {end}");
            }
            if !label.is_empty() {
                let c = shown.iter().find(|c| &c.name == label).unwrap_or_else(|| panic!("{ctx}：页名 {label} 不是看得见的画面片段"));
                assert!(c.start <= *t && *t < c.end(), "{ctx}：{label} 那页的时刻 {t} 不在它里面 [{}, {})", c.start, c.end());
                assert!(*t <= end.max(c.start), "{ctx}：{t} 超过可取时刻");
            }
        }
    }
}

#[test]
fn slides_moments_片尾不到1毫秒的片段_时刻也在它里面() {
    let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
    let mut a = Clip::new(Id("a".into()), Source::Image { path: "a.png".into() }, 0, 0, 1_000_000);
    let mut b = Clip::new(Id("b".into()), Source::Image { path: "b.png".into() }, 1_000_000, 0, 999);
    (a.name, b.name) = ("前".into(), "尾".into());
    p.tracks[0].clips = vec![a, b];
    let got = slides::moments(&p, None);
    let (t, _) = got.iter().find(|m| m.1 == "尾").cloned().expect("尾那段该出一页");
    assert!((1_000_000..1_000_999).contains(&t), "「尾」那页的时刻是 {t}，不在它里面 [1000000, 1000999)：{got:?}");
}

fn target_of(rels_name: &str, target: &str) -> String {
    let base = rels_name.rsplit_once("_rels/").map_or("", |b| b.0).trim_end_matches('/');
    let mut parts: Vec<&str> = if target.starts_with('/') { vec![] } else { base.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn random_deck(g: &mut Rng) -> (Vec<(Vec<u8>, u32, u32, String)>, String) {
    let (w, h) = (g.range(1, 5000) as u32, g.range(1, 5000) as u32);
    let pages = (0..g.range(0, 8)).map(|i| (vec![0xff, 0xd8, i as u8], w, h, g.text(&NASTY, 12))).collect();
    (pages, g.text(&NASTY, 12))
}

#[test]
fn slides_pptx_parts_零件齐全_关系表指的都在() {
    let mut g = Rng::new(3200);
    for case in 0..300 {
        let (pages, title) = random_deck(&mut g);
        let parts = slides::pptx_parts(&pages, &title);
        let names: BTreeSet<&str> = parts.iter().map(|p| p.0.as_str()).collect();
        let ctx = format!("第 {case} 组（种子 3200）{} 页，页名 {:?}，标题 {title:?}", pages.len(), pages.iter().map(|p| &p.3).collect::<Vec<_>>());
        assert_eq!(names.len(), parts.len(), "{ctx}：零件名重复");
        let text = |n: &str| String::from_utf8(parts.iter().find(|p| p.0 == n).unwrap().1.clone()).unwrap();
        let ct = text("[Content_Types].xml");
        for part in ct.split("PartName=\"/").skip(1).map(|s| s.split('"').next().unwrap()) {
            assert!(names.contains(part), "{ctx}：登记了 {part}，包里没有");
        }
        for (name, bytes) in parts.iter().filter(|p| p.0.ends_with(".rels")) {
            let x = String::from_utf8(bytes.clone()).unwrap();
            for t in x.split("Target=\"").skip(1).map(|s| s.split('"').next().unwrap()) {
                let to = target_of(name, t);
                assert!(names.contains(to.as_str()), "{ctx}：{name} 指向 {t}（{to}），包里没有");
            }
        }
        assert_eq!(text("ppt/presentation.xml").matches("<p:sldId ").count(), pages.len(), "{ctx}");
        assert!(text("docProps/app.xml").contains(&format!("<Slides>{}</Slides>", pages.len())), "{ctx}");
    }
}

fn xml_char(c: char) -> bool {
    matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

#[test]
fn slides_pptx_parts_每个xml零件都合法() {
    let mut g = Rng::new(3201);
    let mut pool = NASTY.to_vec();
    pool.extend(["\u{fffe}", "\u{ffff}"]);
    let mut decks = vec![(vec![(vec![0xff, 0xd8], 1920, 1080, "\u{ffff}".to_string())], String::new())];
    decks.extend((0..200).map(|_| {
        let (pages, _) = random_deck(&mut g);
        let pages = pages.into_iter().map(|(b, w, h, _)| (b, w, h, g.text(&pool, 8))).collect();
        (pages, g.text(&pool, 8))
    }));
    let mut found = Vec::new();
    for (case, (pages, title)) in decks.iter().enumerate() {
        for (name, bytes) in slides::pptx_parts(pages, title).iter().filter(|p| p.0.ends_with(".xml") || p.0.ends_with(".rels")) {
            let x = String::from_utf8(bytes.clone()).unwrap();
            let bad: Vec<char> = x.chars().filter(|c| !xml_char(*c)).collect();
            let parsed = roxmltree::Document::parse(&x).err();
            if !bad.is_empty() || parsed.is_some() {
                found.push(format!("第 {case} 组（种子 3201）页名 {:?} 标题 {title:?}：{name} 里有 XML 不认的字 {bad:?}（XML 解析器：{parsed:?}）", pages.iter().map(|p| &p.3).collect::<Vec<_>>()));
                break;
            }
        }
    }
    assert!(found.is_empty(), "{} 组不对，比如：\n{}", found.len(), found.iter().take(3).cloned().collect::<Vec<_>>().join("\n"));
}


#[test]
fn cover_view_of_露出那块在舞台里_形状跟封面一样_一边贴满() {
    let mut g = Rng::new(3300);
    let edges = [1u32, 2, 3, 64, 1080, 1920, 4096, 10_000, u32::MAX];
    for case in 0..5000 {
        let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        let pick = |g: &mut Rng| if g.chance(30) { g.pick(&edges) } else { g.range(1, 8000) as u32 };
        (p.stage.width, p.stage.height) = (pick(&mut g), pick(&mut g));
        let size = g.chance(80).then(|| (pick(&mut g), pick(&mut g)));
        let (vw, vh) = cover::view_of(&p, size);
        let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
        let ctx = format!("第 {case} 组（种子 3300）舞台 {sw}×{sh}，封面 {size:?} → {vw}×{vh}");
        let eps = 1e-9 * sw.max(sh);
        assert!(vw > 0.0 && vh > 0.0 && vw <= sw + eps && vh <= sh + eps, "{ctx}：露出的不在舞台里");
        assert!((vw - sw).abs() <= eps || (vh - sh).abs() <= eps, "{ctx}：两边都没贴满");
        if let Some((tw, th)) = size {
            assert!((vw * th as f64 - vh * tw as f64).abs() <= 1e-9 * vw.max(vh) * (tw.max(th) as f64), "{ctx}：形状不对");
        }
    }
}

#[test]
fn cover_fill_box_铺满居中_形状不变_一边正好() {
    let mut g = Rng::new(3301);
    let edges = [1.0, 2.0, 64.0, 1080.0, 4096.0, 100_000.0];
    for case in 0..20_000 {
        let mut pick = || if g.chance(30) { g.pick(&edges) } else { g.f64(1.0, 8000.0) };
        let (w, h, iw, ih) = (pick(), pick(), pick(), pick());
        let [x, y, bw, bh] = cover::fill_box((w, h), (iw, ih));
        let ctx = format!("第 {case} 组（种子 3301）框 {w}×{h}，图 {iw}×{ih} → {:?}", [x, y, bw, bh]);
        let eps = 1e-9 * (w + h + iw + ih + bw + bh);
        assert!(x <= eps && y <= eps && x + bw >= w - eps && y + bh >= h - eps, "{ctx}：没铺满");
        assert!((x + bw / 2.0 - w / 2.0).abs() <= eps && (y + bh / 2.0 - h / 2.0).abs() <= eps, "{ctx}：没居中");
        assert!((bw * ih - bh * iw).abs() <= 1e-9 * bw * ih.max(iw) * 4.0, "{ctx}：图的形状变了");
        assert!((bw - w).abs() <= eps || (bh - h).abs() <= eps, "{ctx}：两边都比框大");
    }
}

fn words(text: &str) -> Source {
    Source::Text(Box::new(TextContent { text: text.into(), style: TextStyle { size: 80.0, ..Default::default() }, ..Default::default() }))
}

fn inside(p: &str) -> bool {
    !p.is_empty() && !Path::new(p).is_absolute() && !Path::new(p).components().any(|c| matches!(c, Component::ParentDir))
}

#[test]
fn cover_check_通过的设计就是合规矩的设计() {
    let mut g = Rng::new(3302);
    let paths = ["assets/a.png", "a.png", "./a.png", "a/./b.png", "../a.png", "a/../../b.png", "a/../b.png", "/etc/passwd", "", "C:\\x.png", "~/x.png", "a\\..\\b.png", ".", ".."];
    let nums = [0.0, 0.5, 1.0, -1.0, 0.009, 0.01, 20.0, 20.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300];
    let (mut ok_n, mut bad_n) = (0, 0);
    for case in 0..20_000 {
        let dims = [0u32, 1, 63, 64, 1080, 4096, 4097, u32::MAX];
        let mut d = CoverDesign {
            width: if g.chance(30) { g.pick(&dims) } else { g.range(64, 4096) as u32 },
            height: if g.chance(30) { g.pick(&dims) } else { g.range(64, 4096) as u32 },
            background: match g.below(4) {
                0 => CoverBackground::Image { path: g.pick(&paths).into() },
                1 => CoverBackground::Gradient { preset: g.below(9) as u8 },
                2 => CoverBackground::Color { color: Color([1, 2, 3, 255]) },
                _ => CoverBackground::Frame { at: g.range(-5, 5) },
            },
            crop: g.chance(40).then(|| [g.pick(&nums), g.pick(&nums), g.pick(&nums), g.pick(&nums)]),
            adjust: Default::default(),
            layers: Vec::new(),
        };
        for _ in 0..g.range(0, 3) {
            let source = match g.below(4) {
                0 => None,
                1 => Some(words("字")),
                2 => Some(Source::Sticker { name: "心".into() }),
                _ => Some(Source::Image { path: "a.png".into() }),
            };
            let subject = g.chance(40).then(|| g.pick(&paths).to_string());
            let num = |g: &mut Rng| if g.chance(25) { g.pick(&nums) } else { g.f64(0.0, 1.0) };
            d.layers.push(CoverLayer { source, subject, x: num(&mut g), y: num(&mut g), scale: if g.chance(40) { g.pick(&nums) } else { g.f64(0.01, 20.0) } });
        }
        let good = (64..=4096).contains(&d.width)
            && (64..=4096).contains(&d.height)
            && match &d.background {
                CoverBackground::Gradient { preset } => *preset <= 5,
                CoverBackground::Image { path } => inside(path),
                _ => true,
            }
            && d.crop.is_none_or(|c| c.iter().all(|v| v.is_finite()) && c[2] > 0.0 && c[3] > 0.0)
            && d.layers.iter().all(|l| {
                let one = match (&l.source, &l.subject) {
                    (Some(Source::Text(_) | Source::Sticker { .. }), None) => true,
                    (None, Some(m)) => inside(m),
                    _ => false,
                };
                one && [l.x, l.y, l.scale].iter().all(|v| v.is_finite()) && (0.01..=20.0).contains(&l.scale)
            });
        let got = cover::check(&d);
        assert_eq!(got.is_ok(), good, "第 {case} 组（种子 3302）{d:?}：check 说 {got:?}");
        if good { ok_n += 1 } else { bad_n += 1 }
    }
    assert!(ok_n > 1000 && bad_n > 1000, "两边都要有足够的样本：合规 {ok_n}、不合规 {bad_n}");
}

#[cfg(unix)]
#[test]
fn cover_底图和遮罩经链接走出草稿的一律不认() {
    let d = root("cover-link");
    let s = session(&d, "封面");
    let outside = d.join("外面");
    std::fs::create_dir_all(outside.join("深/更深")).unwrap();
    let png = |f: &Path| yunxin_render::harness::write_png(f, 8, 8, &[200; 8 * 8 * 4]).unwrap();
    for f in ["外面/x.png", "外面/深/x.png", "外面/深/更深/x.png"] {
        png(&d.join(f));
    }
    png(&s.abs("assets/在里面.png"));
    let mut g = Rng::new(3303);
    let targets = [outside.clone(), outside.join("深"), d.clone(), PathBuf::from("/")];
    for case in 0..24 {
        let depth = g.range(0, 3) as usize;
        let mut dir = s.dir.clone();
        for k in 0..depth {
            dir.push(format!("层{k}"));
        }
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join(format!("链{case}"));
        let to = g.pick(&targets);
        std::os::unix::fs::symlink(&to, &link).unwrap();
        let rel = format!("{}/{}", link.strip_prefix(&s.dir).unwrap().display(), if to == Path::new("/") { "etc/hosts" } else if to == d { "外面/x.png" } else { "x.png" });
        let ctx = format!("第 {case} 组（种子 3303）{rel} → {}", to.display());
        let bg = CoverDesign { width: 1080, height: 1080, background: CoverBackground::Image { path: rel.clone() }, crop: None, adjust: Default::default(), layers: vec![] };
        assert!(cover::picture_of(s.project(), &s.dir, &bg, &[]).is_err(), "{ctx}：底图走出了草稿");
        let sub = CoverDesign { background: CoverBackground::Image { path: "assets/在里面.png".into() }, layers: vec![CoverLayer { source: None, subject: Some(rel.clone()), x: 0.5, y: 0.5, scale: 1.0 }], ..bg.clone() };
        assert!(cover::picture_of(s.project(), &s.dir, &sub, &[]).is_err(), "{ctx}：遮罩走出了草稿");
    }
    let ok = CoverDesign { width: 1080, height: 1080, background: CoverBackground::Image { path: "assets/在里面.png".into() }, crop: None, adjust: Default::default(), layers: vec![] };
    assert_eq!(cover::picture_of(s.project(), &s.dir, &ok, &[]).unwrap().map(|p| p.0), Some("assets/在里面.png".into()), "草稿里的图照用");
    drop(s);
    std::fs::remove_dir_all(&d).unwrap();
}

fn plain(w: u32, h: u32) -> CoverDesign {
    CoverDesign { width: w, height: h, background: CoverBackground::Color { color: Color([9, 9, 9, 255]) }, crop: None, adjust: Default::default(), layers: vec![] }
}

#[test]
fn cover_挑设计_主封面序号永远在张数里_同比例优先() {
    let mut g = Rng::new(3304);
    let mut fonts = yunxin_render_text::FontLib::new();
    let shapes = [(1080, 1440), (1920, 1080), (1080, 1920), (1080, 1080), (720, 960), (333, 777)];
    for case in 0..3000 {
        let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        let n = g.range(0, 5) as usize;
        let designs: Vec<CoverDesign> = (0..n).map(|_| { let s = g.pick(&shapes); plain(s.0, s.1) }).collect();
        let main = g.chance(70).then(|| g.pick(&[0usize, 1, 2, 3, 7, usize::MAX]));
        p.cover = Some(yunxin_core::Cover { designs: designs.clone(), main, at: Some(0), ..Default::default() });
        let ctx = format!("第 {case} 组（种子 3304）{n} 张 {:?}，主封面 {main:?}", designs.iter().map(|d| (d.width, d.height)).collect::<Vec<_>>());
        if n > 0 {
            let (got, m) = cover::designs_of(&p, &mut fonts).unwrap();
            assert!(got == designs && m < n, "{ctx}：designs_of 回 {m}");
        }
        let size = g.chance(70).then(|| { let s = g.pick(&shapes); (s.0 * 2, s.1 * 2) });
        let picked = cover::design_for(&p, size);
        let same = |d: &CoverDesign, (w, h): (u32, u32)| d.width as u64 * h as u64 == d.height as u64 * w as u64;
        let want = size.and_then(|s| designs.iter().find(|d| same(d, s))).or_else(|| designs.get(main.unwrap_or(0))).or(designs.first());
        assert_eq!(picked, want, "{ctx}：要 {size:?}");
    }
}

#[test]
fn cover_with_text_字永远放得下_标题在副标题上面() {
    let mut g = Rng::new(3305);
    let mut fonts = cover::fonts_of(&[]);
    let pool = ["新", "店", "开", "业", "大", "促", "销", "A", "B", "W", "M", "1", "0", "😀", " ", "!", "全场五折起"];
    let styles: Vec<&str> = cover::styles().iter().map(|s| s.0).collect();
    for case in 0..120 {
        let style = if g.chance(5) { "neon".to_string() } else { g.pick(&styles).to_string() };
        let long = if g.chance(20) { 60 } else { 12 };
        let t = cover::CoverText { title: g.text(&pool, long), sub: g.text(&pool, 20), style: style.clone() };
        let view = (g.range(64, 4096) as f64, g.range(64, 4096) as f64);
        let p = Project::new(view.0 as u32, view.1 as u32, yunxin_core::Fps::new(30, 1));
        let ctx = format!("第 {case} 组（种子 3305）样式 {style}，露出 {view:?}，字 {t:?}");
        let Ok(q) = cover::with_text(&p, 0, &t, view, &mut fonts) else {
            assert!(!cover::has_style(&style), "{ctx}：认得的样式报错了");
            continue;
        };
        assert!(cover::has_style(&style), "{ctx}：不认得的样式没报错");
        let added: Vec<&Clip> = q.tracks[p.tracks.len()..].iter().flat_map(|t| &t.clips).collect();
        assert_eq!(added.len(), usize::from(!t.title.trim().is_empty()) + usize::from(!t.sub.trim().is_empty()), "{ctx}");
        let mut ys = Vec::new();
        for c in &added {
            let Source::Text(x) = &c.source else { panic!("{ctx}：加的不是字") };
            let s = yunxin_render_text::core_style::text_style(&x.style, x.word_art.as_deref(), 1.0);
            let l = yunxin_render_text::layout::layout(&mut fonts, &x.text, &s, yunxin_render_text::Fit::default());
            let edge = s.background.as_ref().map_or(0.0, |b| b.pad_x) + s.strokes.iter().map(|k| k.width).fold(0.0, f32::max);
            let width = l.width as f64 + 2.0 * edge as f64 * x.style.size;
            assert!(width <= view.0 * 1.001 + 1.0, "{ctx}：「{}」{width} 宽，露出那块只有 {}", x.text, view.0);
            ys.push((c.id.0.clone(), c.visual.transform.y));
        }
        if ys.len() == 2 {
            assert!(ys[0].1 < ys[1].1, "{ctx}：标题不在副标题上面 {ys:?}");
        }
    }
}

#[test]
fn cover_draft_words_不空不重复_都来自看得见的字() {
    let mut g = Rng::new(3306);
    let pool = ["你好", "你好", " 你好 ", "", "  ", "\n", "开业", "开业\n大吉", "A"];
    for case in 0..3000 {
        let mut p = Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        let mut visible = BTreeSet::new();
        for t in 0..g.range(1, 3) {
            let mut track = Track::new(Id(format!("x{t}")), TrackKind::Text);
            track.hidden = g.chance(20);
            for k in 0..g.range(0, 6) {
                let text = g.pick(&pool).to_string();
                let mut c = Clip::new(Id(format!("w{t}-{k}")), words(&text), g.pick(&[0, 1, 2, 3]) * 1_000_000, 0, 1_000_000);
                c.disabled = g.chance(15);
                if !track.hidden && !c.disabled {
                    visible.insert(text.trim().to_string());
                }
                track.clips.push(c);
            }
            p.tracks.push(track);
        }
        let got = cover::draft_words(&p);
        let ctx = format!("第 {case} 组（种子 3306）回 {got:?}，看得见的 {visible:?}");
        assert!(got.iter().all(|w| !w.is_empty() && w.trim() == w && visible.contains(w)), "{ctx}");
        assert!(got.windows(2).all(|w| w[0] != w[1]), "{ctx}：挨着重复");
    }
}

fn cover_names(head: &str) -> Vec<String> {
    let mut v = Vec::new();
    for (ratio, _, _) in cover::SHAPES {
        for dup in ["", " (2)", " (1000)"] {
            v.push(format!("{head}-封面-{}{dup}.jpg", ratio.replace(':', "x")));
        }
    }
    for p in cover::PLATFORMS {
        v.push(format!("{head}-封面-{}.jpg", p.1));
        v.push(format!(".{head}-封面-{} (1000).jpg.{}-{}.part.jpg", p.1, u32::MAX, u64::MAX));
    }
    v.push(format!("{head}-封面 (1000).jpg"));
    v
}

#[test]
fn cover_封面文件名都建得出来() {
    let d = root("cover-name");
    let out = d.join("导出");
    std::fs::create_dir_all(&out).unwrap();
    let mut g = Rng::new(3307);
    let pool = ["测", "a", "😀", " ", "/", ":", ".", "-", "封面"];
    let mut cases: Vec<(String, Vec<String>)> = vec![("测".repeat(80), vec![])];
    for _ in 0..60 {
        let name: String = g.text(&pool, 80).chars().take(80).collect();
        let lines: Vec<String> = (0..g.range(0, 3)).map(|_| format!("线{}", g.text(&pool, 30))).collect();
        cases.push((name, lines));
    }
    let mut found = Vec::new();
    for (case, (name, lines)) in cases.iter().enumerate() {
        let dir = d.join(format!("草稿{case}"));
        let mut s = Session::create(&dir, name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
        for l in lines {
            s.apply(&[Op::AddTimeline { name: Some(l.clone()), id: None }], "加时间线").unwrap();
        }
        let head = cover::file_head(s.project());
        for f in cover_names(&head) {
            let path = out.join(&f);
            if path.parent() != Some(out.as_path()) {
                found.push(format!("第 {case} 组（种子 3307）{name:?} {lines:?}：{f:?} 跑出了导出文件夹"));
                continue;
            }
            if f.len() > 255 {
                found.push(format!("第 {case} 组（种子 3307）草稿名 {} 个字、时间线 {lines:?}：{f}（{} 字节）超过 255 字节", name.chars().count(), f.len()));
                continue;
            }
            match std::fs::File::create_new(&path) {
                Ok(_) => std::fs::remove_file(&path).unwrap(),
                Err(e) => found.push(format!("第 {case} 组（种子 3307）草稿名 {} 个字、时间线 {lines:?}：{f}（{} 字节）建不出来：{e}", name.chars().count(), f.len())),
            }
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::remove_dir_all(&d).unwrap();
    assert!(found.is_empty(), "{} 个建不出来，比如：\n{}", found.len(), found.iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
}


#[test]
fn proxy_只认三档_同内容同代理_换档换文件_都在代理夹里() {
    let d = root("proxy");
    let draft = d.join("草稿");
    std::fs::create_dir_all(d.join("别处/更深")).unwrap();
    let (a, b, c) = (d.join("a.mp4"), d.join("别处/更深/换了名.MOV"), d.join("c.mp4"));
    std::fs::write(&a, b"same bytes").unwrap();
    std::fs::write(&b, b"same bytes").unwrap();
    std::fs::write(&c, b"other byte").unwrap();
    let mut seen = BTreeSet::new();
    for size in (0..=70_000u32).chain([u32::MAX, u32::MAX - 1]) {
        let got = yunxin_engine::proxy::proxy_file_at(&draft, &a, size);
        if !matches!(size, 540 | 720 | 1080) {
            assert!(got.is_err(), "短边 {size} 不该认");
            continue;
        }
        let pa = got.unwrap();
        assert_eq!(pa.parent(), Some(draft.join(".yunxin/proxy").as_path()), "{size}：{}", pa.display());
        assert_eq!(yunxin_engine::proxy::proxy_file_at(&draft, &b, size).unwrap(), pa, "{size}：同样内容换名换地方要是同一个代理");
        assert_ne!(yunxin_engine::proxy::proxy_file_at(&draft, &c, size).unwrap(), pa, "{size}：内容不同的共用了代理");
        assert!(seen.insert(pa.clone()), "{size}：跟别的档撞了 {}", pa.display());
    }
    assert_eq!(seen.len(), 3);
    assert_eq!(yunxin_engine::proxy::proxy_file(&draft, &a).unwrap(), yunxin_engine::proxy::proxy_file_at(&draft, &a, 540).unwrap());
    std::fs::remove_dir_all(&d).unwrap();
}


fn snapshot(d: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            v.extend(snapshot(&p));
        } else {
            v.push((p.clone(), std::fs::read(&p).unwrap_or_default()));
        }
    }
    v.sort();
    v
}

#[test]
fn nle_导工程从不覆盖_不改草稿_文件在该在的地方() {
    let d = root("nle");
    let mut g = Rng::new(3400);
    let pool = ["测", "a", "/", "\\", ":", ".", "..", " ", "😀", "\u{0}", "店"];
    for case in 0..12 {
        let name: String = g.text(&pool, 20).chars().take(80).collect();
        let dir = d.join(format!("草稿{case}"));
        let mut s = Session::create(&dir, &name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
        if g.chance(70) {
            let v = Clip::new(Id::default(), Source::Video { path: "a.mp4".into(), duration: Some(3_000_000) }, 0, 0, 2_000_000);
            s.apply(&[Op::AddClip { track: "t1".into(), clip: v }], "放").unwrap();
        }
        let before = serde_json::to_string(s.project()).unwrap();
        let mut made: BTreeSet<PathBuf> = BTreeSet::new();
        for step in 0..8 {
            let kind = g.pick(&["premiere", "fcpxml", "otio"]);
            let ext = match kind { "premiere" => "xml", "fcpxml" => "fcpxml", _ => "otio" };
            let existing: Vec<PathBuf> = made.iter().cloned().collect();
            let out = match g.below(4) {
                0 if !existing.is_empty() => Some(g.pick(&existing)),
                1 => Some(PathBuf::from(format!("相对/{step}.{ext}"))),
                2 => Some(d.join(format!("给的{case}-{step}.{ext}"))),
                _ => None,
            };
            let all_before = snapshot(&d);
            let ctx = format!("第 {case} 组第 {step} 步（种子 3400）草稿名 {name:?}，{kind}，路径 {out:?}");
            let got = s.export_editor(kind, out.clone(), None);
            let all_after = snapshot(&d);
            for (p, bytes) in &all_before {
                let now = all_after.iter().find(|x| &x.0 == p).map(|x| &x.1);
                assert!(now == Some(bytes) || p.ends_with(yunxin_engine::FILE), "{ctx}：{} 被改了或删了", p.display());
            }
            match (&out, got) {
                (Some(o), Err(_)) if !o.is_absolute() || existing.contains(o) => {}
                (Some(o), r) if !o.is_absolute() || existing.contains(o) => panic!("{ctx}：该报错，却 {:?}", r.map(|r| r.file)),
                (Some(o), Ok(r)) => {
                    assert_eq!(&r.file, o, "{ctx}");
                    made.insert(r.file);
                }
                (None, Ok(r)) => {
                    assert_eq!(r.file.parent(), Some(dir.join("导出").as_path()), "{ctx}：{}", r.file.display());
                    assert!(made.insert(r.file.clone()), "{ctx}：名字重了 {}", r.file.display());
                }
                (_, Err(e)) => panic!("{ctx}：导不出来 {}", e.message),
            }
            assert_eq!(serde_json::to_string(s.project()).unwrap(), before, "{ctx}：草稿变了");
        }
        drop(s);
    }
    std::fs::remove_dir_all(&d).unwrap();
}


#[test]
fn 人声增强力度_每个百分点存得对_范围外不收() {
    let d = root("amount");
    let mut s = session(&d, "力度");
    let r = Reporter::silent();
    let id = s.apply(&[Op::AddClip { track: "t1".into(), clip: Clip::new(Id::default(), Source::Video { path: "a.mp4".into(), duration: Some(9_000_000) }, 0, 0, 2_000_000) }], "放").unwrap()[0].clone();
    for pct in 1..=100u8 {
        let a = pct as f64 / 100.0;
        s.run("yunxin.voice-enhance", &json!({ "clips": [id.as_str()], "amount": a }), &r).unwrap();
        let v = yunxin_core::query::find_clip(s.project(), &id).unwrap().1.audio.voice.clone().unwrap_or_default();
        let want = if pct == 100 { "enhance".to_string() } else { format!("enhance:{pct}") };
        assert_eq!(v, want, "力度 {a}");
        assert_eq!(yunxin_audio::voice::Voice::from_id(&v).map(|x| x.key()), Some(want), "力度 {a} 认不回来");
    }
    let before = serde_json::to_string(s.project()).unwrap();
    for a in [0.0, 0.009, 1.01, -1.0, 2.0] {
        assert!(s.run("yunxin.voice-enhance", &json!({ "clips": [id.as_str()], "amount": a }), &r).is_err(), "力度 {a} 不该收");
    }
    assert_eq!(serde_json::to_string(s.project()).unwrap(), before);
    drop(s);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 人声增强开关_锁着的不动_撤销逐字节回原样() {
    let d = root("enhance");
    let mut s = session(&d, "增强");
    let mut g = Rng::new(3500);
    let mut voices: Vec<Option<String>> = vec![None, Some("enhance".into()), Some("enhance:30".into())];
    voices.extend(yunxin_core::fields::VOICES.iter().map(|v| Some(v.to_string())));
    for case in 0..80 {
        let mut ops = Vec::new();
        let mut ids = Vec::new();
        for t in 0..g.range(1, 3) {
            let tid = Id(format!("a{case}-{t}"));
            ops.push(Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) });
            for k in 0..g.range(1, 3) {
                let mut c = Clip::new(Id(format!("s{case}-{t}-{k}")), Source::Audio { path: format!("说话{k}.wav"), duration: Some(9_000_000), stream: None }, k * 3_000_000, 0, 2_000_000);
                c.audio.voice = g.pick(&voices);
                ids.push((c.id.clone(), tid.clone()));
                ops.push(Op::AddClip { track: tid.clone(), clip: c });
            }
            if g.chance(30) {
                ops.push(Op::SetTrack { track: tid.clone(), path: "/locked".into(), value: json!(true) });
            }
        }
        s.apply(&ops, "摆好").unwrap();
        let before = s.project().clone();
        let off = g.chance(40);
        let pct = g.range(1, 100) as u8;
        let pick: Vec<Id> = if g.chance(50) { ids.iter().filter(|_| g.chance(60)).map(|x| x.0.clone()).collect() } else { vec![] };
        let ctx = format!("第 {case} 组（种子 3500）off={off} 力度 {pct} 点名 {pick:?}");
        let got = s.voice_enhance(&pick, pct, off);
        let after = s.project().clone();
        let key = yunxin_audio::voice::Voice::Enhance(pct).key();
        let changed = got.is_ok_and(|r| !r.data["clips"].as_array().unwrap().is_empty());
        for (id, tid) in &ids {
            let (old, new) = (yunxin_core::query::find_clip(&before, id).unwrap().1, yunxin_core::query::find_clip(&after, id).unwrap().1);
            let locked = before.tracks.iter().find(|t| &t.id == tid).unwrap().locked;
            let targeted = pick.is_empty() || pick.contains(id);
            let want = match (locked || !targeted, off) {
                (true, _) => old.audio.voice.clone(),
                (false, true) => old.audio.voice.clone().filter(|v| !v.starts_with("enhance")),
                (false, false) => Some(key.clone()),
            };
            assert_eq!(new.audio.voice, want, "{ctx}：{id}（锁 {locked}、点到 {targeted}）原来 {:?}", old.audio.voice);
            let mut same = new.clone();
            same.audio.voice = old.audio.voice.clone();
            assert_eq!(&same, old, "{ctx}：{id} 除了处理别的也变了");
        }
        if changed {
            s.undo().unwrap();
            assert_eq!(serde_json::to_string(s.project()).unwrap(), serde_json::to_string(&before).unwrap(), "{ctx}：撤销以后不一样");
        }
        s.undo().unwrap();
    }
    drop(s);
    std::fs::remove_dir_all(&d).unwrap();
}

fn tone(path: &Path, seconds: f64) {
    let x: Vec<f32> = (0..(seconds * 24_000.0) as usize).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 24_000.0).sin() * 0.3).collect();
    std::fs::write(path, yunxin_ai::tts::wav::encode(&x)).unwrap();
}

#[test]
fn 试听_不改草稿_文件就在试听夹里_长度对() {
    let d = root("try");
    let mut s = session(&d, "试听");
    std::fs::create_dir_all(s.abs("assets")).unwrap();
    tone(&s.abs("assets/声.wav"), 6.0);
    let mut g = Rng::new(3600);
    let ids = ["普通", "../../逃", "..", "a/b/c", "a\\b", "x:y", " 空 格 ", "../试听/../../x", "..\\..\\y", "/abs"];
    let modes: Vec<String> = ["off", "denoise", "enhance"].iter().map(|m| m.to_string()).chain(yunxin_core::fields::VOICES.iter().take(4).map(|v| v.to_string())).collect();
    let tid = Id("声轨".into());
    s.apply(&[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) }], "轨").unwrap();
    let outside_before: BTreeSet<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    for (case, raw) in ids.iter().enumerate() {
        let id = Id(raw.to_string());
        let len = g.pick(&[500_000, 2_000_000, 4_000_000, 5_500_000]);
        let start = g.pick(&[0, 1_000_000]) + case as i64 * 10_000_000;
        s.apply(&[Op::AddClip { track: tid.clone(), clip: Clip::new(id.clone(), Source::Audio { path: "assets/声.wav".into(), duration: Some(6_000_000), stream: None }, start, 0, len) }], "放").unwrap();
        let before = serde_json::to_string(s.project()).unwrap();
        let mode = g.pick(&modes);
        let at = g.chance(70).then(|| start + g.range(-1_000_000, len + 1_000_000));
        let ctx = format!("第 {case} 组（种子 3600）id {raw:?}，{mode}，片段 {start}+{len}，播放头 {at:?}");
        let got = s.voice_try(&id, &mode, g.range(1, 100) as u8, at).unwrap_or_else(|e| panic!("{ctx}：{}", e.message));
        assert_eq!(serde_json::to_string(s.project()).unwrap(), before, "{ctx}：草稿变了");
        let file = PathBuf::from(got.data["file"].as_str().unwrap());
        assert_eq!(file.parent(), Some(s.dir.join(".yunxin/try").as_path()), "{ctx}：{}", file.display());
        let bytes = std::fs::read(&file).unwrap();
        let want = (len.min(4_000_000) as f64 * 48_000.0 / 1e6).round() as usize * 4;
        assert!(bytes.len() >= 44 && (bytes.len() - 44).abs_diff(want) <= 8, "{ctx}：wav 数据 {} 字节，要 {want}", bytes.len() - 44);
        let (from, to) = (got.data["from"].as_f64().unwrap(), got.data["to"].as_f64().unwrap());
        assert!(from >= start as f64 / 1e6 - 1e-6 && to <= (start + len) as f64 / 1e6 + 1e-6 && to > from, "{ctx}：{from}–{to}");
    }
    let outside_after: BTreeSet<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(outside_before, outside_after, "草稿文件夹外面多了东西");
    drop(s);
    std::fs::remove_dir_all(&d).unwrap();
}

fn bed(s: &mut Session, k: usize, (volume, keys, fade_in, fade_out): (f64, Vec<(Us, f64)>, Us, Us)) -> Id {
    let tid = Id(format!("配乐轨{k}"));
    let mut c = Clip::new(Id(format!("music{k}")), Source::Audio { path: "assets/music.wav".into(), duration: Some(6_000_000), stream: None }, 0, 0, 6_000_000);
    c.audio.volume = volume;
    (c.audio.fade_in, c.audio.fade_out) = (fade_in, fade_out);
    if !keys.is_empty() {
        c.keyframes.insert(yunxin_core::Prop::Volume, keys.iter().map(|&(at, value)| yunxin_core::Keyframe { at, value, ease: yunxin_core::Ease::Linear }).collect());
    }
    let id = c.id.clone();
    s.apply(&[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) }, Op::AddClip { track: tid, clip: c }], "放配乐").unwrap();
    id
}

type Vol = (f64, Vec<(Us, f64)>, Us, Us);
fn vol_of(s: &Session, id: &Id) -> Vol {
    let c = yunxin_core::query::find_clip(s.project(), id).unwrap().1;
    (c.audio.volume, c.keyframes.get(&yunxin_core::Prop::Volume).map(|k| k.iter().map(|k| (k.at, k.value)).collect()).unwrap_or_default(), c.audio.fade_in, c.audio.fade_out)
}
fn same_vol(a: &Vol, b: &Vol, exact: bool) -> bool {
    let eq = |x: f64, y: f64| if exact { x.to_bits() == y.to_bits() } else { (x - y).abs() <= 1e-12 };
    eq(a.0, b.0) && a.2 == b.2 && a.3 == b.3 && a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(p, q)| p.0 == q.0 && eq(p.1, q.1))
}

fn duck_cases(seed: u64, check: &dyn Fn(&str, &[(Id, Vol)], Option<&Vol>, &yunxin_engine::Reply, &Session) -> Vec<String>) -> Vec<String> {
    let d = root(&format!("duck-{seed}"));
    let mut s = session(&d, "变小");
    std::fs::create_dir_all(s.abs("assets")).unwrap();
    tone(&s.abs("assets/music.wav"), 6.0);
    let speech: Vec<f32> = (0..6 * 24_000).map(|i| { let t = i as f32 / 24_000.0; if (t % 1.0) < 0.5 { (t * 180.0 * std::f32::consts::TAU).sin() * 0.4 * (t * 7.0 * std::f32::consts::TAU).sin().abs() } else { 0.0 } }).collect();
    std::fs::write(s.abs("assets/说话.wav"), yunxin_ai::tts::wav::encode(&speech)).unwrap();
    s.apply(&[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(Id("人声".into())) }, Op::AddClip { track: Id("人声".into()), clip: Clip::new(Id("说话".into()), Source::Audio { path: "assets/说话.wav".into(), duration: Some(6_000_000), stream: None }, 0, 0, 6_000_000) }], "说话").unwrap();
    let mut g = Rng::new(seed);
    let mut found = Vec::new();
    for case in 0..10 {
        let n = g.range(1, 2) as usize;
        let ids: Vec<Id> = (0..n)
            .map(|k| {
                let keys: Vec<(Us, f64)> = (0..g.range(0, 3)).map(|j| (j * 2_000_000 + g.range(0, 500_000), g.f64(0.0, 2.0))).collect();
                bed(&mut s, case * 10 + k, (g.pick(&[1.0, 0.5, 0.25, 1.7]), keys, g.pick(&[0, 0, 300_000]), g.pick(&[0, 0, 700_000])))
            })
            .collect();
        let was: Vec<(Id, Vol)> = ids.iter().map(|id| (id.clone(), vol_of(&s, id))).collect();
        let before = serde_json::to_string(s.project()).unwrap();
        let db = |g: &mut Rng| if g.chance(25) { (-17.0, -10.0) } else { let a = g.f64(-60.0, 0.0); (a, g.f64(a, 0.0)) };
        let (a, b) = db(&mut g);
        let ctx = format!("第 {case} 组（种子 {seed}）原来 {was:?}，第一次 {a} / {b} dB");
        s.duck_with(&ids, a, b).unwrap_or_else(|e| panic!("{ctx}：{}", e.message));
        s.undo().unwrap();
        let mut problems = Vec::new();
        if serde_json::to_string(s.project()).unwrap() != before {
            problems.push("变小撤销以后跟原来不一样".to_string());
        }
        s.duck_with(&ids, a, b).unwrap();
        for _ in 0..g.range(0, 2) {
            let (a, b) = db(&mut g);
            s.duck_with(&ids, a, b).unwrap();
        }
        let mine = g.chance(50).then(|| {
            s.apply(&[Op::Set { clip: ids[0].clone(), path: "/audio/volume".into(), value: json!(0.33) }], "手改").unwrap();
            vol_of(&s, &ids[0])
        });
        let off = s.duck_off(&ids).unwrap_or_else(|e| panic!("{ctx}：去掉报错 {}", e.message));
        problems.extend(check(&ctx, &was, mine.as_ref(), &off, &s));
        if !problems.is_empty() {
            found.push(format!("{ctx}：{}", problems.join("；")));
        }
    }
    drop(s);
    std::fs::remove_dir_all(&d).unwrap();
    found
}

#[test]
fn 配乐变小再去掉_没碰过的都还原_改过的不动_撤销回原样() {
    let found = duck_cases(3700, &|_, was, mine, off, s| {
        let mut problems = Vec::new();
        let touched = off.data["touched"].as_array().map_or(0, |t| t.len());
        if touched != usize::from(mine.is_some()) {
            problems.push(format!("回话说改过的有 {touched} 段，用户只改了 {} 段：{}", usize::from(mine.is_some()), off.text()));
        }
        for (k, (id, v)) in was.iter().enumerate() {
            let want = if k == 0 { mine.unwrap_or(v) } else { v };
            if !same_vol(&vol_of(s, id), want, false) {
                problems.push(format!("第 {k} 段该是 {want:?}，实际 {:?}", vol_of(s, id)));
            }
        }
        problems
    });
    assert!(found.is_empty(), "{} 组不对：\n{}", found.len(), found.join("\n"));
}

#[test]
fn 配乐变小再去掉_没碰过的逐位还原() {
    let found = duck_cases(3701, &|_, was, mine, _, s| {
        was.iter().enumerate().filter(|(k, _)| !(*k == 0 && mine.is_some())).filter(|(_, (id, v))| !same_vol(&vol_of(s, id), v, true)).map(|(k, (id, v))| format!("第 {k} 段原来 {v:?}，还原成 {:?}", vol_of(s, id))).collect()
    });
    assert!(found.is_empty(), "{} 组不对：\n{}", found.len(), found.join("\n"));
}
