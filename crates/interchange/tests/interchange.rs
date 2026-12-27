
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::Value;
use std::path::{Path, PathBuf};
use yunxin_core::model::{CueContent, FaceMask, Marker, Transition};
use yunxin_core::{Clip, Color, Ease, Fps, Keyframe, Project, Prop, Source, Speed, Track, TrackKind, SECOND};
use yunxin_interchange::{build, export, free_path, Facts, Format};


fn fixture(fps: Fps) -> Project {
    let mut p = Project::new(1920, 1080, fps);
    p.name = "门店宣传 & 新品".into();
    let named = |mut c: Clip, n: &str| {
        c.name = n.into();
        c
    };
    let mut a = named(Clip::new("A".into(), Source::Video { path: "素材/a.mp4".into(), duration: Some(10 * SECOND) }, 0, 2 * SECOND, 6 * SECOND), "A");
    a.audio.volume = 0.5;
    a.audio.fade_in = 200_000;
    a.audio.fade_out = 500_000;
    let mut b = named(Clip::new("B".into(), Source::Video { path: "素材/b clip.mp4".into(), duration: Some(12 * SECOND) }, 4_500_000, 0, 4 * SECOND), "B");
    b.speed = Speed::Constant(2.0);
    p.tracks[0].clips = vec![a, b];

    let mut pip = Track::new("t2".into(), TrackKind::Video);
    let mut c = named(Clip::new("C".into(), Source::Image { path: "素材/c.png".into() }, SECOND, 0, 2 * SECOND), "C");
    c.visual.transform.scale_x = 0.5;
    c.visual.transform.scale_y = 0.5;
    c.visual.transform.x = 480.0;
    pip.clips.push(c);

    let mut music = Track::new("t3".into(), TrackKind::Audio);
    music.name = "配乐".into();
    let mut m = named(Clip::new("M".into(), Source::Audio { path: "素材/music.wav".into(), duration: Some(60 * SECOND), stream: None }, 0, 0, 6_500_000), "M");
    m.audio.volume = 0.8;
    m.keyframes.insert(Prop::Volume, vec![Keyframe { at: SECOND, value: 1.0, ease: Ease::Linear }, Keyframe { at: 3 * SECOND, value: 0.25, ease: Ease::Linear }]);
    music.clips.push(m);

    let mut subs = Track::new("t4".into(), TrackKind::Caption);
    for (id, text, at, len) in [("q1", "大家好", 500_000, 1_500_000), ("q2", "欢迎来到星河租车", 2 * SECOND, 2 * SECOND)] {
        subs.clips.push(Clip::new(id.into(), Source::Cue(CueContent { text: text.into(), ..Default::default() }), at, 0, len));
    }
    p.tracks.extend([pip, music, subs]);
    p.markers.push(Marker { id: "m1".into(), at: 2 * SECOND, label: "检查".into(), color: Some(Color([255, 0, 0, 255])) });
    p
}

fn fixture_facts(path: &Path) -> Option<Facts> {
    let name = path.file_name()?.to_str()?;
    Some(match name {
        "a.mp4" => Facts { size: Some((1920, 1080)), duration: Some(10 * SECOND), audio: Some((2, 48_000)), fps: Some(30.0), alpha: false },
        "b clip.mp4" => Facts { size: Some((1280, 720)), duration: Some(12 * SECOND), audio: Some((1, 44_100)), fps: Some(25.0), alpha: false },
        "c.png" => Facts { size: Some((1080, 1080)), ..Default::default() },
        "music.wav" => Facts { duration: Some(60 * SECOND), audio: Some((2, 48_000)), ..Default::default() },
        _ => return None,
    })
}

fn built(format: Format, p: &Project) -> yunxin_interchange::Built {
    build(format, p, Path::new("/p"), &mut fixture_facts)
}

fn xml(s: &str) -> Document<'_> {
    Document::parse_with_options(s, ParsingOptions { allow_dtd: true, ..Default::default() }).unwrap_or_else(|e| panic!("XML 读不进来（不良构）：{e}"))
}


fn same(a: &str, b: &str) -> bool {
    let n = |s: &str| s.trim_end_matches("dB").parse::<f64>().ok();
    a == b || matches!((n(a), n(b)), (Some(x), Some(y)) if (x - y).abs() <= 1e-4 * x.abs().max(1.0))
}

fn diff_xml(ours: Node, theirs: Node, path: &str, skip: &[(&str, &str)], out: &mut Vec<String>) {
    let tag = ours.tag_name().name();
    if tag != theirs.tag_name().name() {
        out.push(format!("{path}: 元素 {tag} ≠ {}", theirs.tag_name().name()));
        return;
    }
    let attrs = |n: Node| -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = n
            .attributes()
            .filter(|a| !skip.iter().any(|(t, k)| (*t == "*" || *t == tag) && *k == a.name()))
            .map(|a| (a.name().to_string(), a.value().to_string()))
            .collect();
        v.sort();
        v
    };
    let (ao, at) = (attrs(ours), attrs(theirs));
    if ao.len() != at.len() || ao.iter().zip(&at).any(|(x, y)| x.0 != y.0 || !same(&x.1, &y.1)) {
        out.push(format!("{path}: 属性 {ao:?} ≠ {at:?}"));
    }
    let text = |n: Node| n.children().filter(|c| c.is_text()).map(|c| c.text().unwrap_or("").trim().to_string()).collect::<String>();
    if !same(&text(ours), &text(theirs)) {
        out.push(format!("{path}: 字 {:?} ≠ {:?}", text(ours), text(theirs)));
    }
    let (co, ct): (Vec<Node>, Vec<Node>) = (ours.children().filter(|c| c.is_element()).collect(), theirs.children().filter(|c| c.is_element()).collect());
    if co.len() != ct.len() {
        out.push(format!("{path}: 子元素 {:?} ≠ {:?}", co.iter().map(|c| c.tag_name().name()).collect::<Vec<_>>(), ct.iter().map(|c| c.tag_name().name()).collect::<Vec<_>>()));
    }
    for (i, (o, t)) in co.iter().zip(&ct).enumerate() {
        diff_xml(*o, *t, &format!("{path}/{}[{i}]", o.tag_name().name()), skip, out);
    }
}

fn normalize(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let schema = o.get("OTIO_SCHEMA").and_then(Value::as_str).unwrap_or("");
            let mut out = serde_json::Map::new();
            for (k, x) in o {
                let drop = matches!(k.as_str(), "colors" | "color" | "role" | "source_row" | "source_track" | "track" | "timecode")
                    || (k == "name" && matches!(schema, "Track.1" | "LinearTimeWarp.1"));
                if !drop {
                    out.insert(if k == "openfilm" { "yunxin".into() } else { k.clone() }, normalize(x));
                }
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        x => x.clone(),
    }
}

fn diff_json(ours: &Value, theirs: &Value, path: &str, out: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Object(a), Value::Object(b)) => {
            for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => diff_json(x, y, &format!("{path}.{k}"), out),
                    (x, y) => out.push(format!("{path}.{k}: {x:?} ≠ {y:?}")),
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                diff_json(x, y, &format!("{path}[{i}]"), out);
            }
        }
        (Value::Number(a), Value::Number(b)) if same(&a.to_string(), &b.to_string()) => {}
        (a, b) if a == b => {}
        (a, b) => out.push(format!("{path}: {a} ≠ {b}")),
    }
}

#[test]
fn matches_the_reference_writers() {
    let reference: Value = serde_json::from_str(include_str!("fixtures/reference.json")).unwrap();
    for (key, fps) in [("30", Fps::new(30, 1)), ("29.97", Fps::new(30000, 1001))] {
        let p = fixture(fps);
        let mut out = Vec::new();
        let ours = built(Format::Premiere, &p).doc;
        let theirs = reference[key]["xml"].as_str().unwrap();
        diff_xml(xml(&ours).root_element(), xml(theirs).root_element(), &format!("{key} xml"), &[], &mut out);

        let ours = built(Format::Fcpxml, &p).doc;
        let theirs = reference[key]["fcpxml"].as_str().unwrap();
        let skip = [("*", "role"), ("text-style", "font"), ("gap", "name")];
        diff_xml(xml(&ours).root_element(), xml(theirs).root_element(), &format!("{key} fcpxml"), &skip, &mut out);

        let ours: Value = serde_json::from_str(&built(Format::Otio, &p).doc).unwrap();
        diff_json(&normalize(&ours), &normalize(&reference[key]["otio"]), &format!("{key} otio"), &mut out);
        assert_eq!(ours["markers"][0]["color"], "RED", "OTIO 的标记颜色用 OTIO 自己的名字");
        assert!(out.is_empty(), "跟现版不一样的地方（{} 处）：\n{}", out.len(), out.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
    }
}


fn cuts(fps: Fps) -> (Project, Vec<(i64, i64, i64)>) {
    let mut p = Project::new(1920, 1080, fps);
    let want = [(0, 17, 41), (41, 0, 1), (42, 1234, 250), (292, 9, 3601)];
    let mut at = 0;
    for (k, &(start, src, len)) in want.iter().enumerate() {
        assert_eq!((at as f64 * fps.as_f64() / 1e6).round() as i64, start);
        let c = Clip::new(format!("c{k}").into(), Source::Video { path: "a.mov".into(), duration: None }, at, fps.time_of(src), fps.time_of(src + len));
        at = c.end();
        p.tracks[0].clips.push(c);
    }
    (p, want.to_vec())
}

fn rate_facts(fps: f64) -> impl FnMut(&Path) -> Option<Facts> {
    move |_| Some(Facts { size: Some((1920, 1080)), duration: Some(3600 * SECOND), audio: None, fps: Some(fps), alpha: false })
}

fn frames_of(t: &str, fps: Fps) -> i64 {
    let t = t.strip_suffix('s').unwrap();
    let (a, b) = t.split_once('/').map_or_else(|| (t.parse::<i128>().unwrap(), 1), |(a, b)| (a.parse().unwrap(), b.parse().unwrap()));
    let (n, d) = (a * fps.num as i128, b * fps.den as i128);
    assert_eq!(n % d, 0, "{t} 不是整数帧");
    (n / d) as i64
}

#[test]
fn in_and_out_points_round_trip_at_common_rates() {
    for fps in [Fps::new(24000, 1001), Fps::new(25, 1), Fps::new(30, 1), Fps::new(60, 1)] {
        let (p, want) = cuts(fps);
        let mut facts = rate_facts(fps.as_f64());

        let doc = build(Format::Premiere, &p, Path::new("/p"), &mut facts).doc;
        let d = xml(&doc);
        let items: Vec<Node> = d.descendants().filter(|n| n.has_tag_name("clipitem")).collect();
        assert_eq!(items.len(), want.len(), "{fps:?}");
        for (n, &(start, src, len)) in items.iter().zip(&want) {
            let v = |tag: &str| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).unwrap().parse::<i64>().unwrap();
            assert_eq!((v("start"), v("end"), v("in"), v("out")), (start, start + len, src, src + len), "{fps:?} xml");
        }

        let doc = build(Format::Fcpxml, &p, Path::new("/p"), &mut facts).doc;
        let d = xml(&doc);
        let spine = d.descendants().find(|n| n.has_tag_name("spine")).unwrap();
        let clips: Vec<Node> = spine.children().filter(|n| n.is_element()).collect();
        assert_eq!(clips.len(), want.len(), "{fps:?} 首尾相接，中间没有 gap");
        for (n, &(start, src, len)) in clips.iter().zip(&want) {
            let f = |k: &str| frames_of(n.attribute(k).unwrap(), fps);
            assert_eq!((f("offset"), f("start"), f("duration")), (start, src, len), "{fps:?} fcpxml");
        }

        let doc: Value = serde_json::from_str(&build(Format::Otio, &p, Path::new("/p"), &mut facts).doc).unwrap();
        let read = read_otio(&doc);
        assert_eq!(read.length, want.last().map(|w| w.0 + w.2).unwrap(), "{fps:?} otio 时间线长度");
        assert_eq!(read.clips[0], want.iter().map(|&(s, i, l)| (s, i, l)).collect::<Vec<_>>(), "{fps:?} otio");
    }
}

#[test]
fn media_at_another_rate_counts_its_own_frames() {
    let (p, want) = cuts(Fps::new(30, 1));
    let doc = build(Format::Premiere, &p, Path::new("/p"), &mut rate_facts(60.0)).doc;
    let d = xml(&doc);
    let n = d.descendants().find(|n| n.has_tag_name("clipitem")).unwrap();
    let v = |tag: &str| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).unwrap().parse::<i64>().unwrap();
    assert_eq!((v("start"), v("end"), v("in"), v("out")), (0, want[0].2, want[0].1 * 2, (want[0].1 + want[0].2) * 2));
    let doc: Value = serde_json::from_str(&build(Format::Otio, &p, Path::new("/p"), &mut rate_facts(60.0)).doc).unwrap();
    let read = read_otio(&doc);
    assert_eq!(read.clips[0][0], (0, want[0].1, want[0].2), "读回来换回时间线的帧");
}

struct ReadOtio {
    length: i64,
    clips: Vec<Vec<(i64, i64, i64)>>,
}

fn read_otio(doc: &Value) -> ReadOtio {
    assert_eq!(doc["OTIO_SCHEMA"], "Timeline.1");
    let stack = &doc["tracks"];
    assert_eq!(stack["OTIO_SCHEMA"], "Stack.1");
    let seq = doc["global_start_time"]["rate"].as_f64().unwrap();
    let to_seq = |t: &Value| (t["value"].as_f64().unwrap() / t["rate"].as_f64().unwrap() * seq).round() as i64;
    let (mut length, mut clips) = (0, Vec::new());
    for track in stack["children"].as_array().unwrap() {
        assert_eq!(track["OTIO_SCHEMA"], "Track.1");
        let (mut cursor, mut list) = (0, Vec::new());
        for item in track["children"].as_array().unwrap() {
            let r = &item["source_range"];
            assert_eq!(r["OTIO_SCHEMA"], "TimeRange.1");
            match item["OTIO_SCHEMA"].as_str().unwrap() {
                "Gap.1" => cursor += to_seq(&r["duration"]),
                "Clip.2" => {
                    let key = item["active_media_reference_key"].as_str().unwrap();
                    let media = &item["media_references"][key];
                    assert_eq!(media["OTIO_SCHEMA"], "ExternalReference.1");
                    assert!(media["target_url"].as_str().unwrap().starts_with('/'), "完整路径，不是 file:// 网址");
                    let dur = to_seq(&r["duration"]);
                    list.push((cursor, to_seq(&r["start_time"]), dur));
                    cursor += dur;
                }
                other => panic!("不认识的 {other}"),
            }
        }
        length = length.max(cursor);
        clips.push(list);
    }
    ReadOtio { length, clips }
}

#[test]
fn otio_reads_back_to_the_fixture() {
    let p = fixture(Fps::new(30, 1));
    let doc: Value = serde_json::from_str(&built(Format::Otio, &p).doc).unwrap();
    let read = read_otio(&doc);
    assert_eq!(read.length, 195, "6.5 秒 × 30");
    assert_eq!(read.clips[0], vec![(0, 60, 120), (135, 0, 60)]);
    assert_eq!(read.clips[1], vec![(30, 0, 60)], "画中画的图片");
    assert_eq!(read.clips.len(), 4, "两条画面轨、原声、配乐");
    assert_eq!(doc["tracks"]["children"][0]["children"][2]["effects"][0]["time_scalar"], 2.0);
    assert_eq!(doc["markers"][0]["marked_range"]["start_time"]["value"], 60);
    assert_eq!(doc["tracks"]["markers"], doc["markers"], "标记在 Timeline 和 Stack 两处");
}


#[test]
fn golden_structure() {
    let p = fixture(Fps::new(30000, 1001));
    let b = built(Format::Premiere, &p);
    assert!(b.doc.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"4\">"));
    let d = xml(&b.doc);
    let count = |n: Node, tag: &str| n.children().filter(|c| c.has_tag_name(tag)).count();
    let media = d.descendants().find(|n| n.has_tag_name("media")).unwrap();
    let video = media.children().find(|n| n.has_tag_name("video")).unwrap();
    let audio = media.children().find(|n| n.has_tag_name("audio")).unwrap();
    assert_eq!((count(video, "track"), count(audio, "track")), (2, 4));
    assert_eq!(d.descendants().filter(|n| n.has_tag_name("pathurl")).count(), 4, "四个素材各写一次全的");
    assert!(b.doc.contains("<pathurl>file://localhost/p/%E7%B4%A0%E6%9D%90/b%20clip.mp4</pathurl>"));
    assert!(b.doc.contains("<ntsc>TRUE</ntsc>"));
    assert!(b.doc.contains("<parameterid>speed</parameterid>") && b.doc.contains("<value>200</value>"), "2 倍速");
    assert!(b.doc.contains("<horiz>0.25</horiz>"), "画中画往右挪四分之一");
    assert!(b.srt.as_deref().is_some_and(|s| s.starts_with("1\n00:00:00,500 --> 00:00:02,000\n大家好\n")));

    let b = built(Format::Fcpxml, &p);
    assert!(b.srt.is_none(), "字幕在工程里");
    let d = xml(&b.doc);
    assert_eq!(d.root_element().attribute("version"), Some("1.10"));
    assert!(b.doc.contains("<format id=\"sequence-format\" frameDuration=\"1001/30000s\" width=\"1920\" height=\"1080\""));
    assert!(b.doc.contains("frameDuration=\"1/25s\""), "25 帧的素材有自己的格式");
    let spine = d.descendants().find(|n| n.has_tag_name("spine")).unwrap();
    let tags: Vec<&str> = spine.children().filter(|n| n.is_element()).map(|n| n.tag_name().name()).collect();
    assert_eq!(tags, ["clip", "gap", "clip"], "A、4–4.5 秒的空、B");
    assert_eq!(d.descendants().filter(|n| n.has_tag_name("title")).count(), 2);
    let first = spine.children().find(|n| n.is_element()).unwrap();
    let inner = first.children().find(|n| n.has_tag_name("video")).unwrap();
    assert!(inner.children().any(|n| n.has_tag_name("audio")), "A 的声音在它的 video 里");
    assert!(b.doc.contains("src=\"file:///p/%E7%B4%A0%E6%9D%90/a.mp4\""));

    let doc: Value = serde_json::from_str(&built(Format::Otio, &p).doc).unwrap();
    let kinds: Vec<&str> = doc["tracks"]["children"].as_array().unwrap().iter().map(|t| t["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["Video", "Video", "Audio", "Audio"]);
    assert!((doc["global_start_time"]["rate"].as_f64().unwrap() - 30000.0 / 1001.0).abs() < 1e-12);
}

#[test]
fn hidden_and_muted_come_switched_off() {
    let mut p = fixture(Fps::new(30, 1));
    p.tracks[1].hidden = true;
    p.tracks[2].muted = true;
    let doc: Value = serde_json::from_str(&built(Format::Otio, &p).doc).unwrap();
    let tracks = doc["tracks"]["children"].as_array().unwrap();
    assert_eq!(tracks[1]["enabled"], false, "隐藏的画中画轨还在，关着");
    assert_eq!(tracks[1]["children"][1]["enabled"], false);
    assert_eq!(tracks[3]["enabled"], false, "静音的配乐轨还在，关着");
    assert_eq!(tracks[2]["enabled"], true);
}

#[test]
fn what_does_not_carry_is_reported() {
    let mut p = fixture(Fps::new(30, 1));
    let a = &mut p.tracks[0].clips[0];
    a.face_mask = Some(FaceMask { faces: true, ..Default::default() });
    a.visual.crop.left = 0.1;
    a.visual.adjust.brightness = 0.2;
    a.keyframes.insert(Prop::X, vec![Keyframe { at: 0, value: 0.0, ease: Ease::Linear }]);
    p.tracks[0].clips[1].transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
    p.tracks[0].clips[1].speed = Speed::Curve(vec![[0.0, 1.0], [1.0, 3.0]]);
    let mut text = Track::new("t9".into(), TrackKind::Text);
    text.clips.push(Clip::new("x".into(), Source::Text(Default::default()), 0, 0, SECOND));
    text.clips.push(Clip::new("y".into(), Source::Template { template: "title".into(), params: Value::Null, duration: None }, SECOND, 0, SECOND));
    p.tracks.push(text);
    let b = built(Format::Premiere, &p);
    let has = |list: &[String], s: &str| list.iter().any(|l| l.contains(s));
    for want in ["人脸打码", "裁剪", "画面调节（亮度）", "位置的关键帧", "转场", "文字", "模板文字", "时间线上的标记（1 个）"] {
        assert!(has(&b.left_out, want), "left_out 里没有「{want}」：{:?}", b.left_out);
    }
    assert!(has(&b.left_out, "人脸打码（那边没有打码，发出去之前一定要在那边重新打码）：主轨 0.00s"), "{:?}", b.left_out);
    for want in ["曲线变速", "字幕（工程里没有地方放）"] {
        assert!(has(&b.changed, want), "changed 里没有「{want}」：{:?}", b.changed);
    }
    let o = built(Format::Otio, &p);
    assert!(!has(&o.left_out, "标记"));
    for want in ["画面的位置、大小", "变速", "音量、淡入淡出"] {
        assert!(has(&o.changed, want), "otio changed 里没有「{want}」：{:?}", o.changed);
    }
    let b = build(Format::Fcpxml, &p, Path::new("/p"), &mut |_| None);
    assert!(has(&b.left_out, "素材文件读不到"));
    assert!(has(&b.changed, "素材大小没读到"));
    assert!(xml(&b.doc).descendants().any(|n| n.has_tag_name("asset")));
}

#[test]
fn odd_frame_rates_snap_and_say_so() {
    let p = fixture(Fps::new(30000, 1000));
    assert!(!built(Format::Premiere, &p).changed.iter().any(|l| l.contains("帧率")));
    let b = built(Format::Premiere, &fixture(Fps::new(25, 2)));
    assert!(b.changed.iter().any(|l| l.contains("帧率 12.500")), "{:?}", b.changed);
}


fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-interchange-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn writes_files_and_never_overwrites() {
    let dir = scratch("write");
    let p = fixture(Fps::new(30, 1));
    let out = free_path(&dir, &p.name, Format::Premiere);
    assert_eq!(out, dir.join("门店宣传 & 新品.xml"));
    let r = export(Format::Premiere, &p, &dir, &out, None).unwrap();
    assert_eq!(r.file, out);
    assert_eq!(r.subtitles.as_deref(), Some(dir.join("门店宣传 & 新品.srt").as_path()));
    assert!(std::fs::read_to_string(&out).unwrap().contains("<xmeml version=\"4\">"));
    let before = std::fs::read(&out).unwrap();
    let err = export(Format::Premiere, &p, &dir, &out, None).unwrap_err();
    assert!(err.message.contains("已经有了"), "{}", err.message);
    assert_eq!(std::fs::read(&out).unwrap(), before);
    let other = dir.join("另一个.xml");
    std::fs::write(dir.join("另一个.srt"), "别人的").unwrap();
    assert!(export(Format::Premiere, &p, &dir, &other, None).is_err());
    assert!(!other.exists());
    assert_eq!(std::fs::read_to_string(dir.join("另一个.srt")).unwrap(), "别人的");
    assert_eq!(free_path(&dir, &p.name, Format::Premiere), dir.join("门店宣传 & 新品 (2).xml"));
    assert_eq!(free_path(&dir, &p.name, Format::Otio), dir.join("门店宣传 & 新品 (2).otio"), "旁边的 .srt 也占着名字");
    assert_eq!(free_path(&dir, &p.name, Format::Fcpxml), dir.join("门店宣传 & 新品.fcpxml"), "FCPXML 不写 .srt，不管它");
    assert!(export(Format::Otio, &p, &dir, &dir.join("x.xml"), None).unwrap_err().message.contains(".otio"));
    let r = export(Format::Fcpxml, &p, &dir, &dir.join("片子.fcpxml"), None).unwrap();
    assert!(r.subtitles.is_none() && !dir.join("片子.srt").exists());
    let mut leftovers: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    leftovers.sort();
    assert_eq!(leftovers, ["另一个.srt", "片子.fcpxml", "门店宣传 & 新品.srt", "门店宣传 & 新品.xml"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn text_becomes_a_final_cut_title_and_is_left_out_elsewhere() {
    let mut p = fixture(Fps::new(30, 1));
    let mut text = Track::new("t9".into(), TrackKind::Text);
    let mut c = Clip::new("x".into(), Source::Text(Box::new(yunxin_core::TextContent { text: "开业大吉".into(), ..Default::default() })), SECOND, 0, SECOND);
    c.visual.transform.y = -540.0;
    c.visual.transform.x = 108.0;
    text.clips.push(c);
    p.tracks.push(text);
    let b = built(Format::Fcpxml, &p);
    let d = xml(&b.doc);
    let title = d.descendants().find(|n| n.has_tag_name("title") && n.attribute("name") == Some("开业大吉")).expect("文字变成字幕条");
    assert_eq!(title.attribute("lane"), Some("3"), "两条画面轨上面是字幕，再上面是文字");
    assert_eq!(title.attribute("duration"), Some("30/30s"));
    let pos = title.descendants().find(|n| n.has_tag_name("adjust-transform")).unwrap().attribute("position");
    assert_eq!(pos, Some("10 50"), "位置按画面高的百分之几，y 朝上");
    assert!(b.changed.iter().any(|l| l.starts_with("文字：用的是 Final Cut 的基本字幕条") && l.contains("文字 5 1.00s")), "{:?}", b.changed);
    assert!(!b.left_out.iter().any(|l| l.contains("文字（标题")));
    let x = built(Format::Premiere, &p);
    assert!(x.left_out.iter().any(|l| l.contains("文字（标题、花字）")), "{:?}", x.left_out);
}

#[test]
fn per_clip_mute_disables_audio_without_hiding_video() {
    let mut p = fixture(Fps::new(30, 1));
    p.tracks[0].clips[0].audio.muted = true;
    p.tracks[2].clips[0].audio.muted = true;
    let otio: Value = serde_json::from_str(&built(Format::Otio, &p).doc).unwrap();
    let tracks = otio["tracks"]["children"].as_array().unwrap();
    assert_eq!(tracks[0]["children"][0]["enabled"], true);
    assert_eq!(tracks[2]["children"][0]["enabled"], false);
    assert_eq!(tracks[3]["children"][0]["enabled"], false);
}
