
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use yunxin_media::*;

fn tools() -> Tools {
    Tools::locate(None).expect("需要 ffmpeg")
}

fn fixtures() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join("yunxin-media-test-v1");
        std::fs::create_dir_all(&dir).unwrap();
        let idx = "color=c=black:s=320x240:r=30:d=3,format=yuv420p,geq=lum='16+N*2':cb=128:cr=128";
        let vfr = "color=c=black:s=320x240:r=60:d=1.5,format=yuv420p,geq=lum='16+N*2':cb=128:cr=128,setpts='if(lt(N,30),N/30,1+(N-30)/60)/TB'";
        let gen: &[(&str, &str)] = &[
            ("idx.mp4", &format!("-f lavfi -i {idx} -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p")),
            ("idx_pc.mp4", &format!("-f lavfi -i {} -c:v libx264 -qp 0 -g 30 -pix_fmt yuvj420p", idx.replace("format=yuv420p", "format=yuvj420p"))),
            ("multi.mp4", "-f lavfi -i testsrc2=s=160x120:r=30:d=2 -f lavfi -i sine=f=440:d=2 -f lavfi -i sine=f=1000:d=2 -map 0 -map 1 -map 2 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac"),
            ("idx_a.mp4", &format!("-f lavfi -i {idx} -f lavfi -i sine=d=3 -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p -c:a aac")),
            ("idx_late_audio.mp4", &format!("-f lavfi -i {idx} -itsoffset 0.5 -f lavfi -i sine=d=2.5 -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p -c:a aac")),
            ("idx_late_video.mp4", &format!("-itsoffset 0.3 -f lavfi -i {idx} -f lavfi -i sine=d=3.3 -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p -c:a aac")),
            ("vfr_a.mp4", &format!("-f lavfi -i {vfr} -f lavfi -i sine=d=2.5 -fps_mode vfr -c:v libx264 -qp 0 -pix_fmt yuv420p -c:a aac")),
            ("vfr.mp4", &format!("-f lavfi -i {vfr} -fps_mode vfr -c:v libx264 -qp 0 -pix_fmt yuv420p")),
            ("av.mp4", "-f lavfi -i testsrc2=s=640x360:r=30:d=4 -f lavfi -i sine=f=440:d=4:sample_rate=48000 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest"),
            ("untagged720_bars.mp4", "-f lavfi -i smptehdbars=s=1280x720:r=30:d=2 -vf format=yuv420p,setparams=colorspace=unknown:color_primaries=unknown:color_trc=unknown:range=tv -c:v libx264 -preset ultrafast -crf 12 -pix_fmt yuv420p"),
            ("hdr.mp4", "-f lavfi -i testsrc2=s=640x360:r=30:d=1 -c:v libx265 -pix_fmt yuv420p10le -x265-params log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc -tag:v hvc1"),
            ("stereo.m4a", "-f lavfi -i sine=f=440:d=5:sample_rate=48000 -f lavfi -i sine=f=880:d=5:sample_rate=48000 -filter_complex amerge=inputs=2 -c:a aac"),
            ("img.png", "-f lavfi -i testsrc2=s=640x480 -frames:v 1"),
            ("long_tail.mkv", "-f lavfi -i testsrc2=s=160x120:r=30:d=2 -f lavfi -i sine=d=2.5 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac"),
            ("long_tail.webm", "-f lavfi -i testsrc2=s=160x120:r=30:d=2 -f lavfi -i sine=d=2.5 -c:v libvpx-vp9 -c:a libopus"),
            ("late_video.mkv", "-itsoffset 0.5 -f lavfi -i testsrc2=s=160x120:r=30:d=2 -f lavfi -i sine=d=3 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac"),
            ("shifted.mkv", "-f lavfi -i testsrc2=s=160x120:r=30:d=2 -f lavfi -i sine=d=2.5 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -output_ts_offset 5"),
        ];
        for (name, args) in gen {
            make(&dir, name, |out| {
                let mut c = Command::new(&tools().ffmpeg);
                c.args(["-hide_banner", "-loglevel", "error", "-y"]).args(args.split(' ')).arg(out);
                c
            });
        }
        make(&dir, "rot.mp4", |out| {
            let mut c = Command::new(&tools().ffmpeg);
            c.args(["-hide_banner", "-loglevel", "error", "-y", "-display_rotation", "90", "-i"]).arg(dir.join("av.mp4")).args(["-c", "copy"]).arg(out);
            c
        });
        if cfg!(target_os = "macos") {
            make(&dir, "img.heic", |out| {
                let mut c = Command::new("/usr/bin/sips");
                c.args(["-s", "format", "heic"]).arg(dir.join("img.png")).arg("--out").arg(out);
                c
            });
        }
        dir
    })
}

fn make(dir: &Path, name: &str, cmd: impl Fn(&Path) -> Command) {
    let dst = dir.join(name);
    if dst.is_file() {
        return;
    }
    let ext = Path::new(name).extension().unwrap().to_str().unwrap();
    let part = dir.join(format!("part-{}.{ext}", std::process::id()));
    let st = cmd(&part).stdout(std::process::Stdio::null()).status().unwrap();
    assert!(st.success(), "生成 {name} 失败");
    std::fs::rename(&part, &dst).unwrap();
}

fn f(name: &str) -> PathBuf {
    fixtures().join(name)
}

fn cache_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yunxin-media-cache-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn frame_no(fr: &Frame) -> i64 {
    (fr.data[0] as f64 * 219.0 / 255.0 / 2.0).round() as i64
}

#[test]
fn probe_real_files() {
    let t = tools();
    let rot = probe(&t, &f("rot.mp4")).unwrap();
    let v = rot.video.as_ref().unwrap();
    assert_eq!((v.width, v.height, v.rotation), (640, 360, 270));
    assert_eq!(v.display_size(), (360, 640));
    assert_eq!(rot.audio.as_ref().unwrap().channels, 1);

    let vfr = probe(&t, &f("vfr.mp4")).unwrap();
    assert!(vfr.video.unwrap().vfr);
    assert!((vfr.duration - 2.0).abs() < 0.05, "{}", vfr.duration);

    let hdr = probe(&t, &f("hdr.mp4")).unwrap().video.unwrap();
    assert!(hdr.color.hdr && hdr.bit_depth == 10);

    let a = probe(&t, &f("stereo.m4a")).unwrap();
    assert_eq!(a.kind, MediaKind::Audio);
    assert_eq!(a.audio.unwrap().channels, 2);

    let img = probe(&t, &f("img.png")).unwrap();
    assert_eq!((img.kind, img.duration), (MediaKind::Image, 0.0));
    if cfg!(target_os = "macos") {
        let h = probe(&t, &f("img.heic")).unwrap();
        assert_eq!(h.kind, MediaKind::Image);
        assert_eq!(h.video.unwrap().display_size(), (640, 480));
        assert_ne!(h.decode_path, h.path);
    }
    assert!(matches!(probe(&t, Path::new("/no/such.mp4")), Err(MediaError::NotFound(_))));
}

#[test]
fn probe_talking_head_with_icc() {
    let p = std::env::var_os("YX_E2E_SAMPLE").or_else(|| std::env::var_os("YUNXIN_ASR_SAMPLE")).map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures/验收口播.mp4"));
    if !p.is_file() {
        return;
    }
    let i = probe(&tools(), &p).unwrap();
    let v = i.video.unwrap();
    assert!(v.color.icc);
    assert_eq!(v.display_size(), (1080, 1920));
    assert!((i.duration - 41.27).abs() < 0.1);
}

const IDX_CLIPS: [(&str, f64); 4] = [("idx.mp4", 0.0), ("idx_a.mp4", 0.0), ("idx_late_audio.mp4", 0.0), ("idx_late_video.mp4", 0.3)];

fn nos(src: &Source, from: f64, to: f64, o: &FrameOpts) -> Vec<i64> {
    src.frames(from, to, o).unwrap().map(|r| frame_no(&r.unwrap())).collect()
}

#[test]
fn frame_accurate_seek_hw_and_sw() {
    for (name, off) in IDX_CLIPS {
        let src = Source::open(&tools(), &f(name)).unwrap();
        for hw in [true, false] {
            let o = FrameOpts { hw, ..FrameOpts::rgba(320, 240) };
            let at = |k: f64| off + k / 30.0;
            let ctx = format!("{name} hw={hw}");
            assert_eq!(nos(&src, at(45.0), at(46.0), &o), vec![45], "{ctx}");
            for k in [0, 1, 15, 29, 30, 31, 45, 59, 60, 89] {
                let fr = src.frame_at(at(k as f64), &o).unwrap();
                assert_eq!(frame_no(&fr), k, "{ctx} 第 {k} 帧");
                assert_eq!(fr.data.len(), 320 * 240 * 4);
            }
            assert_eq!(frame_no(&src.frame_at(at(40.3), &o).unwrap()), 40, "{ctx}");
            assert_eq!(frame_no(&src.frame_at(at(40.7), &o).unwrap()), 41, "{ctx}");
            assert_eq!(frame_no(&src.frame_at(99.0, &o).unwrap()), 89, "{ctx} 超出时长取最后一帧");
            let mut it = src.frames(at(15.0), at(45.0), &o).unwrap();
            let got: Vec<i64> = it.by_ref().map(|r| frame_no(&r.unwrap())).collect();
            assert_eq!(got, (15..45).collect::<Vec<_>>(), "{ctx}");
            assert_eq!(it.is_hw(), hw && cfg!(target_os = "macos"), "{ctx} 硬解不该退回软解");
            let mut seams = vec![];
            for (a, b) in [(0.0, 31.0), (31.0, 47.0), (47.0, 90.0)] {
                seams.extend(nos(&src, at(a), at(b), &o));
            }
            assert_eq!(seams, (0..90).collect::<Vec<_>>(), "{ctx}");
            assert_eq!(nos(&src, at(10.0), at(40.0), &FrameOpts { fps: Some(15.0), ..o }), (10..40).step_by(2).collect::<Vec<_>>(), "{ctx}");
            assert_eq!(src.frames(at(75.0), at(120.0), &o).unwrap().count(), 15, "{ctx}");
        }
    }
}

#[test]
fn vfr_maps_time_to_the_right_frame() {
    for name in ["vfr.mp4", "vfr_a.mp4"] {
        let src = Source::open(&tools(), &f(name)).unwrap();
        for hw in [true, false] {
            let o = FrameOpts { fps: Some(30.0), hw, ..FrameOpts::rgba(320, 240) };
            assert_eq!(frame_no(&src.frame_at(0.5, &o).unwrap()), 15, "{name}");
            assert_eq!(frame_no(&src.frame_at(1.5, &o).unwrap()), 60, "{name}");
            assert_eq!(nos(&src, 0.9, 1.2, &o), vec![27, 28, 29, 30, 32, 34, 36, 38, 40], "{name} hw={hw}");
            assert_eq!(nos(&src, 1.2, 1.3, &o), vec![42, 44, 46], "{name} hw={hw}");
        }
    }
}

#[test]
fn rotated_hdr_image_heic_and_nv12() {
    let t = tools();
    let rot = Source::open(&t, &f("rot.mp4")).unwrap();
    let (w, h) = rot.info().video.as_ref().unwrap().fit_within(180, 320);
    assert_eq!((w, h), (180, 320));
    assert_eq!(rot.frame_at(1.0, &FrameOpts::rgba(w, h)).unwrap().data.len(), 180 * 320 * 4);

    let hdr = Source::open(&t, &f("hdr.mp4")).unwrap();
    for hw in [true, false] {
        let fr = hdr.frame_at(0.5, &FrameOpts { hw, ..FrameOpts::rgba(320, 180) }).unwrap();
        assert!(fr.data.iter().any(|&b| b > 50), "HDR 出帧不能全黑 hw={hw}");
    }

    let img = Source::open(&t, &f("img.png")).unwrap();
    let frames: Vec<Frame> = img.frames(0.0, 1.0, &FrameOpts { fps: Some(30.0), ..FrameOpts::rgba(64, 48) }).unwrap().map(Result::unwrap).collect();
    assert_eq!(frames.len(), 30);
    assert!(frames.iter().all(|x| x.data == frames[0].data));
    if cfg!(target_os = "macos") {
        let heic = Source::open(&t, &f("img.heic")).unwrap();
        assert_eq!(heic.frame_at(3.0, &FrameOpts::rgba(64, 48)).unwrap().data.len(), 64 * 48 * 4);
    }

    let av = Source::open(&t, &f("av.mp4")).unwrap();
    let nv = av.frame_at(1.0, &FrameOpts { format: PixFmt::Nv12, ..FrameOpts::rgba(161, 91) }).unwrap();
    assert_eq!((nv.width, nv.height, nv.data.len()), (160, 90, 160 * 90 * 3 / 2));
    assert!(Source::open(&t, &f("stereo.m4a")).is_err());
}

#[test]
fn audio_decode_and_stream() {
    let t = tools();
    let all = decode_audio(&t, &f("stereo.m4a"), &AudioOpts::new(16000, 1)).unwrap();
    assert!((all.len() as i64 - 80000).abs() < 2000, "{}", all.len());
    let peak = all.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.05 && peak <= 1.0, "{peak}");
    let st = decode_audio(&t, &f("stereo.m4a"), &AudioOpts { from: 1.0, to: Some(2.0), ..AudioOpts::new(48000, 2) }).unwrap();
    assert!((st.len() as i64 - 96000).abs() < 100, "{}", st.len());
    let mut s = AudioStream::open(&t, &f("av.mp4"), &AudioOpts::new(8000, 1)).unwrap();
    let mut buf = vec![0f32; 1000];
    let mut total = 0;
    loop {
        let n = s.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        total += n;
    }
    assert!((total as i64 - 32000).abs() < 1000, "{total}");
    assert!(decode_audio(&t, &f("idx.mp4"), &AudioOpts::new(16000, 1)).is_err(), "没音轨要报错");
}

#[test]
fn waveform_is_cached() {
    let t = tools();
    let dir = cache_dir("wave");
    let p = waveform(&t, &f("stereo.m4a"), &dir).unwrap();
    assert!((p.levels[0].len() as i64 - 1000).abs() < 20, "{}", p.levels[0].len());
    assert!(p.levels[0][500][1] > 1000 && p.levels[0][500][0] < -1000);
    assert!(p.levels.last().unwrap().len() <= 256);
    assert_eq!(std::fs::read_dir(dir.join("wave")).unwrap().count(), 1);
    assert_eq!(waveform(&t, &f("stereo.m4a"), &dir).unwrap(), p);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn filmstrip_is_cached_jpeg() {
    let t = tools();
    let dir = cache_dir("thumbs");
    let s = filmstrip(&t, &f("rot.mp4"), 6, 160, 90, &dir).unwrap();
    assert_eq!((s.thumb_w, s.thumb_h, s.times.len()), (50, 90, 6));
    let jpg = probe(&t, &s.path).unwrap().video.unwrap();
    assert_eq!((jpg.width, jpg.height), (300, 90));
    let again = std::time::Instant::now();
    assert_eq!(filmstrip(&t, &f("rot.mp4"), 6, 160, 90, &dir).unwrap().path, s.path);
    assert!(again.elapsed().as_millis() < 500);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn proxy_progress_and_cancel() {
    let t = tools();
    let dir = cache_dir("proxy");
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("p.mp4");
    let mut seen = vec![];
    make_proxy(&t, &f("rot.mp4"), &dst, &ProxyOpts { short_side: 180, kbps: 500 }, &AtomicBool::new(false), |p| seen.push(p)).unwrap();
    assert_eq!(seen.last(), Some(&1.0));
    assert!(seen.windows(2).all(|w| w[0] <= w[1]));
    let i = probe(&t, &dst).unwrap();
    assert_eq!(i.video.unwrap().display_size(), (180, 320));
    assert!(i.audio.is_some());
    assert!((i.duration - 4.0).abs() < 0.1);

    let dst2 = dir.join("c.mp4");
    let r = make_proxy(&t, &f("rot.mp4"), &dst2, &ProxyOpts::default(), &AtomicBool::new(true), |_| {});
    assert!(matches!(r, Err(MediaError::Cancelled)));
    assert!(!dst2.exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "不能留半截文件");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn freq(x: &[f32], rate: f64) -> f64 {
    let z = x.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
    z as f64 / 2.0 / (x.len() as f64 / rate)
}

#[test]
fn pick_audio_stream() {
    let t = tools();
    let i = probe(&t, &f("multi.mp4")).unwrap();
    assert_eq!(i.audio_streams.len(), 2);
    let a = |stream| decode_audio(&t, &f("multi.mp4"), &AudioOpts { stream, from: 0.5, to: Some(1.5), ..AudioOpts::new(16000, 1) }).unwrap();
    let (def, first, second) = (a(None), a(Some(0)), a(Some(1)));
    assert!((freq(&def, 16000.0) - 440.0).abs() < 10.0);
    assert_eq!(def, first, "不选音轨和选第 0 条一样");
    assert!((freq(&second, 16000.0) - 1000.0).abs() < 10.0, "{}", freq(&second, 16000.0));
    assert!(decode_audio(&t, &f("multi.mp4"), &AudioOpts { stream: Some(2), ..AudioOpts::new(16000, 1) }).is_err());
}

#[test]
fn nv12_colour_tags_match_pixels() {
    let t = tools();
    let lim = Source::open(&t, &f("idx.mp4")).unwrap();
    assert_eq!(lim.color(), FrameColor { matrix: Matrix::Bt601, full_range: false, tonemapped: false });
    let full = Source::open(&t, &f("idx_pc.mp4")).unwrap();
    assert!(full.color().full_range);
    let full_y = |k: i64| (2.0 * k as f64 * 255.0 / 219.0).round() as i64;
    for hw in [false, true] {
        let o = FrameOpts { hw, format: PixFmt::Nv12, ..FrameOpts::rgba(320, 240) };
        for (src, k, want) in [(&lim, 60, 136), (&lim, 10, 36), (&full, 60, full_y(60)), (&full, 10, full_y(10))] {
            let y = src.frames(k as f64 / 30.0, (k + 1) as f64 / 30.0, &o).unwrap().next().unwrap().unwrap().data[0] as i64;
            assert!((y - want).abs() <= 1, "hw={hw} k={k} y={y} 应为 {want}");
        }
    }
    let hdr = Source::open(&t, &f("hdr.mp4")).unwrap();
    assert_eq!(hdr.color(), FrameColor { matrix: Matrix::Bt709, full_range: false, tonemapped: true });
}

#[test]
fn hdr_software_tonemap_close_to_videotoolbox() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let hdr = Source::open(&tools(), &f("hdr.mp4")).unwrap();
    let get = |hw| hdr.frames(0.5, 0.5 + 1.0 / 30.0, &FrameOpts { hw, ..FrameOpts::rgba(320, 180) }).unwrap().next().unwrap().unwrap().data;
    let (sw, vt) = (get(false), get(true));
    let diff = sw.iter().zip(&vt).map(|(a, b)| (*a as i64 - *b as i64).abs()).sum::<i64>() as f64 / sw.len() as f64;
    let mean = sw.iter().map(|&x| x as f64).sum::<f64>() / sw.len() as f64;
    assert!(diff < 30.0 && mean > 40.0, "软解和硬解差 {diff:.1}，平均亮度 {mean:.1}");
}

#[test]
fn proxy_decodes_like_original_for_untagged_hd() {
    let t = tools();
    let orig = Source::open(&t, &f("untagged720_bars.mp4")).unwrap();
    assert!(orig.info().video.as_ref().unwrap().color.space.is_none(), "测试片必须没标矩阵");
    let dir = cache_dir("proxycol");
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("p.mp4");
    make_proxy(&t, &f("untagged720_bars.mp4"), &dst, &ProxyOpts { short_side: 360, kbps: 8000 }, &AtomicBool::new(false), |_| {}).unwrap();
    let proxy = Source::open(&t, &dst).unwrap();
    assert_eq!(proxy.color(), orig.color());
    let o = FrameOpts::rgba(640, 360);
    let (a, b) = (orig.frame_at(1.0, &o).unwrap().data, proxy.frame_at(1.0, &o).unwrap().data);
    let diff = a.iter().zip(&b).map(|(x, y)| (*x as i64 - *y as i64).abs()).sum::<i64>() as f64 / a.len() as f64;
    let bias: Vec<f64> = (0..3).map(|c| a.iter().zip(&b).skip(c).step_by(4).map(|(x, y)| *x as f64 - *y as f64).sum::<f64>() / (a.len() / 4) as f64).collect();
    eprintln!("代理和原片平均差 {diff:.2}/255，各通道偏差 {bias:.2?}");
    assert!(diff < 1.5, "代理和原片平均差 {diff:.2}/255");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn matroska_video_end_comes_from_the_stream_tag_not_the_longer_audio() {
    let t = tools();
    for (name, end, total) in [("long_tail.mkv", 2.0, 2.5), ("long_tail.webm", 2.0, 2.5), ("late_video.mkv", 2.5, 3.0), ("shifted.mkv", 2.0, 2.5)] {
        let info = probe(&t, &f(name)).unwrap();
        assert!((info.video_duration - end).abs() <= 1.0 / 30.0, "{name}: {}", info.video_duration);
        if name != "shifted.mkv" {
            assert!((info.duration - total).abs() < 0.05, "{name}: {}", info.duration);
        }
    }
}

#[test]
fn video_end_counts_as_guessed_only_without_stream_length_or_tag() {
    let t = tools();
    for name in ["idx.mp4", "long_tail.mkv", "long_tail.webm"] {
        assert!(!probe(&t, &f(name)).unwrap().video_end_guessed, "{name}");
    }
    let dir = cache_dir("untagged");
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = std::fs::read(f("long_tail.mkv")).unwrap();
    for i in 0..bytes.len() - 8 {
        if &bytes[i..i + 8] == b"DURATION" {
            bytes[i] = b'X';
        }
    }
    std::fs::write(dir.join("untagged.mkv"), bytes).unwrap();
    let info = probe(&t, &dir.join("untagged.mkv")).unwrap();
    assert!(info.video_end_guessed && info.video_duration == info.duration, "{} {}", info.video_duration, info.duration);
    std::fs::remove_dir_all(&dir).unwrap();
}
