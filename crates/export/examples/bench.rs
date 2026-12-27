
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;
use yunxin_export::testkit::{ClipFrames, Tone};
use yunxin_export::*;

const W: u32 = 1080;
const H: u32 = 1920;
const FPS: u32 = 30;
const FRAMES: u64 = 900;

fn main() {
    let t = Tools::locate(None).unwrap();
    let dir = std::env::temp_dir().join("yx-export-bench");
    std::fs::create_dir_all(&dir).unwrap();
    let clip: PathBuf = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        let p = dir.join("foot.mp4");
        if !p.exists() {
            let ok = Command::new(&t.ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=1080x1920:rate=30,noise=alls=12:allf=t", "-t", "30"])
                .args(["-c:v", "h264_videotoolbox", "-b:v", "16M", "-profile:v", "high"])
                .arg(&p)
                .status()
                .unwrap();
            assert!(ok.success());
        }
        p
    });
    let captions: Vec<(u64, u64)> = (0..15).map(|k| (k * 60, k * 60 + 54)).collect();

    let frame = vec![128u8; PixelFormat::Nv12.frame_len(W, H)];
    let mut p = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "nv12", "-s", "1080x1920", "-i", "-", "-f", "null", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let s = Instant::now();
    let mut stdin = p.stdin.take().unwrap();
    for _ in 0..FRAMES {
        stdin.write_all(&frame).unwrap();
    }
    drop(stdin);
    p.wait().unwrap();
    let el = s.elapsed().as_secs_f64();
    println!("管道 NV12 1080×1920：{FRAMES} 帧 {el:.2} 秒 = {:.0} 帧/秒，{:.1} GB/s", FRAMES as f64 / el, frame.len() as f64 * FRAMES as f64 / el / 1e9);

    let boxes: String = captions.iter().map(|&(a, b)| format!(",drawbox=x=270:y=1536:w=540:h=120:color=white@0.75:t=fill:enable='between(n,{a},{})'", b - 1)).collect();
    let out = dir.join("layered.mp4");
    let s = Instant::now();
    let ok = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-hwaccel", "videotoolbox", "-i"])
        .arg(&clip)
        .args(["-vf", &format!("scale=1080:1920,format=nv12{boxes}"), "-frames:v", "900", "-an", "-c:v", "h264_videotoolbox", "-b:v", "8M"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(ok.success());
    println!("分层（全在 ffmpeg 里）：{:.2} 秒", s.elapsed().as_secs_f64());

    for (fmt, workers) in [(PixelFormat::Nv12, 1), (PixelFormat::Nv12, 2), (PixelFormat::Nv12, 4), (PixelFormat::Nv12, 6), (PixelFormat::Nv12, 8), (PixelFormat::Rgba, 4)] {
        run(&t, &dir, &clip, &captions, fmt, workers, EncoderChoice::Auto, Codec::H264);
    }
    run(&t, &dir, &clip, &captions, PixelFormat::Nv12, 4, EncoderChoice::Auto, Codec::Hevc);
    run(&t, &dir, &clip, &captions, PixelFormat::Nv12, 0, EncoderChoice::Software, Codec::H264);
}

#[allow(clippy::too_many_arguments)]
fn run(t: &Tools, dir: &Path, clip: &Path, captions: &[(u64, u64)], fmt: PixelFormat, workers: usize, enc: EncoderChoice, codec: Codec) {
    let mut v = VideoSettings::preset(Resolution::P1080, 9, 16, FPS);
    (v.encoder, v.codec) = (enc, codec);
    let out = dir.join(format!("full-{fmt:?}-{workers}-{codec:?}-{enc:?}.mp4"));
    let _ = std::fs::remove_file(&out);
    let job = ExportJob { out: out.clone(), video: v, frames: FRAMES, audio: Some(AudioSettings { bitrate_kbps: 192, loudness: Some(-14.0) }), key: "bench".into(), workers };
    let make = || {
        let mut c = ClipFrames::open(t, clip, W, H, FPS, fmt)?;
        c.captions = captions.to_vec();
        Ok(Box::new(c) as Box<dyn FrameProducer>)
    };
    let mut tone = Tone { amp: 0.2 };
    let s = Instant::now();
    let sum = export(t, &job, &make, Some(&mut tone), &Reporter::silent()).unwrap();
    let el = s.elapsed().as_secs_f64();
    let bad = verify(t, &out, &Expect { frames: FRAMES, fps: yunxin_export::Fps::new(FPS, 1), width: W, height: H, audio: true }).unwrap();
    let dec = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&out).args(["-f", "null", "-"]).output().unwrap();
    let errs = String::from_utf8_lossy(&dec.stderr).lines().count();
    println!(
        "全管线 {fmt:?} {codec:?} {}，{} 线程，{} 段：{el:.2} 秒（实时的 {:.1} 倍快），校验问题 {bad:?}，解码报错 {errs} 行，{:.1} MB",
        sum.encoder,
        sum.workers,
        sum.chunks,
        30.0 / el,
        std::fs::metadata(&out).unwrap().len() as f64 / 1e6
    );
}
