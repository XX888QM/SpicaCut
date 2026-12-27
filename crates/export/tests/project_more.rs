
use std::path::Path;
use std::process::Command;
use yunxin_core::Project;
use yunxin_export::*;

fn ff(t: &Tools, args: &[&str], out: &Path) {
    let ok = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap();
    assert!(ok.success());
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("yx-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn lumas(t: &Tools, f: &Path) -> Vec<f64> {
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(f).args(["-vf", "extractplanes=y", "-f", "rawvideo", "-"]).output().unwrap();
    o.stdout.chunks_exact(64 * 64).map(|p| p.iter().map(|&v| v as f64).sum::<f64>() / p.len() as f64).collect()
}

fn rms(t: &Tools, f: &Path, at: f64) -> f64 {
    let o = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-t", "0.2", "-i"])
        .arg(f)
        .args(["-vn", "-f", "f32le", "-ac", "1", "-ar", "48000", "-"])
        .output()
        .unwrap();
    let x: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

#[test]
fn reverse_plays_frames_backwards() {
    let t = Tools::locate(None).unwrap();
    let d = dir("rev");
    ff(&t, &["-f", "lavfi", "-i", "nullsrc=s=64x64:r=30,geq=lum='16+3*N':cb=128:cr=128", "-t", "2", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p"], &d.join("ramp.mp4"));
    let p = Project::from_json(
        r#"{"version":1,"stage":{"width":64,"height":64,"fps":{"num":30,"den":1}},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[
            {"id":"c1","start":0,"src_in":0,"src_out":2000000,"reverse":true,"source":{"type":"video","path":"ramp.mp4","duration":2000000}}]}]}"#,
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let out = d.join("rev.mp4");
    let mut o = ExportOptions::new(&out);
    o.audio = None;
    export_project(&p, &d, &o, &Reporter::silent()).unwrap();
    let y = lumas(&t, &out);
    assert_eq!(y.len(), 60);
    for (j, v) in y.iter().enumerate() {
        let want = 16.0 + 3.0 * (59 - j) as f64;
        assert!((v - want).abs() <= 4.0, "第 {j} 帧亮度 {v:.1}，应约 {want}");
    }
}

#[test]
fn audio_stream_hold_keyframes_and_voice() {
    let t = Tools::locate(None).unwrap();
    let d = dir("astream");
    ff(
        &t,
        &["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-f", "lavfi", "-i", "sine=f=440:r=48000", "-t", "3", "-map", "0:a", "-map", "1:a", "-c:a", "aac"],
        &d.join("two.m4a"),
    );
    ff(&t, &["-f", "lavfi", "-i", "color=gray:s=64x64:r=30", "-t", "3", "-c:v", "libx264", "-pix_fmt", "yuv420p"], &d.join("bg.mp4"));
    let p = Project::from_json(
        r#"{"version":1,"stage":{"width":64,"height":64,"fps":{"num":30,"den":1}},"tracks":[
            {"id":"t1","kind":"video","main":true,"clips":[{"id":"v","start":0,"src_in":0,"src_out":3000000,"source":{"type":"video","path":"bg.mp4","duration":3000000}}]},
            {"id":"t2","kind":"audio","clips":[{"id":"a","start":0,"src_in":0,"src_out":3000000,"source":{"type":"audio","path":"two.m4a","duration":3000000,"stream":1},
              "keyframes":{"volume":[{"at":0,"value":1.0,"ease":"hold"},{"at":1000000,"value":0.0}]}}]},
            {"id":"t3","kind":"audio","clips":[{"id":"b","start":2000000,"src_in":0,"src_out":1000000,"source":{"type":"audio","path":"two.m4a","duration":3000000,"stream":1},
              "audio":{"volume":1.0,"fade_in":0,"fade_out":0,"voice":"girl","denoise":false}}]}]}"#,
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let out = d.join("a.mp4");
    export_project(&p, &d, &ExportOptions::new(&out), &Reporter::silent()).unwrap();
    assert_eq!(verify(&t, &out, &Expect { frames: 90, fps: yunxin_export::Fps::new(30, 1), width: 64, height: 64, audio: true }).unwrap().iter().filter(|e| !e.contains("黑")).count(), 0);
    let (a, b, c) = (rms(&t, &out, 0.5), rms(&t, &out, 1.5), rms(&t, &out, 2.5));
    assert!(a > 0.07, "第 1 条音轨该满音量地响：{a}");
    assert!(b < 0.01, "“停住”后 1 秒跳到 0：{b}");
    assert!(c > 0.05, "变声那段该有声：{c}");
}

#[test]
fn range_cuts_picture_and_sound() {
    let t = Tools::locate(None).unwrap();
    let d = dir("range");
    ff(&t, &["-f", "lavfi", "-i", "nullsrc=s=64x64:r=30,geq=lum='16+3*N':cb=128:cr=128", "-t", "2", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p"], &d.join("ramp.mp4"));
    ff(&t, &["-f", "lavfi", "-i", "sine=f=440:r=48000", "-t", "2", "-af", "volume='if(gte(t,1),1,0)':eval=frame", "-c:a", "aac", "-ac", "2"], &d.join("tone.m4a"));
    let p = Project::from_json(
        r#"{"version":1,"stage":{"width":64,"height":64,"fps":{"num":30,"den":1}},"tracks":[
            {"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{"type":"video","path":"ramp.mp4","duration":2000000}}]},
            {"id":"t2","kind":"audio","clips":[{"id":"a1","start":0,"src_in":0,"src_out":2000000,"source":{"type":"audio","path":"tone.m4a","duration":2000000}}]}]}"#,
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let out = d.join("r.mp4");
    let mut o = ExportOptions::new(&out);
    o.range = Some((500_000, 1_500_000));
    export_project(&p, &d, &o, &Reporter::silent()).unwrap();
    assert_eq!(verify(&t, &out, &Expect { frames: 30, fps: yunxin_export::Fps::new(30, 1), width: 64, height: 64, audio: true }).unwrap(), Vec::<String>::new());
    let y = lumas(&t, &out);
    for (j, v) in y.iter().enumerate() {
        let want = 16.0 + 3.0 * (15 + j) as f64;
        assert!((v - want).abs() <= 2.0, "第 {j} 帧亮度 {v:.1}，应约 {want}（素材第 {} 帧）", 15 + j);
    }
    let (quiet, loud) = (rms(&t, &out, 0.1), rms(&t, &out, 0.7));
    assert!(quiet < 0.01 && loud > 0.05, "声音没跟画面一起截：前段 {quiet}，后段 {loud}");
    o.range = Some((1_500_000, 1_000_000));
    assert!(matches!(export_project(&p, &d, &o, &Reporter::silent()), Err(ExportError::Invalid(_))));
}

#[test]
fn chunk_seams_are_frame_exact_with_audio_footage() {
    let t = Tools::locate(None).unwrap();
    let d = dir("seam");
    ff(
        &t,
        &[
            "-f", "lavfi", "-i", "nullsrc=s=64x64:r=30,geq=lum='16+mod(3*N\\,219)':cb=128:cr=128", "-f", "lavfi", "-i", "sine=f=440:r=48000",
            "-t", "4", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p", "-c:a", "aac", "-ac", "2",
        ],
        &d.join("ramp.mp4"),
    );
    let p = Project::from_json(
        r#"{"version":1,"stage":{"width":64,"height":64,"fps":{"num":30,"den":1}},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[
            {"id":"c1","start":0,"src_in":0,"src_out":4000000,"source":{"type":"video","path":"ramp.mp4","duration":4000000}}]}]}"#,
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let out = d.join("s.mp4");
    export_project(&p, &d, &ExportOptions::new(&out), &Reporter::silent()).unwrap();
    for (n, v) in lumas(&t, &out).iter().enumerate() {
        let want = 16.0 + ((3 * n) % 219) as f64;
        assert!((v - want).abs() <= 2.0, "第 {n} 帧亮度 {v:.1}，应约 {want}");
    }
}

fn export_whole(t: &Tools, d: &Path, name: &str, total: i64, from: i64, reverse: bool) -> Vec<f64> {
    let p = Project::from_json(&format!(
        r#"{{"version":1,"stage":{{"width":64,"height":64,"fps":{{"num":30,"den":1}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
            {{"id":"c1","start":0,"src_in":{from},"src_out":{total},"reverse":{reverse},"source":{{"type":"video","path":"{name}","duration":{total}}}}}]}}]}}"#
    ))
    .unwrap_or_else(|e| panic!("{}", e.message));
    let out = d.join(format!("{name}-{from}-{reverse}.mp4"));
    let mut o = ExportOptions::new(&out);
    o.audio = None;
    export_project(&p, d, &o, &Reporter::silent()).unwrap();
    lumas(t, &out)
}

#[test]
fn matroska_with_audio_longer_than_picture_exports_and_holds_the_last_frame() {
    let t = Tools::locate(None).unwrap();
    let d = dir("long-tail");
    ff(
        &t,
        &["-f", "lavfi", "-i", "nullsrc=s=64x64:r=30:d=2,geq=lum='16+3*N':cb=128:cr=128", "-f", "lavfi", "-i", "sine=d=2.5", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p", "-c:a", "aac"],
        &d.join("tail.mkv"),
    );
    let mut bytes = std::fs::read(d.join("tail.mkv")).unwrap();
    let mut renamed = 0;
    for i in 0..bytes.len() - 8 {
        if &bytes[i..i + 8] == b"DURATION" {
            bytes[i] = b'X';
            renamed += 1;
        }
    }
    assert!(renamed > 0);
    std::fs::write(d.join("untagged.mkv"), bytes).unwrap();
    for name in ["tail.mkv", "untagged.mkv"] {
        let total = yunxin_core::secs(yunxin_media::probe(&t, &d.join(name)).unwrap().duration);
        let frames = (total as f64 * 30.0 / 1e6).round() as usize;
        for (from, reverse) in [(0, false), (0, true), (2_300_000, false)] {
            let y = export_whole(&t, &d, name, total, from, reverse);
            if from == 0 {
                assert_eq!(y.len(), frames, "{name} {reverse}");
            }
            for (j, v) in y.iter().enumerate() {
                let source = if reverse { frames - 1 - j } else { j + (from * 30 / 1_000_000) as usize };
                let want = 16.0 + 3.0 * source.min(59) as f64;
                assert!((v - want).abs() <= 5.0, "{name} from={from} reverse={reverse} 第 {j} 帧 {v:.1} 应约 {want}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn footage_missing_its_second_half_fails_the_export_instead_of_freezing() {
    let t = Tools::locate(None).unwrap();
    let d = dir("cut-short");
    ff(&t, &["-f", "lavfi", "-i", "testsrc2=s=64x64:r=30", "-t", "6", "-c:v", "libx264", "-g", "15", "-pix_fmt", "yuv420p", "-movflags", "+faststart"], &d.join("whole.mp4"));
    let whole = std::fs::read(d.join("whole.mp4")).unwrap();
    std::fs::write(d.join("cut.mp4"), &whole[..whole.len() / 2]).unwrap();
    let seen = yunxin_media::probe(&t, &d.join("cut.mp4")).unwrap().video_duration;
    assert!((seen - 6.0).abs() < 0.05, "探测到的画面时长 {seen}");
    let p = Project::from_json(
        r#"{"version":1,"stage":{"width":64,"height":64,"fps":{"num":30,"den":1}},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[
            {"id":"c1","start":0,"src_in":0,"src_out":6000000,"source":{"type":"video","path":"cut.mp4","duration":6000000}}]}]}"#,
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let mut o = ExportOptions::new(d.join("cut-out.mp4"));
    (o.audio, o.workers) = (None, 1);
    for range in [None, Some((4_500_000, 6_000_000))] {
        o.range = range;
        let e = export_project(&p, &d, &o, &Reporter::silent()).expect_err("素材后一半没有画面，导出却成功了").to_string();
        assert!(e.contains("没有画面"), "{range:?} {e}");
    }
    let _ = std::fs::remove_dir_all(&d);
}
