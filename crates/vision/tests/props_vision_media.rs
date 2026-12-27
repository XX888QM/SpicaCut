use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_vision::face::{FaceBox, FaceDetector, check_video_frame_ranges, check_video_frames};
use yunxin_vision::ffmpeg::{ffmpeg_bin, ffprobe_bin};
use yunxin_vision::separate::{Separator, wav_frames};
use yunxin_vision::{ErrorCode, Reporter, Result};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-vision-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
#[ignore = "只给下面那个测试当子进程跑"]
fn child_prints_the_tool_paths() {
    if std::env::var("YX_PROPS_CHILD").is_ok() {
        println!("FFMPEG={}", ffmpeg_bin());
        println!("FFPROBE={}", ffprobe_bin());
    }
}

fn ask_child(exe: &Path, env: &[(&str, &str)]) -> (String, String) {
    let mut cmd = Command::new(exe);
    cmd.args(["--ignored", "--exact", "child_prints_the_tool_paths", "--nocapture", "--test-threads=1"]).env("YX_PROPS_CHILD", "1").env_remove("YUNXIN_FFMPEG").env_remove("YUNXIN_FFPROBE");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let find = |key: &str| text.lines().find_map(|l| l.find(key).map(|i| &l[i + key.len()..])).unwrap_or_else(|| panic!("子进程没打出 {key}：{text}\n{}", String::from_utf8_lossy(&out.stderr))).to_string();
    (find("FFMPEG="), find("FFPROBE="))
}

#[test]
fn bundled_ffmpeg_beside_the_program_beats_path_but_not_the_env_override() {
    let me = std::env::current_exe().unwrap();
    let with = tmpdir("bin-with");
    let without = tmpdir("bin-without");
    let (exe_with, exe_without) = (with.join("prog"), without.join("prog"));
    std::fs::copy(&me, &exe_with).unwrap();
    std::fs::copy(&me, &exe_without).unwrap();
    let canon = |p: &str| std::fs::canonicalize(p).unwrap();
    std::fs::write(with.join("ffmpeg"), b"x").unwrap();
    std::fs::write(with.join("ffprobe"), b"x").unwrap();
    let (a, b) = ask_child(&exe_with, &[]);
    assert_eq!((canon(&a), canon(&b)), (with.canonicalize().unwrap().join("ffmpeg"), with.canonicalize().unwrap().join("ffprobe")), "主程序同目录随包的 ffmpeg/ffprobe 没被用上：{a} {b}");
    let (a, b) = ask_child(&exe_with, &[("YUNXIN_FFMPEG", "/opt/x/ffmpeg-custom")]);
    assert_eq!(a, "/opt/x/ffmpeg-custom", "环境变量指定的要排在随包的前面");
    assert_eq!(canon(&b), with.canonicalize().unwrap().join("ffprobe"), "没指定 ffprobe 的环境变量时仍用随包的");
    let (a, b) = ask_child(&exe_with, &[("YUNXIN_FFMPEG", ""), ("YUNXIN_FFPROBE", "/opt/y/probe")]);
    assert_eq!(canon(&a), with.canonicalize().unwrap().join("ffmpeg"), "环境变量是空串应当当作没设");
    assert_eq!(b, "/opt/y/probe");
    let (a, b) = ask_child(&exe_without, &[]);
    assert_eq!((a.as_str(), b.as_str()), ("ffmpeg", "ffprobe"), "同目录没有随包的就用 PATH 里的名字");
    std::fs::create_dir(without.join("ffmpeg")).unwrap();
    let (a, _) = ask_child(&exe_without, &[]);
    assert_eq!(a, "ffmpeg", "同目录叫 ffmpeg 的是文件夹不是程序，不能当程序用");
    let _ = std::fs::remove_dir_all(&with);
    let _ = std::fs::remove_dir_all(&without);
}

fn stereo_wav(path: &Path, frames: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let data: Vec<u8> = (0..frames * 4).map(|_| 1 + r.range(0, 120) as u8).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(&data);
    std::fs::write(path, b).unwrap();
    data
}

fn fake_separator(dir: &Path, keep_frames: usize, pad_frames: usize, make_accompaniment: bool, exit_code: i32) -> Separator {
    let script = dir.join(format!("fake-separate-{keep_frames}-{pad_frames}-{make_accompaniment}-{exit_code}.sh"));
    let filter = if pad_frames > 0 { format!("apad=pad_len={pad_frames}") } else { format!("atrim=end_sample={keep_frames}") };
    let acc = if make_accompaniment { "cp \"$V\" \"$A\"" } else { "true" };
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nfor a in \"$@\"; do case \"$a\" in --input-wav=*) IN=\"${{a#--input-wav=}}\";; --output-vocals-wav=*) V=\"${{a#--output-vocals-wav=}}\";; --output-accompaniment-wav=*) A=\"${{a#--output-accompaniment-wav=}}\";; esac; done\nffmpeg -v error -nostdin -y -i \"$IN\" -af \"{filter}\" -c:a pcm_s16le \"$V\" || exit 1\n{acc}\nexit {exit_code}\n"
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let models = dir.join("models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::write(models.join("vocals.onnx"), b"").unwrap();
    std::fs::write(models.join("accompaniment.onnx"), b"").unwrap();
    Separator::new(&script, &models).unwrap()
}

fn left_over(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

#[test]
fn separated_stems_always_have_exactly_the_source_length_and_failures_leave_nothing() {
    let dir = tmpdir("sep");
    let mut cases = 0;
    for seed in 1..=10u64 {
        let mut r = Rng::new(seed);
        let frames = r.range(1500, 60_000) as usize;
        let src = dir.join(format!("src{seed}.wav"));
        let data = stereo_wav(&src, frames, seed);
        let (keep, pad) = if r.chance(70) { ((frames / 1024) * 1024, 0) } else { (frames, r.range(1, 900) as usize) };
        let sep = fake_separator(&dir, keep, pad, true, 0);
        let out = dir.join(format!("out{seed}"));
        let (v, a) = sep.split(&src, 0, &out, 2, &Reporter::silent()).unwrap();
        for p in [&v, &a] {
            assert_eq!(wav_frames(p).unwrap(), frames as u64, "seed {seed}: 分出来的声音帧数跟原声不一样（原声 {frames} 帧，分离程序只出了 {} 帧）", if pad > 0 { frames + pad } else { keep });
            let bytes = std::fs::read(p).unwrap();
            let start = bytes.len() - frames * 4;
            let kept = keep.min(frames) * 4;
            assert_eq!(&bytes[start..start + kept], &data[..kept], "seed {seed}: 分离程序出的那部分被改了");
            assert!(bytes[start + kept..].iter().all(|&b| b == 0), "seed {seed}: 补的不是静音");
        }
        assert_eq!(left_over(&out), vec!["accompaniment.wav".to_string(), "vocals.wav".to_string()], "seed {seed}: 输出文件夹里多出了临时文件");
        cases += 1;
    }
    assert_eq!(cases, 10);

    let src = dir.join("fail.wav");
    stereo_wav(&src, 4000, 99);
    let bad = [
        ("程序报错退出", fake_separator(&dir, 1024, 0, true, 3), 0usize),
        ("只出了人声没出伴奏", fake_separator(&dir, 1024, 0, false, 0), 0),
        ("要的声音条不存在", fake_separator(&dir, 1024, 0, true, 0), 5),
    ];
    for (name, sep, stream) in bad {
        let out = dir.join(format!("bad-{stream}-{}", name.len()));
        let e = sep.split(&src, stream, &out, 2, &Reporter::silent());
        assert!(e.is_err(), "{name}：应当报错");
        assert_eq!(left_over(&out), Vec::<String>::new(), "{name}：报错以后输出文件夹里不该留下半截文件");
    }
    let ok = fake_separator(&dir, 1024, 0, true, 0);
    let (r, out) = (Reporter::silent(), dir.join("cancelled"));
    r.cancel();
    let e = ok.split(&src, 0, &out, 2, &r).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled, "叫停应返回已取消");
    assert_eq!(left_over(&out), Vec::<String>::new(), "叫停以后不该留下文件");
    let _ = std::fs::remove_dir_all(&dir);
}

fn green_box(bgr: &[u8], w: usize, h: usize) -> Option<(f64, f64, f64, f64)> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (i, p) in bgr.chunks_exact(3).enumerate() {
        if p[1] > 180 && p[2] < 80 && p[0] < 80 {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > 0).then(|| (x0 as f64 / w as f64, y0 as f64 / h as f64, (x1 - x0) as f64 / w as f64, (y1 - y0) as f64 / h as f64))
}

struct OnlyClose {
    calls: usize,
}
impl FaceDetector for OnlyClose {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, close: bool) -> Result<Vec<FaceBox>> {
        self.calls += 1;
        Ok(if close { green_box(bgr, w, h).map(|(x, y, bw, bh)| FaceBox { x, y, w: bw, h: bh, conf: 0.9 }).into_iter().collect() } else { vec![] })
    }
}

struct TurnedOnly {
    far: usize,
}
impl FaceDetector for TurnedOnly {
    fn detect(&mut self, _: &[u8], _: usize, _: usize, _: bool) -> Result<Vec<FaceBox>> {
        Ok(vec![])
    }
    fn detect_turned(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<FaceBox>> {
        let near = w == 640;
        self.far += usize::from(!near);
        Ok(green_box(bgr, w, h).map(|(x, y, bw, bh)| FaceBox { x, y, w: bw, h: bh, conf: if near { 0.9 } else { 0.55 } }).into_iter().collect())
    }
}

fn painted(path: &Path, frames: usize, block: [u32; 4], on: &[usize]) {
    let when = if on.is_empty() { "0".to_string() } else { on.iter().map(|k| format!("eq(N,{k})")).collect::<Vec<_>>().join("+") };
    let pick = |c: usize| format!("if(({when})*between(X,{},{})*between(Y,{},{}),{},128)", block[0], block[2] - 1, block[1], block[3] - 1, [0, 255, 0][c]);
    let src = format!("color=c=gray:s=64x64:r=30/1,geq=r='{}':g='{}':b='{}'", pick(0), pick(1), pick(2));
    let st = Command::new(yunxin_vision::ffmpeg::tools().unwrap().ffmpeg)
        .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i", &src, "-frames:v", &frames.to_string(), "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"])
        .arg(path)
        .status()
        .unwrap();
    assert!(st.success(), "造测试视频失败");
}

fn union_of(ranges: &[(u64, u64)]) -> Vec<u64> {
    let mut v: Vec<u64> = ranges.iter().flat_map(|&(lo, hi)| lo..hi).collect();
    v.sort_unstable();
    v.dedup();
    v
}

#[test]
fn every_selected_frame_is_looked_at_turned_and_only_those_frames_are_reported() {
    let dir = tmpdir("ranges");
    let r0 = Reporter::silent();
    for seed in 1..=6u64 {
        let mut r = Rng::new(seed);
        let frames = 60usize;
        let mut on: Vec<usize> = (0..r.range(4, 14)).map(|_| r.range(0, frames as i64 - 1) as usize).collect();
        on.sort_unstable();
        on.dedup();
        let mp4 = dir.join(format!("c{seed}.mp4"));
        painted(&mp4, frames, [20, 20, 30, 30], &on);
        for round in 0..3 {
            let ranges: Vec<(u64, u64)> = (0..r.range(1, 5))
                .map(|_| {
                    let (a, b) = (r.range(0, frames as i64) as u64, r.range(0, frames as i64) as u64);
                    if r.chance(15) { (a.max(b), a.min(b)) } else { (a.min(b), a.max(b)) }
                })
                .collect();
            let targets = union_of(&ranges);
            let mut det = TurnedOnly { far: 0 };
            let got = check_video_frame_ranges(&mp4, &ranges, &mut det, &r0).unwrap();
            let want: Vec<u64> = targets.iter().copied().filter(|k| on.contains(&(*k as usize))).collect();
            assert_eq!(got, want, "seed {seed}/{round}: 区间 {ranges:?} 露脸的帧 {on:?} —— 点名的帧不对");
            assert_eq!(det.far, targets.len(), "seed {seed}/{round}: 区间 {ranges:?} 要查 {} 帧，整幅转过来看了 {} 次", targets.len(), det.far);
        }
        let (start, count) = (r.range(0, 40) as u64, r.range(0, 20) as u64);
        let rel = check_video_frames(&mp4, start, count, &mut TurnedOnly { far: 0 }, &r0).unwrap();
        let want: Vec<usize> = (start..start + count).filter(|k| on.contains(&(*k as usize))).map(|k| (k - start) as usize).collect();
        assert_eq!(rel, want, "seed {seed}: check_video_frames 从 {start} 起 {count} 帧，相对帧号不对");
    }

    let frames = 70usize;
    let on: Vec<usize> = (0..frames).filter(|k| k % 3 != 1).collect();
    let mp4 = dir.join("many.mp4");
    painted(&mp4, frames, [20, 20, 30, 30], &on);
    let ranges: Vec<(u64, u64)> = (0..34).map(|i| (2 * i, 2 * i + 1)).collect();
    let mut det = TurnedOnly { far: 0 };
    let got = check_video_frame_ranges(&mp4, &ranges, &mut det, &r0).unwrap();
    let want: Vec<u64> = union_of(&ranges).into_iter().filter(|k| on.contains(&(*k as usize))).collect();
    assert_eq!(got, want, "34 个分开的区间（超过一次最多挑 32 段）点名的帧不对");
    assert_eq!(det.far, 34, "34 个分开的区间只该看 34 帧，空档的帧不能送去看");

    let mut det = TurnedOnly { far: 0 };
    assert!(check_video_frame_ranges(&mp4, &[(60, 80)], &mut det, &r0).is_err(), "区间超出视频末尾必须报错，不能当没脸放行");
    assert!(check_video_frames(&mp4, 65, 9, &mut det, &r0).is_err(), "帧数不够必须报错");
    assert!(check_video_frames(&mp4, u64::MAX, 2, &mut det, &r0).is_err(), "帧号溢出必须报错");
    assert_eq!(check_video_frame_ranges(&mp4, &[], &mut det, &r0).unwrap(), Vec::<u64>::new());
    assert_eq!(check_video_frame_ranges(&mp4, &[(5, 5), (9, 3)], &mut det, &r0).unwrap(), Vec::<u64>::new());
    let cancelled = Reporter::silent();
    cancelled.cancel();
    assert_eq!(check_video_frame_ranges(&mp4, &[(0, 10)], &mut det, &cancelled).unwrap_err().code, ErrorCode::Cancelled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_small_face_seen_only_up_close_is_found_on_every_still_frame_a_big_one_on_every_third() {
    let dir = tmpdir("small");
    let r0 = Reporter::silent();
    let frames = 24usize;
    for (seed, size) in [(1u64, 12u32), (2, 20), (3, 26), (4, 40), (5, 48), (6, 56)] {
        let mut r = Rng::new(seed);
        let x = r.range(3, 64 - size as i64 - 3) as u32;
        let y = r.range(3, 64 - size as i64 - 3) as u32;
        let mp4 = dir.join(format!("s{seed}.mp4"));
        painted(&mp4, frames, [x, y, x + size, y + size], &(0..frames).collect::<Vec<_>>());
        let mut ranges = vec![(0u64, frames as u64)];
        if seed % 2 == 0 {
            ranges = vec![(2, 11), (15, 24)];
        }
        let got = check_video_frame_ranges(&mp4, &ranges, &mut OnlyClose { calls: 0 }, &r0).unwrap();
        let want: Vec<u64> = ranges.iter().flat_map(|&(lo, hi)| (lo..hi).filter(move |k| size <= 26 || (k - lo) % 3 == 0)).collect();
        assert_eq!(got, want, "{size} 像素的脸、区间 {ranges:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
