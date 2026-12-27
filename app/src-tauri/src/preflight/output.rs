use super::*;
use std::io::Read;
use yunxin_engine::subs::{parse_subs, SubCue};
use yunxin_media::{AudioOpts, AudioStream, FrameOpts, Source as Movie};

pub fn scan_output(app: &App, id: &str, job: &str, run: &str) -> Res<Value> {
    let _guard = begin(run)?;
    let task = app.exports.verify_output(id, job)?;
    let path = Path::new(&task.output);
    check_format(path)?;
    let tools = Tools::locate(Some(&app.exe_dir)).map_err(|_| CmdError::not_ready("本机音视频组件不可用"))?;
    let progress = |fraction: f64| {
        (app.emit)("preflight:progress", json!({"run":run, "progress":fraction}));
    };
    progress(0.01);
    let result = inspect_movie(&tools, path, task.subtitle(), run, &progress)?;
    check(run)?;
    app.exports.verify_output(id, job)?;
    crate::access::allow([path]);
    progress(1.0);
    Ok(result)
}

fn check_format(path: &Path) -> Res<()> {
    let meta = path.symlink_metadata()?;
    if !path.is_absolute() || !meta.is_file() {
        return Err(CmdError::invalid("成片位置已变化，请重新导出"));
    }
    let mut header = [0; 8];
    std::fs::File::open(path)?.read_exact(&mut header)?;
    match path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "mp4" | "mov" if &header[4..] == b"ftyp" => (),
        "webm" if header.starts_with(b"\x1a\x45\xdf\xa3") => (),
        _ => return Err(CmdError::invalid("成片格式无法检查，请重新导出视频")),
    }
    Ok(())
}

fn read_cues(movie: &Path, file: &Path) -> Option<Vec<SubCue>> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let meta = file.symlink_metadata().ok()?;
    if file.parent() != movie.parent() || !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut text = String::new();
    let n = std::fs::File::open(file).ok()?.take(LIMIT + 1).read_to_string(&mut text).ok()?;
    if n as u64 > LIMIT {
        return None;
    }
    let (cues, bad) = parse_subs(&text).ok()?;
    (bad.is_empty() && cues.iter().all(|c| c.start >= 0.0 && c.end.is_finite())).then_some(cues)
}

fn compare_caption(cues: &[SubCue], at: Us, text: &str, sampled: &mut HashMap<usize, bool>) {
    let seconds = at as f64 / SECOND as f64;
    let Some(i) = cues.partition_point(|c| c.start <= seconds).checked_sub(1) else { return };
    let cue = &cues[i];
    if seconds < cue.end {
        let expected = caption_key(&cue.text);
        if !expected.is_empty() {
            let digit = |c: char| c.is_ascii_digit() || c == '.';
            *sampled.entry(i).or_default() |= text.match_indices(&expected).any(|(offset, _)| {
                !(expected.starts_with(digit) && text[..offset].ends_with(digit)
                    || expected.ends_with(digit) && text[offset + expected.len()..].starts_with(digit))
            });
        }
    }
}

fn frame_start(index: usize, fps: f64) -> Us {
    (index as f64 * SECOND as f64 / fps).ceil() as Us
}

fn inspect_movie(tools: &Tools, path: &Path, sidecar: Option<&Path>, run: &str, progress: &dyn Fn(f64)) -> Res<Value> {
    let movie = Movie::open(tools, path).map_err(|_| CmdError::invalid("无法读取成片画面，请检查文件是否完整"))?;
    let video = movie.info().video.as_ref().ok_or_else(|| CmdError::invalid("成片没有视频流"))?;
    let (w, h) = video.display_size();
    let fps = movie.fps();
    let duration = movie.video_duration();
    if w == 0 || h == 0 || !(1.0..=120.0).contains(&fps) || !duration.is_finite() || duration <= 0.0 {
        return Err(CmdError::invalid("成片的尺寸、帧率或时长无效"));
    }
    let total = (duration * SECOND as f64).round() as Us;
    let mut report = Report::default();
    let mut sampled = HashMap::new();
    let cues = sidecar.and_then(|file| read_cues(path, file)).unwrap_or_default();
    if sidecar.is_some() && cues.is_empty() {
        report.flag("sidecarFailed", 0);
    }
    for cue in &cues {
        check(run)?;
        if cue.start < duration {
            quote_flags(&cue.text, (cue.start * SECOND as f64).round() as Us, &mut report);
        }
        if cue.end > duration + 0.001 {
            report.flag("captionTail", (cue.start.min(duration) * SECOND as f64).round() as Us);
        }
    }
    if movie.info().audio.is_none() {
        report.flag("noAudio", 0);
    } else if sound(&mut report, tools, path, run, total).is_err() {
        check(run)?;
        report.flag("audioFailed", 0);
    }
    check(run)?;
    progress(0.15);
    let expected = video.frame_count.unwrap_or_else(|| (duration * fps).round() as u64).max(1);
    let (width, height) = video.fit_within(640, 640);
    let opts = FrameOpts::rgba(width, height);
    let mut image = yunxin_render_text::Pixmap::new(width, height).ok_or_else(|| CmdError::invalid("画面尺寸不对"))?;
    let mut failed = false;
    let mut next_vision = 0;
    if let Ok(mut frames) = movie.frames(0.0, expected as f64 / fps, &opts) {
        let mut frame = yunxin_media::Frame { t: 0.0, width, height, format: opts.format, data: Vec::new() };
        while let Ok(true) = frames.read_into(&mut frame) {
            check(run)?;
            let index = report.samples;
            report.samples += 1;
            let at = frame_start(index, fps);
            if black(&frame.data) {
                report.span("black", at, frame_start(index + 1, fps));
            } else if !failed && index >= next_vision {
                image.data_mut().copy_from_slice(&frame.data);
                failed = !recognize(&image, at, &mut report);
                if !failed {
                    compare_caption(&cues, at, &report.frame_text, &mut sampled);
                }
                next_vision = index + expected.div_ceil(72) as usize;
            }
            if index as u64 % expected.div_ceil(90) == 0 {
                progress(0.15 + 0.84 * index as f64 / expected as f64);
            }
        }
    }
    check(run)?;
    if report.samples as u64 != expected {
        report.flag("frameFailed", frame_start(report.samples, fps));
    }
    if report.vision == 0 && !failed {
        report.flag("visionSkipped", 0);
    }
    for (i, matched) in sampled {
        if !matched {
            report.flag("captionMismatch", (cues[i].start * SECOND as f64).round() as Us);
        }
    }
    report.flag(if report.text_seen { "captionCompare" } else { "textUnknown" }, 0);
    report.finish();
    Ok(json!({"issues":report.issues, "samples":report.samples, "visionSamples":report.vision,
        "fps":fps, "aspect":w as f64 / h as f64}))
}

fn sound(report: &mut Report, tools: &Tools, path: &Path, run: &str, total: Us) -> Res<()> {
    let rate = yunxin_export::SAMPLE_RATE;
    let mut stream = AudioStream::open(tools, path, &AudioOpts::new(rate, 2))?;
    let mut buf = vec![0.0; 2 * rate as usize / 20];
    let mut at = 0;
    loop {
        check(run)?;
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let to = at + n as Us * SECOND / (2 * rate as Us);
        levels(report, &buf[..n], at, to);
        at = to;
    }
    if at == 0 || at + 50_000 < total {
        report.span("audioFailed", at, total);
    } else {
        finish_silence(report, at);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_position_never_seeks_to_the_previous_frame() {
        for fps in [24.0, 30.0, 60.0, 30_000.0 / 1001.0] {
            for index in 0..120 {
                let seconds = frame_start(index, fps) as f64 / SECOND as f64;
                assert_eq!((seconds * fps + 1e-6).floor() as usize, index);
            }
        }
    }

    #[test]
    fn caption_comparison_preserves_amounts_and_currencies() {
        for (script, observed, expected) in [
            ("8.8元", "88元", false), ("88元", "8.8元", false), ("8元", "88元", false),
            ("USD 99/day", "ＵＳＤ ９９／ｄａｙ", true), ("¥8.8", "＄８．８", false),
            ("￥８．８", "¥8.8", true), ("¥8", "¥8.8", false), ("２８８元起", "288元起", true),
        ] {
            let (cues, _) = parse_subs(&format!("1\n00:00:00,000 --> 00:00:01,000\n{script}")).unwrap();
            let mut sampled = HashMap::new();
            compare_caption(&cues, SECOND / 2, &caption_key(observed), &mut sampled);
            assert_eq!(sampled.get(&0), Some(&expected), "{script} / {observed}");
        }
    }

    #[test]
    fn real_export_distinguishes_missing_audio_silence_and_black_ranges() {
        let tools = Tools::locate(None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (name, audio, wanted) in [
            ("no-audio", None, "noAudio"),
            ("silent", Some("anullsrc=r=48000:cl=stereo:d=2"), "allSilent"),
            ("partial", Some("aevalsrc=if(lt(t\\,1.3)\\,0\\,0.7*sin(2*PI*500*t)):s=48000:d=2"), "silence"),
        ] {
            let path = dir.path().join(format!("{name}.mov"));
            let mut cmd = std::process::Command::new(&tools.ffmpeg);
            cmd.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "color=black:s=128x96:r=4:d=2"]);
            if let Some(src) = audio {
                cmd.args(["-f", "lavfi", "-i", src, "-c:a", "pcm_s16le"]);
            }
            assert!(cmd.args(["-c:v", "mpeg4"]).arg(&path).status().unwrap().success());
            assert!(check_format(&path).is_ok());
            let srt = path.with_extension("srt");
            std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\n８．８元\n\n2\n00:00:01,000 --> 00:00:02,000\n88元").unwrap();
            let r = inspect_movie(&tools, &path, Some(&srt), name, &|_| {}).unwrap();
            assert_eq!(r["samples"], 8, "{r}");
            assert_eq!(r["visionSamples"], 0);
            let issues = r["issues"].as_array().unwrap();
            assert!(issues.iter().any(|i| i["kind"] == "black" && i["at"] == 0 && i["end"] == 2 * SECOND), "{r}");
            assert!(issues.iter().any(|i| i["kind"] == "visionSkipped"));
            assert!(issues.iter().any(|i| i["kind"] == "textUnknown"));
            assert!(issues.iter().any(|i| i["kind"] == "quoteMismatch" && i["at"] == SECOND));
            assert!(!r.to_string().contains("88元"));
            for kind in ["noAudio", "allSilent", "silence", "audioFailed", "frameFailed"] {
                assert_eq!(issues.iter().any(|i| i["kind"] == kind), kind == wanted, "{r}");
            }
        }
    }

    #[test]
    fn only_compare_sampled_cues_and_reject_unrelated_or_unreadable_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("movie.mp4");
        let file = path.with_extension("srt");
        std::fs::write(&file, "1\n00:00:00,000 --> 00:00:01,000\nHello, 世界！\n\n2\n00:00:01,000 --> 00:00:02,000\n报价999元").unwrap();
        let cues = read_cues(&path, &file).unwrap();
        let mut sampled = HashMap::new();
        compare_caption(&cues, 0, "", &mut sampled);
        compare_caption(&cues, SECOND / 2, "hello世界", &mut sampled);
        compare_caption(&cues, SECOND, "报价990元", &mut sampled);
        compare_caption(&cues, 2 * SECOND, "报价999元", &mut sampled);
        assert_eq!(sampled, HashMap::from([(0, true), (1, false)]));
        assert!(read_cues(&dir.path().join("other/movie.mp4"), &file).is_none());
        std::fs::write(&file, "invalid").unwrap();
        assert!(read_cues(&path, &file).is_none());
        std::fs::write(&path, b"not a movie").unwrap();
        assert!(check_format(&path).is_err());
        #[cfg(unix)]
        {
            let link = path.with_extension("mov");
            std::fs::write(&path, b"\0\0\0\x08ftyp").unwrap();
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(check_format(&link).is_err());
        }
    }
}
