#![cfg(target_os = "macos")]

use std::os::unix::fs::PermissionsExt;
use yunxin_export::testkit::Pattern;
use yunxin_export::*;

struct Cancel(Pattern, Option<(u64, Reporter)>);

impl FrameProducer for Cancel {
    fn format(&self) -> PixelFormat {
        self.0.format
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        if let Some((at, r)) = &self.1 {
            if i == *at {
                r.cancel();
            }
        }
        self.0.frame(i, out)
    }
}

#[test]
fn hardware_failure_is_retried_next_export_and_resume_keeps_the_chunk_encoder() {
    let real = Tools::locate(None).unwrap();
    let d = std::env::temp_dir().join(format!("yx-encoder-retry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let flag = d.join("busy");
    let wrapper = d.join("ffmpeg.sh");
    let script = format!(
        "#!/bin/sh\nif [ -e '{}' ]; then case \"$*\" in *'-f null'*) ;; *h264_videotoolbox*) echo busy >&2; exit 1;; esac; fi\nexec '{}' \"$@\"\n",
        flag.display(),
        real.ffmpeg.display()
    );
    std::fs::write(&wrapper, script).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let t = Tools { ffmpeg: wrapper, ..real };
    let mut video = VideoSettings::preset(Resolution::P720, 16, 9, 30);
    (video.width, video.height) = (64, 64);
    let run = |name: &str, cancel: Option<u64>| {
        let job = ExportJob { out: d.join(name), video: video.clone(), frames: 90, audio: None, key: "k".into(), workers: 1 };
        let r = Reporter::silent();
        let stop = cancel.map(|at| (at, r.clone()));
        let make = move || Ok(Box::new(Cancel(Pattern { width: 64, height: 64, format: PixelFormat::Nv12 }, stop.clone())) as Box<dyn FrameProducer>);
        export(&t, &job, &make, None, &r)
    };
    let frames = |name: &str| probe(&t, &d.join(name)).unwrap().stream("video").unwrap().packets;

    std::fs::write(&flag, "").unwrap();
    assert_eq!(run("a.mp4", None).unwrap().encoder, "libx264");
    let lower = d.join(".b.mp4.yx-parts");
    let higher = d.join(".b.mp4.yx-parts-1");
    std::fs::create_dir(&lower).unwrap();
    assert!(matches!(run("b.mp4", Some(45)), Err(ExportError::Cancelled)));
    assert!(higher.join("c000000000.mp4").is_file());
    std::fs::remove_dir(&lower).unwrap();
    std::fs::remove_file(&flag).unwrap();
    assert_eq!(run("c.mp4", None).unwrap().encoder, "h264_videotoolbox");
    let resumed = run("b.mp4", None).unwrap();
    assert_eq!((resumed.encoder.as_str(), resumed.reused, frames("b.mp4")), ("libx264", 1, 90));
    assert!(!lower.exists() && !higher.exists());

    assert!(matches!(run("d.mp4", Some(45)), Err(ExportError::Cancelled)));
    std::fs::write(&flag, "").unwrap();
    let redone = run("d.mp4", None).unwrap();
    assert_eq!((redone.encoder.as_str(), redone.reused, frames("d.mp4")), ("libx264", 0, 90));
    let _ = std::fs::remove_dir_all(&d);
}
