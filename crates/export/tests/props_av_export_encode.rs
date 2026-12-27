
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use yunxin_core::Project;
use yunxin_export::testkit::{Pattern, Tone};
use yunxin_export::*;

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
    fn range(&mut self, a: i64, b: i64) -> i64 {
        a + self.below((b - a + 1) as u64) as i64
    }
    fn pick<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize].clone()
    }
}

const S: i64 = 1_000_000;

fn tools() -> Tools {
    Tools::locate(None).expect("要装 ffmpeg（YUNXIN_FFMPEG_DIR 指过去）")
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-enc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn listing(d: &Path) -> BTreeSet<String> {
    std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

fn par<T: Send, R: Send>(items: Vec<T>, threads: usize, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let queue = Mutex::new(items.into_iter().enumerate().collect::<Vec<_>>());
    let out = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let Some((i, x)) = queue.lock().unwrap().pop() else { break };
                let r = f(x);
                out.lock().unwrap().push((i, r));
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

fn small(fps: Fps) -> VideoSettings {
    let mut v = VideoSettings::preset(Resolution::P480, 1, 1, 30);
    (v.width, v.height, v.fps) = (64, 64, fps);
    v
}

fn lumas(t: &Tools, f: &Path, size: usize) -> Vec<f64> {
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(f).args(["-vf", "extractplanes=y", "-f", "rawvideo", "-"]).output().unwrap();
    o.stdout.chunks_exact(size * size).map(|p| p.iter().map(|&v| v as f64).sum::<f64>() / p.len() as f64).collect()
}


struct Rec {
    tone: Tone,
    end: Arc<AtomicU64>,
}

impl AudioProducer for Rec {
    fn read(&mut self, at: u64, out: &mut [f32]) -> std::io::Result<()> {
        self.end.fetch_max(at + out.len() as u64 / 2, Ordering::Relaxed);
        self.tone.read(at, out)
    }
}

#[allow(clippy::type_complexity)]
fn export_rates(t: &Tools, d: &Path, cases: &[(Fps, u64)]) -> Vec<(std::result::Result<Summary, String>, u64, Option<Vec<String>>, Vec<(u64, u64)>, usize)> {
    par(cases.iter().copied().enumerate().collect(), 3, |(i, (fps, frames))| {
        let tag = format!("{i}-{}-{}-{frames}.mp4", fps.num, fps.den);
        let out = d.join(&tag);
        let job = ExportJob { out: out.clone(), video: small(fps), frames, audio: Some(AudioSettings { bitrate_kbps: 128, loudness: None }), key: "k".into(), workers: 0 };
        let end = Arc::new(AtomicU64::new(0));
        let (r, rx) = Reporter::channel();
        let make = || Ok(Box::new(Pattern { width: 64, height: 64, format: PixelFormat::Nv12 }) as Box<dyn FrameProducer>);
        let done = export(t, &job, &make, Some(&mut Rec { tone: Tone { amp: 0.1 }, end: end.clone() }), &r).map_err(|e| e.to_string());
        drop(r);
        let progress: Vec<(u64, u64)> = rx.iter().filter(|p| p.task == "导出").map(|p| (p.done, p.total)).collect();
        let bad = done.as_ref().ok().map(|_| verify(t, &out, &Expect { frames, fps, width: 64, height: 64, audio: true }).unwrap());
        let left = listing(d).into_iter().filter(|n| n.contains(&format!("{tag}.yx-parts"))).count();
        let _ = std::fs::remove_file(&out);
        (done, end.load(Ordering::Relaxed), bad, progress, left)
    })
}

#[test]
fn exports_at_any_rate_pass_the_check() {
    let t = tools();
    let d = dir("rates");
    let seed = 0x7A7E;
    let mut rng = Rng::new(seed);
    let mut cases = vec![(Fps::new(60, 1), 297u64), (Fps::new(120, 1), 105), (Fps::new(120, 1), 1800)];
    while cases.len() < 12 {
        let fps = match rng.below(4) {
            0 => rng.pick(&[Fps::new(24000, 1001), Fps::new(30000, 1001), Fps::new(60000, 1001)]),
            1 => Fps::new(120, 1),
            _ => Fps::new(rng.range(1, 118) as u32, 1),
        };
        let most = (fps.as_f64() * 3.0).round() as i64;
        let frames = if rng.below(4) == 0 { rng.range(1, 3) } else { rng.range(1, most) } as u64;
        cases.push((fps, frames));
    }
    let results = export_rates(&t, &d, &cases);
    for ((fps, frames), (done, samples, bad, progress, left)) in cases.iter().zip(results) {
        let input = format!("种子 {seed:#x}：{}/{} 帧率 {frames} 帧", fps.num, fps.den);
        done.unwrap_or_else(|e| panic!("{input}：导不出来 {e}"));
        let want = (*frames as u128 * 48_000 * fps.den as u128 + fps.num as u128 / 2) / fps.num as u128;
        assert_eq!(samples as u128, want, "{input}：声音样本数");
        assert_eq!(bad, Some(Vec::new()), "{input}：导完检查报了");
        assert!(progress.windows(2).all(|w| w[0].0 <= w[1].0) && progress.iter().all(|p| p.0 <= p.1), "{input}：进度 {progress:?}");
        assert_eq!(progress.last(), Some(&(*frames, *frames)), "{input}：最后的进度");
        assert_eq!(left, 0, "{input}：分段目录没删");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn exports_just_below_120_keep_their_rate() {
    let t = tools();
    let d = dir("rates-119");
    let cases = [(Fps::new(120_000, 1001), 256u64), (Fps::new(119, 1), 60)];
    let results = export_rates(&t, &d, &cases);
    let _ = std::fs::remove_dir_all(&d);
    for ((fps, frames), (done, _, bad, _, _)) in cases.iter().zip(results) {
        assert!(done.is_ok(), "{fps:?}");
        assert_eq!(bad, Some(Vec::new()), "{}/{} 帧率 {frames} 帧", fps.num, fps.den);
    }
}


fn ramp(t: &Tools, d: &Path, rate: &str) -> String {
    let name = format!("ramp-{}.mp4", rate.replace('/', "_"));
    if !d.join(&name).exists() {
        let src = format!("nullsrc=s=64x64:r={rate},geq=lum='40+mod(N*6,180)':cb=128:cr=128");
        let ok = Command::new(&t.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &src, "-t", "4", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p"])
            .arg(d.join(&name))
            .status()
            .unwrap();
        assert!(ok.success());
    }
    name
}

fn rate(s: &str) -> Fps {
    match s.split_once('/') {
        Some((a, b)) => Fps::new(a.parse().unwrap(), b.parse().unwrap()),
        None => Fps::new(s.parse().unwrap(), 1),
    }
}

fn ramp_project(name: &str, fps: Fps, start: i64, src_in: i64) -> Project {
    Project::from_json(&format!(
        r#"{{"version":1,"stage":{{"width":64,"height":64,"fps":{{"num":{},"den":{}}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
            {{"id":"c1","start":{start},"src_in":{src_in},"src_out":{},"source":{{"type":"video","path":"{name}","duration":4000000}}}}]}}]}}"#,
        fps.num,
        fps.den,
        src_in + 2 * S
    ))
    .unwrap_or_else(|e| panic!("{}", e.message))
}

struct Cadence {
    source: &'static str,
    film: &'static str,
    start: i64,
    src_in: i64,
    workers: usize,
}

fn export_ramp(t: &Tools, d: &Path, c: &Cadence, tag: &str) -> Vec<f64> {
    let name = ramp(t, d, c.source);
    let out = d.join(format!("{tag}.mp4"));
    let mut o = ExportOptions::new(&out);
    (o.audio, o.workers, o.bitrate) = (None, c.workers, Bitrate::Custom(20_000));
    export_project(&ramp_project(&name, rate(c.film), c.start, c.src_in), d, &o, &Reporter::silent()).unwrap_or_else(|e| panic!("{tag}：{e}"));
    let y = lumas(t, &out, 64);
    let _ = std::fs::remove_file(&out);
    y
}

fn expected_source_frame(c: &Cadence, n: u64) -> Option<i64> {
    let (f, s) = (rate(c.film), rate(c.source));
    let t = f.time_of(n as i64);
    if t < c.start || t >= c.start + 2 * S {
        return None;
    }
    let m = (t - c.start + c.src_in + 1) as i128;
    Some((m * s.num as i128).div_euclid(s.den as i128 * 1_000_000) as i64)
}

fn level(k: i64) -> f64 {
    40.0 + ((k * 6) % 180) as f64
}

fn cadence_mismatches(c: &Cadence, y: &[f64]) -> Vec<(u64, i64, f64)> {
    y.iter()
        .enumerate()
        .filter_map(|(n, &v)| {
            let k = expected_source_frame(c, n as u64)?;
            ((v - level(k)).abs() > 2.5).then_some((n as u64, k, (v - 40.0) / 6.0))
        })
        .collect()
}

fn run_cadence(t: &Tools, d: &Path, cases: &[Cadence], tag: &str) -> Vec<Vec<f64>> {
    for c in cases {
        ramp(t, d, c.source);
    }
    par((0..cases.len()).collect(), 3, |i| export_ramp(t, d, &cases[i], &format!("{tag}-{i}")))
}

fn cadence_report(seed: u64, cases: &[Cadence], ys: &[Vec<f64>]) -> Vec<String> {
    cases
        .iter()
        .zip(ys)
        .filter_map(|(c, y)| {
            let bad = cadence_mismatches(c, y);
            (!bad.is_empty()).then(|| {
                format!(
                    "种子 {seed:#x}：素材 {} 帧 → 成片 {} 帧，片段从 {} 起放素材 {} 起，{} 线程：{} 帧对不上（帧号, 该是素材第几帧, 实际像第几帧 mod 30）{:?}",
                    c.source,
                    c.film,
                    c.start,
                    c.src_in,
                    c.workers,
                    bad.len(),
                    &bad[..bad.len().min(6)]
                )
            })
        })
        .collect()
}

#[test]
fn frame_cadence_follows_the_at_or_before_rule() {
    let t = tools();
    let d = dir("cadence");
    let seed = 0xCADE;
    let mut rng = Rng::new(seed);
    let pairs = [("30", "30"), ("30", "60"), ("30", "120"), ("24", "24"), ("25", "50"), ("30000/1001", "30000/1001"), ("60", "120")];
    let mut cases = vec![Cadence { source: "30", film: "120", start: 0, src_in: 0, workers: 1 }];
    while cases.len() < 6 {
        let (source, film) = rng.pick(&pairs);
        let s = rate(source);
        let (a, b) = (rng.range(0, 12), rng.range(0, 12));
        cases.push(Cadence { source, film, start: s.time_of(a), src_in: s.time_of(b), workers: rng.range(1, 4) as usize });
    }
    let ys = run_cadence(&t, &d, &cases, "aligned");
    let _ = std::fs::remove_dir_all(&d);
    let bad = cadence_report(seed, &cases, &ys);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn frame_cadence_follows_the_at_or_before_rule_for_any_placement() {
    let t = tools();
    let d = dir("cadence-any");
    let seed = 0xCADF;
    let mut rng = Rng::new(seed);
    let mut cases = vec![
        Cadence { source: "24", film: "25", start: 0, src_in: 0, workers: 1 },
        Cadence { source: "24", film: "30", start: 0, src_in: Fps::new(30, 1).time_of(1), workers: 1 },
        Cadence { source: "30", film: "120", start: 54_049, src_in: 90_257, workers: 1 },
    ];
    let pairs = [("24", "25"), ("24", "30"), ("30", "24"), ("60", "30"), ("30", "30000/1001"), ("24000/1001", "30"), ("25", "30"), ("50", "60")];
    while cases.len() < 8 {
        let (source, film) = rng.pick(&pairs);
        cases.push(Cadence { source, film, start: rng.range(0, S / 2), src_in: rng.range(0, S / 2), workers: 1 });
    }
    cases.push(Cadence { source: "30", film: "30", start: 0, src_in: 33_320, workers: 1 });
    let ys = run_cadence(&t, &d, &cases, "any");
    let _ = std::fs::remove_dir_all(&d);
    let bad = cadence_report(seed, &cases, &ys);
    assert!(bad.is_empty(), "{} 组对不上：\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn worker_count_does_not_change_the_frames() {
    let t = tools();
    let d = dir("workers");
    let seed = 0x4B2;
    let mut rng = Rng::new(seed);
    let mut base = vec![Cadence { source: "24", film: "30", start: 100_000, src_in: 0, workers: 1 }];
    let pairs = [("24", "30"), ("24", "25"), ("30", "24"), ("25", "30"), ("30", "30000/1001")];
    while base.len() < 4 {
        let (source, film) = rng.pick(&pairs);
        base.push(Cadence { source, film, start: rng.range(0, S / 2), src_in: rng.range(0, S / 2), workers: 1 });
    }
    let cases: Vec<Cadence> = base.iter().flat_map(|c| [1, 4].map(|w| Cadence { source: c.source, film: c.film, start: c.start, src_in: c.src_in, workers: w })).collect();
    let ys = run_cadence(&t, &d, &cases, "w");
    let _ = std::fs::remove_dir_all(&d);
    let mut bad = Vec::new();
    for (pair, y) in cases.chunks(2).zip(ys.chunks(2)) {
        let c = &pair[0];
        let diff: Vec<(usize, f64, f64)> = y[0].iter().zip(&y[1]).enumerate().filter(|(_, (a, b))| (*a - *b).abs() > 2.5).map(|(n, (a, b))| (n, (a - 40.0) / 6.0, (b - 40.0) / 6.0)).collect();
        if y[0].len() != y[1].len() || !diff.is_empty() {
            bad.push(format!(
                "种子 {seed:#x}：素材 {} 帧 → 成片 {} 帧，片段从 {} 起放素材 {} 起：1 线程和 4 线程有 {} 帧不一样（帧号, 1 线程像第几帧, 4 线程像第几帧 mod 30）{:?}",
                c.source,
                c.film,
                c.start,
                c.src_in,
                diff.len(),
                &diff[..diff.len().min(6)]
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn seek_reopen_and_reverse_match_the_source_frame() {
    let t = tools();
    let gpu = yunxin_render::Gpu::new().unwrap();
    let d = dir("seek");
    let v = small(Fps::new(30, 1));
    let mut pixels = vec![0; PixelFormat::Nv12.frame_len(64, 64)];
    for fps in [20, 25] {
        let name = ramp(&t, &d, &fps.to_string());
        let mut p = ramp_project(&name, v.fps, 0, 0);
        p.tracks[0].clips[0].src_out = 4 * S;
        for order in [&[0, 1, 2, 3, 119, 118, 117, 106, 105, 106, 1][..], &[1, 119, 1, 0, 1][..]] {
            let mut frames = ProjectFrames::new(&t, &gpu, Arc::new(p.clone()), &d, &v, &[]);
            for &n in order {
                frames.frame(n, &mut pixels).unwrap();
                let expected = level((n * fps / 30) as i64);
                assert!((pixels[0] as f64 - expected).abs() <= 2.5, "{fps} fps {n}: {} != {expected}", pixels[0]);
            }
        }
        p.tracks[0].clips[0].source = yunxin_core::Source::Freeze { path: name, at: v.fps.time_of(1) };
        let mut still = ProjectFrames::new(&t, &gpu, Arc::new(p), &d, &v, &[]);
        still.frame(0, &mut pixels).unwrap();
        assert!((pixels[0] as f64 - level(1)).abs() <= 2.5);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn vfr_video_and_freeze_use_the_same_source_grid() {
    use yunxin_render::Sources;
    let t = tools();
    let gpu = yunxin_render::Gpu::new().unwrap();
    let d = dir("vfr-grid");
    let file = d.join("vfr.mp4");
    let ok = Command::new(&t.ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i", "nullsrc=s=64x64:r=30:d=1,geq=lum='40+N*6':cb=128:cr=128"])
        .args(["-vf", "select='not(eq(mod(n,10),8))'", "-fps_mode", "vfr", "-c:v", "libx264", "-qp", "0"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(ok.success());
    let src = yunxin_media::Source::open(&t, &file).unwrap();
    assert_eq!(src.fps(), 27.0);
    let mut info = src.info().video.clone().unwrap();
    for num in [24_000, 30_000, 48_000, 60_000, 120_000] {
        info.fps = num as f64 / 1001.0;
        assert!(mask_rate_matches(&info, (info.fps * 1000.0).round() / 1000.0));
        assert!(mask_rate_matches(&info, info.fps + 1e-9));
        assert!(!mask_rate_matches(&info, info.fps.round()));
    }
    info.fps = 240.0;
    info.nominal_fps = 240.0;
    info.vfr = false;
    assert!(!mask_rate_matches(&info, 120.0));
    let v = small(Fps::new(30, 1));
    let mut p = ramp_project("vfr.mp4", v.fps, 0, 0);
    let mut pixels = vec![0; PixelFormat::Nv12.frame_len(64, 64)];
    let mut video = ProjectFrames::new(&t, &gpu, Arc::new(p.clone()), &d, &v, &[]);
    for (n, k) in [(0, 0), (1, 0), (2, 1), (3, 2), (4, 3), (29, 29), (1, 0)] {
        video.frame(n, &mut pixels).unwrap();
        assert!((pixels[0] as f64 - level(k)).abs() <= 2.5, "{n}: {}", pixels[0]);
    }
    let freeze = yunxin_core::Source::Freeze { path: "vfr.mp4".into(), at: 16_666 };
    let mut sources = MediaSources::new(&t, &d, (64, 64));
    for source in [p.tracks[0].clips[0].source.clone(), freeze] {
        p.tracks[0].clips[0].source = source;
        for fps in [None, Some(30.0), Some(27.0), Some(30.0), None] {
            p.tracks[0].clips[0].face_mask = fps.map(|fps| yunxin_core::FaceMask { fps, frames: vec![vec![]; 30], ..Default::default() });
            let layer = yunxin_core::layers_at(&p, 0).remove(0);
            assert_eq!(layer.mask_fps, fps);
            assert_eq!(sources.frame(&gpu, &layer).is_none(), fps == Some(30.0));
            assert_eq!(sources.error.take().is_some_and(|e| e.contains("重新打码")), fps == Some(30.0));
        }
    }
    let mut still = ProjectFrames::new(&t, &gpu, Arc::new(p), &d, &v, &[]);
    still.frame(0, &mut pixels).unwrap();
    assert!((pixels[0] as f64 - level(0)).abs() <= 2.5, "{}", pixels[0]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn video_ends_before_audio_on_sequential_and_cold_reads() {
    use yunxin_render::Sources;
    let t = tools();
    let gpu = yunxin_render::Gpu::new().unwrap();
    let d = dir("short-video");
    let ok = Command::new(&t.ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i", "nullsrc=s=64x64:r=20:d=0.6,geq=lum='40+N*6':cb=128:cr=128"])
        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:d=1", "-c:v", "libx264", "-qp", "0", "-c:a", "aac"])
        .arg(d.join("tail.mp4"))
        .status()
        .unwrap();
    assert!(ok.success());
    let v = small(Fps::new(30, 1));
    let mut p = ramp_project("tail.mp4", v.fps, 0, 0);
    let clip = &mut p.tracks[0].clips[0];
    clip.source = yunxin_core::Source::Video { path: "tail.mp4".into(), duration: Some(S) };
    clip.src_out = S;
    let mut pixels = vec![0; PixelFormat::Nv12.frame_len(64, 64)];
    for first in [0, 27] {
        let mut frames = ProjectFrames::new(&t, &gpu, Arc::new(p.clone()), &d, &v, &[]);
        for n in first..30 {
            frames.frame(n, &mut pixels).unwrap();
            assert!((pixels[0] as f64 - level((n as i64 * 2 / 3).min(11))).abs() <= 2.5);
        }
    }
    let mut sources = MediaSources::new(&t, &d, (64, 64));
    for n in [12, 20] {
        p.tracks[0].clips[0].face_mask = Some(yunxin_core::FaceMask { fps: 20.0, faces: false, frames: vec![vec![]; n], ..Default::default() });
        let layer = yunxin_core::layers_at(&p, 900_000).remove(0);
        assert_eq!(layer.mask_scanned, n == 20);
        assert_eq!(sources.frame(&gpu, &layer).is_some(), n == 20);
        assert_eq!(sources.error.take().is_some_and(|e| e.contains("重新打码")), n == 12);
    }
    let _ = std::fs::remove_dir_all(&d);
}


#[test]
fn png_zip_entries_have_visible_contiguous_names() {
    let t = tools();
    let d = dir("png");
    let seed = 0x9A6;
    let mut rng = Rng::new(seed);
    let stems = ["片子", "a.b", "😀 x", ".hidden", "..两个点", "x.yx-check"];
    let mut cases = vec![(".成片.yx-check.zip".to_string(), "成片".to_string(), 7u64)];
    while cases.len() < 5 {
        let stem: String = rng.pick(&stems).into();
        let frames = rng.range(1, 24) as u64;
        if rng.below(2) == 0 {
            let want = stem.trim_start_matches('.').to_string();
            cases.push((format!(".{stem}.yx-check.zip"), want, frames));
        } else {
            let want = stem.trim_start_matches('.').to_string();
            cases.push((format!("{stem}.zip"), want, frames));
        }
    }
    cases.push(("片#?%d.zip".into(), "片#?%d".into(), 32));
    let results = par(cases.clone().into_iter().enumerate().collect(), 3, |(i, (name, _, frames))| {
        let sub = d.join(format!("p{i}"));
        std::fs::create_dir_all(&sub).unwrap();
        let out = sub.join(&name);
        let mut v = small(Fps::new(30, 1));
        (v.codec, v.container) = (Codec::Png, Container::Zip);
        let job = ExportJob { out: out.clone(), video: v, frames, audio: None, key: "k".into(), workers: 0 };
        let make = || Ok(Box::new(Pattern { width: 64, height: 64, format: PixelFormat::Rgba }) as Box<dyn FrameProducer>);
        export(&t, &job, &make, None, &Reporter::silent()).unwrap_or_else(|e| panic!("{name}：{e}"));
        let z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let names: Vec<String> = z.file_names().map(String::from).collect();
        let left = listing(&sub);
        let _ = std::fs::remove_dir_all(&sub);
        (names, left)
    });
    for ((name, want, frames), (mut names, left)) in cases.into_iter().zip(results) {
        names.sort();
        let input = format!("种子 {seed:#x}：成片 {name:?} {frames} 帧 → {names:?}");
        let expect: Vec<String> = (0..frames).map(|i| format!("{want}_{i:06}.png")).collect();
        assert_eq!(names, expect, "{input}");
        assert!(names.iter().all(|n| !n.starts_with('.')), "{input}");
        assert_eq!(left, BTreeSet::from([name.clone()]), "{input}：留了别的");
    }
    let _ = std::fs::remove_dir_all(&d);
}


#[derive(Clone)]
struct Plant {
    out: PathBuf,
    at: u64,
    kind: u64,
    done: Arc<AtomicBool>,
    reads: Arc<AtomicU64>,
}

impl Plant {
    fn maybe(&self, i: u64) {
        if i >= self.at && !self.done.swap(true, Ordering::SeqCst) {
            match self.kind {
                0 => std::fs::write(&self.out, b"someone else").unwrap(),
                1 => std::fs::create_dir(&self.out).unwrap(),
                _ => std::os::unix::fs::symlink("别处", &self.out).unwrap(),
            }
        }
    }
    fn intact(&self) -> bool {
        match self.kind {
            0 => std::fs::read(&self.out).ok().as_deref() == Some(&b"someone else"[..]),
            1 => self.out.is_dir() && std::fs::read_dir(&self.out).unwrap().count() == 0,
            _ => std::fs::read_link(&self.out).ok() == Some(PathBuf::from("别处")),
        }
    }
}

impl FrameProducer for Plant {
    fn format(&self) -> PixelFormat {
        PixelFormat::Nv12
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        self.maybe(i);
        Pattern { width: 64, height: 64, format: PixelFormat::Nv12 }.frame(i, out)
    }
}

impl AudioProducer for Plant {
    fn read(&mut self, at: u64, out: &mut [f32]) -> std::io::Result<()> {
        self.maybe(self.reads.fetch_add(1, Ordering::SeqCst));
        Tone { amp: 0.1 }.read(at, out)
    }
}

#[test]
fn target_appearing_mid_render_is_never_overwritten() {
    let t = tools();
    let d = dir("appear");
    let seed = 0xA99;
    let mut rng = Rng::new(seed);
    let cases: Vec<(usize, u64, u64, u64)> = (0..8).map(|i| (i, rng.below(5), rng.range(0, 40) as u64, rng.below(3))).collect();
    let results = par(cases.clone(), 4, |(i, entry, at, kind)| {
        let sub = d.join(format!("a{i}"));
        std::fs::create_dir(&sub).unwrap();
        let ext = ["mp4", "zip", "gif", "m4a", "wav"][entry as usize];
        let out = sub.join(format!("成片 {i}.{ext}"));
        let plant = Plant { out: out.clone(), at, kind, done: Arc::new(AtomicBool::new(false)), reads: Arc::new(AtomicU64::new(0)) };
        let r = Reporter::silent();
        let res = match entry {
            0 | 1 => {
                let mut v = small(Fps::new(30, 1));
                if entry == 1 {
                    (v.codec, v.container) = (Codec::Png, Container::Zip);
                }
                let job = ExportJob { out: out.clone(), video: v, frames: 60, audio: (entry == 0).then(AudioSettings::default), key: "k".into(), workers: 0 };
                let p = plant.clone();
                let make = move || Ok(Box::new(p.clone()) as Box<dyn FrameProducer>);
                let mut tone = Tone { amp: 0.1 };
                export(&t, &job, &make, if entry == 0 { Some(&mut tone as &mut dyn AudioProducer) } else { None }, &r).map(|_| ())
            }
            2 => gif(&t, &mut plant.clone(), 64, 64, &GifSettings { from: 0, to: 60, film_fps: 30, fps: 15, width: 32 }, &out, &r),
            _ => export_audio(&t, &mut plant.clone(), 48_000 * 2, if entry == 3 { AudioFormat::M4a } else { AudioFormat::Wav }, &AudioSettings::default(), &out, &r),
        };
        (res.map_err(|e| e.to_string()), plant.done.load(Ordering::SeqCst), plant.intact(), listing(&sub))
    });
    for ((i, entry, at, kind), (res, planted, intact, left)) in cases.into_iter().zip(results) {
        let input = format!("种子 {seed:#x} 第 {i} 组：入口 {entry} 第 {at} 次放 {kind} → {res:?} {left:?}");
        if !planted {
            assert!(res.is_ok(), "{input}");
            continue;
        }
        assert!(res.as_ref().is_err_and(|e| e.contains("目标文件已存在")), "{input}");
        assert!(intact, "{input}：放的东西被动了");
        assert_eq!(left.len(), 1, "{input}：留了别的");
    }
    let _ = std::fs::remove_dir_all(&d);
}

struct Flat {
    cancel: Option<(u64, Reporter)>,
}

fn flat_level(i: u64) -> f64 {
    16.0 + ((i * 7) % 200) as f64
}

impl FrameProducer for Flat {
    fn format(&self) -> PixelFormat {
        PixelFormat::Nv12
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        if let Some((at, r)) = &self.cancel {
            if i == *at {
                r.cancel();
            }
        }
        let (y, uv) = out.split_at_mut(64 * 64);
        y.fill(flat_level(i) as u8);
        uv.fill(128);
        Ok(())
    }
}

#[test]
fn resumed_exports_reject_missing_and_extra_frames() {
    let t = tools();
    let d = dir("count");
    let mut job = ExportJob { out: d.join("clip.mp4"), video: small(Fps::new(120, 1)), frames: 63, audio: None, key: "k".into(), workers: 1 };
    let make = || Ok(Box::new(Flat { cancel: None }) as Box<dyn FrameProducer>);
    let parts = d.join(".clip.mp4.yx-parts");
    for (frames, choice) in [(62, EncoderChoice::Software), (64, EncoderChoice::Software), (62, EncoderChoice::Auto)] {
        job.video.encoder = choice;
        let r = Reporter::silent();
        let cancel = || Ok(Box::new(Flat { cancel: Some((0, r.clone())) }) as Box<dyn FrameProducer>);
        assert!(matches!(export(&t, &job, &cancel, None, &r), Err(ExportError::Cancelled)));
        let other = ExportJob { out: d.join("other.mp4"), frames, ..job.clone() };
        let original = export(&t, &other, &make, None, &Reporter::silent()).unwrap().encoder;
        std::fs::rename(&other.out, parts.join("c000000000.mp4")).unwrap();
        let (r, rx) = Reporter::channel();
        let result = export(&t, &job, &make, None, &r);
        let progress: Vec<_> = rx.try_iter().map(|p| p.done).collect();
        if original == "libx264" {
            let err = result.unwrap_err();
            assert!(matches!(err, ExportError::Ffmpeg(ref s) if s == &format!("画面 {frames} 帧，应为 63 帧")), "{err}");
            assert!(!job.out.exists() && progress.iter().all(|&n| n < job.frames));
        } else {
            let summary = result.unwrap();
            assert_eq!((summary.encoder.as_str(), summary.reused), ("libx264", 0));
            assert_eq!(probe(&t, &job.out).unwrap().stream("video").unwrap().packets, job.frames);
            assert!(progress.windows(2).all(|p| p[0] <= p[1]));
            assert_eq!(progress.iter().filter(|&&n| n == job.frames).count(), 1);
            assert_eq!(export(&t, &other, &make, None, &Reporter::silent()).unwrap().encoder, original);
            std::fs::remove_file(&job.out).unwrap();
        }
        assert!(!parts.exists());
    }
    let bad = Tools { ffprobe: d.join("missing"), ..t };
    assert!(matches!(export(&bad, &job, &make, None, &Reporter::silent()), Err(ExportError::Io(_))));
    assert!(!job.out.exists() && !parts.exists());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn old_frame_grid_is_not_reused_or_removed() {
    let t = tools();
    let d = dir("old-grid");
    let mut video = small(Fps::new(30, 1));
    video.encoder = EncoderChoice::Software;
    let parts = d.join(".a.mp4.yx-parts");
    std::fs::create_dir(&parts).unwrap();
    let old = format!("yunxin-export 1\n{video:?}\nframes=3\naudio=None\nencoder=libx264\nkey=k\n");
    std::fs::write(parts.join("signature.txt"), &old).unwrap();
    std::fs::write(parts.join("c000000000.mp4"), b"old").unwrap();
    assert!(lock_export_parts(&parts).is_some());
    let job = ExportJob { out: d.join("a.mp4"), video, frames: 3, audio: None, key: "k".into(), workers: 1 };
    let make = || Ok(Box::new(Flat { cancel: None }) as Box<dyn FrameProducer>);
    assert_eq!(export(&t, &job, &make, None, &Reporter::silent()).unwrap().reused, 0);
    assert_eq!(std::fs::read_to_string(parts.join("signature.txt")).unwrap(), old);
    assert_eq!(std::fs::read(parts.join("c000000000.mp4")).unwrap(), b"old");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn cancel_then_resume_gives_the_same_frames() {
    let t = tools();
    let d = dir("resume");
    let seed = 0x2E5;
    let mut rng = Rng::new(seed);
    let cases: Vec<(usize, u64, u64, usize)> = (0..5)
        .map(|i| {
            let frames = rng.range(60, 200) as u64;
            (i, frames, rng.range(0, frames as i64 - 1) as u64, rng.range(1, 3) as usize)
        })
        .collect();
    let results = par(cases.clone(), 3, |(i, frames, cancel, workers)| {
        let out = d.join(format!("续 {i}.mp4"));
        let parts = d.join(format!(".续 {i}.mp4.yx-parts"));
        let job = ExportJob { out: out.clone(), video: small(Fps::new(30, 1)), frames, audio: None, key: "k".into(), workers };
        let r = Reporter::silent();
        let rc = r.clone();
        let make = move || Ok(Box::new(Flat { cancel: Some((cancel, rc.clone())) }) as Box<dyn FrameProducer>);
        let first = export(&t, &job, &make, None, &r);
        let cancelled = matches!(first, Err(ExportError::Cancelled));
        let out_after_cancel = out.exists();
        let kept: Vec<String> = if parts.is_dir() { listing(&parts).into_iter().collect() } else { Vec::new() };
        let known = (0..100).any(|_| lock_export_parts(&parts).is_some() || { std::thread::sleep(std::time::Duration::from_millis(10)); false });
        let mut chunk_bad = Vec::new();
        for n in kept.iter().filter(|n| n.ends_with(".mp4")) {
            let a: u64 = n[1..10].parse().unwrap();
            let y = lumas(&t, &parts.join(n), 64);
            if y.iter().enumerate().any(|(k, v)| (v - flat_level(a + k as u64)).abs() > 3.0) || y.is_empty() {
                chunk_bad.push(format!("{n}：{} 帧", y.len()));
            }
        }
        let chunks_kept = kept.iter().filter(|n| n.ends_with(".mp4")).count();
        let make = || Ok(Box::new(Flat { cancel: None }) as Box<dyn FrameProducer>);
        let second = export(&t, &job, &make, None, &Reporter::silent()).map_err(|e| e.to_string());
        let y = lumas(&t, &out, 64);
        let wrong: Vec<usize> = y.iter().enumerate().filter(|(k, v)| (*v - flat_level(*k as u64)).abs() > 3.0).map(|(k, _)| k).collect();
        (cancelled, out_after_cancel, kept, known, chunk_bad, chunks_kept, second.map(|s| s.reused), y.len(), wrong, parts.exists())
    });
    for ((i, frames, cancel, workers), (cancelled, out_after, kept, known, chunk_bad, chunks_kept, reused, len, wrong, parts_left)) in cases.into_iter().zip(results) {
        let input = format!("种子 {seed:#x} 第 {i} 组：{frames} 帧，第 {cancel} 帧取消，{workers} 线程，留下 {kept:?}");
        assert!(cancelled && !out_after, "{input}：取消后成片 {out_after}");
        assert!(known, "{input}：清缓存不认这个分段目录");
        assert!(kept.iter().all(|n| !n.ends_with(".part")), "{input}：留了半截段");
        assert!(chunk_bad.is_empty(), "{input}：留下的段不对 {chunk_bad:?}");
        assert_eq!(reused, Ok::<usize, String>(chunks_kept), "{input}：续用的段数");
        assert_eq!(len as u64, frames, "{input}：成片帧数");
        assert!(wrong.is_empty(), "{input}：这些帧不对 {wrong:?}");
        assert!(!parts_left, "{input}：分段目录没删");
    }
    let _ = std::fs::remove_dir_all(&d);
}


struct Want(Arc<Mutex<Vec<u64>>>);

impl FrameProducer for Want {
    fn format(&self) -> PixelFormat {
        PixelFormat::Nv12
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        self.0.lock().unwrap().push(i);
        Pattern { width: 64, height: 64, format: PixelFormat::Nv12 }.frame(i, out)
    }
}

#[test]
fn gif_samples_frames_inside_the_range_in_order() {
    let t = tools();
    let d = dir("gif");
    let seed = 0x61F;
    let mut rng = Rng::new(seed);
    let cases: Vec<GifSettings> = (0..8)
        .map(|_| {
            let from = rng.range(0, 30) as u64;
            GifSettings { from, to: from + rng.range(1, 60) as u64, film_fps: rng.pick(&[24, 25, 30, 60]), fps: rng.range(5, 30) as u32, width: 32 }
        })
        .collect();
    let results = par(cases.clone(), 4, |s| {
        let out = d.join(format!("{}-{}-{}-{}.gif", s.from, s.to, s.film_fps, s.fps));
        let got = Arc::new(Mutex::new(Vec::new()));
        gif(&t, &mut Want(got.clone()), 64, 64, &s, &out, &Reporter::silent()).unwrap();
        let packets = probe(&t, &out).unwrap().stream("video").unwrap().packets;
        let _ = std::fs::remove_file(&out);
        let v = got.lock().unwrap().clone();
        (v, packets)
    });
    for (s, (got, packets)) in cases.iter().zip(results) {
        let input = format!("种子 {seed:#x}：{s:?} → {got:?}");
        let n = ((s.to - s.from) * s.fps as u64 / s.film_fps as u64).max(1);
        assert_eq!(got.len() as u64, n, "{input}：张数");
        assert!(got.iter().all(|&i| (s.from..s.to).contains(&i)), "{input}：出了范围");
        assert!(got.windows(2).all(|w| w[0] <= w[1]), "{input}：倒着走");
        let want: Vec<u64> = (0..n).map(|j| s.from + j * s.film_fps as u64 / s.fps as u64).collect();
        assert_eq!(got, want, "{input}：抽的帧号不是 from + j×成片帧率÷动图帧率");
        assert_eq!(packets, n, "{input}：动图里的张数");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn gif_progress_never_exceeds_the_total() {
    let t = tools();
    let d = dir("gif-progress");
    let (r, rx) = Reporter::channel();
    let mut p = Pattern { width: 64, height: 64, format: PixelFormat::Nv12 };
    gif(&t, &mut p, 64, 64, &GifSettings { from: 0, to: 1, film_fps: 30, fps: 12, width: 32 }, &d.join("a.gif"), &r).unwrap();
    drop(r);
    let progress: Vec<(u64, u64)> = rx.iter().map(|p| (p.done, p.total)).collect();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(progress, [(1, 1)]);
}
