
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use yunxin_core::{duration, secs, AudioProps, Clip, CueInput, Editor, Fps, Id, Op, Project, Source, Speed, TrackKind, Visual};
use yunxin_export::*;

const W: u32 = 360;
const H: u32 = 640;

fn white_band(t: &Tools, f: &Path, at: f64) -> usize {
    let o = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-i"])
        .arg(f)
        .args(["-frames:v", "1", "-vf", "crop=iw:ih*0.2:0:ih*0.7,format=gray", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    o.stdout.iter().filter(|&&b| b > 235).count()
}

fn rms_at(t: &Tools, f: &Path, at: f64) -> f64 {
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
fn stage1_like_project_exports() {
    let t = Tools::locate(None).unwrap();
    let dir = std::env::temp_dir().join(format!("yx-export-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let ok = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=540x960:rate=30", "-f", "lavfi", "-i", "sine=f=330:r=48000"])
        .args(["-t", "12", "-af", "volume='if(between(t,4,8),0,1)':eval=frame", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac", "-ac", "2"])
        .arg(dir.join("assets/s.mp4"))
        .status()
        .unwrap();
    assert!(ok.success());

    let mut ed = Editor::new(Project::new(W, H, Fps::new(30, 1)));
    let main = ed.project.tracks.iter().find(|x| x.main).map(|x| x.id.clone()).unwrap();
    let dur = secs(12.0);
    let clip = Clip {
        id: Id("c1".into()),
        name: "素材".into(),
        source: Source::Video { path: "assets/s.mp4".into(), duration: Some(dur) },
        start: 0,
        src_in: 0,
        src_out: dur,
        speed: Speed::default(),
        reverse: false,
        disabled: false,
        link: None,
        visual: Visual::default(),
        audio: AudioProps::default(),
        keyframes: BTreeMap::new(),
        transition: None,
        ..Default::default()
    };
    ed.apply(&[Op::AddClip { track: main, clip }], "放素材").unwrap();
    for at in [4.0, 8.0] {
        let id = ed.project.tracks.iter().flat_map(|x| &x.clips).find(|c| c.start <= secs(at - 0.5) && secs(at - 0.5) < c.end()).unwrap().id.clone();
        ed.apply(&[Op::Split { clip: id, at: secs(at) }], "分割").unwrap();
    }
    let mid = ed.project.tracks.iter().flat_map(|x| &x.clips).find(|c| c.start <= secs(6.0) && secs(6.0) < c.end()).unwrap().id.clone();
    ed.apply(&[Op::Delete { clips: vec![mid], ripple: true }], "删除").unwrap();
    let track = Id("cap".into());
    ed.apply(
        &[
            Op::AddTrack { kind: TrackKind::Caption, at: None, name: "字幕".into(), id: Some(track.clone()) },
            Op::AddCue { track: track.clone(), cue: CueInput { start: secs(1.0), end: secs(3.0), text: "第一条字幕".into(), words: vec![], second: None }, id: None },
        ],
        "加字幕",
    )
    .unwrap();
    assert_eq!(duration(&ed.project), secs(8.0));

    let out = dir.join("成片.mp4");
    let mut o = ExportOptions::new(&out);
    o.audio = Some(AudioSettings { bitrate_kbps: 192, loudness: Some(-14.0) });
    let (r, rx) = Reporter::channel();
    let got = export_project(&ed.project, &dir, &o, &r).unwrap();
    drop(r);
    assert_eq!(got, out);
    assert_eq!(rx.iter().last().map(|p| (p.done, p.total)), Some((240, 240)));
    assert_eq!(verify(&t, &out, &Expect { frames: 240, fps: yunxin_export::Fps::new(30, 1), width: W, height: H, audio: true }).unwrap(), Vec::<String>::new());

    let (on, off) = (white_band(&t, &out, 2.0), white_band(&t, &out, 6.0));
    assert!(on > off + 200, "字幕白像素：有字幕 {on}，没字幕 {off}");
    for at in [1.0, 3.8, 4.2, 7.0] {
        assert!(rms_at(&t, &out, at) > 0.05, "{at} 秒没声音");
    }

    let big = dir.join("720.mp4");
    let mut o = ExportOptions::new(&big);
    o.resolution = Some(Resolution::P720);
    export_project(&ed.project, &dir, &o, &Reporter::silent()).unwrap();
    assert_eq!(verify(&t, &big, &Expect { frames: 240, fps: yunxin_export::Fps::new(30, 1), width: 720, height: 1280, audio: true }).unwrap(), Vec::<String>::new());
    let (on2, off2) = (white_band(&t, &big, 2.0), white_band(&t, &big, 6.0));
    assert!(on2 > off2 + 600 && on2 > on * 3, "720p 字幕白像素：有字幕 {on2}（360p 时 {on}），没字幕 {off2}");
    let _ = std::fs::remove_dir_all(&dir);
}
