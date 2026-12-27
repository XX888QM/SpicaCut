
use std::path::Path;
use yunxin_core::{Prop, Project, Source, TrackKind};
use yunxin_migrate::convert::{convert, MediaInfo, Options};
use yunxin_migrate::film::parse_film;
use yunxin_migrate::report::Level;

mod common;
use common::fixture;

fn run(name: &str) -> yunxin_migrate::convert::Imported {
    let dir = fixture(name);
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.clone(), out_dir: dir, ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((1920.0, 1080.0)) });
    let mut imp = convert(&film, &opts, &mut probe);
    imp.report.items.retain(|_| true);
    imp
}

fn roundtrip(p: &Project) -> Project {
    Project::from_json(&p.to_json()).unwrap_or_else(|e| panic!("core 不认这份草稿：{}", e.message))
}

#[test]
fn 真实草稿验收口播() {
    let imp = run("real");
    let p = roundtrip(&imp.project);
    assert_eq!((p.stage.width, p.stage.height), (1080, 1920));
    let kinds: Vec<TrackKind> = p.tracks.iter().map(|t| t.kind).collect();
    assert_eq!(kinds, vec![TrackKind::Audio, TrackKind::Video, TrackKind::Text, TrackKind::Caption]);
    let pack = &p.tracks[2];
    assert_eq!((pack.name.as_str(), pack.clips.len()), ("口播包装", 1));
    assert!(matches!(&pack.clips[0].source, Source::Template { template, .. } if template == "make:talk"));
    let main = p.tracks.iter().find(|t| t.main).unwrap();
    assert_eq!(main.clips.len(), 7);
    assert_eq!(main.clips[1].start, 3_430_000);
    assert_eq!(main.clips[1].src_in, 6_520_000);
    assert!(main.clips[1].keyframes.contains_key(&Prop::Volume));
    let cap = p.tracks.last().unwrap();
    assert!(!cap.clips.is_empty());
    assert!(matches!(&cap.clips[0].source, Source::Cue(c) if !c.words.is_empty()));
    let text = imp.report.to_text("x");
    assert_eq!(imp.report.count(Level::丢失), 0, "{text}");
    assert!(text.contains("口播包装带过来了（标题、重点 5 条、进度条），样子按新版的画，跟原来略有不同"), "{text}");
}

#[test]
fn 合成草稿覆盖全部功能() {
    let imp = run("all");
    let p = roundtrip(&imp.project);
    let text = imp.report.to_text("all");
    let clip = |name: &str| p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.name == name).unwrap_or_else(|| panic!("没有片段 {name}\n{text}"));

    assert!(p.tracks.iter().any(|t| t.hidden) && p.tracks.iter().any(|t| t.locked) && p.tracks.iter().any(|t| t.muted));
    assert!(p.tracks.last().unwrap().clips.iter().any(|c| c.name == "画中画"));
    let main = p.tracks.iter().find(|t| t.main).unwrap();
    assert!(main.clips.iter().any(|c| c.name == "main"));

    let pip = clip("画中画");
    assert_eq!(pip.speed, yunxin_core::Speed::Constant(2.0));
    assert_eq!(pip.start, 2_000_000);
    assert_eq!(pip.visual.transform.rotation, 15.0);
    assert_eq!(pip.visual.blend, yunxin_core::BlendMode::Screen);
    assert!(pip.visual.corner_radius > 0.0);
    assert!(pip.visual.crop.top > 0.0);
    assert_eq!(pip.visual.lut.as_deref(), Some("looks/a.cube"));
    let want: Vec<(String, f64)> = [("brightness", 1.2), ("contrast", 0.9), ("hue-rotate", 30.0)].iter().map(|(n, a)| (n.to_string(), *a)).collect();
    assert_eq!(pip.visual.legacy_filter, want);
    assert_eq!((pip.visual.adjust.blur, pip.visual.adjust.hue, pip.visual.adjust.brightness), (3.0, 0.0, 0.0));
    assert!(pip.visual.effects.is_empty(), "{:?}", pip.visual.effects);
    assert!(pip.keyframes.contains_key(&Prop::ScaleX) && pip.keyframes.contains_key(&Prop::Opacity));
    assert_eq!(pip.audio.fade_in, 500_000);
    assert!(pip.keyframes[&Prop::Rotation].iter().any(|k| k.at >= 1_000_000 + 2_800_000));

    let m = clip("main");
    assert!(m.reverse);
    assert_eq!(m.keyframes[&Prop::Volume].len(), 3);
    assert!(m.link.is_some() && m.link == clip("main2").link);
    assert_eq!(p.markers.len(), 2, "踩点 9 秒超出片段不算");
    assert_eq!(clip("main2").audio.volume, 0.0);

    assert!(clip("pic").visual.mask.is_some());
    let cut = clip("cutpic");
    assert!(cut.visual.effects.iter().any(|e| e.name == "cutout") && !cut.visual.effects.iter().any(|e| e.name == "chroma_key"));
    assert!(cut.matte.is_empty(), "导入时不跑模型");
    assert!(cut.visual.effects.iter().any(|e| e.name == "beauty" && e.params.get("smooth") == Some(&0.5) && e.params.get("lip") == Some(&0.0) && e.params.get("lip_rgb") == Some(&(0xff0066 as f64))));

    assert!(matches!(&clip("words").source, Source::Text(t) if t.text == "你好" && t.style.size == 80.0 && t.style.weight >= 700));
    assert!(p.tracks.iter().flat_map(|t| &t.clips).all(|c| !matches!(&c.source, Source::Template { template, .. } if template.starts_with("page:"))));
    assert!(text.contains("没带过来：网页页面『tpl』（第 3 秒起，长 4 秒）"), "{text}");

    let vo = clip("vo");
    assert!(vo.audio.denoise);
    assert!(matches!(&vo.source, Source::Audio { path, stream: Some(1), .. } if path.ends_with("assets/vo.wav")));
    assert_eq!(clip("bed").audio.fade_out, 2_000_000);

    let cap = p.tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap();
    let cs = cap.caption_style.as_ref().unwrap();
    assert_eq!(cs.text.font, "PingFang SC");
    assert!((cs.text.size - 56.16).abs() < 1e-6);
    assert!(cs.highlight.is_some());
    assert_eq!(cap.clips.len(), 2);

    assert!(clip("sh").keyframes[&Prop::Hue].iter().any(|k| k.value == 90.0), "{:?}", clip("sh").keyframes);
    for needle in ["mask", "position", "spin", "@font-face", "data-yx-raw", "自动压低", "字幕样式选择器 ::cue(#c3)", "<b>", "位置跟第一条不一样", "只带了第一个"] {
        assert!(text.contains(needle) || text.to_lowercase().contains(&needle.to_lowercase()), "报告里没提到「{needle}」\n{text}");
    }
}

#[test]
fn 新草稿不在现版草稿文件夹里_素材写完整路径() {
    let dir = fixture("make/talk");
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let out = std::env::temp_dir().join("yx-migrate-out-test");
    let opts = Options { draft_dir: dir.clone(), out_dir: out, ..Default::default() };
    let mut probe = |_: &Path| None;
    let imp = convert(&film, &opts, &mut probe);
    let main = imp.project.tracks.iter().find(|t| t.main).unwrap();
    let path = main.clips[0].source.path().unwrap();
    assert_eq!(Path::new(path), std::fs::canonicalize(&dir).unwrap().join("assets/talk.mp4"));
}

#[test]
fn 草稿在符号链接后面_素材路径都找得到() {
    let base = std::env::temp_dir().join(format!("yx-migrate-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let real = base.join("真的/旧草稿");
    copy_dir(&fixture("make/promo-voice"), &real);
    std::os::unix::fs::symlink(base.join("真的"), base.join("链接")).unwrap();
    let draft = base.join("链接/旧草稿");
    let film = parse_film(&std::fs::read_to_string(draft.join("film.html")).unwrap());
    for (out, made) in [(base.join("新/草稿"), false), (base.join("链接/新草稿"), true), (draft.clone(), true)] {
        if made {
            std::fs::create_dir_all(&out).unwrap();
        }
        let opts = Options { draft_dir: draft.clone(), out_dir: out.clone(), ..Default::default() };
        let mut probe = |_: &Path| None;
        let p = convert(&film, &opts, &mut probe).project;
        std::fs::create_dir_all(&out).unwrap();
        let srcs: Vec<String> = p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.source.path().map(String::from)).collect();
        assert!(srcs.iter().all(|f| Path::new(f).is_absolute() == (out != draft)), "{srcs:?}");
        let mut paths = srcs.clone();
        for c in p.tracks.iter().flat_map(|t| &t.clips) {
            if let Source::Template { params, .. } = &c.source {
                paths.extend(params["make"]["input"]["photos"].as_array().into_iter().flatten().filter_map(|m| m["path"].as_str().map(String::from)));
            }
        }
        assert!(paths.len() >= 3, "{paths:?}");
        for f in &paths {
            assert!(out.join(f).exists(), "新草稿在 {} 时 {f} 找不到", out.display());
        }
    }
    let _ = std::fs::remove_dir_all(&base);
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

#[test]
fn 软件里导入写完整路径() {
    let dir = fixture("make/talk");
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.clone(), out_dir: std::env::temp_dir().join("yx-migrate-abs"), absolute: true };
    let mut probe = |_: &Path| None;
    let imp = convert(&film, &opts, &mut probe);
    let main = imp.project.tracks.iter().find(|t| t.main).unwrap();
    let path = main.clips[0].source.path().unwrap();
    let want = std::fs::canonicalize(&dir).unwrap().join("assets/talk.mp4");
    assert_eq!(Path::new(path), want);
}

#[test]
fn 发光_文字变阴影_图片报近似() {
    let html = r#"<!doctype html><html><head><meta name="viewport" content="width=1080, height=1920"><style>
      .glow { filter: drop-shadow(0 0 16px rgb(255 255 255 / .85)); }
    </style></head><body>
    <section><iframe id="w" class="glow" src="assets/saved/openfilm/text-1.html#t=0,2" overrides='[{"at":"h1","text":"开业","style":{"fontSize":"80px"}}]'></iframe></section>
    <section><img id="p" class="glow" src="assets/p.png#t=0,2"></section>
    </body></html>"#;
    let film = parse_film(html);
    let dir = std::env::temp_dir().join("yx-migrate-glow");
    let opts = Options { draft_dir: dir.clone(), out_dir: dir, ..Default::default() };
    let mut probe = |_: &Path| None;
    let imp = convert(&film, &opts, &mut probe);
    let clips: Vec<&yunxin_core::Clip> = imp.project.tracks.iter().flat_map(|t| &t.clips).collect();
    let text = clips.iter().find_map(|c| match &c.source { Source::Text(t) => Some(t), _ => None }).unwrap();
    let sh = text.style.shadows.last().unwrap();
    assert_eq!((sh.color.0, sh.x, sh.y, sh.blur), ([255, 255, 255, 0xD9], 0.0, 0.0, 0.2));
    assert!(clips.iter().all(|c| c.visual.adjust.glow == 0.0 && c.visual.effects.is_empty()));
    assert!(imp.report.items.iter().any(|i| i.level == Level::近似 && i.msg == "外沿白光没带过来" && i.who.contains("p")), "{:?}", imp.report.items);
}

#[test]
fn 字幕样式长度换算不看书写顺序_换不了的进报告() {
    let dir = std::env::temp_dir().join(format!("yx-migrate-cue-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let css = "letter-spacing: 8px; line-height: 150%; -webkit-text-stroke: 4px; color: #ff0000; font-size: 40px; text-shadow: 2px 4px 1rem #000";
    std::fs::write(dir.join("c.vtt"), format!("WEBVTT\n\nSTYLE\n::cue {{ {css} }}\n\nc1\n00:00:00.000 --> 00:00:02.000\n字\n")).unwrap();
    let film = parse_film(r#"<!doctype html><html><head><meta name="viewport" content="width=1080, height=1920"></head><body><section><track kind="captions" src="c.vtt"></section></body></html>"#);
    let opts = Options { draft_dir: dir.clone(), out_dir: dir.clone(), ..Default::default() };
    let mut probe = |_: &Path| None;
    let imp = convert(&film, &opts, &mut probe);
    let t = &imp.project.tracks.iter().find_map(|t| t.caption_style.as_ref()).unwrap().text;
    assert_eq!((t.size, t.letter_spacing, t.line_height), (40.0, 0.2, 1.5));
    assert_eq!((t.strokes[0].color.0, t.strokes[0].width), ([255, 0, 0, 255], 0.05));
    let text = imp.report.to_text("x");
    assert!(t.shadows.is_empty() && text.contains("字幕阴影 2px 4px 1rem #000 换算不了"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
