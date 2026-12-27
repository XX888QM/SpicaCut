
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_export::testkit::{Pattern, Tone};
use yunxin_export::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn expect(frames: u64, fps: Fps) -> Expect {
    Expect { frames, fps, width: 64, height: 64, audio: true }
}

#[test]
fn high_fps_exports_with_aac_padding_pass_the_check() {
    let t = Tools::locate(None).expect("要装 ffmpeg");
    let d = dir("avsync");
    for (fps, frames) in [(60, 297), (120, 105), (120, 1800)] {
        let out = d.join(format!("{fps}-{frames}.mp4"));
        let mut v = VideoSettings::preset(Resolution::P720, 9, 16, fps);
        (v.width, v.height) = (64, 64);
        let j = ExportJob { out: out.clone(), video: v, frames, audio: Some(AudioSettings { bitrate_kbps: 128, loudness: None }), key: "t".into(), workers: 0 };
        let make = || Ok(Box::new(Pattern { width: 64, height: 64, format: PixelFormat::Nv12 }) as Box<dyn FrameProducer>);
        export(&t, &j, &make, Some(&mut Tone { amp: 0.05 }), &Reporter::silent()).unwrap();
        let info = probe(&t, &out).unwrap();
        let (vd, ad) = (info.stream("video").unwrap().duration, info.stream("audio").unwrap().duration);
        assert!(ad - vd < AUDIO_PACKET_SECS, "{fps} 帧 {frames} 帧：声音比画面长 {:.4} 秒，超过一包了", ad - vd);
        assert_eq!(verify(&t, &out, &expect(frames, Fps::new(fps, 1))).unwrap(), Vec::<String>::new(), "{fps} 帧 {frames} 帧（声音 {ad}，画面 {vd}）");
    }
    let _ = std::fs::remove_dir_all(&d);
}

const AUDIO_PACKET_SECS: f64 = 1024.0 / 48_000.0;

fn make(t: &Tools, out: &Path, late: f64, audio_secs: f64) {
    let ok = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=64x64:rate=60:duration=1"])
        .args(["-itsoffset", &late.to_string(), "-f", "lavfi", "-i", &format!("sine=f=440:r=48000:duration={audio_secs}")])
        .args(["-map", "0:v", "-map", "1:a", "-ac", "2", "-c:a", "aac", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .args(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv"])
        .arg(out)
        .status()
        .unwrap();
    assert!(ok.success());
}

#[test]
fn real_desync_is_still_caught() {
    let t = Tools::locate(None).expect("要装 ffmpeg");
    let d = dir("avsync-bad");
    let sync = |name: &str, late: f64, secs: f64| {
        let f = d.join(name);
        make(&t, &f, late, secs);
        let bad = verify(&t, &f, &expect(60, Fps::new(60, 1))).unwrap();
        (bad.iter().filter(|b| b.contains("音画不同步")).count(), bad)
    };
    assert_eq!(sync("ok.mp4", 0.0, 1.0).0, 0, "对齐的不能报");
    for (name, late, secs, why) in [
        ("long.mp4", 0.0, 1.025, "声音长出一包多（25 毫秒）"),
        ("short.mp4", 0.0, 0.98, "声音短了 20 毫秒（超过 1 帧）"),
        ("late.mp4", 0.04, 0.96, "声音晚 40 毫秒开始"),
    ] {
        let (n, bad) = sync(name, late, secs);
        assert_eq!(n, 1, "{why}要报音画不同步：{bad:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}
