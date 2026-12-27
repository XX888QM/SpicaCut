
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use yunxin_core::model::{CueContent, FaceMask};
use yunxin_core::{Clip, Fps, Project, Reporter, Source, Track, TrackKind, SECOND};
use yunxin_interchange::{build, export, export_with, free_path, media, media_dir, Extras, Facts, Folder, Format, Rate, MANIFEST};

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
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
    fn chance(&mut self, pct: i64) -> bool {
        self.range(0, 99) < pct
    }
}

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

const FPS_LIST: [(u32, u32); 8] = [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (50, 1), (60000, 1001), (60, 1)];

fn rate_of(f: Fps) -> Rate {
    Rate::of_project(f).0
}
fn rnum(r: Rate) -> i128 {
    r.base as i128 * if r.ntsc { 1000 } else { 1 }
}
fn rden(r: Rate) -> i128 {
    if r.ntsc {
        1001
    } else {
        1
    }
}


#[test]
fn frames_is_the_nearest_frame_and_monotonic() {
    for (n, d) in FPS_LIST {
        let r = rate_of(Fps::new(n, d));
        let (num, den) = (rnum(r), rden(r));
        let unit = den * 1_000_000;
        let mut rng = Rng::new(n as u64 * 7 + d as u64);
        let mut cases: Vec<i64> = vec![0, 1, -1, 41_708, 41_709, 41_667, 1_000_000, 3_600_000_000, -1_000_000];
        for k in -50..2000i64 {
            let mid2 = (2 * k + 1) as i128 * unit;
            let us = (mid2 / (2 * num)) as i64;
            cases.extend([us - 1, us, us + 1, (k as i128 * unit / num) as i64]);
        }
        for _ in 0..20_000 {
            cases.push(rng.range(-5_000_000, 40_000_000_000));
        }
        cases.sort_unstable();
        let mut last = i64::MIN;
        for us in cases {
            let f = r.frames(us) as i128;
            let err2 = 2 * (f * unit - us as i128 * num);
            assert!(err2 <= unit && err2 > -unit, "fps={n}/{d} us={us} -> frame {f}（不是最近的一帧）");
            assert!(f >= last as i128 || last == i64::MIN, "fps={n}/{d} us={us} 帧数倒退 {f} < {last}");
            last = f as i64;
        }
    }
}

#[test]
fn convert_between_clocks_is_exact_enough_and_reversible() {
    let rates: Vec<Rate> = FPS_LIST.iter().map(|&(n, d)| rate_of(Fps::new(n, d))).chain([rate_of(Fps::new(48, 1)), rate_of(Fps::new(120, 1))]).collect();
    for &a in &rates {
        for &b in &rates {
            let mut last = i64::MIN;
            for f in -3000..=30_000i64 {
                let g = a.convert(f, b);
                let err2 = 2 * (g as i128 * rnum(a) * rden(b) - f as i128 * rnum(b) * rden(a));
                let unit = rnum(a) * rden(b);
                assert!(err2 <= unit && err2 > -unit, "{a:?}->{b:?} f={f} -> {g}");
                assert!(g >= last, "{a:?}->{b:?} f={f} 倒退");
                last = g;
                if a == b {
                    assert_eq!(g, f, "同一个钟必须原样 {a:?} f={f}");
                }
                if b.fps() >= a.fps() {
                    assert_eq!(b.convert(g, a), f, "{a:?}->{b:?} f={f} 换过去再换回来不是原样");
                }
            }
        }
    }
}

#[test]
fn rate_classification_matches_the_exact_fraction() {
    for n in 2..=240u32 {
        assert_eq!(Rate::of(n as f64), Rate { base: n, ntsc: false }, "整数 {n}");
        assert_eq!(Rate::of(n as f64 * 1000.0 / 1001.0), Rate { base: n, ntsc: true }, "NTSC {n}");
        assert_eq!(Rate::of_project(Fps::new(n * 1000, 1001)), (Rate { base: n, ntsc: true }, true), "草稿 {n}*1000/1001");
        assert_eq!(Rate::of_project(Fps::new(n, 1)), (Rate { base: n, ntsc: false }, true), "草稿 {n}/1");
    }
    for seed in 1..=20_000u64 {
        let mut r = Rng::new(seed);
        let den = *r.pick(&[1u32, 1, 2, 1001, 1001, 1000, 2002, 7, 100]);
        let num = r.range(2 * den as i64, 130_000.max(2 * den as i64)) as u32;
        let f = Fps::new(num, den);
        let (rate, exact) = Rate::of_project(f);
        let oracle = num % den == 0 && num / den >= 1 || (num as i128 * 1001) % (den as i128 * 1000) == 0 && (num as i128 * 1001) / (den as i128 * 1000) >= 1;
        assert!(rate.base >= 1, "seed {seed}: {num}/{den} base=0");
        assert_eq!(exact, oracle, "seed {seed}: {num}/{den} -> {rate:?} exact={exact}");
        if exact {
            assert_eq!(rnum(rate) * den as i128, num as i128 * rden(rate), "seed {seed}: 说对得上，其实不等");
        }
    }
}


fn xml(s: &str) -> Document<'_> {
    Document::parse_with_options(s, ParsingOptions { allow_dtd: true, ..Default::default() }).unwrap_or_else(|e| panic!("XML 不良构：{e}\n{s}"))
}

fn text_of<'a>(n: &Node<'a, 'a>, tag: &str) -> &'a str {
    n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).unwrap_or("")
}

fn frames_of(t: &str, fps: Fps) -> i64 {
    let t = t.strip_suffix('s').unwrap();
    let (a, b) = t.split_once('/').map_or_else(|| (t.parse::<i128>().unwrap(), 1), |(a, b)| (a.parse().unwrap(), b.parse().unwrap()));
    let (n, d) = (a * fps.num as i128, b * fps.den as i128);
    assert_eq!(n % d, 0, "{t} 不是整数帧");
    (n / d) as i64
}

fn long_facts(rate: f64) -> impl FnMut(&Path) -> Option<Facts> {
    move |_| Some(Facts { size: Some((1920, 1080)), duration: Some(36_000 * SECOND), audio: None, fps: Some(rate), alpha: false })
}

#[derive(Clone, Debug)]
struct Spec {
    start: i64,
    len: i64,
    src_in: i64,
}

fn gen_main(r: &mut Rng, fps: Fps) -> (Project, Vec<Spec>) {
    let mut p = Project::new(1920, 1080, fps);
    let n = r.range(1, 6);
    let (mut pos, mut specs) = (0i64, Vec::new());
    for k in 0..n {
        let gap = if r.chance(60) { 0 } else { r.range(0, 2_000_000) };
        let len = match r.range(0, 9) {
            0 => r.range(1, 20_000),
            1 => r.range(20_000, 80_000),
            _ => r.range(100_000, 3_000_000),
        };
        let src_in = r.range(0, 5_000_000);
        let start = pos + gap;
        let c = Clip::new(format!("c{k}").into(), Source::Video { path: "a.mov".into(), duration: None }, start, src_in, src_in + len);
        pos = c.end();
        specs.push(Spec { start, len, src_in });
        p.tracks[0].clips.push(c);
    }
    (p, specs)
}

fn read_otio(doc: &Value) -> Vec<(i64, i64, i64)> {
    let seq = doc["global_start_time"]["rate"].as_f64().unwrap();
    let to_seq = |t: &Value| (t["value"].as_f64().unwrap() / t["rate"].as_f64().unwrap() * seq).round() as i64;
    let mut out = Vec::new();
    let track = &doc["tracks"]["children"][0];
    let mut pos = 0;
    for item in track["children"].as_array().map_or(&[][..], |v| &v[..]) {
        let r = &item["source_range"];
        let dur = to_seq(&r["duration"]);
        match item["OTIO_SCHEMA"].as_str().unwrap() {
            "Gap.1" => pos += dur,
            _ => {
                out.push((pos, to_seq(&r["start_time"]), dur));
                pos += dur;
            }
        }
    }
    out
}

#[test]
fn all_three_formats_agree_on_every_frame() {
    for seed in 1..=1200u64 {
        let mut r = Rng::new(seed);
        let &(n, d) = r.pick(&FPS_LIST);
        let fps = Fps::new(n, d);
        let rate = rate_of(fps);
        let (p, specs) = gen_main(&mut r, fps);
        let tag = format!("seed {seed} fps={n}/{d} specs={specs:?}");
        let want: Vec<(usize, i64, i64, i64)> = specs
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let (a, b) = (rate.frames(s.start), rate.frames(s.start + s.len));
                (b > a).then(|| (i, a, b - a, rate.frames(s.src_in)))
            })
            .collect();
        let mut facts = long_facts(rate.fps());
        let b = build(Format::Premiere, &p, Path::new("/p"), &mut facts);
        let d1 = xml(&b.doc);
        let items: Vec<Node> = d1.descendants().filter(|n| n.has_tag_name("clipitem")).collect();
        assert_eq!(items.len(), want.len(), "{tag}：XML 段数");
        let mut got = Vec::new();
        for (it, &(_, a, len, src)) in items.iter().zip(&want) {
            let v = |t: &str| text_of(it, t).parse::<i64>().unwrap();
            assert_eq!((v("start"), v("end"), v("in"), v("out")), (a, a + len, src, src + len), "{tag}：XML");
            got.push((v("start"), v("end")));
        }
        if want.len() < specs.len() {
            assert!(b.left_out.iter().any(|l| l.contains("太短")), "{tag}：不到一帧的段没进报告 {:?}", b.left_out);
        }
        for (k, &(i, ..)) in want.iter().enumerate().take(want.len().saturating_sub(1)) {
            let j = want[k + 1].0;
            if j == i + 1 && specs[i].start + specs[i].len == specs[j].start {
                assert_eq!(got[k].1, got[k + 1].0, "{tag}：首尾相接的两段刀口差了帧");
            }
        }
        let f = build(Format::Fcpxml, &p, Path::new("/p"), &mut facts);
        let d2 = xml(&f.doc);
        let spine = d2.descendants().find(|n| n.has_tag_name("spine")).unwrap();
        let rfps = Fps::new(rnum(rate) as u32, rden(rate) as u32);
        let clips: Vec<(i64, i64, i64)> = spine
            .children()
            .filter(|n| n.is_element() && n.has_tag_name("clip"))
            .map(|n| (frames_of(n.attribute("offset").unwrap(), rfps), frames_of(n.attribute("duration").unwrap(), rfps), frames_of(n.attribute("start").unwrap(), rfps)))
            .collect();
        assert_eq!(clips, want.iter().map(|&(_, a, l, s)| (a, l, s)).collect::<Vec<_>>(), "{tag}：FCPXML");
        let o = build(Format::Otio, &p, Path::new("/p"), &mut facts);
        let doc: Value = serde_json::from_str(&o.doc).unwrap();
        assert_eq!(read_otio(&doc), want.iter().map(|&(_, a, l, s)| (a, s, l)).collect::<Vec<_>>(), "{tag}：OTIO");
    }
}

#[test]
fn constant_speed_uses_rounded_source_frames() {
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed);
        let &(n, d) = r.pick(&FPS_LIST);
        let fps = Fps::new(n, d);
        let rate = rate_of(fps);
        let speed = *r.pick(&[0.25f64, 0.5, 1.5, 2.0, 3.0, 4.0]);
        let (start, src_in, len) = (r.range(0, 3_000_000), r.range(0, 4_000_000), r.range(200_000, 2_500_000));
        let mut p = Project::new(1920, 1080, fps);
        let mut c = Clip::new("a".into(), Source::Video { path: "a.mov".into(), duration: None }, start, src_in, src_in + len);
        c.speed = yunxin_core::Speed::Constant(speed);
        let tl = c.len();
        p.tracks[0].clips.push(c);
        let (a, e) = (rate.frames(start), rate.frames(start + tl));
        let b = build(Format::Premiere, &p, Path::new("/p"), &mut long_facts(rate.fps()));
        let d1 = xml(&b.doc);
        let it = d1.descendants().find(|n| n.has_tag_name("clipitem")).unwrap();
        let v = |t: &str| text_of(&it, t).parse::<i64>().unwrap();
        let tag = format!("seed {seed} {n}/{d} speed={speed} start={start} src_in={src_in} len={len} tl={tl}");
        assert_eq!(v("start"), a, "{tag}");
        assert_eq!(v("in"), rate.frames(src_in), "{tag}");
        assert_eq!(v("out") - v("in"), ((e - a) as f64 * speed + 0.5).floor() as i64, "{tag}：素材上用的帧数");
    }
}

#[test]
fn speed_changed_clip_ends_on_the_shared_cut() {
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed);
        let &(n, d) = r.pick(&FPS_LIST);
        let fps = Fps::new(n, d);
        let rate = rate_of(fps);
        let speed = *r.pick(&[0.25f64, 0.5, 1.5, 2.0, 3.0, 4.0]);
        let (start, src_in, len) = (r.range(0, 3_000_000), r.range(0, 4_000_000), r.range(200_000, 2_500_000));
        let mut p = Project::new(1920, 1080, fps);
        let mut c = Clip::new("a".into(), Source::Video { path: "a.mov".into(), duration: None }, start, src_in, src_in + len);
        c.speed = yunxin_core::Speed::Constant(speed);
        let end = start + c.len();
        let next = Clip::new("b".into(), Source::Video { path: "a.mov".into(), duration: None }, end, 0, SECOND);
        p.tracks[0].clips.extend([c, next]);
        let b = build(Format::Premiere, &p, Path::new("/p"), &mut long_facts(rate.fps()));
        let d1 = xml(&b.doc);
        let items: Vec<Node> = d1.descendants().filter(|n| n.has_tag_name("clipitem")).collect();
        let v = |n: &Node, t: &str| text_of(n, t).parse::<i64>().unwrap();
        assert_eq!(v(&items[0], "end"), v(&items[1], "start"), "seed {seed} {n}/{d} speed={speed} start={start} len={len}：首尾相接的两段刀口差了帧");
        let want = rate.frames(end) - rate.frames(start);
        let f = build(Format::Fcpxml, &p, Path::new("/p"), &mut long_facts(rate.fps()));
        let doc = xml(&f.doc);
        let first = doc.descendants().find(|n| n.has_tag_name("clip")).unwrap();
        assert_eq!(frames_of(first.attribute("duration").unwrap(), fps), want, "seed {seed}");
        let o = build(Format::Otio, &p, Path::new("/p"), &mut long_facts(rate.fps()));
        let clips = read_otio(&serde_json::from_str(&o.doc).unwrap());
        assert_eq!((clips[0].2, clips[1].0), (want, rate.frames(end)), "seed {seed}");
    }
}

#[test]
fn retimed_span_stops_at_the_probed_media_end() {
    let mut p = Project::new(1920, 1080, Fps::new(30, 1));
    let mut c = Clip::new("a".into(), Source::Video { path: "a.mov".into(), duration: None }, SECOND, SECOND, 5 * SECOND);
    c.speed = yunxin_core::Speed::Constant(0.5);
    p.tracks[0].clips.push(c);
    let b = build(Format::Premiere, &p, Path::new("/p"), &mut |_| Some(Facts { duration: Some(2 * SECOND), size: Some((1920, 1080)), ..Default::default() }));
    let doc = xml(&b.doc);
    let item = doc.descendants().find(|n| n.has_tag_name("clipitem")).unwrap();
    assert_eq!((text_of(&item, "end"), text_of(&item, "out")), ("90", "60"));
    assert!(b.changed.iter().any(|m| m.contains("素材比片段短")));
}


fn pct_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(&b[i + 1..i + 3]).unwrap();
            assert!(h.chars().all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c)), "百分号后不是两位大写十六进制：{s}");
            out.push(u8::from_str_radix(h, 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

const NAME_CHARS: &[&str] = &[
    "a", "B", "9", " ", " ", "中", "文", "素", "材", "&", "<", ">", "\"", "'", "%", "#", "?", "[", "]", "{", "}", "|", "^", "`", "~", "\\", ";", "@", "=", "+", ",", "$", "!", "(", ")", "😀", "é", ".", "-", "_", "：", "%41",
    "&amp;", "]]>", "--",
];

fn gen_name(r: &mut Rng) -> String {
    let n = r.range(1, 10);
    let s: String = (0..n).map(|_| *r.pick(NAME_CHARS)).collect();
    if s.trim().is_empty() { format!("x{s}") } else { s }
}

#[test]
fn media_paths_survive_url_escaping_in_every_format() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let (dir, file) = (gen_name(&mut r), gen_name(&mut r));
        let project_dir = PathBuf::from(format!("/p {dir}"));
        let rel = format!("{}/{file}.mp4", gen_name(&mut r));
        let mut p = Project::new(1280, 720, Fps::new(30, 1));
        p.tracks[0].clips.push(Clip::new("a".into(), Source::Video { path: rel.clone().into(), duration: None }, 0, 0, SECOND));
        let full = project_dir.join(&rel);
        let tag = format!("seed {seed} path={}", full.display());
        let mut facts = long_facts(30.0);
        let x = build(Format::Premiere, &p, &project_dir, &mut facts).doc;
        let d1 = xml(&x);
        let url = d1.descendants().find(|n| n.has_tag_name("pathurl")).and_then(|n| n.text()).unwrap().to_string();
        let rest = url.strip_prefix("file://localhost").unwrap_or_else(|| panic!("{tag}：{url}"));
        assert!(rest.is_ascii() && !rest.contains([' ', '"', '#', '<', '>', '?', '[', ']', '^', '`', '{', '|', '}', '~', '\\']), "{tag}：网址里留着不安全的字符 {url}");
        assert_eq!(pct_decode(rest), full.to_string_lossy().as_bytes(), "{tag}：XML 路径还原不了");
        let f = build(Format::Fcpxml, &p, &project_dir, &mut facts).doc;
        let d2 = xml(&f);
        let src = d2.descendants().find(|n| n.has_tag_name("media-rep")).and_then(|n| n.attribute("src")).unwrap();
        assert_eq!(pct_decode(src.strip_prefix("file://").unwrap()), full.to_string_lossy().as_bytes(), "{tag}：FCPXML 路径还原不了");
        let o = build(Format::Otio, &p, &project_dir, &mut facts).doc;
        let v: Value = serde_json::from_str(&o).unwrap();
        assert_eq!(v["tracks"]["children"][0]["children"][0]["media_references"]["MAIN"]["target_url"], full.to_string_lossy().as_ref(), "{tag}：OTIO 路径");
    }
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}')).collect()
}

#[test]
fn names_round_trip_through_xml_and_fcpxml() {
    let weird: &[&str] = &["\u{1}", "\u{8}", "\u{b}", "\u{1f}", "\t", "\n", "\r", "\u{7f}", "\u{85}", "\u{2028}", "\u{feff}"];
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let mut gen = |r: &mut Rng| -> String {
            let n = r.range(1, 8);
            (0..n).map(|_| if r.chance(30) { r.pick(weird).to_string() } else { r.pick(NAME_CHARS).to_string() }).collect()
        };
        let (pname, cname) = (gen(&mut r), gen(&mut r));
        let shown = if pname.trim().is_empty() { "SpicaCut".to_string() } else { pname.clone() };
        let mut p = Project::new(1280, 720, Fps::new(30, 1));
        p.name = pname.clone();
        let mut c = Clip::new("a".into(), Source::Video { path: "a.mp4".into(), duration: None }, 0, 0, SECOND);
        c.name = cname.clone();
        p.tracks[0].clips.push(c);
        let mut facts = long_facts(30.0);
        let tag = format!("seed {seed} project={pname:?} clip={cname:?}");
        let x = build(Format::Premiere, &p, Path::new("/p"), &mut facts).doc;
        let d1 = xml(&x);
        let it = d1.descendants().find(|n| n.has_tag_name("clipitem")).unwrap();
        let norm = |s: &str| clean(s).replace("\r\n", "\n").replace('\r', "\n");
        assert_eq!(text_of(&it, "name").replace('\r', "\n"), norm(&cname), "{tag}：XML 片段名");
        let seq = d1.descendants().find(|n| n.has_tag_name("sequence")).unwrap();
        assert_eq!(text_of(&seq, "name").replace('\r', "\n"), norm(&shown), "{tag}：XML 工程名");
        let f = build(Format::Fcpxml, &p, Path::new("/p"), &mut facts).doc;
        let d2 = xml(&f);
        let clip = d2.descendants().find(|n| n.has_tag_name("clip")).unwrap();
        assert_eq!(clip.attribute("name").unwrap(), clean(&cname), "{tag}：FCPXML 片段名");
        let ev = d2.descendants().find(|n| n.has_tag_name("event")).unwrap();
        assert_eq!(ev.attribute("name").unwrap(), clean(&shown), "{tag}：FCPXML 事件名");
        let o = build(Format::Otio, &p, Path::new("/p"), &mut facts).doc;
        let v: Value = serde_json::from_str(&o).unwrap();
        assert_eq!(v["tracks"]["children"][0]["children"][0]["name"], cname.as_str(), "{tag}：OTIO 片段名");
    }
}

#[test]
fn xml_non_characters_never_reach_the_document() {
    for bad in ['\u{fffe}', '\u{ffff}'] {
        let mut p = Project::new(1280, 720, Fps::new(30, 1));
        p.name = format!("工程{bad}名");
        let mut c = Clip::new("a".into(), Source::Video { path: "a.mp4".into(), duration: None }, 0, 0, SECOND);
        c.name = format!("片段{bad}");
        p.tracks[0].clips.push(c);
        for format in [Format::Premiere, Format::Fcpxml] {
            let doc = build(format, &p, Path::new("/p"), &mut long_facts(30.0)).doc;
            assert!(Document::parse_with_options(&doc, ParsingOptions { allow_dtd: true, ..Default::default() }).is_ok(), "{format:?} U+{:X} 写进去后 XML 读不进来", bad as u32);
        }
    }
}


fn parse_stamp(s: &str) -> i64 {
    let (hms, ms) = s.split_once(',').unwrap();
    let p: Vec<i64> = hms.split(':').map(|x| x.parse().unwrap()).collect();
    ((p[0] * 60 + p[1]) * 60 + p[2]) * 1000 + ms.parse::<i64>().unwrap()
}

#[test]
fn srt_numbers_are_dense_and_cues_never_overlap() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let mut p = Project::new(1280, 720, Fps::new(30, 1));
        let mut cap = Track::new("t2".into(), TrackKind::Caption);
        let n = r.range(1, 8);
        let mut input: Vec<(i64, i64, String)> = Vec::new();
        for k in 0..n {
            let (start, len) = (r.range(0, 10_000_000), r.range(5_000, 3_000_000));
            let text = if r.chance(10) { "   ".to_string() } else { format!(" 第{k}句 {} ", gen_name(&mut r).replace(['\n', '\r'], "")) };
            if !text.trim().is_empty() {
                input.push((start, start + len, text.trim().to_string()));
            }
            cap.clips.push(Clip::new(format!("q{k}").into(), Source::Cue(CueContent { text, ..Default::default() }), start, 0, len));
        }
        p.tracks.push(cap);
        let b = build(Format::Premiere, &p, Path::new("/p"), &mut long_facts(30.0));
        let srt = b.srt.clone().unwrap_or_default();
        let tag = format!("seed {seed} input={input:?}\nsrt={srt}");
        let mut sorted = input.clone();
        sorted.sort_by_key(|c| c.0);
        let expect: Vec<&(i64, i64, String)> = (0..sorted.len()).filter(|&i| sorted.get(i + 1).is_none_or(|nx| nx.0 > sorted[i].0)).map(|i| &sorted[i]).collect();
        let blocks: Vec<&str> = srt.split("\n\n").filter(|b| !b.trim().is_empty()).collect();
        assert_eq!(blocks.len(), expect.len(), "{tag}：条数");
        let mut prev_end = 0;
        for (i, (blk, want)) in blocks.iter().zip(&expect).enumerate() {
            let lines: Vec<&str> = blk.lines().collect();
            assert_eq!(lines[0], (i + 1).to_string(), "{tag}：编号");
            let (a, e) = lines[1].split_once(" --> ").unwrap();
            let (a, e) = (parse_stamp(a), parse_stamp(e));
            assert!(a >= prev_end - 0 || a >= 0, "{tag}");
            assert!(e >= a, "{tag}：结尾早于开头 {a} {e}");
            assert!((a - (want.0 + 500) / 1000).abs() <= 1, "{tag}：开头时间不对");
            assert_eq!(lines[2..].join("\n"), want.2, "{tag}：文字");
            if i > 0 {
                assert!(a >= prev_end, "{tag}：第 {i} 条开头 {a} 在上一条结尾 {prev_end} 之前（叠着了）");
            }
            prev_end = e;
        }
    }
}


#[test]
fn masked_clips_are_always_reported_with_capped_places() {
    for n in 0..=12i64 {
        for format in [Format::Premiere, Format::Fcpxml, Format::Otio] {
            let mut p = Project::new(1280, 720, Fps::new(30, 1));
            for k in 0..n {
                let mut c = Clip::new(format!("c{k}").into(), Source::Video { path: "a.mp4".into(), duration: None }, k * 2 * SECOND, 0, SECOND);
                c.face_mask = Some(FaceMask { faces: true, ..Default::default() });
                p.tracks[0].clips.push(c);
            }
            let b = build(format, &p, Path::new("/p"), &mut long_facts(30.0));
            let lines: Vec<&String> = b.left_out.iter().filter(|l| l.contains("人脸打码")).collect();
            if n == 0 {
                assert!(lines.is_empty(), "{format:?} 没打码却报了打码");
                continue;
            }
            assert_eq!(lines.len(), 1, "{format:?} n={n}：同一类要归成一行 {:?}", b.left_out);
            let l = lines[0];
            if n <= 5 {
                assert_eq!(l.matches('、').count() as i64, n - 1, "{format:?} n={n}：{l}");
                assert!(!l.contains('等'), "{format:?} n={n}：{l}");
            } else {
                assert_eq!(l.matches('、').count(), 4, "{format:?} n={n}：{l}");
                assert!(l.contains(&format!("等 {n} 处")), "{format:?} n={n}：{l}");
            }
        }
    }
}

#[test]
fn mask_consent_is_off_unless_asked_for() {
    let e = Extras::default();
    assert!(!e.masks_ok && !e.render && !e.collect && !e.stems && !e.timelines && !e.png);
}


fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-nle-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn snapshot(root: &Path) -> BTreeMap<String, (bool, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, (bool, Vec<u8>)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
            let ft = e.file_type().unwrap();
            if ft.is_dir() {
                out.insert(rel, (true, Vec::new()));
                walk(base, &p, out);
            } else {
                out.insert(rel, (false, std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn image_project(names: &[String]) -> Project {
    let mut p = Project::new(320, 568, Fps::new(30, 1));
    p.name = "props".into();
    for (k, n) in names.iter().enumerate() {
        p.tracks[0].clips.push(Clip::new(format!("c{k}").into(), Source::Image { path: n.clone().into() }, k as i64 * SECOND, 0, SECOND));
    }
    p
}

#[test]
fn export_never_overwrites_and_leaves_no_partial_files() {
    let _g = serial();
    for seed in 1..=40u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("noover{seed}"));
        let format = *r.pick(&[Format::Premiere, Format::Fcpxml, Format::Otio]);
        let stem = gen_name(&mut r).replace(['/', '\\', ':'], "_");
        let out = root.join(format!("{stem}.{}", format.ext()));
        std::fs::write(root.join("a.png"), b"png").unwrap();
        let mut p = image_project(&["a.png".to_string()]);
        let mut cap = Track::new("t2".into(), TrackKind::Caption);
        cap.clips.push(Clip::new("q".into(), Source::Cue(CueContent { text: "你好".into(), ..Default::default() }), 0, 0, SECOND));
        p.tracks.push(cap);
        let extras = Extras { collect: r.chance(50), ..Default::default() };
        let tag = format!("seed {seed} out={}", out.display());
        match r.range(0, 2) {
            0 => {
                std::fs::write(&out, b"mine").unwrap();
                let before = snapshot(&root);
                assert!(export_with(format, &p, &root, &out, None, &extras, &Reporter::silent()).is_err(), "{tag}：盖了已有的工程");
                assert_eq!(snapshot(&root), before, "{tag}：出错后文件夹变了");
            }
            1 if format != Format::Fcpxml => {
                std::fs::write(out.with_extension("srt"), b"other").unwrap();
                let before = snapshot(&root);
                assert!(export_with(format, &p, &root, &out, None, &extras, &Reporter::silent()).is_err(), "{tag}：盖了字幕");
                assert_eq!(snapshot(&root), before, "{tag}：字幕冲突后文件夹变了（留了半截）");
            }
            _ => {
                let rep = export_with(format, &p, &root, &out, None, &extras, &Reporter::silent()).unwrap_or_else(|e| panic!("{tag}：{e:?}"));
                assert!(rep.file.exists(), "{tag}");
                let after = snapshot(&root);
                assert!(export_with(format, &p, &root, &out, None, &extras, &Reporter::silent()).is_err(), "{tag}：第二次覆盖了");
                assert_eq!(snapshot(&root), after, "{tag}：第二次出错动了东西");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn wrong_extension_is_refused_and_writes_nothing() {
    let _g = serial();
    let root = scratch("ext");
    let p = image_project(&["a.png".to_string()]);
    for (i, format) in [Format::Premiere, Format::Fcpxml, Format::Otio].into_iter().enumerate() {
        for bad in ["x", "x.txt", "x.xml.bak", "x.otio ", "x.XMLx", "x."] {
            let out = root.join(format!("{i}-{bad}"));
            let wrong = !out.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(format.ext()));
            if wrong {
                assert!(export(format, &p, &root, &out, None).is_err(), "{format:?} {bad}");
            }
        }
        assert!(snapshot(&root).is_empty(), "{format:?}：写了东西 {:?}", snapshot(&root).keys().collect::<Vec<_>>());
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn free_path_is_always_free_and_stays_inside() {
    let _g = serial();
    for seed in 1..=250u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("free{seed}"));
        let format = *r.pick(&[Format::Premiere, Format::Fcpxml, Format::Otio]);
        let raw = *r.pick(&["工程", "a/b", "..", ".", "  ", "", "x\\y", "c:d", "名 字", "a\0b", "../escape", "e (2)"]);
        let stem = format!("{raw}{}", if r.chance(30) { gen_name(&mut r) } else { String::new() });
        let taken = r.range(0, 4);
        for n in 1..=taken {
            let base: String = stem.trim().chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '-' } else { c }).collect();
            let base = if base.is_empty() { "SpicaCut".to_string() } else { base };
            let name = if n == 1 { base.clone() } else { format!("{base} ({n})") };
            match r.range(0, 2) {
                0 => std::fs::write(root.join(format!("{name}.{}", format.ext())), b"x").unwrap(),
                1 => std::fs::write(root.join(format!("{name}.srt")), b"x").unwrap(),
                _ => {
                    let m = root.join(format!("{name} 素材"));
                    std::fs::create_dir_all(&m).unwrap();
                    std::fs::write(m.join("别人的.txt"), b"x").unwrap();
                }
            }
        }
        let got = free_path(&root, &stem, format);
        let tag = format!("seed {seed} stem={stem:?} -> {}", got.display());
        assert_eq!(got.parent(), Some(root.as_path()), "{tag}：跑出文件夹了");
        assert!(!got.exists(), "{tag}：已经存在");
        assert_eq!(got.extension().and_then(|e| e.to_str()), Some(format.ext()), "{tag}");
        assert!(media::usable(&media_dir(&got)), "{tag}：素材文件夹被别人占着");
        if format != Format::Fcpxml {
            assert!(!got.with_extension("srt").exists(), "{tag}：字幕位置被占");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}


fn set_mtime(p: &Path, t: SystemTime) {
    std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
}
fn mtime(p: &Path) -> SystemTime {
    std::fs::metadata(p).unwrap().modified().unwrap()
}
fn t0(k: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000 + k * 7)
}

const SRC_NAMES: &[&str] = &["a.mov", "a (2).mov", "a (3).mov", "noext", "中文 素材.mp4", ".hidden", "a.b.c", "b.png", ".yunxin-media.json"];

fn fill(r: &mut Rng, p: &Path, clock: &mut u64) {
    let n = r.range(0, 120) as usize;
    let bytes: Vec<u8> = (0..n).map(|_| r.next() as u8).collect();
    std::fs::write(p, bytes).unwrap();
    *clock += 1;
    set_mtime(p, t0(*clock));
}

#[test]
fn own_media_folder_is_reused_and_stale_copies_are_refreshed() {
    let _g = serial();
    for seed in 1..=100u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("own{seed}"));
        let dir = root.join("工程 素材");
        let nsub = r.range(1, 4) as usize;
        let mut srcs: Vec<PathBuf> = Vec::new();
        let mut clock = 0u64;
        for k in 0..nsub {
            let sub = root.join(format!("s{k}"));
            std::fs::create_dir_all(&sub).unwrap();
            let name = r.pick(SRC_NAMES);
            let p = sub.join(name);
            fill(&mut r, &p, &mut clock);
            srcs.push(p);
        }
        let mut stamps: BTreeMap<PathBuf, (u64, SystemTime)> = BTreeMap::new();
        let mut names: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
        for round in 0..r.range(2, 5) {
            for s in &srcs {
                match r.range(0, 4) {
                    0 => fill(&mut r, s, &mut clock),
                    1 => {
                        clock += 1;
                        set_mtime(s, t0(clock));
                    }
                    _ => {}
                }
            }
            let used: Vec<&PathBuf> = srcs.iter().filter(|_| r.chance(75)).collect();
            let before_files: BTreeMap<String, (bool, Vec<u8>)> = snapshot(&dir);
            let mut f = Folder::open(&dir).unwrap_or_else(|e| panic!("seed {seed} 第 {round} 次：自己的文件夹打不开：{}", e.message));
            let mut placed = BTreeMap::new();
            let (mut want_copied, mut want_reused) = (0, 0);
            let mut stale_names = Vec::new();
            for s in &used {
                let at = f.place_copy(s).unwrap_or_else(|e| panic!("seed {seed} 第 {round} 次 {}：{}", s.display(), e.message)).unwrap();
                let st = (std::fs::metadata(s).unwrap().len(), mtime(s));
                if placed.contains_key(*s) {
                    continue;
                }
                if stamps.get(*s) == Some(&st) {
                    want_reused += 1;
                } else {
                    want_copied += 1;
                    stale_names.push(at.clone());
                }
                placed.insert((*s).clone(), at);
            }
            let reused_mtimes: Vec<(PathBuf, SystemTime)> = placed.iter().filter(|(s, _)| stamps.get(*s) == Some(&(std::fs::metadata(s).unwrap().len(), mtime(s)))).map(|(_, a)| (a.clone(), mtime(a))).collect();
            let tag = format!("seed {seed} 第 {round} 次");
            assert_eq!((f.copied, f.reused), (want_copied, want_reused), "{tag}：新拷/直接用的数目不对");
            f.commit().unwrap_or_else(|e| panic!("{tag}：commit {}", e.message));
            for (s, at) in &placed {
                assert_eq!(at.parent(), Some(dir.as_path()), "{tag}：副本跑出文件夹");
                assert_eq!(std::fs::read(at).unwrap(), std::fs::read(s).unwrap(), "{tag}：{} 的副本不是新素材的样子", s.display());
                if let Some(old) = names.get(s) {
                    assert_eq!(old, at, "{tag}：同一个素材换了名字");
                }
                stamps.insert(s.clone(), (std::fs::metadata(s).unwrap().len(), mtime(s)));
                names.insert(s.clone(), at.clone());
            }
            let mut distinct: Vec<&PathBuf> = placed.values().collect();
            distinct.sort();
            distinct.dedup();
            assert_eq!(distinct.len(), placed.len(), "{tag}：不同素材落到了同一个副本 {placed:?}");
            for (a, t) in reused_mtimes {
                assert_eq!(mtime(&a), t, "{tag}：没变的素材又被重拷了");
            }
            let after = snapshot(&dir);
            for (k, v) in &before_files {
                if v.0 || k == MANIFEST || stale_names.iter().any(|s| s.file_name().unwrap().to_string_lossy() == *k) {
                    continue;
                }
                assert_eq!(after.get(k), Some(v), "{tag}：别的副本 {k} 被动了");
            }
            assert!(after.keys().all(|k| !k.contains(".SpicaCut正在导")), "{tag}：暂存没清掉");
            assert!(media::usable(&dir), "{tag}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn same_name_exports_in_three_formats_share_one_folder() {
    let _g = serial();
    for seed in 1..=30u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("fmt{seed}"));
        let mut names: Vec<String> = Vec::new();
        for k in 0..r.range(1, 4) {
            let n = format!("{k}-{}.png", gen_name(&mut r).replace(['/', '\\', ':'], "_"));
            let mut c = 0;
            fill(&mut r, &root.join(&n), &mut c);
            names.push(n);
        }
        let p = image_project(&names);
        let extras = Extras { collect: true, ..Default::default() };
        let mut sequence = vec![Format::Premiere, Format::Fcpxml, Format::Otio, Format::Premiere];
        if r.chance(50) {
            sequence.reverse();
        }
        for (i, format) in sequence.into_iter().enumerate() {
            let out = root.join(format!("同名.{}", format.ext()));
            let rep = export_with(format, &p, &root, &out, None, &extras, &Reporter::silent()).unwrap_or_else(|e| panic!("seed {seed} 第 {i} 次 {format:?}：{}", e.message));
            let m = rep.media.clone().unwrap();
            let files: Vec<(String, Vec<u8>)> = snapshot(&m).into_iter().filter(|(k, _)| k != MANIFEST).map(|(k, v)| (k, v.1)).collect();
            assert_eq!(files.len(), names.len(), "seed {seed} 第 {i} 次 {format:?}：素材份数 {files:?}");
            for n in &names {
                let want = std::fs::read(root.join(n)).unwrap();
                assert!(files.iter().any(|f| f.1 == want && f.0 == *n), "seed {seed} 第 {i} 次：{n} 的副本不对");
            }
            std::fs::remove_file(&out).unwrap();
            let _ = std::fs::remove_file(out.with_extension("srt"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn foreign_content_is_never_touched_and_failed_or_stopped_leaves_no_trace() {
    let _g = serial();
    for seed in 1..=150u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("foreign{seed}"));
        let dir = root.join("素材");
        let mut clock = 0u64;
        let src = root.join("src.mov");
        fill(&mut r, &src, &mut clock);
        let tag = format!("seed {seed}");
        match r.range(0, 4) {
            0 => {
                std::fs::create_dir_all(&dir).unwrap();
                for k in 0..r.range(1, 3) {
                    std::fs::write(dir.join(format!("别人{k}.txt")), [k as u8; 5]).unwrap();
                }
                let before = snapshot(&root);
                assert!(!media::usable(&dir), "{tag}");
                assert!(Folder::open(&dir).is_err(), "{tag}：打开了别人的文件夹");
                assert_eq!(snapshot(&root), before, "{tag}");
            }
            1 => {
                std::fs::create_dir_all(&dir).unwrap();
                let key = *r.pick(&["../evil", "a/b", "", ".", "..", MANIFEST]);
                let body = format!(r#"{{"app":"SpicaCut","files":{{"{key}":{{"kind":"drawn","clip":"x","size":0,"mtime":0}}}}}}"#);
                std::fs::write(dir.join(MANIFEST), body).unwrap();
                let before = snapshot(&root);
                assert!(!media::usable(&dir), "{tag}：认了伪造的清单 key={key:?}");
                assert!(Folder::open(&dir).is_err(), "{tag}：打开了伪造清单的文件夹 key={key:?}");
                assert_eq!(snapshot(&root), before, "{tag}");
            }
            2 => {
                std::fs::create_dir_all(&dir).unwrap();
                let mut f = Folder::open(&dir).unwrap();
                f.commit().unwrap();
                let same = r.chance(40);
                let content = if same { std::fs::read(&src).unwrap() } else { vec![9u8; r.range(0, 50) as usize + 1] };
                let differs = content != std::fs::read(&src).unwrap();
                std::fs::write(dir.join("src.mov"), &content).unwrap();
                let before = snapshot(&root);
                let mut f = Folder::open(&dir).unwrap();
                let res = f.place_copy(&src);
                if differs {
                    assert!(res.is_err(), "{tag}：盖了别人的同名文件");
                } else {
                    assert_eq!(res.unwrap().unwrap(), dir.join("src.mov"), "{tag}：一样的同名文件应当照用");
                }
                f.abort();
                assert_eq!(snapshot(&root), before, "{tag}：abort 以后树变了");
            }
            3 => {
                let mut f = Folder::open(&dir).unwrap();
                f.place_copy(&src).unwrap();
                let tmp = f.place_drawn("clip-1", &dir.join("透明 clip-1.mov")).unwrap();
                std::fs::write(tmp, b"drawn").unwrap();
                f.abort();
                assert!(!dir.exists(), "{tag}：新建的文件夹没删");
                assert_eq!(snapshot(&root).keys().cloned().collect::<Vec<_>>(), vec!["src.mov".to_string()], "{tag}");
            }
            _ => {
                let mut f = Folder::open(&dir).unwrap();
                f.place_copy(&src).unwrap();
                let tmp = f.place_drawn("clip-1", &dir.join("透明 clip-1.mov")).unwrap();
                std::fs::write(tmp, b"drawn v1").unwrap();
                f.commit().unwrap();
                let src2 = root.join("src2.mov");
                fill(&mut r, &src2, &mut clock);
                fill(&mut r, &src, &mut clock);
                let mut f = Folder::open(&dir).unwrap();
                f.place_copy(&src).unwrap();
                f.place_copy(&src2).unwrap();
                let tmp = f.place_drawn("clip-1", &dir.join("透明 clip-1.mov")).unwrap();
                std::fs::write(tmp, b"drawn v2").unwrap();
                let tmp2 = f.place_drawn("clip-2", &dir.join("透明 clip-2.mov")).unwrap();
                std::fs::write(tmp2, b"drawn 2").unwrap();
                std::fs::write(dir.join("透明 clip-2.mov"), b"someone else").unwrap();
                let before = snapshot(&root);
                let res = f.commit();
                assert!(res.is_err(), "{tag}：目标被别人占了还提交成功");
                let after = snapshot(&root);
                let strip = |m: &BTreeMap<String, (bool, Vec<u8>)>| m.iter().filter(|(k, _)| !k.contains(".SpicaCut正在导")).map(|(k, v)| (k.clone(), v.clone())).collect::<BTreeMap<_, _>>();
                assert_eq!(strip(&after), strip(&before), "{tag}：commit 失败后没有回到原样");
                assert!(after.keys().all(|k| !k.contains(".SpicaCut正在导")), "{tag}：留下了暂存");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn placements_stay_inside_the_folder_and_never_hit_the_manifest() {
    let _g = serial();
    for seed in 1..=120u64 {
        let mut r = Rng::new(seed);
        let root = scratch(&format!("inside{seed}"));
        let dir = root.join("素材");
        let mut clock = 0u64;
        let src = root.join(MANIFEST);
        fill(&mut r, &src, &mut clock);
        let mut f = Folder::open(&dir).unwrap();
        let at = f.place_copy(&src).unwrap().unwrap();
        assert_eq!(at.parent(), Some(dir.as_path()));
        assert_ne!(at.file_name().unwrap(), MANIFEST, "seed {seed}：副本占了清单的名字");
        for bad in [dir.join("sub").join("x.mov"), root.join("x.mov"), dir.join("..").join("x.mov"), dir.join(MANIFEST), dir.clone(), PathBuf::from("/x.mov")] {
            assert!(f.place_drawn("c", &bad).is_err(), "seed {seed}：收了不在文件夹正下面的位置 {}", bad.display());
        }
        let ok = f.place_drawn("c", &dir.join("透明 c.mov")).unwrap();
        assert!(ok.starts_with(&dir) && ok.parent() != Some(dir.as_path()), "seed {seed}：暂存位置应在文件夹的藏起来的暂存目录里 {}", ok.display());
        assert!(f.place_drawn("c", &dir.join("透明 c.mov")).is_err(), "seed {seed}：同一个名字这次派了两次");
        std::fs::write(&ok, b"x").unwrap();
        f.commit().unwrap();
        assert!(media::usable(&dir), "seed {seed}：清单被破坏");
        assert_eq!(std::fs::read(dir.join("透明 c.mov")).unwrap(), b"x");
        assert_eq!(std::fs::read(&at).unwrap(), std::fs::read(&src).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn second_open_is_refused_while_the_first_is_alive() {
    let _g = serial();
    let root = scratch("lock");
    let dir = root.join("素材");
    let first = Folder::open(&dir).unwrap();
    first.commit().unwrap();
    assert!(media::usable(&dir));
    let a = Folder::open(&dir).unwrap();
    let before = snapshot(&root);
    assert!(Folder::open(&dir).is_err(), "第一个还开着，第二个不该能开（清单已在，只剩锁挡着）");
    assert_eq!(snapshot(&root), before);
    a.abort();
    assert!(dir.exists());
    let b = Folder::open(&dir).unwrap();
    b.commit().unwrap();
    assert!(media::usable(&dir));
    let _ = std::fs::remove_dir_all(&root);
}
