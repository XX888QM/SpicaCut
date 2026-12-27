
use crate::audio::{self, AudioSettings};
use crate::encoder::{encoders, is_software, mark_broken, mark_straight_alpha, pick_encoder, video_args, works};
use crate::proc::{run, Proc};
use crate::settings::{Codec, Container, EncoderChoice, Fps, VideoSettings};
use crate::{AudioProducer, ExportError, FrameProducer, Reporter, Result, Tools};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use std::sync::Mutex;
use std::time::{Duration, Instant};

const CHUNK_SECONDS: u64 = 10;
const MIN_CHUNKS: u64 = 16;

#[derive(Debug, Clone)]
pub struct ExportJob {
    pub out: PathBuf,
    pub video: VideoSettings,
    pub frames: u64,
    pub audio: Option<AudioSettings>,
    pub key: String,
    pub workers: usize,
}

#[derive(Debug, Clone)]
pub struct Summary {
    pub encoder: String,
    pub chunks: usize,
    pub reused: usize,
    pub workers: usize,
    pub elapsed: Duration,
}

pub type FrameFactory<'a> = dyn Fn() -> io::Result<Box<dyn FrameProducer>> + Sync + 'a;

struct Reported {
    video: Mutex<(Instant, u64)>,
    mixed: u64,
}

enum Attempt {
    Published(Summary),
    FrameMismatch(u64),
}

pub fn export<'p>(tools: &Tools, job: &ExportJob, frames: &FrameFactory, mut audio: Option<&mut (dyn AudioProducer + 'p)>, r: &Reporter) -> Result<Summary> {
    job.video.check()?;
    if job.frames == 0 {
        return Err(ExportError::Invalid("没有帧".into()));
    }
    if job.audio.is_some() && audio.is_none() {
        return Err(ExportError::Invalid("要声音但没给声音来源".into()));
    }
    if job.audio.is_some() && job.video.codec == Codec::Png {
        return Err(ExportError::Invalid("PNG 序列没有声音，audio 给 None".into()));
    }
    let mut reported = Reported { video: Mutex::new((Instant::now() - Duration::from_secs(1), 0)), mixed: 0 };
    let mut video = job.video.clone();
    loop {
        crate::refuse_existing(&job.out)?;
        r.check()?;
        let (encoder, store) = match resumable(tools, job, &video) {
            Some((choice, encoder, store)) => {
                video.encoder = choice;
                (encoder.to_string(), store)
            }
            None => {
                let encoder = pick_encoder(tools, video.codec, video.encoder);
                let store = Store::open(&job.out, &signature(job, &video, &encoder), video.container)?;
                (encoder, store)
            }
        };
        let can_retry = !is_software(&encoder) && video.codec != Codec::HevcAlpha;
        match export_with(tools, job, &video, &encoder, store, frames, audio.as_deref_mut(), r, &mut reported) {
            Ok(Attempt::Published(summary)) => return Ok(summary),
            Ok(Attempt::FrameMismatch(actual)) => {
                r.check()?;
                let issue = format!("画面 {actual} 帧，应为 {} 帧", job.frames);
                if !can_retry {
                    return Err(ExportError::Ffmpeg(issue));
                }
                r.report("导出", reported.video.get_mut().unwrap().1, job.frames, &format!("{issue}，换软件编码重来"));
            }
            Err(ExportError::Ffmpeg(e)) if can_retry && !r.is_cancelled() => {
                eprintln!("yunxin-export: 显卡编码器 {encoder} 失败，换软件编码重来：{e}");
                mark_broken(&encoder);
            }
            Err(e) => return Err(e),
        }
        video.encoder = EncoderChoice::Software;
    }
}

pub(crate) fn chunks_of(total: u64, fps: Fps) -> Vec<(u64, u64)> {
    let second = (fps.as_f64().round() as u64).max(1);
    let size = (total.div_ceil(MIN_CHUNKS).div_ceil(second) * second).clamp(second, CHUNK_SECONDS * second);
    (0..total).step_by(size as usize).map(|a| (a, (a + size).min(total))).collect()
}

fn auto_workers(encoder: &str) -> usize {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    if is_software(encoder) {
        (cores / 4).clamp(2, 6)
    } else {
        4
    }
}

struct Store {
    dir: PathBuf,
    _lock: fs::File,
    container: Container,
}

pub fn lock_export_parts(dir: &Path) -> Option<fs::File> {
    if !dir.symlink_metadata().ok()?.is_dir() { return None; }
    for entry in fs::read_dir(dir).ok()? {
        let e = entry.ok()?;
        if !e.file_type().ok()?.is_file() { return None; }
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::nlink(&e.metadata().ok()?) != 1 { return None; }
        let name = e.file_name();
        let n = name.to_str()?;
        if matches!(n, "signature.txt" | "list.txt" | "audio.m4a" | "audio.webm" | "audio.f32" | "audio.audio-part" | "result.part") { continue; }
        let (num, ext) = n.strip_prefix('c')?.split_once('.')?;
        if num.len() < 9 || !num.bytes().all(|b| b.is_ascii_digit()) || !matches!(ext, "mov" | "mp4" | "webm" | "part") { return None; }
    }
    let path = dir.join("signature.txt");
    let file = fs::File::open(&path).ok()?;
    file.try_lock().ok()?;
    let text = fs::read_to_string(path).ok()?;
    (text.starts_with("yunxin-export 1\nVideoSettings {") && text.contains("\nframes=") && text.contains("\nkey=")).then_some(file)
}

fn signature(job: &ExportJob, video: &VideoSettings, encoder: &str) -> String {
    format!("yunxin-export 1\n{video:?}\nframes={}\naudio={:?}\nencoder={encoder}\nframe_grid=absolute\nkey={}\n", job.frames, job.audio, job.key)
}

fn parts_dir(out: &Path, i: u32) -> Result<PathBuf> {
    let name = out.file_name().ok_or_else(|| ExportError::Invalid(format!("成片路径不对：{}", out.display())))?;
    let base = format!(".{}.yx-parts", name.to_string_lossy());
    Ok(out.with_file_name(if i == 0 { base } else { format!("{base}-{i}") }))
}

fn resumable(tools: &Tools, job: &ExportJob, video: &VideoSettings) -> Option<(EncoderChoice, &'static str, Store)> {
    let mut candidates: Vec<_> = [video.encoder, EncoderChoice::Software]
        .into_iter()
        .flat_map(|choice| {
            let v = VideoSettings { encoder: choice, ..video.clone() };
            encoders(video.codec, choice).map(move |e| (signature(job, &v, e), choice, e))
        })
        .collect();
    let has_chunk = |dir: &Path| {
        fs::read_dir(dir).is_ok_and(|files| files.flatten().any(|f| f.path().extension().is_some_and(|x| x == video.container.ffmpeg_name()) && f.file_name().to_string_lossy().starts_with('c')))
    };
    (0..1000).find_map(|i| {
        let dir = parts_dir(&job.out, i).ok()?;
        let _lock = lock_export_parts(&dir)?;
        let found = fs::read_to_string(dir.join("signature.txt")).ok()?;
        let &(_, choice, encoder) = candidates.iter().find(|c| c.0 == found)?;
        if !has_chunk(&dir) { return None; }
        if !is_software(encoder) && !works(tools, encoder) {
            candidates.retain(|c| c.2 != encoder);
            return None;
        }
        Some((choice, encoder, Store { dir, _lock, container: video.container }))
    })
}

impl Store {
    fn open(out: &Path, signature: &str, container: Container) -> Result<Store> {
        if let Some(parent) = out.parent() { fs::create_dir_all(parent)?; }
        for i in 0..1000 {
            let dir = parts_dir(out, i)?;
            let sig = dir.join("signature.txt");
            let lock = match fs::create_dir(&dir) {
                Ok(()) => {
                    let mut f = fs::File::create_new(&sig)?;
                    f.try_lock().map_err(io::Error::other)?;
                    f.write_all(signature.as_bytes())?;
                    f
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    let Some(f) = lock_export_parts(&dir) else { continue };
                    if fs::read_to_string(&sig)? != signature { continue; }
                    f
                }
                Err(e) => return Err(e.into()),
            };
            return Ok(Store { dir, _lock: lock, container });
        }
        Err(ExportError::Invalid("同名分段目录太多，请换一个导出文件名".into()))
    }
    fn chunk(&self, (a, _): (u64, u64)) -> PathBuf {
        self.dir.join(format!("c{a:09}.{}", self.container.ffmpeg_name()))
    }

    fn concat(&self, tools: &Tools, chunks: &[(u64, u64)]) -> Result<std::process::Command> {
        let list = chunks.iter().map(|&c| format!("file '{}'\n", self.chunk(c).file_name().unwrap().to_string_lossy())).collect::<String>();
        fs::write(self.dir.join("list.txt"), list)?;
        let mut tools = tools.clone();
        if tools.ffmpeg.components().count() > 1 {
            tools.ffmpeg = std::path::absolute(&tools.ffmpeg)?;
        }
        let mut cmd = crate::ffmpeg(&tools);
        cmd.current_dir(&self.dir).args(["-f", "concat", "-i", "list.txt"]);
        Ok(cmd)
    }
}

#[allow(clippy::too_many_arguments)]
fn export_with<'p>(
    tools: &Tools,
    job: &ExportJob,
    video: &VideoSettings,
    encoder: &str,
    store: Store,
    make_frames: &FrameFactory,
    audio: Option<&mut (dyn AudioProducer + 'p)>,
    r: &Reporter,
    reported: &mut Reported,
) -> Result<Attempt> {
    let start = Instant::now();
    let result = export_into(tools, job, video, encoder, make_frames, audio, r, &store, start, reported);
    match &result {
        Ok(Attempt::Published(_)) => {}
        Err(e) if matches!(e, ExportError::Cancelled) || r.is_cancelled() => {
            let _ = fs::remove_file(store.dir.join("result.part"));
        }
        Ok(Attempt::FrameMismatch(_)) | Err(_) => {
            let _ = fs::remove_dir_all(&store.dir);
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn export_into<'p>(
    tools: &Tools,
    job: &ExportJob,
    video: &VideoSettings,
    encoder: &str,
    make_frames: &FrameFactory,
    audio: Option<&mut (dyn AudioProducer + 'p)>,
    r: &Reporter,
    store: &Store,
    start: Instant,
    reported: &mut Reported,
) -> Result<Attempt> {
    let single = video.codec == Codec::HevcAlpha;
    let chunks = if single { vec![(0, job.frames)] } else { chunks_of(job.frames, video.fps) };
    let left: Vec<(u64, u64)> = chunks.iter().copied().filter(|&c| !store.chunk(c).is_file()).collect();
    let reused = chunks.len() - left.len();
    let reused_frames: u64 = chunks.iter().filter(|&&c| store.chunk(c).is_file()).map(|(a, b)| b - a).sum();
    let workers = if job.workers > 0 { job.workers } else { auto_workers(encoder) }.min(left.len()).max(1);

    let done = AtomicU64::new(reused_frames);
    let report = |force: bool| {
        let mut last = reported.video.lock().unwrap();
        let d = done.load(Ordering::Relaxed);
        if !force && (d <= last.1 || d == job.frames || last.0.elapsed() < Duration::from_millis(100)) {
            return;
        }
        *last = (Instant::now(), d);
        let elapsed = start.elapsed();
        let fresh = d - reused_frames;
        let msg = if fresh > 0 { format!("剩约 {:.0} 秒", elapsed.as_secs_f64() * (job.frames - d) as f64 / fresh as f64) } else { String::new() };
        r.report("导出", d, job.frames, &msg);
    };
    let failed = AtomicBool::new(false);
    let stop = || failed.load(Ordering::Relaxed) || r.is_cancelled();
    let next = AtomicUsize::new(0);
    let args = video_args(encoder, video);
    let webm = video.container == Container::Webm;
    let audio_file = store.dir.join(if webm { "audio.webm" } else { "audio.m4a" });
    let samples = ((job.frames as u128 * audio::SAMPLE_RATE as u128 * video.fps.den as u128 + video.fps.num as u128 / 2) / video.fps.num.max(1) as u128) as u64;
    let mut audio = audio;
    let muxed = if single && job.audio.is_some() { Some(audio_file.as_path()) } else { None };
    if let (true, Some(settings)) = (muxed.is_some() && !left.is_empty() && !audio_file.is_file(), &job.audio) {
        let producer = audio.take().ok_or_else(|| ExportError::Invalid("要声音但没给声音来源".into()))?;
        audio::encode_track(tools, producer, samples, settings, &audio_file, webm, r, &mut reported.mixed)?;
    }

    let (video_result, audio_result) = std::thread::scope(|s| {
        let audio_thread = match (audio, &job.audio) {
            (Some(producer), Some(settings)) if muxed.is_none() && !audio_file.is_file() => {
                let (file, failed, mixed) = (&audio_file, &failed, &mut reported.mixed);
                Some(s.spawn(move || {
                    let r = audio::encode_track(tools, producer, samples, settings, file, webm, r, mixed);
                    if r.is_err() {
                        failed.store(true, Ordering::Relaxed);
                    }
                    r
                }))
            }
            _ => None,
        };
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| -> Result<()> {
                    let run_worker = || -> Result<()> {
                        let mut producer = make_frames()?;
                        let fmt = producer.format();
                        let mut buf = vec![0u8; fmt.frame_len(video.width, video.height)];
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&c) = left.get(i) else { return Ok(()) };
                            if stop() {
                                return Err(ExportError::Cancelled);
                            }
                            encode_chunk(tools, video, &args, fmt, &mut *producer, &mut buf, c, &store.chunk(c), muxed, &stop, &|| {
                                done.fetch_add(1, Ordering::Relaxed);
                                report(false);
                            })?;
                        }
                    };
                    let r = run_worker();
                    if r.is_err() {
                        failed.store(true, Ordering::Relaxed);
                    }
                    r
                })
            })
            .collect();
        let results: Vec<Result<()>> = handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(ExportError::Invalid("编码线程崩了".into())))).collect();
        let mut errors: Vec<ExportError> = results.into_iter().filter_map(|r| r.err()).collect();
        errors.sort_by_key(|e| matches!(e, ExportError::Cancelled));
        let video_result = errors.into_iter().next().map_or(Ok(()), Err);
        let audio_result = audio_thread.map(|h| h.join().unwrap_or_else(|_| Err(ExportError::Invalid("声音线程崩了".into()))));
        (video_result, audio_result)
    });
    r.check()?;
    if let Some(Err(e)) = audio_result {
        return Err(e);
    }
    video_result?;

    let finish = || {
        let _ = fs::remove_dir_all(&store.dir);
        report(true);
        Attempt::Published(Summary { encoder: encoder.to_string(), chunks: chunks.len(), reused, workers, elapsed: start.elapsed() })
    };
    if video.codec == Codec::Png && video.container == Container::Zip {
        let frames = store.dir.join("png");
        fs::create_dir(&frames)?;
        let result = pack_png(tools, store, &chunks, &job.out);
        let _ = fs::remove_dir_all(&frames);
        result?;
        return Ok(finish());
    }
    let install_video = |tmp: &Path| -> Result<Attempt> {
        r.check()?;
        let info = crate::probe(tools, tmp);
        r.check()?;
        let info = info.map_err(|e| io::Error::other(format!("无法检查成片帧数：{e}")))?;
        let frames = info.stream("video").map(|v| v.packets).filter(|&n| n > 0).ok_or_else(|| io::Error::other("无法读取成片帧数"))?;
        if frames != job.frames {
            return Ok(Attempt::FrameMismatch(frames));
        }
        crate::install_final(tmp, &job.out)?;
        Ok(finish())
    };
    if single {
        let only = store.chunk(chunks[0]);
        mark_straight_alpha(&only)?;
        return install_video(&only);
    }

    let tmp = store.dir.join("result.part");
    let mut cmd = store.concat(tools, &chunks)?;
    if job.audio.is_some() {
        cmd.arg("-i").arg(audio_file.file_name().unwrap()).args(["-map", "0:v", "-map", "1:a"]);
    }
    cmd.args(["-c", "copy"]);
    if !webm {
        cmd.args(["-movflags", "+faststart"]);
    }
    cmd.args(["-f", video.container.ffmpeg_name(), "result.part"]);
    run(cmd)?;
    install_video(&tmp)
}

fn visible_stem(out: &Path) -> String {
    let raw = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let clean = raw
        .strip_prefix('.')
        .and_then(|s| s.strip_suffix(".yx-check"))
        .unwrap_or(&raw)
        .trim_start_matches('.');
    if clean.is_empty() { "sequence".into() } else { clean.to_owned() }
}

fn pack_png(tools: &Tools, store: &Store, chunks: &[(u64, u64)], out: &Path) -> Result<()> {
    let frames = store.dir.join("png");
    let mut cmd = store.concat(tools, chunks)?;
    cmd.args(["-c:v", "copy", "-f", "image2", "-start_number", "0", "png/%06d.png"]);
    run(cmd)?;
    let mut names: Vec<_> = fs::read_dir(&frames)?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    let stem = visible_stem(out);
    let tmp = store.dir.join("result.part");
    let zerr = |e: zip::result::ZipError| ExportError::Io(io::Error::other(e));
    let mut z = zip::ZipWriter::new(fs::File::create(&tmp)?);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
    for n in &names {
        z.start_file(format!("{stem}_{n}"), opt).map_err(zerr)?;
        io::copy(&mut fs::File::open(frames.join(n))?, &mut z)?;
    }
    z.finish().map_err(zerr)?.sync_all()?;
    crate::install_final(&tmp, out)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn encode_chunk(
    tools: &Tools,
    video: &VideoSettings,
    args: &[String],
    fmt: crate::PixelFormat,
    producer: &mut dyn FrameProducer,
    buf: &mut [u8],
    (a, b): (u64, u64),
    path: &Path,
    audio: Option<&Path>,
    stop: &dyn Fn() -> bool,
    on_frame: &dyn Fn(),
) -> Result<()> {
    let part = path.with_extension("part");
    let mut cmd = crate::ffmpeg(tools);
    let rate = format!("{}/{}", video.fps.num, video.fps.den);
    cmd.args(["-f", "rawvideo", "-pix_fmt", fmt.ffmpeg_name(), "-s", &format!("{}x{}", video.width, video.height), "-framerate", &rate]);
    if fmt == crate::PixelFormat::Nv12 {
        cmd.args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    }
    cmd.args(["-i", "-"]);
    match audio {
        Some(a) => cmd.arg("-i").arg(a).args(["-map", "0:v", "-map", "1:a", "-c:a", "copy"]),
        None => cmd.arg("-an"),
    };
    if fmt == crate::PixelFormat::Rgba && !args.iter().any(|a| a == "-vf") {
        cmd.args(["-vf", "scale=out_color_matrix=bt709:out_range=tv"]);
    }
    cmd.args(args).args(["-r:v", &rate, "-f", video.container.ffmpeg_name()]).arg(&part);
    let mut p = Proc::spawn(cmd, true)?;
    for i in a..b {
        if stop() {
            drop(p);
            let _ = fs::remove_file(&part);
            return Err(ExportError::Cancelled);
        }
        producer.frame(i, buf)?;
        if let Err(e) = p.stdin().write_all(buf) {
            let why = p.kill_and_stderr();
            let _ = fs::remove_file(&part);
            return Err(if e.kind() == io::ErrorKind::BrokenPipe && !why.is_empty() { ExportError::Ffmpeg(why) } else { ExportError::Io(e) });
        }
        on_frame();
    }
    let r = p.finish();
    if r.is_err() {
        let _ = fs::remove_file(&part);
    }
    r?;
    fs::rename(&part, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_are_whole_seconds_and_cover_everything() {
        let c = chunks_of(900, Fps::new(30, 1));
        assert_eq!(c.first(), Some(&(0, 60)));
        assert_eq!(c.last().unwrap().1, 900);
        assert!(c.windows(2).all(|w| w[0].1 == w[1].0));
        assert!(chunks_of(30 * 600, Fps::new(30, 1)).iter().all(|(a, b)| b - a <= 300));
        assert_eq!(chunks_of(10, Fps::new(30, 1)), vec![(0, 10)]);
        let c = chunks_of(2400, Fps::new(120, 1));
        assert!(c.iter().all(|(a, b)| a % 120 == 0 && b - a <= 240) && c.last().unwrap().1 == 2400, "{c:?}");
        assert_eq!(chunks_of(1798, Fps::new(30000, 1001))[0], (0, 120));
    }
}
