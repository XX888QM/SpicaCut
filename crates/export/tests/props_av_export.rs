
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::Project;
use yunxin_export::*;


struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn range(&mut self, a: i64, b: i64) -> i64 {
        a + self.below((b - a + 1) as u64) as i64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize].clone()
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

const S: i64 = 1_000_000;
const CODECS: [Codec; 7] = [Codec::H264, Codec::Hevc, Codec::ProRes4444, Codec::HevcAlpha, Codec::Vp9, Codec::ProRes422Hq, Codec::Png];
const CONTAINERS: [Container; 4] = [Container::Mp4, Container::Mov, Container::Webm, Container::Zip];
const RESOLUTIONS: [Resolution; 5] = [Resolution::P480, Resolution::P720, Resolution::P1080, Resolution::K2, Resolution::K4];

fn tools() -> Tools {
    Tools::locate(None).expect("要装 ffmpeg（YUNXIN_FFMPEG_DIR 指过去）")
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-av-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn project(stage: (u32, u32), fps: (u32, u32), tracks: Value) -> Project {
    Project::from_json(&json!({"version":1,"stage":{"width":stage.0,"height":stage.1,"fps":{"num":fps.0,"den":fps.1}},"tracks":tracks}).to_string())
        .unwrap_or_else(|e| panic!("草稿不对：{}", e.message))
}


#[test]
fn settings_check_accepts_exactly_the_documented_space() {
    let base = || {
        let mut v = VideoSettings::preset(Resolution::P1080, 9, 16, 30);
        (v.width, v.height) = (1080, 1920);
        v
    };
    let side_ok = |x: u32| (64..=8192).contains(&x) && x % 2 == 0;
    let mut cases = 0u64;
    for x in 0..=8300u32 {
        let mut v = base();
        v.width = x;
        assert_eq!(v.check().is_ok(), side_ok(x), "宽 {x}");
        let mut v = base();
        v.height = x;
        assert_eq!(v.check().is_ok(), side_ok(x), "高 {x}");
        cases += 2;
    }
    for (den, top) in [(1u32, 130u32), (1001, 130_000), (0, 130)] {
        for num in 0..=top {
            let mut v = base();
            v.fps = Fps::new(num, den);
            let f = num as f64 / den as f64;
            let want = num > 0 && den > 0 && (1.0..=120.0).contains(&f);
            assert_eq!(v.check().is_ok(), want, "帧率 {num}/{den}");
            cases += 1;
        }
    }
    for codec in CODECS {
        for container in CONTAINERS {
            let mut v = base();
            (v.codec, v.container) = (codec, container);
            let fits = match codec {
                Codec::H264 | Codec::Hevc => matches!(container, Container::Mp4 | Container::Mov),
                Codec::ProRes4444 | Codec::HevcAlpha | Codec::ProRes422Hq => container == Container::Mov,
                Codec::Vp9 => container == Container::Webm,
                Codec::Png => matches!(container, Container::Zip | Container::Mov),
            };
            let platform = codec != Codec::HevcAlpha || cfg!(target_os = "macos");
            assert_eq!(v.check().is_ok(), fits && platform, "{codec:?} 装进 {container:?}");
            assert_eq!(codec.rgba(), codec.alpha() || codec == Codec::ProRes422Hq);
            cases += 1;
        }
    }
    for k in 0..=400_100u32 {
        for b in [Bitrate::Custom(k), Bitrate::Cap(k)] {
            let mut v = base();
            v.bitrate = b;
            assert_eq!(v.check().is_ok(), (100..=400_000).contains(&k), "{b:?}");
            if v.check().is_ok() {
                assert_eq!(v.bitrate_bps(), k as u64 * 1000);
            }
            cases += 1;
        }
    }
    println!("设置检查穷举 {cases} 组");
}

#[test]
fn presets_are_even_and_keep_the_short_side() {
    let mut cases = 0;
    for res in RESOLUTIONS {
        for aw in 0..=64u32 {
            for ah in 0..=64u32 {
                let v = VideoSettings::preset(res, aw, ah, 30);
                let (w, h) = (v.width, v.height);
                assert!(w % 2 == 0 && h % 2 == 0, "{res:?} {aw}:{ah} → {w}×{h} 不是偶数");
                assert_eq!(w.min(h), res.short_side(), "{res:?} {aw}:{ah} → {w}×{h} 短边不对");
                let (a, b) = (aw.max(1) as f64, ah.max(1) as f64);
                let long_want = res.short_side() as f64 * a.max(b) / a.min(b);
                assert!((w.max(h) as f64 - long_want).abs() <= 1.0, "{res:?} {aw}:{ah} → {w}×{h} 长边应约 {long_want}");
                assert_eq!(w >= h, a > b || (a == b), "{res:?} {aw}:{ah} 横竖反了");
                cases += 1;
            }
        }
    }
    println!("档位尺寸穷举 {cases} 组");
}

#[test]
fn bitrate_levels_are_ordered_and_bounded() {
    let mut cases = 0;
    for res in RESOLUTIONS {
        for (aw, ah) in [(9, 16), (16, 9), (1, 1), (4, 3), (21, 9), (1, 4)] {
            let mut prev = 0u64;
            for fps in 1..=120u32 {
                let rate = |codec: Codec, b: Bitrate| {
                    let mut v = VideoSettings::preset(res, aw, ah, fps);
                    (v.codec, v.bitrate) = (codec, b);
                    v.bitrate_bps()
                };
                for codec in CODECS {
                    let l = [Bitrate::Lower, Bitrate::Recommended, Bitrate::Higher, Bitrate::Master].map(|b| rate(codec, b));
                    assert!(l.windows(2).all(|w| w[0] <= w[1]), "{res:?} {aw}:{ah} {fps} 帧 {codec:?}：{l:?} 档位顺序乱了");
                    assert!(l.iter().all(|&b| (1_000_000..=150_000_000).contains(&b)), "{res:?} {aw}:{ah} {fps} {codec:?}：{l:?} 出界");
                    cases += 1;
                }
                let h264 = rate(Codec::H264, Bitrate::Recommended);
                for c in [Codec::Hevc, Codec::Vp9, Codec::HevcAlpha] {
                    assert!(rate(c, Bitrate::Recommended) <= h264, "{c:?} 比 H.264 还高");
                }
                assert!(h264 >= prev, "{res:?} {aw}:{ah}：帧率 {fps} 的推荐码率 {h264} 比上一档 {prev} 低");
                prev = h264;
            }
        }
    }
    println!("码率档穷举 {cases} 组");
}

#[test]
fn video_settings_from_any_draft_are_sane() {
    let seed = 0xA11CE;
    let mut rng = Rng::new(seed);
    let mut cases = 0;
    for _ in 0..30_000 {
        let sw = rng.pick(&[2u32, 3, 63, 64, 65, 720, 1080, 1081, 1920, 3840, 8192]).max(rng.range(2, 8192) as u32 * rng.below(2) as u32);
        let sh = rng.pick(&[2u32, 3, 64, 1080, 1919, 1920, 2160, 8192]).max(rng.range(2, 8192) as u32 * rng.below(2) as u32);
        let fps = (rng.pick(&[0u32, 1, 24, 30, 60, 120, 121, 240, 24000, 30000, 60000]), rng.pick(&[0u32, 1, 2, 1001, 1000]));
        let p = Project::new(sw, sh, Fps::new(fps.0, fps.1));
        let mut o = ExportOptions::new("x.mp4");
        o.resolution = if rng.chance(0.5) { Some(rng.pick(&RESOLUTIONS)) } else { None };
        o.frame = if rng.chance(0.5) {
            let a = rng.range(1, 400) as u32;
            Some((a, ((a as f64 * rng.range(25, 400) as f64 / 100.0).round() as u32).max(1)))
        } else {
            None
        };
        o.fill = if rng.chance(0.5) { Fill::Cover } else { Fill::Contain };
        o.bitrate = rng.pick(&[Bitrate::Recommended, Bitrate::Cap(5000), Bitrate::Custom(5000)]);
        let input = format!("种子 {seed:#x}：舞台 {sw}×{sh} 帧率 {fps:?} 清晰度 {:?} 比例 {:?} {:?}", o.resolution, o.frame, o.bitrate);
        let v = o.video_settings(&p);
        let f = v.fps.as_f64();
        assert!(v.fps.num > 0 && v.fps.den > 0 && (1.0..=120.0).contains(&f), "{input} → 帧率 {:?}", v.fps);
        let own = fps.0 as f64 / fps.1.max(1) as f64;
        if fps.0 > 0 && fps.1 > 0 && (1.0..=120.0).contains(&own) {
            assert_eq!(v.fps, Fps::new(fps.0, fps.1), "{input}：草稿帧率合法就照用");
        }
        assert!(v.width % 2 == 0 && v.height % 2 == 0 && v.width >= 2 && v.height >= 2, "{input} → {}×{}", v.width, v.height);
        match (o.resolution, o.frame) {
            (None, None) => assert_eq!((v.width, v.height), (sw.max(2) & !1, sh.max(2) & !1), "{input}"),
            (Some(r), _) => assert_eq!(v.width.min(v.height), r.short_side(), "{input}"),
            (None, Some((a, b))) => {
                let want = a as f64 / b as f64;
                let got = v.width as f64 / v.height as f64;
                let tol = 2.0 / v.width.min(v.height) as f64 * want.max(1.0 / want) + 1e-9;
                assert!((got / want - 1.0).abs() <= tol, "{input} → {}×{} 比例 {got} 应为 {want}", v.width, v.height);
            }
        }
        assert_eq!(v.encoder == EncoderChoice::Software, matches!(o.bitrate, Bitrate::Cap(_)), "{input}");
        assert_eq!((v.codec, v.container, v.fill, v.bitrate), (o.codec, o.container, o.fill, o.bitrate));
        cases += 1;
    }
    println!("画面设置随机 {cases} 组");
}

fn renderer_accepts(stage: (u32, u32), out: (u32, u32)) -> bool {
    let (sw, sh) = (stage.0 as f32, stage.1 as f32);
    let k = out.0 as f32 / sw;
    ((out.1 as f32 / sh) - k).abs() <= k * 0.01
}

fn picture_ok(stage: (u32, u32), out: (u32, u32), fill: Fill) -> std::result::Result<(u32, u32), String> {
    let pic = picture_size(stage, out, fill);
    let why = format!("舞台 {stage:?} 成片 {out:?} {fill:?} → 画 {pic:?}");
    if pic.0 == 0 || pic.1 == 0 || pic.0 % 2 != 0 || pic.1 % 2 != 0 {
        return Err(format!("{why} 不是偶数"));
    }
    if pic != out {
        match fill {
            Fill::Contain if pic.0 > out.0 || pic.1 > out.1 => return Err(format!("{why} 留黑边却放不进去")),
            Fill::Cover if pic.0 < out.0 || pic.1 < out.1 => return Err(format!("{why} 铺满却盖不住")),
            _ => {}
        }
    }
    let (sx, sy) = (out.0 as f64 / stage.0 as f64, out.1 as f64 / stage.1 as f64);
    let scale = if fill == Fill::Contain { sx.min(sy) } else { sx.max(sy) };
    let expected = |v| (((v as f64 * scale / 2.0).round() as u32) * 2).max(2);
    let want = if renderer_accepts(stage, out) { out } else { (expected(stage.0), expected(stage.1)) };
    if pic != want || (pic.0 != out.0 && pic.1 != out.1) {
        return Err(format!("{why} 应占 {want:?}"));
    }
    let size = render_size(stage, pic);
    if size.0 < pic.0 || size.1 < pic.1 || size.0 % 2 != 0 || size.1 % 2 != 0 || !renderer_accepts(stage, size) {
        return Err(format!("{why} 渲染画幅 {size:?} 不合要求"));
    }
    Ok(pic)
}

const UI_FRAMES: [(u32, u32); 7] = [(9, 16), (16, 9), (3, 4), (4, 3), (1, 1), (4, 5), (21, 9)];
const UI_STAGES: [(u32, u32); 9] = [(1080, 1920), (1920, 1080), (1080, 1080), (1080, 1350), (1440, 1080), (720, 1280), (1081, 1921), (3840, 2160), (2160, 3840)];

fn gif_out(stage: (u32, u32), frame: Option<(u32, u32)>, long: u32) -> (u32, u32) {
    let mut o = ExportOptions::new("x.gif");
    o.frame = frame;
    let v = o.video_settings(&Project::new(stage.0, stage.1, Fps::new(30, 1)));
    let k = long as f64 / v.width.max(v.height) as f64;
    (((v.width as f64 * k / 2.0).round() as u32 * 2).max(2), ((v.height as f64 * k / 2.0).round() as u32 * 2).max(2))
}

#[test]
fn picture_size_fits_and_passes_the_renderer_check_for_ui_choices() {
    let mut cases = 0;
    for stage in UI_STAGES {
        let p = Project::new(stage.0, stage.1, Fps::new(30, 1));
        for frame in UI_FRAMES.iter().copied().map(Some).chain([None]) {
            for res in RESOLUTIONS.iter().copied().map(Some).chain([None]) {
                for fill in [Fill::Contain, Fill::Cover] {
                    let mut o = ExportOptions::new("x.mp4");
                    (o.frame, o.resolution, o.fill) = (frame, res, fill);
                    let v = o.video_settings(&p);
                    picture_ok(stage, (v.width, v.height), fill).unwrap();
                    cases += 1;
                }
            }
            for long in [320, 480, 640, 800, 1080] {
                for fill in [Fill::Contain, Fill::Cover] {
                    picture_ok(stage, gif_out(stage, frame, long), fill).unwrap();
                    cases += 1;
                }
            }
        }
    }
    println!("界面组合穷举 {cases} 组");
}

#[test]
fn picture_size_passes_the_renderer_check_for_custom_ratios() {
    let mut bad = Vec::new();
    if let Err(e) = picture_ok((1080, 1920), gif_out((1080, 1920), Some((4, 1)), 320), Fill::Contain) {
        bad.push(format!("动图 4:1 长边 320：{e}"));
    }
    if let Err(e) = picture_ok((265, 779), (1106, 3284), Fill::Contain) {
        bad.push(format!("窄 1%：{e}"));
    }
    let seed = 0xB0B;
    let mut rng = Rng::new(seed);
    for i in 0..60_000 {
        let stage = if rng.chance(0.5) { rng.pick(&UI_STAGES) } else { (rng.range(64, 4096) as u32, rng.range(64, 4096) as u32) };
        let a = rng.range(1, 400) as u32;
        let frame = Some((a, ((a as f64 * (0.25 + rng.unit() * 3.75)).round() as u32).clamp(1, 1600)));
        let fill = if rng.chance(0.5) { Fill::Cover } else { Fill::Contain };
        let out = if rng.chance(0.5) {
            let mut o = ExportOptions::new("x.mp4");
            (o.frame, o.resolution, o.fill) = (frame, if rng.chance(0.5) { Some(rng.pick(&RESOLUTIONS)) } else { None }, fill);
            let v = o.video_settings(&Project::new(stage.0, stage.1, Fps::new(30, 1)));
            (v.width, v.height)
        } else {
            gif_out(stage, frame, rng.pick(&[320, 480, 640, 800, 1080]))
        };
        if let Err(e) = picture_ok(stage, out, fill) {
            if bad.len() < 30 {
                bad.push(format!("种子 {seed:#x} 第 {i} 组 比例 {frame:?}：{e}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} 组：\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn parse_frame_never_panics_and_accepts_exactly_1_4_to_4_1() {
    let seed = 0xF4A;
    let mut rng = Rng::new(seed);
    let alphabet: Vec<char> = "0123456789.:- e+NaInf１：\u{0}\u{FFFD}".chars().collect();
    for _ in 0..50_000 {
        let n = rng.below(12) as usize;
        let s: String = (0..n).map(|_| rng.pick(&alphabet)).collect();
        let r = std::panic::catch_unwind(|| parse_frame(&s));
        assert!(r.is_ok(), "种子 {seed:#x}：「{s:?}」panic 了");
        if let Ok(Ok((w, h))) = r {
            assert!(w >= 1 && h >= 1 && (0.24..=4.2).contains(&(w as f64 / h as f64)), "「{s:?}」→ {w}:{h}");
        }
    }
    let mut cases = 0;
    for a in 1..=60u32 {
        for b in 1..=60u32 {
            let ok = (0.25..=4.0).contains(&(a as f64 / b as f64));
            match parse_frame(&format!("{a}:{b}")) {
                Ok(x) => assert!(ok && x == (a * 100, b * 100), "{a}:{b} → {x:?}"),
                Err(_) => assert!(!ok, "{a}:{b} 该收"),
            }
            cases += 1;
        }
    }
    for s in ["0:1", "-1:1", "1:0", "NaN:1", "inf:1", "1:1:1", "", ":", "4.01:1", "1:4.01"] {
        assert!(parse_frame(s).is_err(), "「{s}」该拒");
    }
    assert_eq!(parse_frame(" 2.39 : 1 ").unwrap(), (239, 100));
    println!("比例穷举 {cases} 组 + 随机串 50000 个");
}


#[test]
fn srt_and_vtt_are_well_formed_for_any_cues() {
    let seed = 0x5127;
    let mut rng = Rng::new(seed);
    let words = ["大家好", "", " ", "\n", "\r\n", "a --> b", "-->", "1", "😀", "\t", "  第二行  ", "\n\n\n", "00:00:01,000 --> 00:00:02,000"];
    let stamp = |s: &str, sep: char| -> i64 {
        let (b, l) = (s.as_bytes(), s.len());
        assert!(l >= 12 && b[l - 10] == b':' && b[l - 7] == b':' && b[l - 4] == sep as u8, "时间戳 {s:?}");
        let n = |r: std::ops::Range<usize>| s[r].parse::<i64>().unwrap();
        let hours = s[..s.len() - 10].parse::<i64>().unwrap();
        hours * 3_600_000 + n(s.len() - 9..s.len() - 7) * 60_000 + n(s.len() - 6..s.len() - 4) * 1000 + n(s.len() - 3..s.len())
    };
    for case in 0..3000 {
        let k = rng.below(8) as usize;
        let mut cues: Vec<Cue> = (0..k)
            .map(|_| {
                let start = rng.pick(&[-5_000_000, 0, 499, 500, 1_000_000, 3_723_456_789, 360_000_000_000]) + rng.range(-1000, 5_000_000);
                let end = start + rng.pick(&[-1, 0, 1, 499, 500, 1000, 2_000_000]);
                let text: String = (0..rng.below(4)).map(|_| rng.pick(&words)).collect();
                Cue { start, end, text }
            })
            .collect();
        if rng.chance(0.5) {
            cues.sort_by_key(|c| c.start);
        }
        let sorted = cues.windows(2).all(|w| w[0].start <= w[1].start);
        let valid: Vec<&Cue> = cues.iter().filter(|c| c.end > c.start && c.text.lines().any(|l| !l.trim().is_empty())).collect();
        let input = format!("种子 {seed:#x} 第 {case} 组：{cues:?}");
        for (vtt_mode, text) in [(false, srt(&cues)), (true, vtt(&cues))] {
            let body = if vtt_mode { text.strip_prefix("WEBVTT\n\n").unwrap_or_else(|| panic!("{input}：VTT 没头")) } else { &text };
            let blocks: Vec<&str> = body.split("\n\n").filter(|b| !b.is_empty()).collect();
            assert_eq!(blocks.len(), valid.len(), "{input}：条数不对\n{text}");
            let mut last = i64::MIN;
            for (i, (b, c)) in blocks.iter().zip(&valid).enumerate() {
                let mut lines = b.lines();
                if !vtt_mode {
                    assert_eq!(lines.next(), Some((i + 1).to_string().as_str()), "{input}：序号");
                }
                let times = lines.next().unwrap();
                let (a, z) = times.split_once(" --> ").unwrap_or_else(|| panic!("{input}：时间行 {times:?}"));
                let sep = if vtt_mode { '.' } else { ',' };
                let (a, z) = (stamp(a, sep), stamp(z, sep));
                assert!(a <= z, "{input}：{times}");
                assert_eq!(a, (c.start.max(0) + 500) / 1000, "{input}：开头四舍五入到毫秒");
                if sorted {
                    assert!(a >= last, "{input}：排好的字幕时间戳倒回去了");
                }
                last = a;
                let rest: Vec<&str> = lines.collect();
                assert!(!rest.is_empty() && rest.iter().all(|l| !l.trim().is_empty() && l.trim() == *l), "{input}：正文 {rest:?}");
                if vtt_mode {
                    assert!(rest.iter().all(|l| !l.contains("-->")), "{input}：VTT 正文有 -->");
                }
            }
        }
    }
}

#[test]
fn vtt_text_never_contains_the_cue_arrow() {
    for text in ["--->", "a ----> b", "-->>"] {
        let v = vtt(&[Cue { start: 0, end: 1_000_000, text: text.into() }]);
        let body = v.lines().skip(3).collect::<Vec<_>>().join("\n");
        assert!(!body.contains("-->"), "正文 {text:?} 写成了 {body:?}");
    }
}

fn captioned(rng: &mut Rng, total: i64) -> Project {
    let mut cues = Vec::new();
    let mut at = rng.range(0, 2 * S);
    let mut i = 0;
    while at < total {
        let len = rng.range(100_000, 3 * S).min(total - at);
        cues.push(json!({"id": format!("q{i}"), "start": at, "src_in": 0, "src_out": len, "source": {"type": "cue", "text": format!("第{i}句")}}));
        at += len + rng.range(0, S);
        i += 1;
    }
    project(
        (64, 64),
        (30, 1),
        json!([
            {"id":"v","kind":"video","main":true,"clips":[{"id":"bg","start":0,"src_in":0,"src_out":total,"source":{"type":"solid","color":"#336699"}}]},
            {"id":"c","kind":"caption","clips":cues}
        ]),
    )
}

fn joined_clock_cues(p: &Project, ranges: &[(i64, i64)]) -> Vec<Cue> {
    let q = join_ranges(p, ranges).unwrap();
    let all = project_cues(p);
    let mut want = Vec::new();
    for c in &q.tracks[0].clips {
        for x in all.iter().filter(|x| x.end > c.src_in && x.start < c.src_out) {
            want.push(Cue { start: c.start + x.start.max(c.src_in) - c.src_in, end: c.start + x.end.min(c.src_out) - c.src_in, text: x.text.clone() });
        }
    }
    want
}

fn random_ranges(rng: &mut Rng, total: i64, past_end: bool) -> Vec<(i64, i64)> {
    (0..rng.range(1, 6))
        .map(|_| {
            let a = rng.range(0, total - 1);
            let b = if past_end && rng.chance(0.4) { total + rng.range(1, 5 * S) } else { rng.range(a + 1, total) };
            (a, b)
        })
        .collect()
}

#[test]
fn cues_in_follow_the_joined_clock_when_ranges_stay_inside_the_film() {
    let seed = 0xC0E5;
    let mut rng = Rng::new(seed);
    for case in 0..3000 {
        let total = rng.range(2 * S, 30 * S);
        let p = captioned(&mut rng, total);
        let total = yunxin_core::duration(&p);
        let ranges = random_ranges(&mut rng, total, false);
        assert_eq!(cues_in(&p, &ranges), joined_clock_cues(&p, &ranges), "种子 {seed:#x} 第 {case} 组：片长 {total} 段 {ranges:?}");
    }
}

#[test]
fn cues_in_follow_the_joined_clock_even_when_a_range_runs_past_the_end() {
    let p = project(
        (64, 64),
        (30, 1),
        json!([
            {"id":"v","kind":"video","main":true,"clips":[{"id":"bg","start":0,"src_in":0,"src_out":10 * S,"source":{"type":"solid","color":"#336699"}}]},
            {"id":"c","kind":"caption","clips":[{"id":"q","start":S / 2,"src_in":0,"src_out":S,"source":{"type":"cue","text":"开头"}}]}
        ]),
    );
    let ranges = [(8 * S, 12 * S), (0, 2 * S)];
    assert_eq!(cues_in(&p, &ranges), joined_clock_cues(&p, &ranges), "最小反例");
    let seed = 0xC0E6;
    let mut rng = Rng::new(seed);
    for case in 0..2000 {
        let total = rng.range(2 * S, 30 * S);
        let p = captioned(&mut rng, total);
        let total = yunxin_core::duration(&p);
        let ranges = random_ranges(&mut rng, total, true);
        assert_eq!(cues_in(&p, &ranges), joined_clock_cues(&p, &ranges), "种子 {seed:#x} 第 {case} 组：片长 {total} 段 {ranges:?}");
    }
}


fn sounding(p: &Project) -> BTreeSet<String> {
    p.tracks
        .iter()
        .filter(|t| yunxin_core::query::track_audible(p, t) && matches!(t.kind, yunxin_core::TrackKind::Video | yunxin_core::TrackKind::Audio))
        .flat_map(|t| &t.clips)
        .filter(|c| c.source.has_audio() && !c.disabled && !c.audio.muted && c.audio.volume > 0.0)
        .map(|c| c.id.0.clone())
        .collect()
}

fn random_sound_project(rng: &mut Rng) -> Project {
    let paths = ["sfx/boom.wav", "lib/sfx/a.wav", "music/song.wav", "x/music/b.wav", "voice.wav", "rec/me.wav", "musicx.wav", "sfxy/a.wav", "C:\\lib\\sfx\\c.wav"];
    let mut tracks = vec![json!({"id":"main","kind":"video","main":true,"clips":[]})];
    for i in 0..rng.range(1, 7) {
        let kind = rng.pick(&["audio", "audio", "video", "caption"]);
        let source = match (kind, rng.below(3)) {
            ("caption", _) => json!({"type":"cue","text":"字"}),
            ("video", 0) => json!({"type":"compound","tracks":[{"id":format!("in{i}"),"kind":"audio","clips":[{"id":format!("inner{i}"),"start":0,"src_in":0,"src_out":S,"source":{"type":"audio","path":"voice.wav"}}]}]}),
            ("video", _) => json!({"type":"video","path":"film.mp4","duration":10 * S}),
            _ => json!({"type":"audio","path":rng.pick(&paths)}),
        };
        let clip = json!({"id": format!("c{i}"), "start": 0, "src_in": 0, "src_out": S, "source": source, "disabled": rng.chance(0.15),
            "audio": {"volume": rng.pick(&[0.0, 0.5, 1.0]), "muted": rng.chance(0.15)}});
        tracks.push(json!({"id": format!("t{i}"), "kind": kind, "muted": rng.chance(0.15), "hidden": rng.chance(0.1), "solo": rng.chance(0.1), "clips": [clip]}));
    }
    project((64, 64), (30, 1), Value::Array(tracks))
}

#[test]
fn stems_split_every_audible_clip_into_exactly_one_stem() {
    let seed = 0x57E3;
    let mut rng = Rng::new(seed);
    for case in 0..20_000 {
        let p = random_sound_project(&mut rng);
        let all = sounding(&p);
        let stems = audio_stems(&p);
        let input = format!("种子 {seed:#x} 第 {case} 组：{}", p.to_json());
        let mut seen = BTreeSet::new();
        for (name, q) in &stems {
            let s = sounding(q);
            assert!(!s.is_empty(), "{input}：{name} 轨没声音也出了");
            assert!(s.is_subset(&all), "{input}：{name} 轨让不出声的片段出声了");
            for id in &s {
                assert!(seen.insert(id.clone()), "{input}：{id} 在两轨里都出声");
                let c = p.tracks.iter().flat_map(|t| &t.clips).find(|c| &c.id.0 == id).unwrap();
                assert_eq!(stem_of(c), *name, "{input}：{id} 归错轨");
                let want = match &c.source {
                    yunxin_core::Source::Audio { path, .. } => {
                        let q = path.replace('\\', "/");
                        if q.contains("/sfx/") || q.starts_with("sfx/") {
                            "音效"
                        } else if q.contains("/music/") || q.starts_with("music/") {
                            "配乐"
                        } else {
                            "人声"
                        }
                    }
                    _ => "原片声",
                };
                assert_eq!(*name, want, "{input}：{id} 应归 {want}");
            }
        }
        assert_eq!(seen, all, "{input}：有出声的片段哪轨都不在");
        let order: Vec<usize> = stems.iter().map(|(n, _)| STEMS.iter().position(|s| s == n).unwrap()).collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{input}：分轨顺序 {order:?}");
    }
}


#[test]
fn lock_export_parts_only_accepts_pure_part_folders() {
    let seed = 0x10C4;
    let mut rng = Rng::new(seed);
    let root = dir("locks");
    let good_sig = "yunxin-export 1\nVideoSettings { width: 64 }\nframes=10\naudio=None\nencoder=x\nkey=k\n";
    let fixed = ["signature.txt", "list.txt", "audio.m4a", "audio.webm", "audio.f32", "audio.audio-part", "result.part"];
    for case in 0..2000 {
        let d = root.join(format!("{case}.yx-parts"));
        std::fs::create_dir(&d).unwrap();
        let mut ok = true;
        let sig = rng.pick(&[good_sig, good_sig, good_sig, "", "old", "yunxin-export 1\nVideoSettings {\nframes=1\n", "yunxin-export 2\nVideoSettings {\nframes=1\nkey=\n"]);
        let sig_ok = sig.starts_with("yunxin-export 1\nVideoSettings {") && sig.contains("\nframes=") && sig.contains("\nkey=");
        if rng.chance(0.9) {
            std::fs::write(d.join("signature.txt"), sig).unwrap();
            ok &= sig_ok;
        } else {
            ok = false;
        }
        let mut names = Vec::new();
        for _ in 0..rng.below(6) {
            let digits = rng.pick(&[8usize, 9, 9, 10]);
            let num: String = (0..digits).map(|_| char::from(b'0' + rng.below(10) as u8)).collect();
            let name = match rng.below(10) {
                0 => rng.pick(&fixed).to_string(),
                1 => format!("c{num}.MOV"),
                2 => format!("c{num}.mov.part"),
                3 => rng.pick(&["照片.jpg", ".DS_Store", "c.mov", "C000000000.mov", "c00000000a.mp4", "signature.txt.bak", "c０００００００００.mp4"]).to_string(),
                _ => format!("c{num}.{}", rng.pick(&["mov", "mp4", "webm", "part"])),
            };
            if names.contains(&name) || name == "signature.txt" {
                continue;
            }
            let pure = fixed.contains(&name.as_str())
                || name.strip_prefix('c').and_then(|r| r.split_once('.')).is_some_and(|(n, e)| n.len() >= 9 && n.bytes().all(|b| b.is_ascii_digit()) && matches!(e, "mov" | "mp4" | "webm" | "part"));
            match rng.below(12) {
                0 => {
                    std::fs::create_dir(d.join(&name)).unwrap();
                    ok = false;
                }
                1 => {
                    std::os::unix::fs::symlink(root.join("elsewhere"), d.join(&name)).unwrap();
                    ok = false;
                }
                2 => {
                    std::fs::write(root.join(format!("{case}-{name}")), b"x").unwrap();
                    std::fs::hard_link(root.join(format!("{case}-{name}")), d.join(&name)).unwrap();
                    ok = false;
                }
                _ => {
                    std::fs::write(d.join(&name), b"x").unwrap();
                    ok &= pure;
                }
            }
            names.push(name);
        }
        let input = format!("种子 {seed:#x} 第 {case} 组：签名 {sig:?} 文件 {names:?}");
        let got = lock_export_parts(&d);
        assert_eq!(got.is_some(), ok, "{input}");
        if got.is_some() {
            assert!(lock_export_parts(&d).is_none(), "{input}：锁着的还认");
            let link = root.join(format!("{case}.link"));
            std::os::unix::fs::symlink(&d, &link).unwrap();
            drop(got);
            assert!(lock_export_parts(&link).is_none(), "{input}：目录是链接也认了");
            let again = (0..100).any(|_| lock_export_parts(&d).is_some() || { std::thread::sleep(std::time::Duration::from_millis(10)); false });
            assert!(again, "{input}：放开锁以后不认了");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn install_new_never_overwrites_and_copies_exactly() {
    let seed = 0x1257;
    let mut rng = Rng::new(seed);
    let d = dir("install");
    for case in 0..1500 {
        let src = d.join(format!("{case}.part"));
        let dst = d.join(format!("{case}-成片 {}.mp4", rng.pick(&["", "😀", "a b", ".."])));
        let body: Vec<u8> = (0..rng.below(5000)).map(|_| rng.next() as u8).collect();
        let src_is_dir = rng.chance(0.1);
        if src_is_dir {
            std::fs::create_dir(&src).unwrap();
        } else {
            std::fs::write(&src, &body).unwrap();
        }
        let old: Vec<u8> = (0..rng.below(50)).map(|_| rng.next() as u8).collect();
        let kind = rng.below(6);
        match kind {
            0 => std::fs::write(&dst, &old).unwrap(),
            1 => std::fs::create_dir(&dst).unwrap(),
            2 => std::os::unix::fs::symlink(&src, &dst).unwrap(),
            3 => std::os::unix::fs::symlink(d.join("没有这个"), &dst).unwrap(),
            _ => {}
        }
        let input = format!("种子 {seed:#x} 第 {case} 组：目标原来是 {kind}，临时文件是目录 {src_is_dir}");
        let r = install_new(&src, &dst);
        match kind {
            0..=3 => {
                if src_is_dir {
                    assert!(r.is_err(), "{input}");
                } else {
                    assert_eq!(r.as_ref().map_err(|e| e.kind()), Err(std::io::ErrorKind::AlreadyExists), "{input}");
                }
                match kind {
                    0 => assert_eq!(std::fs::read(&dst).unwrap(), old, "{input}：原文件被改了"),
                    1 => assert!(dst.is_dir(), "{input}"),
                    _ => assert!(dst.symlink_metadata().unwrap().file_type().is_symlink(), "{input}：链接被换了"),
                }
            }
            _ if src_is_dir => {
                assert!(r.is_err(), "{input}：目录也装上了");
                assert!(dst.symlink_metadata().is_err(), "{input}：留了半截目标");
            }
            _ => {
                r.unwrap_or_else(|e| panic!("{input}：{e}"));
                assert_eq!(std::fs::read(&dst).unwrap(), body, "{input}：内容不一样");
            }
        }
        if !src_is_dir {
            assert_eq!(std::fs::read(&src).unwrap(), body, "{input}：临时文件被动了");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}


#[test]
fn mixer_renders_the_same_in_any_block_split() {
    use yunxin_audio::envelope::{Ease, Key};
    use yunxin_audio::mixer::{Clip, Mixer, Pcm};
    let seed = 0x313C;
    let mut rng = Rng::new(seed);
    for case in 0..400 {
        let mut m = Mixer::new();
        m.master = rng.pick(&[1.0, 0.5, 0.0, 2.0]);
        for _ in 0..rng.range(0, 5) {
            let ch = rng.pick(&[1u16, 2]);
            let n = rng.range(0, 4000) as usize;
            let data: Vec<f32> = (0..n * ch as usize).map(|_| rng.unit() as f32 * 2.0 - 1.0).collect();
            let mut c = Clip::new(Box::new(Pcm { data: data.into(), channels: ch }), rng.range(-2000, 6000), rng.range(0, 500) as usize, rng.range(0, 5000) as usize);
            c.gain = rng.pick(&[1.0, 0.3, 0.0, 1.7]);
            (c.fade_in, c.fade_out) = (rng.range(0, 60_000), rng.range(0, 60_000));
            c.pan = rng.pick(&[0.0, -1.0, 0.4, 1.0]);
            c.muted = rng.chance(0.1);
            let mut t = 0;
            for _ in 0..rng.below(5) {
                t += rng.range(0, 40_000);
                c.keys.push(Key { t, gain: rng.unit() as f32 * 2.0, ease: rng.pick(&[Ease::Linear, Ease::Hold, Ease::EaseInOut]) });
            }
            m.clips.push(c);
        }
        let start = rng.range(-3000, 3000);
        let len = rng.range(1, 9000) as usize;
        let mut whole = vec![0f32; len * 2];
        m.render(start, &mut whole);
        for split in 0..3 {
            let mut got = vec![f32::NAN; len * 2];
            let mut at = 0usize;
            while at < len {
                let n = (rng.range(1, if split == 0 { 7 } else { 4800 }) as usize).min(len - at);
                m.render(start + at as i64, &mut got[at * 2..(at + n) * 2]);
                at += n;
            }
            let diff = whole.iter().zip(&got).position(|(a, b)| a.to_bits() != b.to_bits());
            assert!(diff.is_none(), "种子 {seed:#x} 第 {case} 组第 {split} 种切法：第 {} 个样本不一样（起点 {start}，长 {len}）", diff.unwrap_or(0));
        }
    }
}

#[test]
fn sample_and_microsecond_conversions_round_trip() {
    use yunxin_audio::{frames_of, us_of, RATE};
    for f in -3_000_000i64..=3_000_000 {
        assert_eq!(frames_of(us_of(f, RATE), RATE), f, "第 {f} 个样本");
    }
    let mut rng = Rng::new(0xF5A3);
    for _ in 0..2_000_000 {
        let t = rng.range(-(1 << 40), 1 << 40);
        let back = us_of(frames_of(t, RATE), RATE);
        assert!((back - t).abs() <= 11, "{t} 微秒 → {back}");
    }
}


fn clip_file(t: &Tools, out: &Path, fps: &str, frames: u64, audio: Option<(u64, u64)>, size: u32) {
    let mut c = Command::new(&t.ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size={size}x{size}:rate={fps}")]);
    if let Some((samples, late)) = audio {
        c.args(["-itsoffset", &format!("{:.6}", late as f64 / 48_000.0), "-f", "lavfi", "-i", "sine=f=440:r=48000"]);
        c.args(["-map", "0:v", "-map", "1:a", "-af", &format!("atrim=end_sample={samples}"), "-ac", "2", "-c:a", "pcm_s16le"]);
    }
    c.args(["-vf", &format!("trim=end_frame={frames},setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv")]);
    c.args(["-c:v", "libx264", "-bf", "0", "-pix_fmt", "yuv420p"]);
    let o = c.arg(out).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

fn fps_of(s: &str) -> Fps {
    match s.split_once('/') {
        Some((a, b)) => Fps::new(a.parse().unwrap(), b.parse().unwrap()),
        None => Fps::new(s.parse().unwrap(), 1),
    }
}

fn par<T: Send, R: Send>(items: Vec<T>, threads: usize, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let items: Vec<(usize, T)> = items.into_iter().enumerate().collect();
    let queue = std::sync::Mutex::new(items);
    let out = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let Some((i, x)) = queue.lock().unwrap().pop() else { break };
                let r = f(x);
                out.lock().unwrap().push((i, r));
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

#[test]
fn verify_sync_tolerance_matches_the_rule() {
    let t = tools();
    let d = dir("sync");
    let seed = 0x5A11;
    let mut rng = Rng::new(seed);
    let mut cases = Vec::new();
    cases.push(("60".to_string(), 900u64, 900 * 800 + 898, 0u64));
    while cases.len() < 36 {
        let fps = rng.pick(&["24", "25", "30", "50", "60", "120", "30000/1001", "60000/1001", "12"]);
        let f = fps_of(fps);
        let frames = rng.range(6, 90) as u64;
        let video = frames as f64 * f.den as f64 / f.num as f64;
        let vs = (video * 48_000.0).round() as i64;
        let late = if rng.chance(0.25) { rng.range(0, 4000) as u64 } else { 0 };
        let extra = rng.range(-3000, 3000);
        let samples = (vs + extra - late as i64).max(48) as u64;
        let frame = f.den as f64 / f.num as f64;
        let (ls, ae) = (late as f64 / 48_000.0, (late + samples) as f64 / 48_000.0);
        let lines = [ls - frame, video - ae - frame, ae - video - frame.max(1024.0 / 48_000.0)];
        if lines.iter().any(|x| x.abs() < 0.002) {
            continue;
        }
        cases.push((fps.to_string(), frames, samples, late));
    }
    let results = par(cases.clone(), 6, |(fps, frames, samples, late)| {
        let f = d.join(format!("{}-{frames}-{samples}-{late}.mov", fps.replace('/', "_")));
        clip_file(&t, &f, &fps, frames, Some((samples, late)), 64);
        let bad = verify(&t, &f, &Expect { frames, fps: fps_of(&fps), width: 64, height: 64, audio: true }).unwrap();
        let _ = std::fs::remove_file(&f);
        bad
    });
    for ((fps, frames, samples, late), bad) in cases.iter().zip(results) {
        let f = fps_of(fps);
        let frame = f.den as f64 / f.num as f64;
        let video = *frames as f64 * frame;
        let (as_, ae) = (*late as f64 / 48_000.0, (late + samples) as f64 / 48_000.0);
        let want = as_ > frame || video - ae > frame || ae - video > frame.max(1024.0 / 48_000.0);
        let got = bad.iter().any(|b| b.contains("音画不同步"));
        assert_eq!(got, want, "种子 {seed:#x}：{fps} 帧 {frames} 帧，声音 {samples} 样本晚 {late}：画面 {video:.4} 秒、声音 {as_:.4}–{ae:.4} 秒，报了 {bad:?}");
        assert!(bad.iter().all(|b| b.contains("音画不同步") || b.contains("时长")), "{fps} {frames} {samples} {late}：别的也报了 {bad:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

fn fatal(issue: &str, codec: Codec) -> bool {
    !matches!(issue, "第一帧是黑的" | "最后一帧是黑的") && !(!matches!(codec, Codec::H264 | Codec::Hevc) && issue.starts_with("色彩标记不是 BT.709 限定范围"))
}

#[test]
fn verify_reports_structural_defects_as_fatal_kinds() {
    let t = tools();
    let d = dir("defects");
    let seed = 0xDEF;
    let mut rng = Rng::new(seed);
    let mut cases = Vec::new();
    for i in 0..48 {
        let fps = rng.pick(&["24", "30", "60", "30000/1001"]);
        let frames = rng.range(10, 60) as u64;
        let f = fps_of(fps);
        let samples = (frames as f64 * f.den as f64 / f.num as f64 * 48_000.0).round() as u64;
        let has_audio = rng.chance(0.6);
        let defect = if i < 4 { 0 } else { 1 + (i as i64 - 4) % if has_audio { 6 } else { 5 } };
        let defect = if !has_audio && defect == 4 { 5 } else if has_audio && defect == 5 { 6 } else { defect };
        cases.push((fps, frames, samples, has_audio, defect, [-4i64, -3, -2, -1, 1, 2, 3, 4][i % 8]));
    }
    let results = par(cases.clone(), 6, |(fps, frames, samples, has_audio, defect, k)| {
        let f = d.join(format!("{}-{frames}-{defect}-{has_audio}.mov", fps.replace('/', "_")));
        let audio = has_audio.then_some((if defect == 6 { samples / 2 } else { samples }, 0));
        clip_file(&t, &f, fps, frames, audio, 64);
        let mut e = Expect { frames, fps: fps_of(fps), width: 64, height: 64, audio: has_audio };
        match defect {
            1 => e.frames = (frames as i64 + k) as u64,
            2 => e.width = 96,
            3 => e.fps = if fps == "24" { Fps::new(25, 1) } else { Fps::new(24, 1) },
            4 => e.audio = false,
            5 => e.audio = true,
            _ => {}
        }
        let bad = verify(&t, &f, &e).unwrap();
        let _ = std::fs::remove_file(&f);
        bad
    });
    for (c, bad) in cases.iter().zip(results) {
        let input = format!("种子 {seed:#x}：{c:?} → {bad:?}");
        if c.4 == 0 {
            assert!(bad.is_empty(), "{input}：没毛病的片子报了");
        } else {
            assert!(bad.iter().any(|b| fatal(b, Codec::H264) && fatal(b, Codec::ProRes4444)), "{input}：结构问题没有一条会被拦下");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

struct Failing {
    inner: testkit::Pattern,
    fail: bool,
}

impl FrameProducer for Failing {
    fn format(&self) -> PixelFormat {
        self.inner.format()
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        if self.fail {
            return Err(std::io::Error::other("画不出来"));
        }
        self.inner.frame(i, out)
    }
}

fn listing(d: &Path) -> BTreeSet<String> {
    std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

#[test]
fn cover_failure_keeps_the_old_file_and_leaves_no_temp() {
    let t = tools();
    let d = dir("cover");
    let seed = 0xC07E;
    let mut rng = Rng::new(seed);
    let mut cases = Vec::new();
    for i in 0..30 {
        let ext = rng.pick(&["jpg", "png", "yxbad"]);
        let fail = rng.chance(0.2);
        let old: Option<Vec<u8>> = rng.chance(0.6).then(|| (0..rng.below(300)).map(|_| rng.next() as u8).collect());
        let crop = (rng.range(8, 32) as u32 * 2, rng.range(8, 32) as u32 * 2);
        cases.push((i, ext, fail, old, crop));
    }
    let results = par(cases.clone(), 6, |(i, ext, fail, old, crop)| {
        let sub = d.join(format!("c{i}"));
        std::fs::create_dir(&sub).unwrap();
        let out = sub.join(format!("封面 {i}.{ext}"));
        if let Some(b) = &old {
            std::fs::write(&out, b).unwrap();
        }
        let mut p = Failing { inner: testkit::Pattern { width: 64, height: 64, format: PixelFormat::Nv12 }, fail };
        let r = cover_crop(&t, &mut p, 3, 64, 64, crop, &out);
        let size = r.is_ok().then(|| probe(&t, &out).unwrap().stream("video").map(|v| (v.width, v.height)));
        (r.map_err(|e| e.to_string()), listing(&sub), std::fs::read(&out).ok(), size)
    });
    for (c, (r, names, now, size)) in cases.iter().zip(results) {
        let (i, ext, fail, old, crop) = c;
        let input = format!("种子 {seed:#x}：第 {i} 组 .{ext} 出错 {fail} 原文件 {} 裁 {crop:?} → {r:?} {names:?}", old.is_some());
        let name = format!("封面 {i}.{ext}");
        let should_fail = *fail || *ext == "yxbad";
        assert_eq!(r.is_err(), should_fail, "{input}");
        if should_fail {
            assert_eq!(&now, old, "{input}：原来的文件被动了");
        } else {
            assert_eq!(size, Some(Some(*crop)), "{input}：大小不对");
        }
        let want: BTreeSet<String> = if now.is_some() { [name].into() } else { BTreeSet::new() };
        assert_eq!(names, want, "{input}：留了临时文件");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn cover_crop_gives_exactly_the_requested_odd_size() {
    let t = tools();
    let d = dir("cover-odd");
    let mut bad = Vec::new();
    for crop in [(33u32, 33u32), (17, 64), (64, 41), (63, 63)] {
        let out = d.join(format!("{}x{}.png", crop.0, crop.1));
        let mut p = testkit::Pattern { width: 64, height: 64, format: PixelFormat::Nv12 };
        cover_crop(&t, &mut p, 0, 64, 64, crop, &out).unwrap();
        let v = probe(&t, &out).unwrap().stream("video").map(|v| (v.width, v.height));
        if v != Some(crop) {
            bad.push(format!("要 {crop:?} 出 {v:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(&d);
    assert!(bad.is_empty(), "{bad:?}");
}

struct Counted(std::sync::Arc<std::sync::atomic::AtomicU64>);

impl FrameProducer for Counted {
    fn format(&self) -> PixelFormat {
        PixelFormat::Nv12
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        testkit::Pattern { width: 64, height: 64, format: PixelFormat::Nv12 }.frame(i, out)
    }
}

impl AudioProducer for Counted {
    fn read(&mut self, _: u64, out: &mut [f32]) -> std::io::Result<()> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        out.fill(0.0);
        Ok(())
    }
}

fn is_exists(e: &ExportError) -> bool {
    matches!(e, ExportError::Io(x) if x.kind() == std::io::ErrorKind::AlreadyExists)
}

#[test]
fn existing_targets_are_refused_before_any_work() {
    let t = tools();
    let d = dir("exists");
    let seed = 0xE215;
    let mut rng = Rng::new(seed);
    let solid = project((64, 64), (30, 1), json!([{"id":"v","kind":"video","main":true,"clips":[{"id":"r","start":0,"src_in":0,"src_out":S,"source":{"type":"solid","color":"#ff0000"}}]},
        {"id":"a","kind":"audio","clips":[{"id":"s","start":0,"src_in":0,"src_out":S,"source":{"type":"audio","path":"没有.wav"}}]}]));
    let gpu_ok = yunxin_render::Gpu::new().is_ok();
    for case in 0..60 {
        let sub = d.join(format!("e{case}"));
        std::fs::create_dir(&sub).unwrap();
        let entry = rng.below(if gpu_ok { 9 } else { 7 });
        let ext = ["mp4", "m4a", "mp3", "wav", "gif", "mp4", "zip", "mp4", "gif"][entry as usize];
        let out = sub.join(format!("{} 成片.{ext}", rng.pick(&["新店开业", "😀", "a", ".隐藏"])));
        let kind = rng.below(6);
        let body: Vec<u8> = (0..rng.below(100)).map(|_| rng.next() as u8).collect();
        let elsewhere = sub.join("别处");
        match kind {
            0 => std::fs::write(&out, &body).unwrap(),
            1 => std::fs::create_dir(&out).unwrap(),
            2 => {
                std::fs::create_dir(&out).unwrap();
                std::fs::write(out.join("x"), &body).unwrap();
            }
            3 => {
                std::fs::write(&elsewhere, &body).unwrap();
                std::os::unix::fs::symlink(&elsewhere, &out).unwrap();
            }
            4 => std::os::unix::fs::symlink(sub.join("没有"), &out).unwrap(),
            _ => {
                std::fs::create_dir(&elsewhere).unwrap();
                std::os::unix::fs::symlink(&elsewhere, &out).unwrap();
            }
        }
        let before = listing(&sub);
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let r = Reporter::silent();
        let res: Result<()> = match entry {
            0 | 5 | 6 => {
                let mut v = VideoSettings::preset(Resolution::P480, 1, 1, 30);
                (v.width, v.height) = (64, 64);
                if entry == 6 {
                    (v.codec, v.container) = (Codec::Png, Container::Zip);
                }
                let job = ExportJob { out: out.clone(), video: v, frames: 30, audio: (entry == 0).then(AudioSettings::default), key: "k".into(), workers: 0 };
                let make = || Ok(Box::new(Counted(calls.clone())) as Box<dyn FrameProducer>);
                let mut a = Counted(calls.clone());
                export(&t, &job, &make, if entry == 0 { Some(&mut a as &mut dyn AudioProducer) } else { None }, &r).map(|_| ())
            }
            1..=3 => {
                let f = [AudioFormat::M4a, AudioFormat::Mp3, AudioFormat::Wav][entry as usize - 1];
                export_audio(&t, &mut Counted(calls.clone()), 48_000, f, &AudioSettings::default(), &out, &r)
            }
            4 => gif(&t, &mut Counted(calls.clone()), 64, 64, &GifSettings { from: 0, to: 30, film_fps: 30, fps: 10, width: 32 }, &out, &r),
            7 => export_project_full(&solid, &sub, &ExportOptions::new(&out), &r).map(|_| ()),
            _ => export_gif_with(&solid, &sub, 0, S, &out, &[], &GifOptions::default(), &r),
        };
        let input = format!("种子 {seed:#x} 第 {case} 组：入口 {entry} 原来是 {kind} → {:?}", res.as_ref().err());
        assert!(res.as_ref().is_err_and(is_exists), "{input}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0, "{input}：报错前已经干活了");
        assert_eq!(listing(&sub), before, "{input}：目录里多了东西");
        match kind {
            0 => assert_eq!(std::fs::read(&out).unwrap(), body, "{input}"),
            2 => assert_eq!(std::fs::read(out.join("x")).unwrap(), body, "{input}"),
            3 => assert_eq!(std::fs::read(&elsewhere).unwrap(), body, "{input}"),
            _ => assert!(out.symlink_metadata().is_ok(), "{input}"),
        }
    }
    let out = d.join("e0").join("草稿声音.m4a");
    std::fs::write(&out, b"old").unwrap();
    let e = export_project_audio_with(&solid, &d, AudioFormat::M4a, &out, None, &Reporter::silent()).unwrap_err();
    assert!(is_exists(&e), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

fn tones(t: &Tools, d: &Path) {
    for (f, name) in [(440, "a.wav"), (660, "b.wav")] {
        let ok = Command::new(&t.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("sine=f={f}:r=48000:d=3"), "-ac", "2", "-c:a", "pcm_s16le"])
            .arg(d.join(name))
            .status()
            .unwrap();
        assert!(ok.success());
    }
}

fn random_inner(rng: &mut Rng) -> Value {
    Value::Array(
        (0..rng.range(1, 3))
            .map(|i| {
                let src_in = rng.range(0, S);
                let len = rng.range(S / 5, 3 * S - src_in);
                json!({"id": format!("i{i}"), "kind": "audio", "clips": [{"id": format!("x{i}"), "start": rng.range(0, 3 * S / 2), "src_in": src_in, "src_out": src_in + len,
                    "source": {"type": "audio", "path": rng.pick(&["a.wav", "b.wav"])},
                    "audio": {"volume": rng.pick(&[0.2, 0.5, 0.8, 1.0]), "fade_in": rng.range(0, S / 2), "fade_out": rng.range(0, S / 2)}}]})
            })
            .collect(),
    )
}

fn wrap(tracks: Value, levels: usize, end: i64) -> Value {
    let mut t = tracks;
    for l in 0..levels {
        t = json!([{"id": format!("w{l}"), "kind": "video", "main": l + 1 == levels, "clips": [{"id": format!("k{l}"), "start": 0, "src_in": 0, "src_out": end, "source": {"type": "compound", "tracks": t}}]}]);
    }
    t
}

fn mix(t: &Tools, p: &Project, d: &Path, secs: usize) -> Vec<f32> {
    let mut m = build_mixer(t, p, d).unwrap_or_else(|e| panic!("{e}"));
    let mut out = vec![0f32; secs * 48_000 * 2];
    m.render(0, &mut out);
    out
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

#[test]
fn compound_audio_is_transparent_up_to_eight_levels() {
    let t = tools();
    let d = dir("compound");
    tones(&t, &d);
    let seed = 0xC0B0;
    let mut rng = Rng::new(seed);
    for case in 0..14 {
        let inner = random_inner(&mut rng);
        let mut flat = vec![json!({"id":"m","kind":"video","main":true,"clips":[]})];
        flat.extend(inner.as_array().unwrap().clone());
        let flat_p = project((64, 64), (30, 1), Value::Array(flat));
        let end = yunxin_core::duration(&flat_p);
        let want = mix(&t, &flat_p, &d, 5);
        let levels = rng.range(1, 8) as usize;
        let input = format!("种子 {seed:#x} 第 {case} 组：{levels} 层，里面 {inner}");
        let got = mix(&t, &project((64, 64), (30, 1), wrap(inner.clone(), levels, end)), &d, 5);
        assert!(max_diff(&got, &want) < 1e-4, "{input}：差 {}", max_diff(&got, &want));
        let deep = rng.range(9, 12) as usize;
        let mut m = build_mixer(&t, &project((64, 64), (30, 1), wrap(inner.clone(), deep, end)), &d).unwrap_or_else(|e| panic!("{input}：套 {deep} 层报错 {e}"));
        let mut buf = vec![0f32; 4800];
        m.render(0, &mut buf);
        let a = rng.range(0, end - 1);
        let b = rng.range(a + 1, end);
        let at = rng.range(0, S);
        let cut = json!([{"id":"w","kind":"video","main":true,"clips":[{"id":"k","start":at,"src_in":a,"src_out":b,"source":{"type":"compound","tracks":inner}}]}]);
        let got = mix(&t, &project((64, 64), (30, 1), cut), &d, 5);
        let f = |us: i64| yunxin_audio::frames_of(us, 48_000) as usize;
        let (lo, n, from) = (f(at), f(b - a), f(a));
        let n = n.min(5 * 48_000 - lo);
        assert!(max_diff(&got[2 * lo..2 * (lo + n)], &want[2 * from..2 * (from + n)]) < 1e-4, "{input}：裁 {a}–{b} 放在 {at} 对不上");
        assert!(got[..2 * lo].iter().chain(&got[2 * (lo + n)..]).all(|v| *v == 0.0), "{input}：段外有声音");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn cached_mixer_equals_fresh_mixer() {
    let t = tools();
    let d = dir("cache");
    tones(&t, &d);
    let seed = 0xCAC4E;
    let mut rng = Rng::new(seed);
    let inner = random_inner(&mut rng);
    let mut p = project(
        (64, 64),
        (30, 1),
        json!([{"id":"w","kind":"video","main":true,"clips":[{"id":"k","start":0,"src_in":0,"src_out":2 * S,"source":{"type":"compound","tracks":inner}}]},
            {"id":"t","kind":"audio","clips":[{"id":"top","start":S / 2,"src_in":0,"src_out":2 * S,"source":{"type":"audio","path":"b.wav"}}]}]),
    );
    let mut cache = AudioCache::default();
    let render = |m: &mut yunxin_audio::mixer::Mixer| {
        let mut out = vec![0f32; 5 * 48_000 * 2];
        m.render(0, &mut out);
        out
    };
    render(&mut build_mixer_cached(&t, &p, &d, &mut cache).unwrap());
    for (pick, a) in [(0usize, S / 3), (0, S / 2), (1, S / 4), (1, S / 3), (0, S / 5)] {
        let c = &mut p.tracks[pick].clips[0];
        (c.src_in, c.src_out) = (a, 2 * S);
        let cached = render(&mut build_mixer_cached(&t, &p, &d, &mut cache).unwrap());
        let fresh = render(&mut build_mixer(&t, &p, &d).unwrap());
        assert!(cached.iter().zip(&fresh).all(|(a, b)| a.to_bits() == b.to_bits()), "第 {pick} 条片段入点改到 {a}：缓存的跟现做的不一样，差 {}：{}", max_diff(&cached, &fresh), p.to_json());
    }
    for step in 0..100 {
        let what = rng.below(11);
        let made = cache.made();
        let active = |c: &yunxin_core::Clip| !c.disabled && !c.audio.muted && c.audio.volume > 0.0;
        let pick = rng.below(2) as usize;
        let was = active(&p.tracks[pick].clips[0]);
        {
            let top = &mut p.tracks[pick].clips[0];
            match what {
                0 => top.audio.volume = rng.pick(&[0.0, 0.3, 1.0, 1.5]),
                1 => top.start = rng.range(0, S),
                2 => (top.audio.fade_in, top.audio.fade_out) = (rng.range(0, S / 2), rng.range(0, S / 2)),
                3 => top.src_out = top.src_in + rng.range(S / 4, 2 * S),
                4 => top.audio.muted = rng.chance(0.5),
                5 => top.disabled = rng.chance(0.5),
                9 => {
                    let a = rng.range(0, S / 2);
                    (top.src_in, top.src_out) = (a, a + rng.range(S / 2, 2 * S));
                }
                10 => {
                    let a = rng.range(0, S / 2);
                    (top.src_in, top.src_out) = (a, top.src_out.max(a + S / 4));
                }
                _ => {}
            }
        }
        if (6..=8).contains(&what) {
            let yunxin_core::Source::Compound { tracks } = &mut p.tracks[0].clips[0].source else { unreachable!() };
            let i = rng.below(tracks.len() as u64) as usize;
            let c = &mut tracks[i].clips[0];
            if what == 6 { c.audio.volume = rng.pick(&[0.1, 0.6, 1.0]) } else { c.start = rng.range(0, S) }
        }
        let input = format!("种子 {seed:#x} 第 {step} 步（改法 {what}）：{}", p.to_json());
        let cached = render(&mut build_mixer_cached(&t, &p, &d, &mut cache).unwrap());
        let fresh = render(&mut build_mixer(&t, &p, &d).unwrap());
        assert!(cached.iter().zip(&fresh).all(|(a, b)| a.to_bits() == b.to_bits()), "{input}：缓存的跟现做的不一样，差 {}", max_diff(&cached, &fresh));
        if matches!(what, 0..=2) && was && active(&p.tracks[pick].clips[0]) {
            assert_eq!(cache.made(), made, "{input}：只改音量 / 位置 / 淡入淡出也重做了");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn stem_mixes_add_up_to_the_full_mix() {
    let t = tools();
    let d = dir("stems");
    tones(&t, &d);
    for sub in ["sfx", "music"] {
        std::fs::create_dir_all(d.join(sub)).unwrap();
        std::fs::copy(d.join("a.wav"), d.join(sub).join("a.wav")).unwrap();
    }
    let seed = 0x5737;
    let mut rng = Rng::new(seed);
    for case in 0..10 {
        let mut tracks = vec![json!({"id":"m","kind":"video","main":true,"clips":[]})];
        for i in 0..rng.range(2, 5) {
            let source = if rng.chance(0.25) {
                json!({"type":"compound","tracks":random_inner(&mut rng)})
            } else {
                json!({"type":"audio","path":rng.pick(&["sfx/a.wav", "music/a.wav", "b.wav", "a.wav"])})
            };
            let len = rng.range(S / 2, 2 * S);
            tracks.push(json!({"id": format!("t{i}"), "kind": if source["type"] == "compound" { "video" } else { "audio" }, "muted": rng.chance(0.1),
                "clips": [{"id": format!("c{i}"), "start": rng.range(0, S), "src_in": 0, "src_out": len, "source": source,
                    "audio": {"volume": rng.pick(&[0.0, 0.4, 1.0]), "muted": rng.chance(0.1), "fade_in": rng.range(0, S / 4)}}]}));
        }
        let p = project((64, 64), (30, 1), Value::Array(tracks));
        let full = mix(&t, &p, &d, 4);
        let mut sum = vec![0f32; full.len()];
        for (_, q) in audio_stems(&p) {
            for (s, v) in sum.iter_mut().zip(mix(&t, &q, &d, 4)) {
                *s += v;
            }
        }
        assert!(max_diff(&sum, &full) < 1e-5, "种子 {seed:#x} 第 {case} 组：分轨加起来差 {}：{}", max_diff(&sum, &full), p.to_json());
    }
    let _ = std::fs::remove_dir_all(&d);
}
