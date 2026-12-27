use super::*;
use yunxin_core::{Color, CueContent, Id, Speed};

fn add(p: &mut Project, kind: TrackKind, source: Source, start: Us, len: Us) -> &mut Clip {
    let id = p.tracks.len();
    let mut t = Track::new(Id(format!("t{id}")), kind);
    t.clips.push(Clip::new(Id(format!("c{id}")), source, start, 0, len));
    p.tracks.push(t);
    &mut p.tracks.last_mut().unwrap().clips[0]
}

#[test]
fn checks_visible_text_and_used_files_only_without_echoing_sensitive_text() {
    let mut p = Project::default();
    let missing = Source::Image { path: "missing.jpg".into() };
    add(&mut p, TrackKind::Video, missing.clone(), 0, SECOND);
    add(&mut p, TrackKind::Video, missing.clone(), SECOND, SECOND);
    add(&mut p, TrackKind::Video, missing, 2 * SECOND, SECOND).disabled = true;
    let q = CueContent { text: "因该 ¥99 联系 138 0000 0000".into(), second: Some("沪A·12345".into()), ..Default::default() };
    add(&mut p, TrackKind::Caption, Source::Cue(q), SECOND, SECOND).visual.transform.y = 930.0;
    let mut r = Report::default();
    inspect(&mut r, &p, tempfile::tempdir().unwrap().path(), &[], "inspect").unwrap();
    for kind in ["duplicate", "missing", "phone", "price", "typo", "unsafe", "plate"] {
        assert!(r.issues.iter().any(|x| x.kind == kind && x.at == SECOND), "{kind}: {:?}", r.issues);
    }
    let tail: Vec<_> = r.issues.iter().filter(|x| x.at >= 2 * SECOND).map(|x| (x.kind, x.at, x.end)).collect();
    assert_eq!(tail, [("gap", 2 * SECOND, Some(3 * SECOND))]);
    assert!(!serde_json::to_string(&r.issues).unwrap().contains("138"));
}

#[test]
fn real_audio_trim_multitrack_and_solo() {
    let tools = Tools::locate(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let src = "aevalsrc=if(lt(t\\,1)\\,0\\,0.7*sin(2*PI*500*t)):s=48000:d=3";
    assert!(std::process::Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i", src, "-ac", "2"])
        .arg(tmp.path().join("test.wav"))
        .status()
        .unwrap()
        .success());
    let mut p = Project::default();
    for _ in 0..2 {
        let c = add(
            &mut p,
            TrackKind::Audio,
            Source::Audio { path: "test.wav".into(), stream: None, duration: Some(3 * SECOND) },
            SECOND,
            3 * SECOND,
        );
        c.audio.volume = 1.5;
        c.src_in = SECOND;
    }
    let mut r = Report::default();
    audio(&mut r, &p, tmp.path(), &tools, "checkmix", &|_| {}).unwrap();
    assert!(r.issues.iter().any(|x| x.kind == "silence" && x.end == Some(SECOND)));
    assert!(r.issues.iter().any(|x| x.kind == "clipping" && x.at == SECOND));
    p.tracks[1].solo = true;
    p.tracks[1].clips[0].speed = Speed::Constant(2.0);
    let mut r = Report::default();
    audio(&mut r, &p, tmp.path(), &tools, "checksolo", &|_| {}).unwrap();
    assert!(!r.issues.iter().any(|x| x.kind == "clipping" || x.kind == "audioFailed"));
    assert!(r.issues.iter().any(|x| x.kind == "silence" && x.at == 2 * SECOND));
}

#[test]
fn bounded_windows_and_cancellation() {
    let mut p = Project::default();
    let c = add(&mut p, TrackKind::Video, Source::Video { path: "long.mov".into(), duration: None }, 0, 7200 * SECOND);
    c.src_in = SECOND;
    let q = audio_window(&p, 60 * SECOND, 90 * SECOND).unwrap();
    let clip = &q.tracks[0].clips[0];
    assert_eq!((clip.start, clip.src_in, clip.src_out), (60 * SECOND, 61 * SECOND, 91 * SECOND));
    assert!(sample_indices(&p).len() <= 361);
    cancel("stop_here");
    assert_eq!(check("stop_here").unwrap_err().code, "cancelled");
    check("different_run").unwrap();
}

#[test]
fn long_fades_preserve_gain_and_decode_budget() {
    let mut p = Project::default();
    let c = add(&mut p, TrackKind::Video, Source::Video { path: "long.mov".into(), duration: None }, 0, 301 * SECOND);
    c.audio.fade_out = SECOND / 2;
    c.audio.volume = 0.35;
    for start in (0..301).step_by(30) {
        let (a, b) = (start * SECOND, (start + 30).min(301) * SECOND);
        let q = audio_window(&p, a, b).expect("普通淡出不应触发长片解码上限");
        let clip = &q.tracks[0].clips[0];
        assert_eq!((clip.start, clip.src_in, clip.src_out), (a, a, b));
        assert_eq!(clip.audio.fade_out, if start == 300 { SECOND / 2 } else { 0 });
        for at in [a, b - 250_000, b - 1] {
            assert_eq!(yunxin_core::query::volume_at(clip, at), yunxin_core::query::volume_at(&p.tracks[1].clips[0], at));
        }
    }
    let mut complex = p.clone();
    complex.tracks[1].clips[0].audio.denoise = true;
    assert!(audio_window(&complex, 0, 30 * SECOND).is_none());
    p.tracks[1].clips[0].audio.fade_in = 301 * SECOND;
    assert!(audio_window(&p, 0, 30 * SECOND).is_none());
}

#[test]
fn long_fades_crossing_window_edges_match_full_mix() {
    let tools = Tools::locate(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    assert!(std::process::Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "sine=frequency=437:sample_rate=48000:duration=33"])
        .arg(tmp.path().join("wave.wav")).status().unwrap().success());
    let mut p = Project::default();
    let c = add(&mut p, TrackKind::Audio, Source::Audio { path: "wave.wav".into(), duration: Some(33 * SECOND), stream: None },
        29_800_008, 32_100_013);
    c.src_in = SECOND + 4;
    c.audio.volume = 0.4;
    c.audio.fade_in = 500_000;
    c.audio.fade_out = 1_500_003;
    let mut whole = yunxin_export::build_mixer(&tools, &p, tmp.path()).unwrap();
    for (from, samples) in [(0, [29_850_000, 29_950_000]), (30, [30_000_000, 59_950_000]), (60, [60_000_000, 60_850_000])] {
        let q = audio_window(&p, from * SECOND, (from + 30) * SECOND).unwrap();
        let mut part = yunxin_export::build_mixer(&tools, &q, tmp.path()).unwrap();
        for at in samples {
            let frame = at * yunxin_export::SAMPLE_RATE as i64 / SECOND;
            let (mut a, mut b) = ([0.0; 4800], [0.0; 4800]);
            whole.render(frame, &mut a);
            part.render(frame, &mut b);
            assert!(a.iter().any(|v| v.abs() > 0.001));
            assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6), "窗口 {from}，时间 {at}");
        }
    }
}

#[test]
fn composite_black_then_white_with_system_vision() {
    let mut p = Project::default();
    add(&mut p, TrackKind::Video, Source::Solid { color: Color::BLACK }, 0, SECOND);
    add(&mut p, TrackKind::Video, Source::Solid { color: Color::WHITE }, SECOND / 2, SECOND / 2);
    let mut r = Report::default();
    frames(&mut r, Arc::new(p), tempfile::tempdir().unwrap().path(), &Tools::locate(None).unwrap(), &[], "composite", &|_| {}).unwrap();
    assert_eq!(r.samples, 4, "{:?}", r.issues);
    assert_eq!(r.issues.iter().filter(|x| x.kind == "black").count(), 1);
    #[cfg(target_os = "macos")]
    assert_eq!(r.vision, 2, "{:?}", r.issues);
}

#[cfg(target_os = "macos")]
#[test]
fn vision_reads_phone_and_plate_from_pixels_and_gives_reference_boxes() {
    let mut engine = TextEngine::new(yunxin_engine::cover::fonts_of(&[]));
    for (text, kind) in [("138 0000 0000", "phone"), ("沪A12345", "plate")] {
        let drawn = engine.draw_text(text, &yunxin_render_text::TextStyle::default(), Fit::default(), &[]);
        let mut fixture = yunxin_render_text::Pixmap::new(drawn.image.width(), drawn.image.height() + 150).unwrap();
        let offset = 4 * fixture.width() as usize * 20;
        fixture.data_mut()[offset..offset + drawn.image.data().len()].copy_from_slice(drawn.image.data());
        for pixel in fixture.data_mut().chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        let mut result = Report::default();
        assert!(vision::inspect(&fixture, SECOND, &mut result));
        let issue = result.issues.iter().find(|x| x.kind == kind).unwrap_or_else(|| panic!("missing {kind}"));
        let [x, y, w, h] = issue.boxes[0];
        assert!(x >= 0.0 && y < 0.5 && w > 0.4 && h > 0.1 && x + w <= 1.01 && y + h <= 1.01);
    }
}

#[test]
fn gaps_consider_upper_tracks_and_missing_audio_is_not_silence() {
    let tools = Tools::locate(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Project::default();
    let white = Source::Solid { color: Color::WHITE };
    add(&mut p, TrackKind::Video, white.clone(), 0, SECOND);
    add(&mut p, TrackKind::Video, white.clone(), SECOND / 2, SECOND);
    add(&mut p, TrackKind::Video, white, 2 * SECOND, SECOND);
    let src = Source::Audio { path: "missing.wav".into(), duration: None, stream: None };
    add(&mut p, TrackKind::Audio, src, 0, 3 * SECOND);
    let mut r = Report::default();
    inspect(&mut r, &p, tmp.path(), &[], "gap").unwrap();
    audio(&mut r, &p, tmp.path(), &tools, "gap", &|_| {}).unwrap();
    let gaps: Vec<_> = r.issues.iter().filter(|x| x.kind == "gap").map(|x| (x.at, x.end)).collect();
    assert_eq!(gaps, [(1_500_000, Some(2 * SECOND))]);
    assert!(r.issues.iter().any(|x| x.kind == "audioFailed"));
    assert!(!r.issues.iter().any(|x| x.kind == "silence"));
}

#[test]
fn quote_comparison_keeps_currency_and_location_without_echoing_amounts() {
    let mut report = Report::default();
    text_flags("售价 1,299.00 元", SECOND, &mut report);
    text_flags("一千二百九十九元", 2 * SECOND, &mut report);
    text_flags("$29", 3 * SECOND, &mut report);
    assert!(!report.issues.iter().any(|i| i.kind == "quoteMismatch"));
    text_flags("报价￥1399", 4 * SECOND, &mut report);
    report.finish();
    let times = report.issues.iter().filter(|i| i.kind == "quoteMismatch").map(|i| i.at).collect::<Vec<_>>();
    assert_eq!(times, [SECOND, 4 * SECOND]);
    assert!(report.issues.iter().any(|i| i.kind == "verifyQuote"));
    let data = serde_json::to_string(&report.issues).unwrap();
    assert!(!data.contains("1399") && !data.contains("1299"));
}

#[test]
fn fullwidth_and_foreign_currency_quotes_are_checked_separately() {
    let mut r = Report::default();
    for (i, value) in ["２８８元起", "￥288.00", "USD 99/day", "＄９９", "EUR 120", "£2.5"].iter().enumerate() {
        text_flags(value, i as Us * SECOND, &mut r);
    }
    assert_eq!(r.issues.iter().filter(|i| i.kind == "price").count(), 6);
    assert!(!r.issues.iter().any(|i| i.kind == "quoteMismatch"));
    text_flags("USD 9.9/day", 6 * SECOND, &mut r);
    r.finish();
    let times = r.issues.iter().filter(|i| i.kind == "quoteMismatch").map(|i| i.at).collect::<Vec<_>>();
    assert_eq!(times, [2 * SECOND, 6 * SECOND]);
}

#[test]
fn batch_quotes_and_rental_rates_are_found_without_a_currency_suffix() {
    for (text, amount) in [
        ("价格是2万。", 20_000.0), ("价格是人民币299。", 299.0), ("人民币299", 299.0),
        ("The price is 299.", 299.0), ("价格是每天199。", 199.0), ("日租价199", 199.0),
        ("每天租金199", 199.0), ("租金199一天", 199.0), ("周租金999", 999.0),
    ] {
        let mut r = Report::default();
        text_flags(text, SECOND, &mut r);
        assert_eq!(r.quotes.get("CNY"), Some(&(amount, SECOND)), "{text}");
        r.finish();
        assert!(r.issues.iter().any(|i| i.kind == "price" && i.at == SECOND), "{text}");
        assert!(r.issues.iter().any(|i| i.kind == "verifyQuote"), "{text}");
    }
    let mut r = Report::default();
    text_flags("日租金199，周租金999", SECOND, &mut r);
    assert_eq!(r.issues.iter().filter(|i| i.kind == "price").count(), 2);
    r.finish();
    assert!(r.issues.iter().any(|i| i.kind == "quoteMismatch" && i.at == SECOND));
    let mut r = Report::default();
    text_flags("2026款，行驶2万公里，7座", 0, &mut r);
    assert!(r.quotes.is_empty());
}

#[test]
fn missing_and_overhanging_captions_are_distinct_and_disabled_cues_are_ignored() {
    let mut p = Project::default();
    add(&mut p, TrackKind::Video, Source::Solid { color: Color::WHITE }, 0, SECOND);
    let cue = Source::Cue(CueContent { text: "报价 1234 元".into(), ..Default::default() });
    add(&mut p, TrackKind::Caption, cue.clone(), SECOND / 2, SECOND).disabled = true;
    add(&mut p, TrackKind::Caption, cue.clone(), 2 * SECOND, SECOND);
    let mut r = Report::default();
    inspect(&mut r, &p, Path::new("."), &[], "past_end").unwrap();
    assert!(r.issues.iter().any(|i| i.kind == "noCaptions"));
    assert!(r.issues.iter().any(|i| i.kind == "captionTail" && i.at == 2 * SECOND));
    assert!(!r.issues.iter().any(|i| i.kind == "price" || i.at == SECOND / 2));
    add(&mut p, TrackKind::Caption, cue, SECOND / 2, SECOND);
    let mut r = Report::default();
    inspect(&mut r, &p, Path::new("."), &[], "partial").unwrap();
    assert!(!r.issues.iter().any(|i| i.kind == "noCaptions"));
    assert!(r.issues.iter().any(|i| i.kind == "captionTail" && i.at == SECOND / 2));
}
