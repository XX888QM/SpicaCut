
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::{Editor, Op, Project};
use yunxin_export::*;

const RATE: usize = 48_000;
const S: i64 = 1_000_000;

fn setup() -> (Tools, PathBuf) {
    let t = Tools::locate(None).unwrap();
    let d = std::env::temp_dir().join(format!("yx-export-compound-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for (f, name) in [(440, "a.wav"), (660, "b.wav")] {
        if !d.join(name).exists() {
            let ok = Command::new(&t.ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("sine=f={f}:r=48000:d=3"), "-ac", "2", "-c:a", "pcm_s16le"])
                .arg(d.join(name))
                .status()
                .unwrap();
            assert!(ok.success());
        }
    }
    (t, d)
}

fn inner(b_extra: Value) -> Value {
    let mut b = json!({"id":"b","start":S,"src_in":0,"src_out":2 * S,"source":{"type":"audio","path":"b.wav"},"audio":{"volume":0.5,"fade_in":300000}});
    b.as_object_mut().unwrap().extend(b_extra.as_object().unwrap().clone());
    json!([
        {"id":"ia","kind":"audio","clips":[{"id":"a","start":0,"src_in":0,"src_out":2 * S,"source":{"type":"audio","path":"a.wav"},"audio":{"volume":0.8}}]},
        {"id":"ib","kind":"audio","clips":[b]}
    ])
}

fn project(tracks: Value) -> Project {
    Project::from_json(&json!({"version":1,"stage":{"width":64,"height":64,"fps":{"num":30,"den":1}},"tracks":tracks}).to_string()).unwrap_or_else(|e| panic!("{}", e.message))
}

fn flat(b_extra: Value) -> Project {
    let mut t = vec![json!({"id":"t1","kind":"video","main":true,"clips":[]})];
    t.extend(inner(b_extra).as_array().unwrap().clone());
    project(Value::Array(t))
}

fn compound(tracks: Value, clip: Value) -> Value {
    let mut k = json!({"id":"k","start":0,"src_in":0,"src_out":3 * S,"source":{"type":"compound","tracks":tracks}});
    k.as_object_mut().unwrap().extend(clip.as_object().unwrap().clone());
    k
}

fn packed(clip: Value) -> Project {
    project(json!([{"id":"t1","kind":"video","main":true,"clips":[compound(inner(json!({})), clip)]}]))
}

fn mix(t: &Tools, p: &Project, d: &Path) -> Vec<f32> {
    let mut m = build_mixer(t, p, d).unwrap();
    let mut out = vec![0f32; 4 * RATE * 2];
    m.render(0, &mut out);
    out
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn freq(x: &[f32], from: f64, to: f64) -> f64 {
    let (a, b) = ((from * RATE as f64) as usize, (to * RATE as f64) as usize);
    let ups = (a + 1..b).filter(|&i| x[2 * (i - 1)] < 0.0 && x[2 * i] >= 0.0).count();
    ups as f64 / (to - from)
}

#[test]
fn compound_clips_sound_like_their_contents() {
    let (t, d) = setup();
    let want = mix(&t, &flat(json!({})), &d);
    assert!(rms(&want) > 0.03, "对照没声音");

    let got = mix(&t, &packed(json!({})), &d);
    assert!(max_diff(&got, &want) < 1e-4, "打包后差 {}", max_diff(&got, &want));

    let two = project(json!([{"id":"t1","kind":"video","main":true,"clips":[compound(json!([{"id":"iv","kind":"video","clips":[compound(inner(json!({})), json!({"id":"k0"}))]}]), json!({}))]}]));
    let got = mix(&t, &two, &d);
    assert!(max_diff(&got, &want) < 1e-4, "套两层差 {}", max_diff(&got, &want));

    let got = mix(&t, &packed(json!({"start": S / 2, "src_in": 700_000, "src_out": 2_600_000})), &d);
    let (a, b, shift) = (RATE / 2, RATE / 2 + RATE * 19 / 10, RATE / 5);
    assert!(max_diff(&got[2 * a..2 * b], &want[2 * (a + shift)..2 * (b + shift)]) < 1e-4, "裁过的对不上");
    assert!(got[..2 * a].iter().chain(&got[2 * b..]).all(|v| *v == 0.0), "放的那段以外有声音");

    let got = mix(&t, &packed(json!({"audio": {"volume": 0.5, "fade_out": 500_000}})), &d);
    let len = 3 * S;
    let expect: Vec<f32> = want.iter().enumerate().map(|(i, v)| {
        let local = ((i / 2) as f64 * 1e6 / RATE as f64) as i64;
        if local >= len { 0.0 } else { v * 0.5 * yunxin_core::query::fade_gain(local as f64, len as f64, 0, 500_000) as f32 }
    }).collect();
    assert!(max_diff(&got, &expect) < 1e-3, "音量淡出差 {}", max_diff(&got, &expect));

    let got = mix(&t, &packed(json!({"keyframes": {"volume": [{"at": 0, "value": 0.25}, {"at": 3 * S, "value": 0.25}]}})), &d);
    let quarter: Vec<f32> = want.iter().map(|v| v * 0.25).collect();
    assert!(max_diff(&got, &quarter) < 1e-4, "音量线差 {}", max_diff(&got, &quarter));

    for clip in [json!({"audio": {"volume": 0.0}}), json!({"disabled": true}), json!({"audio": {"muted": true}})] {
        assert!(mix(&t, &packed(clip.clone()), &d).iter().all(|v| *v == 0.0), "{clip}");
    }
    let mut muted = packed(json!({}));
    muted.tracks[0].muted = true;
    assert!(mix(&t, &muted, &d).iter().all(|v| *v == 0.0), "轨静音了还有声音");
    let mut one = flat(json!({}));
    one.tracks[2].clips[0].audio.muted = true;
    let mut only_a = flat(json!({}));
    only_a.tracks[2].muted = true;
    assert!(max_diff(&mix(&t, &one, &d), &mix(&t, &only_a, &d)) < 1e-6 && rms(&mix(&t, &one, &d)) > 0.01, "单段静音不对");
    let mut inside = packed(json!({}));
    let yunxin_core::Source::Compound { tracks } = &mut inside.tracks[0].clips[0].source else { panic!() };
    tracks[1].clips[0].audio.muted = true;
    assert!(max_diff(&mix(&t, &inside, &d), &mix(&t, &only_a, &d)) < 1e-4, "复合片段里面的单段静音不对");

    let mut inner_mute = packed(json!({}));
    let mut flat_mute = flat(json!({}));
    let yunxin_core::Source::Compound { tracks } = &mut inner_mute.tracks[0].clips[0].source else { panic!() };
    tracks[1].muted = true;
    flat_mute.tracks[2].muted = true;
    assert!(max_diff(&mix(&t, &inner_mute, &d), &mix(&t, &flat_mute, &d)) < 1e-4, "里面的轨静音不对");
    let yunxin_core::Source::Compound { tracks } = &mut inner_mute.tracks[0].clips[0].source else { panic!() };
    (tracks[1].muted, tracks[1].solo) = (false, true);
    let mut only_b = flat(json!({}));
    only_b.tracks[1].muted = true;
    assert!(max_diff(&mix(&t, &inner_mute, &d), &mix(&t, &only_b, &d)) < 1e-4, "里面的轨独奏不对");

    let fx = json!({"audio": {"volume": 0.5, "fade_in": 300000, "voice": "robot", "denoise": true}});
    let got = mix(&t, &project(json!([{"id":"t1","kind":"video","main":true,"clips":[compound(inner(fx.clone()), json!({}))]}])), &d);
    let want_fx = mix(&t, &flat(fx), &d);
    assert!(rms(&want_fx) > 0.01 && max_diff(&got, &want_fx) < 1e-4, "里面的变声降噪差 {}", max_diff(&got, &want_fx));
}

#[test]
fn compound_speed_keeps_pitch_and_timing() {
    let (t, d) = setup();
    let no_fade = json!({"audio": {"volume": 0.5}});
    let fast = project(json!([{"id":"t1","kind":"video","main":true,"clips":[compound(inner(no_fade.clone()), json!({"speed": {"constant": 2.0}}))]}]));
    let got = mix(&t, &fast, &d);
    let mut each = flat(json!({"audio": {"volume": 0.5}, "start": S / 2, "speed": {"constant": 2.0}}));
    each.tracks[1].clips[0].speed = yunxin_core::Speed::Constant(2.0);
    let want = mix(&t, &each, &d);
    let w = RATE / 50 * 2;
    for (k, (g, e)) in got.chunks(w).zip(want.chunks(w)).enumerate().take(75) {
        assert!((rms(g) - rms(e)).abs() < 0.03 + 0.1 * rms(e), "第 {k} 个 20 毫秒：{} 对 {}", rms(g), rms(e));
    }
    assert!(got[2 * RATE * 3 / 2 + 2 * RATE / 100..].iter().all(|v| v.abs() < 1e-3), "1.5 秒以后该没声音了");
    let f = freq(&got, 0.05, 0.45);
    assert!((f - 440.0).abs() < 15.0, "2 倍速后 A 是 {f:.0} Hz");
    let back = project(json!([{"id":"t1","kind":"video","main":true,"clips":[compound(inner(no_fade), json!({"reverse": true}))]}]));
    let got = mix(&t, &back, &d);
    let f = freq(&got, 0.1, 0.9);
    assert!((f - 660.0).abs() < 15.0, "倒放后开头应该是 B：{f:.0} Hz");
}

#[test]
fn preview_cache_redoes_only_the_changed_layer() {
    let (t, d) = setup();
    let p = packed(json!({}));
    let mut cache = AudioCache::default();
    build_mixer_cached(&t, &p, &d, &mut cache).unwrap();
    assert_eq!((cache.made(), cache.len()), (3, 3), "里面两个 + 复合片段一个");
    let mut q = p.clone();
    q.tracks[0].clips[0].audio.volume = 0.3;
    q.tracks[0].clips[0].start = S;
    build_mixer_cached(&t, &q, &d, &mut cache).unwrap();
    assert_eq!(cache.made(), 3, "只改复合片段的音量和位置不该重做");
    let yunxin_core::Source::Compound { tracks } = &mut q.tracks[0].clips[0].source else { panic!() };
    tracks[0].clips[0].audio.volume = 0.2;
    build_mixer_cached(&t, &q, &d, &mut cache).unwrap();
    assert_eq!((cache.made(), cache.len()), (4, 3), "里面改音量只重混复合片段");
    q.tracks[0].clips[0].src_out = 2 * S;
    build_mixer_cached(&t, &q, &d, &mut cache).unwrap();
    assert_eq!((cache.made(), cache.len()), (5, 3));
}

#[test]
fn nested_timeline_exports_with_sound() {
    let (t, d) = setup();
    let op = |v: Value| -> Op { serde_json::from_value(v).unwrap() };
    let mut ed = Editor::new(Project::new(64, 64, yunxin_core::Fps::new(30, 1)));
    let home = ed.project.timelines.first().map(|x| x.id.clone());
    ed.apply(&[op(json!({"op":"add_timeline","name":"片头","id":"tlB"}))], "新建").unwrap();
    let main = ed.project.tracks.iter().find(|x| x.main).unwrap().id.clone();
    ed.apply(
        &[
            op(json!({"op":"add_clip","track":main,"clip":{"id":"pic","start":0,"src_in":0,"src_out":2 * S,"source":{"type":"solid","color":"#ff3300"}}})),
            op(json!({"op":"add_track","kind":"audio","id":"ta"})),
            op(json!({"op":"add_clip","track":"ta","clip":{"id":"tone","start":0,"src_in":0,"src_out":2 * S,"source":{"type":"audio","path":"a.wav"}}})),
        ],
        "放",
    )
    .unwrap();
    let b_alone = ed.project.clone();
    let a = home.unwrap_or_else(|| ed.project.timelines[0].id.clone());
    ed.apply(&[Op::SwitchTimeline { timeline: a }], "切回").unwrap();
    ed.apply(&[op(json!({"op":"nest_timeline","timeline":"tlB","at":0,"id":"n1"}))], "放进来").unwrap();
    let p = ed.project.clone();
    assert!(p.tracks.iter().flat_map(|x| &x.clips).any(|c| c.timeline.as_ref().is_some_and(|x| x.0 == "tlB")), "放进来了");
    assert!(max_diff(&mix(&t, &p, &d), &mix(&t, &b_alone, &d)) < 1e-4);
    let out = d.join("nested.mp4");
    let mut o = ExportOptions::new(&out);
    o.audio = Some(AudioSettings { bitrate_kbps: 192, loudness: None });
    export_project(&p, &d, &o, &Reporter::silent()).unwrap();
    assert_eq!(verify(&t, &out, &Expect { frames: 60, fps: Fps::new(30, 1), width: 64, height: 64, audio: true }).unwrap(), Vec::<String>::new());
    let pcm = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&out).args(["-vn", "-f", "f32le", "-ac", "1", "-ar", "48000", "-"]).output().unwrap().stdout;
    let x: Vec<f32> = pcm.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    assert!(rms(&x) > 0.03, "放进来的时间线导出没声音：{}", rms(&x));
}
