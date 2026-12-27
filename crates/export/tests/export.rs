
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_export::testkit::{ClipFrames, Pattern, Tone};
use yunxin_export::*;

fn tools() -> Tools {
    Tools::locate(None).expect("要装 ffmpeg")
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn small(codec: Codec, container: Container, encoder: EncoderChoice) -> VideoSettings {
    let mut v = VideoSettings::preset(Resolution::P720, 9, 16, 30);
    (v.width, v.height) = (360, 640);
    (v.codec, v.container, v.encoder) = (codec, container, encoder);
    v
}

fn job(out: &Path, video: VideoSettings, frames: u64, audio: Option<AudioSettings>) -> ExportJob {
    ExportJob { out: out.into(), video, frames, audio, key: "test".into(), workers: 0 }
}

fn expect(j: &ExportJob) -> Expect {
    Expect { frames: j.frames, fps: j.video.fps, width: j.video.width, height: j.video.height, audio: j.audio.is_some() }
}

fn lufs(t: &Tools, f: &Path) -> f64 {
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-nostats", "-i"]).arg(f).args(["-af", "ebur128", "-f", "null", "-"]).output().unwrap();
    let s = String::from_utf8_lossy(&o.stderr);
    let at = s.rfind("I:").unwrap();
    s[at + 2..].split_whitespace().next().unwrap().parse().unwrap()
}

#[test]
fn publishing_never_overwrites_an_output_that_appeared_during_rendering() {
    let d = dir("collision");
    let tmp = d.join("rendered.part");
    let out = d.join("movie.mp4");
    std::fs::write(&tmp, b"rendered").unwrap();
    std::fs::write(&out, b"external").unwrap();
    assert_eq!(install_new(&tmp, &out).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&out).unwrap(), b"external");
    assert_eq!(std::fs::read(&tmp).unwrap(), b"rendered");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn nv12_h264_mp4_with_audio_and_loudness() {
    let t = tools();
    let d = dir("nv12");
    let out = d.join("片.mp4");
    let v = small(Codec::H264, Container::Mp4, EncoderChoice::Auto);
    let j = job(&out, v.clone(), 75, Some(AudioSettings { bitrate_kbps: 160, loudness: Some(-14.0) }));
    let (r, rx) = Reporter::channel();
    let make = || Ok(Box::new(Pattern { width: v.width, height: v.height, format: PixelFormat::Nv12 }) as Box<dyn FrameProducer>);
    let mut tone = Tone { amp: 0.05 };
    let s = export(&t, &j, &make, Some(&mut tone), &r).unwrap();
    drop(r);
    let last = rx.iter().last().unwrap();
    assert_eq!((last.done, last.total), (75, 75));
    assert!(s.chunks >= 2, "{s:?}");
    assert_eq!(verify(&t, &out, &expect(&j)).unwrap(), Vec::<String>::new());
    assert!(!d.join(".片.mp4.yx-parts").exists(), "导完分段目录要删掉");
    let l = lufs(&t, &out);
    assert!((l + 14.0).abs() < 1.0, "响度 {l}");
}

#[test]
fn rgba_hevc_mov_software() {
    let t = tools();
    let d = dir("rgba");
    let out = d.join("a.mov");
    let v = small(Codec::Hevc, Container::Mov, EncoderChoice::Software);
    let j = job(&out, v.clone(), 40, None);
    let make = || Ok(Box::new(Pattern { width: v.width, height: v.height, format: PixelFormat::Rgba }) as Box<dyn FrameProducer>);
    let s = export(&t, &j, &make, None, &Reporter::silent()).unwrap();
    assert_eq!(s.encoder, "libx265");
    assert_eq!(verify(&t, &out, &expect(&j)).unwrap(), Vec::<String>::new());
    let p = probe(&t, &out).unwrap();
    assert_eq!(p.stream("video").unwrap().codec, "hevc");
}

struct CancelAt {
    inner: Pattern,
    at: u64,
    r: Reporter,
}

impl FrameProducer for CancelAt {
    fn format(&self) -> PixelFormat {
        self.inner.format()
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        if i == self.at {
            self.r.cancel();
        }
        self.inner.frame(i, out)
    }
}

#[test]
fn cancel_keeps_finished_chunks_and_resume_reuses_them() {
    let t = tools();
    let d = dir("resume");
    let out = d.join("r.mp4");
    let v = small(Codec::H264, Container::Mp4, EncoderChoice::Auto);
    let mut j = job(&out, v.clone(), 30 * 16, Some(AudioSettings::default()));
    j.workers = 1;
    let r = Reporter::silent();
    let r2 = r.clone();
    let make = move || Ok(Box::new(CancelAt { inner: Pattern { width: 360, height: 640, format: PixelFormat::Nv12 }, at: 30 * 5 + 7, r: r2.clone() }) as Box<dyn FrameProducer>);
    let mut tone = Tone { amp: 0.1 };
    assert!(matches!(export(&t, &j, &make, Some(&mut tone), &r), Err(ExportError::Cancelled)));
    assert!(!out.exists());
    let parts = d.join(".r.mp4.yx-parts");
    let kept = std::fs::read_dir(&parts).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "mp4")).count();
    assert_eq!(kept, 5, "取消前完成的 5 段留着");

    let higher = d.join(".r.mp4.yx-parts-1");
    std::fs::rename(&parts, &higher).unwrap();
    std::fs::create_dir(&parts).unwrap();
    std::fs::copy(higher.join("signature.txt"), parts.join("signature.txt")).unwrap();
    let make = || Ok(Box::new(Pattern { width: 360, height: 640, format: PixelFormat::Nv12 }) as Box<dyn FrameProducer>);
    let s = export(&t, &j, &make, Some(&mut tone), &Reporter::silent()).unwrap();
    assert_eq!((s.reused, s.chunks), (5, 16));
    assert!(!higher.exists() && parts.join("signature.txt").is_file());
    assert_eq!(verify(&t, &out, &expect(&j)).unwrap(), Vec::<String>::new());

    let _ = std::fs::remove_file(&out);
    j.key = "changed".into();
    std::fs::create_dir_all(&parts).unwrap();
    std::fs::write(parts.join("signature.txt"), "old").unwrap();
    std::fs::write(parts.join("c000000000.mp4"), "junk").unwrap();
    let s = export(&t, &j, &make, Some(&mut tone), &Reporter::silent()).unwrap();
    assert_eq!(s.reused, 0);
    assert_eq!(std::fs::read(parts.join("c000000000.mp4")).unwrap(), b"junk");
    assert_eq!(std::fs::read(parts.join("signature.txt")).unwrap(), b"old");
}

#[test]
fn footage_with_captions() {
    let t = tools();
    let d = dir("clip");
    let clip = d.join("clip.mp4");
    let ok = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=540x960:rate=30", "-t", "3", "-pix_fmt", "yuv420p", "-c:v", "libx264"])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(ok.success());
    let out = d.join("f.mp4");
    let v = small(Codec::H264, Container::Mp4, EncoderChoice::Auto);
    let j = job(&out, v.clone(), 90, Some(AudioSettings::default()));
    let make = || {
        let mut c = ClipFrames::open(&t, &clip, v.width, v.height, v.fps.num, PixelFormat::Nv12)?;
        c.captions = vec![(0, 40), (45, 90)];
        Ok(Box::new(c) as Box<dyn FrameProducer>)
    };
    let mut tone = Tone { amp: 0.1 };
    export(&t, &j, &make, Some(&mut tone), &Reporter::silent()).unwrap();
    assert_eq!(verify(&t, &out, &expect(&j)).unwrap(), Vec::<String>::new());
}

#[test]
fn audio_only_cover_gif_and_black_check() {
    let t = tools();
    let d = dir("extras");
    for name in ["a.f32", "a.audio-part"] { std::fs::write(d.join(name), b"original").unwrap(); }
    for (f, name, codec) in [(AudioFormat::Mp3, "a.mp3", "mp3"), (AudioFormat::Wav, "a.wav", "pcm_s16le"), (AudioFormat::M4a, "a.m4a", "aac")] {
        let p = d.join(name);
        export_audio(&t, &mut Tone { amp: 0.3 }, 48_000 * 2, f, &AudioSettings { bitrate_kbps: 128, loudness: Some(-16.0) }, &p, &Reporter::silent()).unwrap();
        for old in ["a.f32", "a.audio-part"] { assert_eq!(std::fs::read(d.join(old)).unwrap(), b"original"); }
        let info = probe(&t, &p).unwrap();
        let a = info.stream("audio").unwrap();
        assert_eq!((a.codec.as_str(), a.sample_rate, a.channels), (codec, 48_000, 2));
        assert!((info.duration - 2.0).abs() < 0.06, "{name} {}", info.duration);
        assert!((lufs(&t, &p) + 16.0).abs() < 1.0, "{name}");
    }
    let mut pat = Pattern { width: 360, height: 640, format: PixelFormat::Nv12 };
    let jpg = d.join("cover.jpg");
    cover(&t, &mut pat, 10, 360, 640, &jpg).unwrap();
    assert_eq!(probe(&t, &jpg).unwrap().stream("video").unwrap().width, 360);
    let g = d.join("a.gif");
    gif(&t, &mut pat, 360, 640, &GifSettings { from: 0, to: 60, film_fps: 30, fps: 10, width: 180 }, &g, &Reporter::silent()).unwrap();
    let gi = probe(&t, &g).unwrap();
    let gv = gi.stream("video").unwrap();
    assert_eq!((gv.codec.as_str(), gv.width, gv.packets), ("gif", 180, 20));

    let black = d.join("black.mp4");
    let st = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=black:size=360x640:rate=30", "-t", "1", "-pix_fmt", "yuv420p", "-c:v", "libx264"])
        .arg(&black)
        .status()
        .unwrap();
    assert!(st.success());
    let bad = verify(&t, &black, &Expect { frames: 30, fps: yunxin_export::Fps::new(30, 1), width: 360, height: 640, audio: true }).unwrap();
    assert!(bad.iter().any(|b| b.contains("第一帧是黑的")) && bad.iter().any(|b| b.contains("没有声音")) && bad.iter().any(|b| b.contains("色彩")), "{bad:?}");
}

struct Red;

impl FrameProducer for Red {
    fn format(&self) -> PixelFormat {
        PixelFormat::Rgba
    }
    fn frame(&mut self, _: u64, out: &mut [u8]) -> std::io::Result<()> {
        out.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[255, 0, 0, 255]));
        Ok(())
    }
}

#[test]
fn rgba_is_converted_with_bt709_matrix() {
    let t = tools();
    let d = dir("red");
    let out = d.join("red.mp4");
    let v = small(Codec::H264, Container::Mp4, EncoderChoice::Auto);
    let j = job(&out, v, 30, None);
    export(&t, &j, &|| Ok(Box::new(Red) as Box<dyn FrameProducer>), None, &Reporter::silent()).unwrap();
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&out).args(["-frames:v", "1", "-vf", "extractplanes=y", "-f", "rawvideo", "-"]).output().unwrap();
    let y = o.stdout.iter().map(|&v| v as f64).sum::<f64>() / o.stdout.len() as f64;
    assert!((y - 63.0).abs() < 3.0, "Y = {y}");
}
