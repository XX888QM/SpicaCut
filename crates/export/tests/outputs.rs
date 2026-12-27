
use std::process::Command;
use yunxin_core::{Editor, Fps, Op, Project};
use yunxin_export::*;

fn draft(t: &Tools, dir: &std::path::Path) -> Project {
    std::fs::create_dir_all(dir).unwrap();
    let ok = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=180x320:rate=30", "-f", "lavfi", "-i", "sine=f=440:r=48000"])
        .args(["-t", "3", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac", "-ac", "2"])
        .arg(dir.join("s.mp4"))
        .status()
        .unwrap();
    assert!(ok.success());
    let mut ed = Editor::new(Project::new(360, 640, Fps::new(30, 1)));
    let op: Op = serde_json::from_value(serde_json::json!({ "op": "add_clip", "track": "t1", "clip": { "id": "c1", "start": 0, "src_in": 0, "src_out": 3_000_000,
        "source": { "type": "video", "path": "s.mp4", "duration": 3_000_000 } } }))
    .unwrap();
    ed.apply(&[op], "放素材").unwrap();
    ed.project
}

fn probe_secs(t: &Tools, f: &std::path::Path) -> f64 {
    let o = Command::new(&t.ffprobe).args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0.0)
}

#[test]
fn cover_gif_and_audio_from_a_draft() {
    let Ok(t) = Tools::locate(None) else { return };
    let dir = std::env::temp_dir().join(format!("yx-export-outputs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = draft(&t, &dir);
    let r = Reporter::silent();

    let cover_png = dir.join("封面.png");
    match export_cover(&p, &dir, 1_000_000, "新店开业", &cover_png, &[], None) {
        Err(ExportError::Invalid(e)) if e.contains("显卡") => return,
        other => other.unwrap(),
    }
    let info = probe(&t, &cover_png).unwrap();
    assert_eq!(info.stream("video").map(|s| s.width), Some(360));
    export_cover(&p, &dir, 99_000_000, "", &dir.join("尾.jpg"), &[], None).unwrap();
    let wide = dir.join("横.png");
    export_cover(&p, &dir, 1_000_000, "新店开业", &wide, &[], Some((1920, 1080))).unwrap();
    let v = probe(&t, &wide).unwrap();
    assert_eq!(v.stream("video").map(|s| (s.width, s.height)), Some((1920, 1080)));
    assert!(export_cover(&p, &dir, 0, "", &dir.join("坏.png"), &[], Some((0, 10))).is_err());

    let g = dir.join("a.gif");
    std::fs::write(dir.join("a.gif-part"), b"keep").unwrap();
    export_gif(&p, &dir, 500_000, 2_500_000, &g, &[], &r).unwrap();
    assert!(std::fs::metadata(&g).unwrap().len() > 1000);
    assert_eq!(std::fs::read(dir.join("a.gif-part")).unwrap(), b"keep");
    assert!((probe_secs(&t, &g) - 2.0).abs() < 0.3, "{}", probe_secs(&t, &g));
    assert!(export_gif(&p, &dir, 2_000_000, 1_000_000, &g, &[], &r).is_err());

    for (f, name) in [(AudioFormat::M4a, "a.m4a"), (AudioFormat::Mp3, "a.mp3")] {
        let out = dir.join(name);
        export_project_audio(&p, &dir, f, &out, &r).unwrap();
        assert!((probe_secs(&t, &out) - 3.0).abs() < 0.2, "{name}: {}", probe_secs(&t, &out));
        assert!(!out.with_extension("f32").exists());
    }
    let empty = Project::new(360, 640, Fps::new(30, 1));
    assert!(export_project_audio(&empty, &dir, AudioFormat::Wav, &dir.join("x.wav"), &r).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn audio_cache_redoes_only_what_changed() {
    let Ok(t) = Tools::locate(None) else { return };
    let dir = std::env::temp_dir().join(format!("yx-export-audiocache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = draft(&t, &dir);
    let mut cache = AudioCache::default();
    build_mixer_cached(&t, &p, &dir, &mut cache).unwrap();
    assert_eq!((cache.made(), cache.len()), (1, 1));
    let mut louder = p.clone();
    louder.tracks[0].clips[0].audio.volume = 0.5;
    build_mixer_cached(&t, &louder, &dir, &mut cache).unwrap();
    assert_eq!(cache.made(), 1, "只改音量不该重新解码");
    let mut shorter = p.clone();
    shorter.tracks[0].clips[0].src_out = 2_000_000;
    build_mixer_cached(&t, &shorter, &dir, &mut cache).unwrap();
    assert_eq!((cache.made(), cache.len()), (2, 1));
    let _ = std::fs::remove_dir_all(&dir);
}
