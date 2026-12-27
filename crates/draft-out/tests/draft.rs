
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use yunxin_core::model::{CaptionStyle, Shadow, Stroke, TextContent, TextStyle, Transform, Transition, Visual};
use yunxin_core::{AudioProps, Clip, Color, CueContent, Fps, Keyframe, Paint, Project, Prop, Source, Track, TrackKind, SECOND};
use yunxin_draft_out::{build_draft, Facts};

const S: i64 = SECOND;

fn clip(id: &str, source: Source, start: i64, src_in: i64, src_out: i64) -> Clip {
    Clip::new(id.into(), source, start, src_in, src_out)
}
fn video(path: &str) -> Source {
    Source::Video { path: path.into(), duration: Some(10 * S) }
}
fn cue(id: &str, text: &str, start: i64, end: i64) -> Clip {
    clip(id, Source::Cue(CueContent { text: text.into(), ..Default::default() }), start, 0, end - start)
}
fn key(at: i64, value: f64) -> Keyframe {
    Keyframe { at, value, ..Default::default() }
}

fn fixture() -> Project {
    let mut p = Project::new(1920, 1080, Fps::new(30, 1));
    p.name = "Film".into();
    let shot = Clip {
        visual: Visual { transform: Transform { x: 480.0, y: -270.0, scale_x: 0.5, scale_y: 0.5, ..Default::default() }, ..Default::default() },
        audio: AudioProps { volume: 0.5, fade_in: 200_000, fade_out: 500_000, ..Default::default() },
        ..clip("c1", video("a.mp4"), 0, 2 * S, 6 * S)
    };
    let next = Clip { transition: Some(Transition { kind: "dissolve".into(), duration: S / 2 }), ..clip("c2", video("b.mp4"), 4 * S, 0, 4 * S) };
    p.tracks[0].clips = vec![shot, next];
    p.tracks.push(Track { clips: vec![clip("c3", Source::Image { path: "c.png".into() }, S, 0, 2 * S)], ..Track::new("t2".into(), TrackKind::Video) });
    let style = TextStyle {
        size: 108.0,
        weight: 700,
        fill: Paint::Solid(Color([255, 204, 0, 255])),
        strokes: vec![Stroke { color: Color::BLACK, width: 0.05 }],
        shadows: vec![Shadow { color: Color([0, 0, 0, 128]), x: 0.0, y: 0.05, blur: 0.0 }],
        ..Default::default()
    };
    let mut words = Clip {
        visual: Visual { transform: Transform { y: -270.0, ..Default::default() }, ..Default::default() },
        ..clip("c4", Source::Text(Box::new(TextContent { text: "限时特惠".into(), style, ..Default::default() })), S / 2, 0, S)
    };
    words.keyframes.insert(Prop::Opacity, vec![key(0, 0.0), key(S / 2, 1.0)]);
    p.tracks.push(Track { clips: vec![words], ..Track::new("t3".into(), TrackKind::Text) });
    let mut bed = Clip {
        audio: AudioProps { volume: 0.8, fade_in: S, ..Default::default() },
        ..clip("c5", Source::Audio { path: "bed.wav".into(), duration: Some(20 * S), stream: None }, 0, 0, 8 * S)
    };
    bed.keyframes.insert(Prop::Volume, vec![key(S, 1.0), key(2 * S, 0.25)]);
    p.tracks.push(Track { name: "音频 4".into(), clips: vec![bed], ..Track::new("t4".into(), TrackKind::Audio) });
    let look = CaptionStyle {
        text: TextStyle { size: 45.0, weight: 400, strokes: vec![Stroke { color: Color::BLACK, width: 0.08 }], ..Default::default() },
        transform: Transform { y: 432.0, ..Default::default() },
        max_width: Some(0.82),
        ..Default::default()
    };
    let cues = vec![cue("c6", "大家好", S / 2, 2 * S), cue("c7", "欢迎来到星河租车", 2 * S, 4 * S), cue("c8", "  ", 4 * S, 4 * S + S / 2)];
    p.tracks.push(Track { name: "Subtitles".into(), caption_style: Some(look), clips: cues, ..Track::new("t5".into(), TrackKind::Caption) });
    p
}

fn facts(p: &Path) -> Option<Facts> {
    let name = p.file_name()?.to_str()?;
    Some(match name {
        "a.mp4" | "b.mp4" => Facts { size: Some((1920, 1080)), duration: Some(10 * S), audio: true },
        "c.png" => Facts { size: Some((1080, 1080)), duration: None, audio: false },
        "bed.wav" => Facts { size: None, duration: Some(20 * S), audio: true },
        _ => return None,
    })
}

fn draft(p: &Project) -> (Value, Value, yunxin_draft_out::Report) {
    build_draft(p, Path::new("/p"), Path::new("/d/Film"), &mut facts, 1_700_000_000_000)
}

fn normalize(v: &Value) -> Value {
    match v {
        Value::String(s) => {
            let hex = |s: &str| s.chars().all(|c| c.is_ascii_hexdigit());
            let id = (s.len() == 32 && hex(s) && s.to_lowercase() == *s)
                || (s.len() == 36 && s.to_uppercase() == *s && hex(&s.replace('-', "")))
                || (s.len() == 28 && s.ends_with("_0_0") && hex(&s[..24]));
            if id {
                json!("ID")
            } else if s.starts_with("{\"styles\"") {
                normalize(&serde_json::from_str(s).unwrap())
            } else {
                v.clone()
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), normalize(v))).collect()),
        _ => v.clone(),
    }
}

fn diff(a: &Value, b: &Value, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                diff(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), &format!("{path}/{k}"), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                diff(p, q, &format!("{path}/{i}"), out);
            }
        }
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9 => {}
        _ if a == b => {}
        _ => out.push(format!("{path}: 我们 {a} / 现版 {b}")),
    }
}

#[test]
fn same_draft_as_the_current_version_writes() {
    let reference: Value = serde_json::from_str(include_str!("fixtures/reference.json")).unwrap();
    let (info, meta, _) = draft(&fixture());
    let mut out = Vec::new();
    diff(&normalize(&info), &normalize(&reference["info"]), "info", &mut out);
    diff(&normalize(&meta), &normalize(&reference["meta"]), "meta", &mut out);
    let expected = ["info/tracks/2/name: 我们 \"文字 3\" / 现版 \"Text 1\""];
    eprintln!("跟现版不一样的地方（{} 处）：\n{}", out.len(), out.join("\n"));
    let unexpected: Vec<&String> = out.iter().filter(|d| !expected.contains(&d.as_str())).collect();
    assert!(unexpected.is_empty(), "跟现版不一样的地方：\n{}", unexpected.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
}

#[test]
fn golden_structure() {
    let (info, meta, report) = draft(&fixture());
    assert_eq!(info["canvas_config"], json!({ "width": 1920, "height": 1080, "ratio": "original" }));
    assert_eq!(info["fps"], json!(30));
    assert_eq!(info["duration"], json!(8_000_000));
    let tracks = info["tracks"].as_array().unwrap();
    let shape: Vec<(String, i64, usize)> =
        tracks.iter().map(|t| (t["type"].as_str().unwrap().to_string(), t["flag"].as_i64().unwrap(), t["segments"].as_array().unwrap().len())).collect();
    assert_eq!(shape, [("video".into(), 0, 2), ("video".into(), 0, 1), ("text".into(), 0, 1), ("audio".into(), 0, 1), ("text".into(), 1, 2)]);
    for (i, t) in tracks.iter().enumerate() {
        assert!(t["segments"].as_array().unwrap().iter().all(|s| s["render_index"] == json!(i)));
    }

    let shot = &tracks[0]["segments"][0];
    assert_eq!(shot["target_timerange"], json!({ "start": 0, "duration": 4_000_000 }));
    assert_eq!(shot["source_timerange"], json!({ "start": 2_000_000, "duration": 4_000_000 }));
    assert_eq!(shot["clip"]["scale"], json!({ "x": 0.5, "y": 0.5 }));
    assert_eq!(shot["clip"]["transform"], json!({ "x": 0.5, "y": 0.5 }));
    assert_eq!(shot["volume"], json!(0.5));
    let materials = &info["materials"];
    let by_id = |kind: &str, id: &Value| materials[kind].as_array().unwrap().iter().find(|m| &m["id"] == id).cloned();
    let fade = shot["extra_material_refs"].as_array().unwrap().iter().find_map(|r| by_id("audio_fades", r)).unwrap();
    assert_eq!((fade["fade_in_duration"].as_i64(), fade["fade_out_duration"].as_i64()), (Some(200_000), Some(500_000)));
    let a = by_id("videos", &shot["material_id"]).unwrap();
    assert_eq!((a["path"].as_str(), a["type"].as_str(), a["width"].as_i64()), (Some("/p/a.mp4"), Some("video"), Some(1920)));

    let still = &tracks[1]["segments"][0];
    assert_eq!(still["source_timerange"], json!({ "start": 0, "duration": 2_000_000 }));
    assert_eq!(by_id("videos", &still["material_id"]).unwrap()["type"], json!("photo"));
    assert_eq!(still["volume"], json!(0));

    let words = &tracks[2]["segments"][0];
    assert_eq!(words["source_timerange"], Value::Null);
    let keys: Vec<(String, Vec<i64>)> = words["common_keyframes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| (k["property_type"].as_str().unwrap().into(), k["keyframe_list"].as_array().unwrap().iter().map(|p| p["time_offset"].as_i64().unwrap()).collect()))
        .collect();
    assert_eq!(keys, [("KFTypeAlpha".to_string(), vec![0, 500_000])]);
    let text = by_id("texts", &words["material_id"]).unwrap();
    assert_eq!(text["check_flag"], json!(7 | 8 | 32));
    let content: Value = serde_json::from_str(text["content"].as_str().unwrap()).unwrap();
    assert_eq!(content["text"], json!("限时特惠"));
    assert_eq!(content["styles"][0]["range"], json!([0, 4]));
    assert_eq!(content["styles"][0]["size"], json!(14.4));
    assert_eq!(content["styles"][0]["bold"], json!(true));

    let bed = &tracks[3]["segments"][0];
    assert_eq!(bed["volume"], json!(0.8));
    let vol = &bed["common_keyframes"][0];
    assert_eq!(vol["property_type"], json!("KFTypeVolume"));
    let points: Vec<(i64, f64)> =
        vol["keyframe_list"].as_array().unwrap().iter().map(|k| (k["time_offset"].as_i64().unwrap(), k["values"][0].as_f64().unwrap())).collect();
    assert_eq!(points, [(1_000_000, 0.8), (2_000_000, 0.2)]);
    assert_eq!(by_id("audios", &bed["material_id"]).unwrap()["path"], json!("/p/bed.wav"));

    let subs = &tracks[4]["segments"];
    assert_eq!(subs[1]["target_timerange"], json!({ "start": 2_000_000, "duration": 2_000_000 }));
    assert_eq!(subs[0]["clip"]["transform"], json!({ "x": 0, "y": -0.8 }));
    let line = by_id("texts", &subs[0]["material_id"]).unwrap();
    assert_eq!((line["type"].as_str(), line["language"].as_str(), line["recognize_text"].as_str()), (Some("subtitle"), Some("zh-CN"), Some("大家好")));
    assert_eq!(info["config"]["subtitle_taskinfo"][0]["id"], line["recognize_task_id"]);

    for s in tracks.iter().filter(|t| t["type"] != json!("text")).flat_map(|t| t["segments"].as_array().unwrap()) {
        assert!(s["extra_material_refs"].as_array().unwrap().iter().any(|r| by_id("speeds", r).is_some()));
    }
    let library = meta["draft_materials"][0]["value"].as_array().unwrap();
    assert_eq!(library.len(), 4);
    for m in materials["videos"].as_array().unwrap().iter().chain(materials["audios"].as_array().unwrap()) {
        let entry = library.iter().find(|e| e["id"] == m["local_material_id"]).unwrap();
        assert_eq!(entry["file_Path"], m["path"]);
    }
    let kinds: Vec<&str> = library.iter().map(|e| e["metetype"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["video", "video", "photo", "music"]);

    let mut seen = HashSet::new();
    for t in tracks {
        assert!(seen.insert(t["id"].as_str().unwrap().to_string()));
        for s in t["segments"].as_array().unwrap() {
            assert!(seen.insert(s["id"].as_str().unwrap().to_string()));
        }
    }
    assert_eq!(meta["draft_id"], info["id"]);
    assert_eq!(meta["draft_fold_path"], json!("/d/Film"));
    assert_eq!(meta["draft_root_path"], json!("/d"));

    assert_eq!(report.left_out, ["转场（剪映里是直接切过去）：主轨 4.00s"]);
    assert!(report.changed.is_empty(), "{:?}", report.changed);
}

#[test]
fn keyframes_on_the_file_clock() {
    let mut p = Project::new(1920, 1080, Fps::new(30, 1));
    let tone = || Source::Audio { path: "tone.wav".into(), duration: Some(6 * S), stream: None };
    let mut clips = Vec::new();
    for (i, (start, speed)) in [(0, 1.0), (S, 2.0), (2 * S, 0.5)].into_iter().enumerate() {
        let len = (S as f64 * speed) as i64;
        let mut c = Clip { speed: yunxin_core::Speed::Constant(speed), ..clip(&format!("c{i}"), tone(), start, S, S + len) };
        c.keyframes.insert(Prop::Volume, vec![key(S, 0.0), key(S + len / 2, 0.5), key(S + len, 1.0)]);
        clips.push(c);
    }
    p.tracks.push(Track { clips, ..Track::new("t9".into(), TrackKind::Audio) });
    let (info, _, _) = build_draft(&p, Path::new("/p"), Path::new("/d/F"), &mut |_| None, 0);
    let times: Vec<(i64, Vec<i64>)> = info["tracks"][0]["segments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let list = s["common_keyframes"][0]["keyframe_list"].as_array().unwrap();
            (s["source_timerange"]["start"].as_i64().unwrap(), list.iter().map(|k| k["time_offset"].as_i64().unwrap()).collect())
        })
        .collect();
    assert_eq!(
        times,
        [(1_000_000, vec![1_000_000, 1_500_000, 2_000_000]), (1_000_000, vec![1_000_000, 2_000_000, 3_000_000]), (1_000_000, vec![1_000_000, 1_250_000, 1_500_000])]
    );
}

#[test]
fn hidden_muted_and_disabled() {
    let mut p = fixture();
    p.tracks[1].hidden = true;
    p.tracks[0].muted = true;
    p.tracks[3].clips[0].disabled = true;
    p.tracks[4].hidden = true;
    let (info, _, _) = draft(&p);
    let t = &info["tracks"];
    assert_eq!(t[0]["segments"][0]["volume"], json!(0));
    assert_eq!(t[0]["segments"][0]["last_nonzero_volume"], json!(0.5), "剪映里一点就能把声音打开");
    assert_eq!(t[1]["segments"][0]["visible"], json!(false));
    assert_eq!(t[3]["segments"][0]["volume"], json!(0));
    assert_eq!((t[4]["attribute"].as_i64(), t[4]["segments"][0]["visible"].as_bool()), (Some(1), Some(false)));
    let mut q = fixture();
    q.tracks[3].muted = true;
    let (info, _, _) = draft(&q);
    assert_eq!((info["tracks"][3]["attribute"].as_i64(), info["tracks"][3]["segments"][0]["volume"].as_f64()), (Some(1), Some(0.8)));
}

#[test]
fn what_does_not_map_is_listed() {
    let mut p = fixture();
    let main = &mut p.tracks[0].clips;
    main[0].visual.filter = Some(yunxin_core::model::FilterRef { name: "cream".into(), intensity: 1.0 });
    main[0].visual.adjust.brightness = 0.2;
    main[0].face_mask = Some(Default::default());
    main[0].audio.voice = Some("robot".into());
    main[0].keyframes.insert(Prop::Brightness, vec![key(2 * S, 0.0)]);
    main[1].speed = yunxin_core::Speed::Curve(vec![[0.0, 1.0], [1.0, 2.0]]);
    main.push(clip("c9", Source::Template { template: "make:product".into(), params: Value::Null, duration: Some(3 * S) }, 8 * S, 0, 3 * S));
    p.tracks.push(Track {
        clips: vec![clip("c10", Source::Effect { name: "snow".into(), params: Default::default() }, 0, 0, S)],
        ..Track::new("t6".into(), TrackKind::Effect)
    });
    p.markers.push(Default::default());
    let (info, _, report) = build_draft(&p, Path::new("/p"), Path::new("/d/F"), &mut |p| facts(p).filter(|_| !p.ends_with("b.mp4")), 0);
    let all = report.left_out.join("\n");
    for what in ["转场", "模板片段", "画面特效（特效轨）", "滤镜", "画面调节（亮度）", "人脸打码", "变声", "亮度的关键帧", "时间线上的标记（1 个）", "素材文件读不到"] {
        assert!(all.contains(what), "报告里少了「{what}」：\n{all}");
    }
    assert!(all.contains("/p/b.mp4"), "{all}");
    assert!(report.changed.iter().any(|c| c.starts_with("曲线变速")), "{:?}", report.changed);
    let b = &info["tracks"][0]["segments"][1];
    let m = info["materials"]["videos"].as_array().unwrap().iter().find(|m| m["id"] == b["material_id"]).unwrap();
    assert_eq!((m["width"].as_i64(), m["height"].as_i64()), (Some(1920), Some(1080)));
    assert_eq!(info["tracks"][0]["segments"].as_array().unwrap().len(), 2, "模板那段空着");
}

#[test]
fn crop_becomes_a_rectangle_mask() {
    let mut p = fixture();
    p.tracks[0].clips[1].visual.crop = yunxin_core::model::Crop { left: 0.1, top: 0.2, right: 0.3, bottom: 0.0 };
    let (info, _, report) = draft(&p);
    let seg = &info["tracks"][0]["segments"][1];
    let mask = info["materials"]["masks"].as_array().unwrap().iter().find(|m| seg["extra_material_refs"].as_array().unwrap().contains(&m["id"])).unwrap();
    assert_eq!(mask["config"]["centerX"], json!(-0.2));
    assert_eq!(mask["config"]["centerY"], json!(-0.2));
    assert_eq!((mask["config"]["width"].as_f64(), mask["config"]["height"].as_f64()), (Some(0.6), Some(0.8)));
    assert_eq!(info["materials"]["common_mask"].as_array().unwrap().len(), 1);
    assert!(!report.left_out.join("").contains("裁剪"));
}

#[test]
fn muted_audio_does_not_restore_volume_from_keyframes() {
    let mut p = fixture();
    p.tracks[3].clips[0].audio.muted = true;
    let (info, _, _) = draft(&p);
    let seg = &info["tracks"][3]["segments"][0];
    assert_eq!(seg["volume"].as_f64(), Some(0.0));
    assert_eq!(seg["last_nonzero_volume"].as_f64(), Some(0.8));
    assert_eq!(seg["common_keyframes"], json!([]));
}

#[test]
fn only_rendered_cues_are_hidden_when_a_single_cue_overrides_the_track() {
    use yunxin_draft_out::{build_draft_with, needs_drawing, Build};
    let mut p = fixture();
    let track = &mut p.tracks[4];
    track.clips[0].caption_style = Some(CaptionStyle { highlight: Some(Color::WHITE), ..Default::default() });
    assert!(needs_drawing(track, &track.clips[0]));
    assert!(!needs_drawing(track, &track.clips[1]));
    let mut options = Build::default();
    options.drawn.insert("c6".into(), "/d/Film/字幕.mov".into());
    let (info, _, _) = build_draft_with(&p, Path::new("/p"), Path::new("/d/Film"), &mut facts, 1, &options);
    let subs = info["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Subtitles").unwrap();
    assert_eq!(subs["attribute"], 0);
    assert_eq!(subs["segments"][0]["visible"], false);
    assert_eq!(subs["segments"][1]["visible"], true);
}
