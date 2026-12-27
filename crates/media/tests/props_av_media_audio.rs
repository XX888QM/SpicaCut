
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use yunxin_media::*;


struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn f64(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
}


fn tools() -> Tools {
    Tools::locate(None).expect("需要 ffmpeg")
}

const MAC: bool = cfg!(target_os = "macos");

fn fixtures() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join("yunxin-media-props-v2");
        std::fs::create_dir_all(&dir).unwrap();
        let idx = "color=c=black:s=320x240:r=30:d=3,format=yuv420p,geq=lum='if(gte(mod(floor(N/pow(2,floor(X/40))),2),1),235,16)':cb=128:cr=128";
        let ramp = "nullsrc=s=256x64:r=30:d=1,format=yuv420p,geq=lum='X':cb=128:cr=128";
        let ramp10 = "nullsrc=s=256x64:r=30:d=1,format=yuv420p10le,geq=lum='4*X':cb=512:cr=512";
        let hdr = |transfer: &str, matrix: bool, bits: u8| {
            if MAC && bits == 10 {
                let space = if matrix { "bt2020nc" } else { "unknown" };
                return format!("-vf format=p010le,setparams=range=tv:colorspace={space}:color_primaries=bt2020:color_trc={transfer} -c:v hevc_videotoolbox -allow_sw 1 -profile:v main10 -pix_fmt p010le -b:v 4000k -tag:v hvc1");
            }
            let pix = if bits == 10 { "yuv420p10le" } else { "yuv420p" };
            format!(
                "-c:v libx265 -pix_fmt {pix} -x265-params log-level=error:colorprim=bt2020:transfer={transfer}{} -tag:v hvc1",
                if matrix { ":colormatrix=bt2020nc" } else { "" }
            )
        };
        let tag = |m: &str| format!("-vf format=yuv420p,setparams=colorspace={m}:color_primaries={m}:color_trc={m}:range=tv -c:v libx264 -preset ultrafast -crf 12 -pix_fmt yuv420p -colorspace {m} -color_primaries {m} -color_trc {m} -color_range tv");
        let gen: Vec<(&str, String)> = vec![
            ("idx.mp4", format!("-f lavfi -i {idx} -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p")),
            ("idx_a.mp4", format!("-f lavfi -i {idx} -f lavfi -i sine=d=3 -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p -c:a aac")),
            ("idx_late_audio.mp4", format!("-f lavfi -i {idx} -itsoffset 0.5 -f lavfi -i sine=d=2.5 -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p -c:a aac")),
            ("idx_late_video.mp4", format!("-itsoffset 0.3 -f lavfi -i {idx} -f lavfi -i sine=d=3.3 -c:v libx264 -qp 0 -g 30 -pix_fmt yuv420p -c:a aac")),
            ("idx_long_audio.mp4", format!("-f lavfi -i {} -f lavfi -i sine=d=1 -c:v libx264 -qp 0 -g 20 -pix_fmt yuv420p -c:a aac", idx.replace("r=30:d=3", "r=20:d=0.6"))),
            ("idx_pc.mp4", format!("-f lavfi -i {} -c:v libx264 -qp 0 -g 30 -pix_fmt yuvj420p", idx.replace("format=yuv420p", "format=yuvj420p"))),
            ("ramp10_pq.mp4", format!("-f lavfi -i {ramp10} {}", hdr("smpte2084", true, 10))),
            ("ramp10_hlg.mp4", format!("-f lavfi -i {ramp10} {}", hdr("arib-std-b67", true, 10))),
            ("ramp8_pq.mp4", format!("-f lavfi -i {ramp} {}", hdr("smpte2084", true, 8))),
            ("ramp8_hlg.mp4", format!("-f lavfi -i {ramp} {}", hdr("arib-std-b67", true, 8))),
            ("bars10_pq.mp4", format!("-f lavfi -i testsrc2=s=640x360:r=30:d=1 {}", hdr("smpte2084", true, 10))),
            ("bars10_pq_nomatrix.mp4", format!("-f lavfi -i testsrc2=s=640x360:r=30:d=1 {}", hdr("smpte2084", false, 10))),
            ("untagged720.mp4", "-f lavfi -i smptehdbars=s=1280x720:r=30:d=1 -vf format=yuv420p,setparams=colorspace=unknown:color_primaries=unknown:color_trc=unknown:range=tv -c:v libx264 -preset ultrafast -crf 12 -pix_fmt yuv420p".into()),
            ("tagged709_small.mp4", format!("-f lavfi -i smptebars=s=320x240:r=30:d=1 {}", tag("bt709"))),
            ("tagged601_hd.mp4", format!("-f lavfi -i smptehdbars=s=1280x720:r=30:d=1 {}", tag("smpte170m"))),
        ];
        for (name, args) in &gen {
            make(&dir, name, |out| {
                let mut c = Command::new(&tools().ffmpeg);
                c.args(["-hide_banner", "-loglevel", "error", "-y"]).args(args.split(' ')).arg(out);
                c
            });
        }
        make(&dir, "idx_offset.mp4", |out| {
            let mut c = Command::new(&tools().ffmpeg);
            c.args(["-v", "error", "-itsoffset", "0.01", "-i"]).arg(dir.join("idx.mp4"))
                .args(["-f", "lavfi", "-i", "sine=d=3.1", "-c:v", "copy", "-c:a", "aac"]).arg(out);
            c
        });
        for (name, late) in [("idx_sparse.mp4", false), ("idx_sparse_late.mp4", true)] {
            make(&dir, name, |out| {
                let mut c = Command::new(&tools().ffmpeg);
                c.args(["-v", "error", "-t", "1"]);
                if late { c.args(["-itsoffset", "0.01"]); }
                c.arg("-i").arg(dir.join("idx.mp4"));
                if late { c.args(["-f", "lavfi", "-i", "sine=d=1.1", "-enc_time_base:v", "1:30000", "-c:a", "aac"]); }
                c.args(["-vf", "select='not(between(n,8,16))'", "-fps_mode", "vfr", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p"]).arg(out);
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
    let part = dir.join(format!("part-{}-{name}.{ext}", std::process::id()));
    let st = cmd(&part).stdout(std::process::Stdio::null()).status().unwrap();
    assert!(st.success(), "生成 {name} 失败");
    std::fs::rename(&part, &dst).unwrap();
}

fn f(name: &str) -> PathBuf {
    fixtures().join(name)
}

fn hdr_source(name: &str) -> Source {
    let src = Source::open(&tools(), &f(name)).unwrap();
    let v = src.info().video.as_ref().unwrap();
    let pix = if name.starts_with("ramp8_") { "yuv420p" } else { "yuv420p10le" };
    let trc = if name.ends_with("_hlg.mp4") { "arib-std-b67" } else { "smpte2084" };
    assert_eq!(v.pix_fmt, pix, "{name}");
    assert_eq!(v.color.primaries.as_deref(), Some("bt2020"), "{name}");
    assert_eq!(v.color.transfer.as_deref(), Some(trc), "{name}");
    assert_eq!(v.color.space.as_deref(), (!name.contains("nomatrix")).then_some("bt2020nc"), "{name}");
    src
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yunxin-media-props-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn frame_no(fr: &Frame) -> i64 {
    let w = fr.width as usize;
    (0..8).map(|i| ((fr.data[((2 * i + 1) * w / 16) * 4] > 128) as i64) << i).sum()
}

fn nos(src: &Source, from: f64, to: f64, o: &FrameOpts) -> Vec<i64> {
    src.frames(from, to, o).unwrap().map(|r| frame_no(&r.unwrap())).collect()
}

const IDX: [(&str, f64); 4] = [("idx.mp4", 0.0), ("idx_a.mp4", 0.0), ("idx_late_audio.mp4", 0.0), ("idx_late_video.mp4", 0.3)];
const N: i64 = 90;

fn small() -> FrameOpts {
    FrameOpts { hw: false, ..FrameOpts::rgba(32, 24) }
}


#[test]
fn b001_any_chunking_rejoins_to_each_frame_once() {
    let srcs: Vec<Source> = IDX.iter().map(|(n, _)| Source::open(&tools(), &f(n)).unwrap()).collect();
    let mut rng = Rng::new(0xB001);
    let mut cases: Vec<(usize, bool, Vec<i64>)> = vec![(1, false, vec![0, 31, 47, 90]), (1, MAC, vec![0, 31, 47, 90])];
    for k in 0..14 {
        let clip = k % IDX.len();
        let hw = MAC && rng.below(3) == 0;
        let pieces = 1 + rng.below(5) as usize;
        let mut cuts: Vec<i64> = (0..pieces - 1).map(|_| 1 + rng.below(N as u64 - 1) as i64).collect();
        cuts.extend([0, N]);
        cuts.sort();
        cuts.dedup();
        cases.push((clip, hw, cuts));
    }
    let all: Vec<i64> = (0..N).collect();
    for (i, (clip, hw, cuts)) in cases.iter().enumerate() {
        let (name, off) = IDX[*clip];
        let o = FrameOpts { hw: *hw, ..small() };
        let at = |k: i64| off + k as f64 / 30.0;
        let got: Vec<i64> = cuts.windows(2).flat_map(|w| nos(&srcs[*clip], at(w[0]), at(w[1]), &o)).collect();
        assert_eq!(got, all, "种子 0xB001 第 {i} 组：{name} hw={hw} 切点 {cuts:?}");
    }
}

#[test]
fn b001_any_start_any_rate_gives_nearest_frames() {
    let srcs: Vec<Source> = IDX.iter().map(|(n, _)| Source::open(&tools(), &f(n)).unwrap()).collect();
    let mut rng = Rng::new(0xB0011);
    let mut cases: Vec<(usize, bool, f64, i64, i64, f64)> = vec![(1, false, 30.0, 15, 30, 0.0), (1, MAC, 30.0, 15, 30, 0.0), (1, false, 30.0, 15, 30, 0.3), (1, false, 30.0, 15, 30, -0.3)];
    for k in 0..40 {
        let s = rng.below(N as u64 - 1) as i64;
        let len = 1 + rng.below((N - 1 - s).min(30) as u64) as i64;
        let frac = (rng.below(81) as f64 - 40.0) / 100.0;
        let frac = if s == 0 { frac.abs() } else { frac };
        let fps = rng.pick(&[30.0, 30.0, 15.0, 25.0, 20.0, 50.0, 45.0, 60.0]);
        cases.push((k % IDX.len(), MAC && rng.below(4) == 0, fps, s, len, if fps == 30.0 { frac } else { 0.0 }));
    }
    for (i, &(clip, hw, fps, s, len, frac)) in cases.iter().enumerate() {
        let (name, off) = IDX[clip];
        let o = FrameOpts { hw, fps: Some(fps), ..small() };
        let (from, to) = (off + (s as f64 + frac) / 30.0, off + ((s + len) as f64 + frac) / 30.0);
        let n = ((len as f64 / 30.0 * fps) - 1e-6).ceil().max(1.0) as i64;
        let want: Vec<i64> = (0..n).map(|k| (s as f64 + frac + k as f64 * 30.0 / fps).round() as i64).collect();
        let it = srcs[clip].frames(from, to, &o).unwrap();
        assert_eq!(it.len_hint() as i64, n, "种子 0xB0011 第 {i} 组 len_hint");
        let got: Vec<i64> = it.map(|r| frame_no(&r.unwrap())).collect();
        let ctx = format!("种子 0xB0011 第 {i} 组：{name} hw={hw} fps={fps} 从第 {s}+{frac} 帧起 {len} 帧：出 {got:?} 理想 {want:?}");
        if fps <= 30.0 {
            assert_eq!(got, want, "{ctx}");
        } else {
            assert_eq!(got.len(), want.len(), "{ctx}");
            assert!(got.iter().zip(&want).all(|(g, w)| (g - w).abs() <= 1), "{ctx} 偏出一帧以外");
            assert!(got.windows(2).all(|w| w[1] >= w[0]), "{ctx} 往回走了");
            assert!((got[0]..=*got.last().unwrap()).all(|k| got.contains(&k)), "{ctx} 中间有原帧被跳过");
        }
    }
}

#[test]
fn b001_frame_at_picks_nearest_frame() {
    let srcs: Vec<Source> = IDX.iter().map(|(n, _)| Source::open(&tools(), &f(n)).unwrap()).collect();
    let mut rng = Rng::new(0xB0012);
    for (us, want) in [(16_666, 0), (16_667, 1), (49_999, 1), (50_000, 2), (50_001, 2), (150_000, 5)] {
        let t = us as f64 / 1e6;
        let frame = srcs[0].frame_at(t, &small()).unwrap();
        assert_eq!(frame.t, t);
        assert_eq!(frame_no(&frame), want, "{us}");
    }
    let mut cases: Vec<(usize, f64)> = vec![(1, 40.3), (1, 40.7), (3, -0.4), (2, 200.0), (1, 89.0)];
    for k in 0..26 {
        cases.push((k % IDX.len(), rng.below(N as u64) as f64 + rng.f64() * 0.8 - 0.4));
    }
    for (i, &(clip, kf)) in cases.iter().enumerate() {
        let (name, off) = IDX[clip];
        let want = (kf.round() as i64).clamp(0, N - 1);
        let got = frame_no(&srcs[clip].frame_at(off + kf / 30.0, &small()).unwrap());
        assert_eq!(got, want, "种子 0xB0012 第 {i} 组：{name} 第 {kf:.3} 帧处");
    }
}

#[test]
fn b001_video_end_includes_start_offset_but_excludes_audio_tail() {
    let src = Source::open(&tools(), &f("idx_long_audio.mp4")).unwrap();
    assert_eq!(src.info().duration, 1.0);
    assert_eq!(src.video_duration(), 0.6);
    assert_eq!(frame_no(&src.frame_at(0.9, &small()).unwrap()), 11);
    let delayed = Source::open(&tools(), &f("idx_late_video.mp4")).unwrap();
    assert_eq!(delayed.video_duration(), 3.3);
    assert_eq!(frame_no(&delayed.frame_at(3.3, &small()).unwrap()), 89);
    let offset = Source::open(&tools(), &f("idx_offset.mp4")).unwrap();
    assert_eq!(frame_no(&offset.frame_at(0.055, &small()).unwrap()), 1);
    assert_eq!(frame_no(&offset.frame_at(0.065, &small()).unwrap()), 2);
}

#[test]
fn b001_sparse_vfr_seek_matches_continuous_decode() {
    for name in ["idx_sparse.mp4", "idx_sparse_late.mp4"] {
        let src = Source::open(&tools(), &f(name)).unwrap();
        assert_eq!(src.fps(), 21.0);
        assert_eq!(src.info().video.as_ref().unwrap().nominal_fps, 30.0);
        for (fps, start) in [(None, 8), (Some(30.0), 11)] {
            let rate = fps.unwrap_or(src.fps());
            for hw in [false, MAC] {
                let opts = FrameOpts { fps, hw, ..small() };
                let full = nos(&src, 0.0, 1.0, &opts);
                assert_eq!(full.len(), rate as usize);
                assert_eq!(full[start..start + 4], [7; 4]);
                for k in [start, start + 3] {
                    let t = k as f64 / rate;
                    assert_eq!(nos(&src, t, 1.0, &opts), full[k..], "{name} hw={hw} rate={rate} k={k}");
                    assert_eq!(frame_no(&src.frame_at(t, &opts).unwrap()), full[k]);
                }
            }
        }
    }
}


fn ramp_cols(src: &Source, t: f64, hw: bool, fmt: PixFmt) -> Vec<i64> {
    let o = FrameOpts { hw, format: fmt, ..FrameOpts::rgba(256, 64) };
    let mut frames = src.frames(t, t + 1.0 / 30.0, &o).unwrap();
    let fr = frames.next().unwrap().unwrap();
    assert_eq!(frames.is_hw(), hw && MAC);
    let px = if fmt == PixFmt::Rgba { 4 } else { 1 };
    (0..256).map(|x| fr.data[32 * 256 * px + x * px] as i64).collect()
}

#[test]
fn b002_hdr_soft_decode_tonemaps_every_grey_level() {
    let mut rng = Rng::new(0xB002);
    for name in ["ramp10_pq.mp4", "ramp10_hlg.mp4"] {
        let src = hdr_source(name);
        assert!(src.info().video.as_ref().unwrap().color.hdr, "{name} 必须是 HDR");
        assert_eq!(src.color(), FrameColor { matrix: Matrix::Bt709, full_range: false, tonemapped: true });
        for k in 0..3 {
            let (time, fmt) = (rng.f64() * 0.9, if k == 0 { PixFmt::Rgba } else { rng.pick(&[PixFmt::Rgba, PixFmt::Nv12]) });
            let sw = ramp_cols(&src, time, false, fmt);
            let ctx = format!("种子 0xB002 {name} 第 {k} 组 t={time:.3} {fmt:?}");
            assert!(sw.windows(2).all(|w| w[1] + 2 >= w[0]), "{ctx} 软解灰阶不单调：{sw:?}");
            assert!(sw[16] <= 20, "{ctx} 黑电平 {}", sw[16]);
            if fmt == PixFmt::Rgba && name == "ramp10_pq.mp4" {
                assert!(sw[150..236].iter().all(|&v| v >= 215), "{ctx} 参考白以上没转亮：{:?}", &sw[150..236]);
            }
            if MAC && name == "ramp10_pq.mp4" {
                let hw = ramp_cols(&src, time, true, fmt);
                let worst = (16..236).map(|x| ((sw[x] - hw[x]).abs(), x)).max().unwrap();
                assert!(worst.0 <= 32, "{ctx} 软解和硬解第 {} 级差 {}：软 {:?} 硬 {:?}", worst.1, worst.0, &sw[16..236], &hw[16..236]);
            }
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn hlg_soft_decode_matches_videotoolbox_per_level() {
    let src = hdr_source("ramp10_hlg.mp4");
    for fmt in [PixFmt::Rgba, PixFmt::Nv12] {
        let (sw, hw) = (ramp_cols(&src, 0.5, false, fmt), ramp_cols(&src, 0.5, true, fmt));
        let worst = (16..236).map(|x| ((sw[x] - hw[x]).abs(), x)).max().unwrap();
        assert!(worst.0 <= 32, "{fmt:?} HLG 软解和硬解第 {} 级差 {}", worst.1, worst.0);
    }
}

#[test]
fn b002_hdr_proxy_is_sdr_and_looks_like_original() {
    let t = tools();
    let dir = scratch("hdrproxy");
    for name in ["ramp10_pq.mp4", "ramp10_hlg.mp4", "ramp8_pq.mp4", "ramp8_hlg.mp4"] {
        let orig = hdr_source(name);
        let dst = dir.join(format!("{name}.proxy.mp4"));
        make_proxy(&t, &f(name), &dst, &ProxyOpts { short_side: 64, kbps: 4000 }, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(orig.color().tonemapped, "{name}");
        let proxy = Source::open(&t, &dst).unwrap();
        let pv = proxy.info().video.as_ref().unwrap();
        assert!(!pv.color.hdr, "{name} 的代理还是 HDR：{:?}", pv.color);
        assert_eq!(pv.color.primaries.as_deref(), Some("bt709"), "{name}");
        assert_eq!(pv.color.space.as_deref(), Some("bt709"), "{name}");
        assert_eq!(pv.color.transfer.as_deref(), Some("bt709"), "{name}");
        assert_eq!(proxy.color(), FrameColor { tonemapped: false, ..orig.color() }, "{name}");
        let (a, b) = (ramp_cols(&orig, 0.5, false, PixFmt::Rgba), ramp_cols(&proxy, 0.5, false, PixFmt::Rgba));
        let worst = (16..236).map(|x| ((a[x] - b[x]).abs(), x)).max().unwrap();
        assert!(worst.0 <= 6, "{name} 代理和原片第 {} 级差 {}：原 {:?} 代理 {:?}", worst.1, worst.0, &a[16..236], &b[16..236]);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn hdr_untagged_matrix_soft_decode_matches_tagged() {
    let get = |name: &str| hdr_source(name).frame_at(0.5, &FrameOpts { hw: false, ..FrameOpts::rgba(320, 180) }).unwrap().data;
    let (a, b) = (get("bars10_pq.mp4"), get("bars10_pq_nomatrix.mp4"));
    let bias: Vec<f64> = (0..3).map(|c| a.iter().zip(&b).skip(c).step_by(4).map(|(x, y)| *x as f64 - *y as f64).sum::<f64>() / (a.len() / 4) as f64).collect();
    assert!(bias.iter().all(|b| b.abs() < 1.5), "标了 2020 矩阵和没标的同一 HDR 片，软解各通道平均差 {bias:.2?}");
}


#[test]
fn b003_proxy_keeps_frame_colour_for_every_tag_combo() {
    let t = tools();
    let dir = scratch("proxycol");
    let mut rng = Rng::new(0xB003);
    for name in ["untagged720.mp4", "idx.mp4", "idx_pc.mp4", "tagged709_small.mp4", "tagged601_hd.mp4"] {
        let short = rng.pick(&[180u32, 200, 240]);
        let dst = dir.join(format!("{name}.proxy.mp4"));
        make_proxy(&t, &f(name), &dst, &ProxyOpts { short_side: short, kbps: 8000 }, &AtomicBool::new(false), |_| {}).unwrap();
        let orig = Source::open(&t, &f(name)).unwrap();
        let proxy = Source::open(&t, &dst).unwrap();
        let ctx = format!("种子 0xB003 {name} 短边 {short}");
        assert_eq!(proxy.color(), FrameColor { tonemapped: false, ..orig.color() }, "{ctx}");
        let (w, h) = orig.info().video.as_ref().unwrap().fit_within(320, 320);
        let o = FrameOpts { hw: false, ..FrameOpts::rgba(w, h) };
        let (a, b) = (orig.frame_at(0.5, &o).unwrap().data, proxy.frame_at(0.5, &o).unwrap().data);
        let bias: Vec<f64> = (0..3).map(|c| a.iter().zip(&b).skip(c).step_by(4).map(|(x, y)| *x as f64 - *y as f64).sum::<f64>() / (a.len() / 4) as f64).collect();
        assert!(bias.iter().all(|b| b.abs() < 2.5), "{ctx} 代理偏色 {bias:.2?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}


#[test]
fn frames_params_are_checked_and_count_is_exact() {
    let src = Source::open(&tools(), &f("idx.mp4")).unwrap();
    let mut rng = Rng::new(0xF4A3);
    let bad_fps = [0.0, -1.0, f64::NAN, -f64::INFINITY];
    for i in 0..400 {
        let from = rng.f64() * 3.0;
        let (to, fps, w, h) = match i % 4 {
            0 => (from - rng.f64() * 2.0, 30.0, 32, 24),
            1 => (if rng.below(2) == 0 { f64::NAN } else { from }, 30.0, 32, 24),
            2 => (from + 0.5, rng.pick(&bad_fps), 32, 24),
            _ => (from + 0.5, 30.0, rng.pick(&[0u32, 32]), if rng.below(2) == 0 { 0 } else { 24 }),
        };
        if w != 0 && h != 0 && i % 4 == 3 {
            continue;
        }
        let o = FrameOpts { fps: Some(fps), hw: false, ..FrameOpts::rgba(w, h) };
        assert!(src.frames(from, to, &o).is_err(), "种子 0xF4A3 第 {i} 组：{from}..{to} fps={fps} {w}x{h} 应报错");
    }
    for i in 0..40 {
        let from = rng.f64() * 2.5;
        let to = from + rng.f64() * 2.0 + 1e-4;
        let fps = rng.pick(&[1.0, 23.976, 25.0, 30.0, 59.94, 60.0, 120.0]);
        let (w, h) = (1 + rng.below(64) as u32, 1 + rng.below(64) as u32);
        let fmt = rng.pick(&[PixFmt::Rgba, PixFmt::Nv12]);
        let it = src.frames(from, to, &FrameOpts { fps: Some(fps), format: fmt, hw: false, ..FrameOpts::rgba(w, h) }).unwrap();
        let n = (((to - from) * fps - 1e-6).ceil()).max(1.0) as u64;
        assert_eq!(it.len_hint(), n, "种子 0xF4A3 合法第 {i} 组：{from}..{to} fps={fps}");
        if fmt == PixFmt::Nv12 {
            let fr = it.take(1).next().unwrap().unwrap();
            assert!(fr.width % 2 == 0 && fr.height % 2 == 0 && fr.width >= 2 && fr.height >= 2, "{w}x{h} → {}x{}", fr.width, fr.height);
            assert_eq!(fr.data.len(), PixFmt::Nv12.frame_len(fr.width, fr.height));
        }
    }
}

#[test]
fn frames_with_negative_from_stay_inside_range() {
    let src = Source::open(&tools(), &f("idx.mp4")).unwrap();
    let (from, to) = (-1.0, 1.0);
    let o = FrameOpts { fps: Some(30.0), ..small() };
    let frames: Vec<Frame> = src.frames(from, to, &o).unwrap().map(Result::unwrap).collect();
    let max_n = ((to - from.max(0.0)) * 30.0_f64).ceil() as usize;
    assert_eq!(frames.len(), max_n);
    assert!(frames.iter().all(|fr| fr.t >= 0.0 && fr.t < to));
    assert!(src.frames(from, 0.0, &o).is_err());
    assert!(src.frames(f64::NAN, 1.0, &o).is_err());
}


#[test]
fn fit_within_is_even_inside_box_and_touches_it_exhaustive() {
    let mut cases = 0u64;
    for w in 1..=40u32 {
        for h in 1..=40u32 {
            for rotation in [0u32, 90] {
                let v = VideoInfo {
                    codec: "h264".into(),
                    width: w,
                    height: h,
                    rotation,
                    fps: 30.0,
                    nominal_fps: 30.0,
                    vfr: false,
                    frame_count: None,
                    pix_fmt: "yuv420p".into(),
                    bit_depth: 8,
                    color: ColorInfo::default(),
                };
                let (dw, dh) = v.display_size();
                assert_eq!((dw, dh), if rotation == 90 { (h, w) } else { (w, h) });
                for mw in 2..=40u32 {
                    for mh in 2..=40u32 {
                        let (ow, oh) = v.fit_within(mw, mh);
                        let even = ow % 2 == 0 && oh % 2 == 0 && ow >= 2 && oh >= 2;
                        let inside = ow <= mw && oh <= mh;
                        let touches = ow + 2 > mw || oh + 2 > mh;
                        let upright = dw >= dh || ow <= oh;
                        assert!(even && inside && touches && upright, "{w}x{h} 转 {rotation} 框 {mw}x{mh} → {ow}x{oh}：偶数 {even} 在框里 {inside} 贴框 {touches} 方向 {upright}");
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 40 * 40 * 2 * 39 * 39);
}


fn key_model(b: &[u8]) -> String {
    const C: usize = 64 * 1024;
    let mut h: u64 = 0xcbf29ce484222325;
    let mut feed = |xs: &[u8]| xs.iter().for_each(|&x| h = (h ^ x as u64).wrapping_mul(0x100000001b3));
    feed(&(b.len() as u64).to_le_bytes());
    let l = b.len();
    for at in [0, l.saturating_sub(C) / 2, l.saturating_sub(C)] {
        feed(&b[at..(at + C).min(l)]);
    }
    format!("{h:016x}")
}

#[test]
fn file_key_matches_reference_and_sees_sampled_changes() {
    let dir = scratch("key");
    let mut rng = Rng::new(0xF11E);
    let k = 64 * 1024u64;
    let mut sizes = vec![0u64, 1, 2, k - 1, k, k + 1, 2 * k - 1, 2 * k, 2 * k + 1, 3 * k - 1, 3 * k, 3 * k + 1, 5 * k + 7];
    sizes.extend((0..12).map(|_| rng.below(6 * k)));
    for (i, &n) in sizes.iter().enumerate() {
        let mut b: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
        let (p, q) = (dir.join(format!("a{i}")), dir.join(format!("b{i}.mov")));
        std::fs::write(&p, &b).unwrap();
        std::fs::write(&q, &b).unwrap();
        let key = file_key(&p).unwrap();
        let ctx = format!("种子 0xF11E 第 {i} 组 长度 {n}");
        assert_eq!(key, key_model(&b), "{ctx}");
        assert_eq!(key, file_key(&q).unwrap(), "{ctx} 同内容不同名");
        assert!(key.len() == 16 && key.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{key}");
        if n == 0 {
            continue;
        }
        let at = rng.below(n) as usize;
        b[at] ^= 1 + rng.below(255) as u8;
        std::fs::write(&p, &b).unwrap();
        let l = n as usize;
        let c = k as usize;
        let mid = l.saturating_sub(c) / 2;
        let inside = at < c || (mid..mid + c).contains(&at) || at >= l.saturating_sub(c);
        assert_eq!(file_key(&p).unwrap() != key, inside, "{ctx} 改第 {at} 字节");
        b.push(0);
        std::fs::write(&p, &b).unwrap();
        assert_ne!(file_key(&p).unwrap(), key, "{ctx} 长一字节");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}


fn write_f32_wav(path: &Path, x: &[f32], rate: u32, ch: u16) {
    let data = (x.len() * 4) as u32;
    let mut b = Vec::with_capacity(44 + x.len() * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&ch.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * ch as u32 * 4).to_le_bytes());
    b.extend_from_slice(&(ch * 4).to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    x.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
    std::fs::write(path, b).unwrap();
}

#[test]
fn waveform_streaming_equals_whole_decode() {
    let t = tools();
    let dir = scratch("wave");
    let mut rng = Rng::new(0x3A7E);
    let mut lens = vec![1usize, 79, 80, 81, 81_920, 81_921, 81_920 * 2 + 40];
    lens.extend((0..5).map(|_| 1 + rng.below(250_000) as usize));
    for (i, &n) in lens.iter().enumerate() {
        let amp = rng.pick(&[0.01f32, 0.5, 1.0, 1.7]);
        let x: Vec<f32> = (0..n).map(|_| (rng.f64() as f32 * 2.0 - 1.0) * amp).collect();
        let p = dir.join(format!("w{i}.wav"));
        write_f32_wav(&p, &x, 16_000, 1);
        let cache = dir.join(format!("cache{i}"));
        let peaks = waveform(&t, &p, &cache).unwrap();
        let whole = decode_audio(&t, &p, &AudioOpts::new(16_000, 1)).unwrap();
        let ctx = format!("种子 0x3A7E 第 {i} 组 {n} 个样本 幅度 {amp}");
        assert_eq!(whole.len(), n, "{ctx} 整段解码长度");
        let want: Vec<[i16; 2]> = whole
            .chunks(80)
            .map(|c| c.iter().fold([i16::MAX, i16::MIN], |a, &v| {
                let q = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                [a[0].min(q), a[1].max(q)]
            }))
            .collect();
        assert_eq!(peaks.levels[0], want, "{ctx} 第 0 层");
        assert_eq!(peaks.base_rate, 200.0);
        for (k, w) in peaks.levels.windows(2).enumerate() {
            let merged: Vec<[i16; 2]> = w[0].chunks(2).map(|c| [c.iter().map(|p| p[0]).min().unwrap(), c.iter().map(|p| p[1]).max().unwrap()]).collect();
            assert_eq!(w[1], merged, "{ctx} 第 {} 层不是上一层两两合并", k + 1);
            assert!(w[0].len() > 256, "{ctx} 第 {k} 层已经 ≤256 还在往下分");
        }
        assert!(peaks.levels.last().unwrap().len() <= 256, "{ctx}");
        assert_eq!(waveform(&t, &p, &cache).unwrap(), peaks, "{ctx} 缓存读回不一样");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn waveform_level_pick_is_coarsest_sufficient() {
    let mut rng = Rng::new(0x1E7E);
    for levels in 1..=12usize {
        let p = Peaks { base_rate: 200.0, levels: (0..levels).map(|k| vec![[0i16, 0]; 4096 >> k]).collect() };
        let exact: Vec<f64> = (0..levels).map(|k| 200.0 / (1u32 << k) as f64).collect();
        for i in 0..2000 {
            let px = if i < exact.len() { exact[i] } else { 10f64.powf(rng.f64() * 8.0 - 3.0) };
            let (slice, rate) = p.level_for(px);
            let k = (0..levels).find(|&k| exact[k] == rate).expect("速率不是某一层的");
            assert_eq!(slice.len(), p.levels[k].len(), "{levels} 层 px={px}");
            assert!(rate >= px || k == 0, "{levels} 层 px={px} 挑了第 {k} 层（{rate}/秒）不够细");
            assert!(k + 1 == levels || exact[k + 1] < px, "{levels} 层 px={px} 第 {} 层就够了却挑了第 {k} 层", k + 1);
        }
    }
}


#[test]
fn decode_audio_length_and_seams_are_exact() {
    let t = tools();
    let dir = scratch("adec");
    let mut rng = Rng::new(0xA0D1);
    let total = 48_000 * 3 + 123;
    let x: Vec<f32> = (0..total * 2).map(|i| ((i / 2) as f32 * 0.013).sin() * 0.5 + if i % 2 == 0 { 0.1 } else { -0.1 }).collect();
    let p = dir.join("s.wav");
    write_f32_wav(&p, &x, 48_000, 2);
    let dur = total as f64 / 48_000.0;
    let dec = |from: f64, to: Option<f64>, rate: u32| decode_audio(&t, &p, &AudioOpts { from, to, ..AudioOpts::new(rate, 2) }).unwrap();
    assert_eq!(dec(0.0, None, 48_000), x, "整段原样读回");
    for i in 0..14 {
        let r = rng.f64() * dur;
        let a = rng.pick(&[0.0, r, 1.0, 0.5 + 1.0 / 48_000.0]);
        let c = (a + rng.f64() * (dur - a + 0.5)).max(a + 0.01);
        let b = a + (c - a) * rng.f64();
        let ctx = format!("种子 0xA0D1 第 {i} 组 a={a:.6} b={b:.6} c={c:.6}");
        let whole = dec(a, Some(c), 48_000);
        let want = ((c.min(dur) - a) * 48_000.0).round() as i64;
        assert!(whole.len() % 2 == 0, "{ctx} 不是整帧");
        assert!((whole.len() as i64 / 2 - want).abs() <= 1, "{ctx} 长度 {} 帧，应为 {want}", whole.len() / 2);
        let joined = [dec(a, Some(b), 48_000), dec(b, Some(c), 48_000)].concat();
        assert!((joined.len() as i64 - whole.len() as i64).abs() <= 2, "{ctx} 接缝处多了或少了样本：{} 对 {}", joined.len(), whole.len());
        let ms = |v: f64| (v * 1000.0).round() / 1000.0;
        let (ma, mc) = (ms(a), ms(c).max(ms(a) + 0.01));
        let mb = ms(ma + (mc - ma) * rng.f64());
        let mw = dec(ma, Some(mc), 48_000);
        let mj = [dec(ma, Some(mb), 48_000), dec(mb, Some(mc), 48_000)].concat();
        assert_eq!(mj.len(), mw.len(), "{ctx} 整毫秒 {ma}/{mb}/{mc} 接缝处多了或少了样本");
        assert!(mj == mw, "{ctx} 整毫秒 {ma}/{mb}/{mc} 两段接起来跟整段不一样");
        let rate = rng.pick(&[16_000u32, 22_050, 44_100]);
        let rs = dec(a, Some(c), rate);
        let want = ((c.min(dur) - a) * rate as f64).round() as i64;
        assert!(rs.len() % 2 == 0 && (rs.len() as i64 / 2 - want).abs() <= 2, "{ctx} {rate}Hz 长度 {} 帧，应为 {want}", rs.len() / 2);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn low_fps_picks_nearest_frame() {
    let src = Source::open(&tools(), &f("idx.mp4")).unwrap();
    for fps in [10.0, 5.0, 6.0, 3.0, 12.0, 7.0, 25.0] {
        let o = FrameOpts { fps: Some(fps), ..small() };
        for us in [0, 16_666, 16_667, 476_667, 590_000, 590_001] {
            let from = us as f64 / 1e6;
            let got = nos(&src, from, from + 1.0, &o);
            let rate = fps as i64;
            let want: Vec<i64> = (0..rate).map(|k| ((us * rate + k * 1_000_000) * 30 + 500_000 * rate) / (1_000_000 * rate)).collect();
            assert_eq!(got, want, "fps={fps} us={us}");
        }
        assert_eq!(frame_no(&src.frame_at(3.0, &o).unwrap()), 89);
        assert_eq!(nos(&src, 2.99, 3.5, &o), vec![89]);
    }
    let o = FrameOpts { hw: MAC, fps: Some(25.0), ..small() };
    assert_eq!(nos(&src, 2.75, 3.0, &o), vec![83, 84, 85, 86, 87, 89, 89]);
}
