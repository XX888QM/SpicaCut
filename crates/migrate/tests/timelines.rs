
use std::path::Path;
use yunxin_core::{Project, Source};
use yunxin_migrate::convert::{convert, MediaInfo, Options};
use yunxin_migrate::film::parse_film;

fn film(stage: &str, body: &str) -> String {
    format!("<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"{stage}\"></head><body>{body}</body></html>")
}

#[test]
fn 几条时间线都带过来() {
    let root = std::env::temp_dir().join(format!("yx-migrate-tl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["assets", "timelines/Intro", "timelines/Teaser", ".openfilm"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let w = |f: &str, s: String| std::fs::write(root.join(f), s).unwrap();
    w("film.html", film("width=1080, height=1920", r#"<section><img id="a" src="assets/a.png#t=0,3"><iframe id="片头" src="timelines/Intro/film.html#t=0,2" at="3"></iframe><iframe id="没了" src="timelines/Gone/film.html#t=0,1" at="5"></iframe></section>"#));
    w("timelines/Intro/film.html", film("width=1920, height=1080", r#"<section><img id="b" src="../../assets/b.png#t=0,2"></section>"#));
    w("timelines/Teaser/film.html", film("width=1080, height=1920", r#"<section><img id="a2" src="../../assets/a.png#t=0,1"><iframe id="片头" src="../Intro/film.html#t=0,2" at="1"></iframe></section>"#));
    w(".openfilm/timelines.json", r#"{"main":"横版","names":{"timelines/Intro":"片头","timelines/Teaser":"预告"},"order":["timelines/Intro","","timelines/Teaser"]}"#.into());

    let opts = Options { draft_dir: root.clone(), out_dir: root.clone(), ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((1920.0, 1080.0)) });
    let html = std::fs::read_to_string(root.join("film.html")).unwrap();
    let imp = convert(&parse_film(&html), &opts, &mut probe);
    let p = imp.project;
    let text = imp.report.to_text("测试");

    let tabs: Vec<(&str, bool)> = p.timelines.iter().map(|t| (t.name.as_str(), t.body.is_none())).collect();
    assert_eq!(tabs, [("片头", false), ("横版", true), ("预告", false)], "{text}");
    let intro = p.timelines[0].id.clone();
    let clips: Vec<_> = p.tracks.iter().flat_map(|t| &t.clips).collect();
    assert_eq!(clips.len(), 2, "{text}");
    let nested = clips.iter().find(|c| c.timeline.is_some()).expect("放进来的时间线");
    assert_eq!((nested.timeline.as_ref(), nested.start, nested.len()), (Some(&intro), 3_000_000, 2_000_000));
    let Source::Compound { tracks } = &nested.source else { panic!("是复合片段") };
    assert!(tracks.iter().flat_map(|t| &t.clips).any(|c| c.source.path().is_some_and(|x| x.ends_with("assets/b.png"))), "里面是片头那条的内容");
    assert!(text.contains("timelines/Gone/film.html"), "对不上的写进报告：{text}");
    let body = |i: usize| p.timelines[i].body.as_ref().unwrap();
    assert_eq!((body(0).stage.width, body(0).stage.height), (1920, 1080));
    assert!(body(2).tracks.iter().flat_map(|t| &t.clips).any(|c| c.timeline.as_ref() == Some(&intro)));
    assert!(body(0).tracks.iter().flat_map(|t| &t.clips).all(|c| c.source.path().is_none_or(|x| Path::new(x).ends_with("assets/b.png"))));
    let back = Project::from_json(&p.to_json()).unwrap();
    assert_eq!(back, p);
    let q = yunxin_core::apply(&p, &[yunxin_core::Op::SwitchTimeline { timeline: p.timelines[2].id.clone() }]).unwrap().project;
    assert!(q.tracks.iter().flat_map(|t| &t.clips).any(|c| c.timeline.as_ref() == Some(&intro)));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn 只有一条的老草稿不多出时间线表() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/all");
    let film_ = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.clone(), out_dir: dir, ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((1920.0, 1080.0)) });
    assert!(convert(&film_, &opts, &mut probe).project.timelines.is_empty());
}
