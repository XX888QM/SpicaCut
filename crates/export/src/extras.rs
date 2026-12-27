
use crate::proc::Proc;
use crate::project::{ExportOptions, ProjectAudio, ProjectFrames};
use crate::{ffmpeg, AudioFormat, AudioSettings, ExportError, FrameProducer, PixelFormat, Reporter, Result, Tools};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_core::{self as core, Project, Source, TrackKind, Us};
use yunxin_render as gfx;

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: i64,
    pub end: i64,
    pub text: String,
}

fn stamp(us: i64, sep: char) -> String {
    let ms = (us.max(0) + 500) / 1000;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn clean(text: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

pub fn srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    let mut n = 0;
    for c in cues.iter().filter(|c| c.end > c.start && !clean(&c.text).is_empty()) {
        n += 1;
        out += &format!("{n}\n{} --> {}\n{}\n\n", stamp(c.start, ','), stamp(c.end, ','), clean(&c.text));
    }
    out
}

pub fn vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for c in cues.iter().filter(|c| c.end > c.start && !clean(&c.text).is_empty()) {
        let text = clean(&c.text).replace("-->", "->").replace("-->", "--&gt;");
        out += &format!("{} --> {}\n{text}\n\n", stamp(c.start, '.'), stamp(c.end, '.'));
    }
    out
}

fn raw_input(fmt: PixelFormat, w: u32, h: u32, fps: u32) -> Vec<String> {
    let mut a: Vec<String> = ["-f", "rawvideo", "-pix_fmt", fmt.ffmpeg_name()].map(String::from).to_vec();
    a.extend(["-s".into(), format!("{w}x{h}"), "-framerate".into(), fps.to_string()]);
    if fmt == PixelFormat::Nv12 {
        a.extend(["-color_range", "tv", "-colorspace", "bt709"].map(String::from));
    }
    a.extend(["-i", "-"].map(String::from));
    a
}

pub fn cover(tools: &Tools, producer: &mut dyn FrameProducer, index: u64, width: u32, height: u32, out: &Path) -> Result<()> {
    cover_crop(tools, producer, index, width, height, (width, height), out)
}

pub fn cover_crop(tools: &Tools, producer: &mut dyn FrameProducer, index: u64, width: u32, height: u32, crop: (u32, u32), out: &Path) -> Result<()> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name = out.file_name().ok_or_else(|| ExportError::Invalid(format!("封面路径不对：{}", out.display())))?.to_string_lossy().into_owned();
    let fmt = producer.format();
    let mut buf = vec![0u8; fmt.frame_len(width, height)];
    producer.frame(index, &mut buf)?;
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = out.with_file_name(match out.extension() {
        Some(ext) => format!(".{name}.{}-{seq}.part.{}", std::process::id(), ext.to_string_lossy()),
        None => format!(".{name}.{}-{seq}.part", std::process::id()),
    });
    let mut cmd = ffmpeg(tools);
    cmd.args(raw_input(fmt, width, height, 30));
    if crop != (width, height) {
        cmd.args(["-vf", &format!("crop={}:{}:exact=1", crop.0.min(width), crop.1.min(height))]);
    }
    cmd.args(["-frames:v", "1", "-q:v", "2", "-update", "1"]).arg(&tmp);
    let encoded = (|| -> Result<()> {
        let mut p = Proc::spawn(cmd, true)?;
        p.stdin().write_all(&buf)?;
        p.finish()?;
        Ok(())
    })()
    .and_then(|_| fs::rename(&tmp, out).map_err(ExportError::Io));
    if encoded.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    encoded
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GifSettings {
    pub from: u64,
    pub to: u64,
    pub film_fps: u32,
    pub fps: u32,
    pub width: u32,
}

pub fn gif(tools: &Tools, producer: &mut dyn FrameProducer, film_w: u32, film_h: u32, s: &GifSettings, out: &Path, r: &Reporter) -> Result<()> {
    if s.to <= s.from || s.fps == 0 || s.film_fps == 0 || s.width < 16 {
        return Err(ExportError::Invalid(format!("GIF 设置不对：{s:?}")));
    }
    crate::refuse_existing(out)?;
    let fmt = producer.format();
    let tmp = (0..1000).find_map(|i| {
        let path = out.with_file_name(format!(".yx-gif-{}-{i}.part", std::process::id()));
        match fs::File::create_new(&path) {
            Ok(_) => Some(Ok(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
            Err(e) => Some(Err(e)),
        }
    }).ok_or_else(|| ExportError::Invalid("无法创建动图临时文件".into()))??;
    let result = gif_to(tools, producer, fmt, film_w, film_h, s, &tmp, r)
        .and_then(|_| crate::install_final(&tmp, out));
    let _ = fs::remove_file(&tmp);
    result
}

#[allow(clippy::too_many_arguments)]
fn gif_to(tools: &Tools, producer: &mut dyn FrameProducer, fmt: PixelFormat, film_w: u32, film_h: u32, s: &GifSettings, tmp: &Path, r: &Reporter) -> Result<()> {
    let mut buf = vec![0u8; fmt.frame_len(film_w, film_h)];
    let n = ((s.to - s.from) * s.fps as u64 / s.film_fps as u64).max(1);
    let mut cmd = ffmpeg(tools);
    cmd.args(raw_input(fmt, film_w, film_h, s.fps))
        .args(["-vf", &format!("scale={}:-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1:dither=sierra2_4a", s.width)])
        .args(["-loop", "0", "-f", "gif"])
        .arg(tmp);
    let mut p = Proc::spawn(cmd, true)?;
    for j in 0..n {
        r.check()?;
        let i = s.from + j * s.film_fps as u64 / s.fps as u64;
        producer.frame(i, &mut buf)?;
        if let Err(e) = p.stdin().write_all(&buf) {
            return Err(ExportError::Ffmpeg(format!("{e}: {}", p.kill_and_stderr())));
        }
        r.report("导出 GIF", j + 1, n, "");
    }
    p.finish()?;
    Ok(())
}


pub fn project_cues(p: &Project) -> Vec<Cue> {
    let mut v: Vec<Cue> = p
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Caption && !t.hidden)
        .flat_map(|t| &t.clips)
        .filter(|c| !c.disabled)
        .filter_map(|c| match &c.source {
            Source::Cue(q) => {
                let text = match q.second.as_deref().map(str::trim) {
                    Some(s) if !s.is_empty() => format!("{}\n{s}", q.text),
                    _ => q.text.clone(),
                };
                Some(Cue { start: c.start, end: c.start + c.len(), text })
            }
            _ => None,
        })
        .collect();
    v.sort_by_key(|c| c.start);
    v
}

pub fn with_title(p: &Project, at: Us, title: &str) -> Project {
    with_title_in(p, at, title, (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64))
}

pub fn with_title_in(p: &Project, at: Us, title: &str, view: (f64, f64)) -> Project {
    let mut p = p.clone();
    let title = title.trim();
    if title.is_empty() {
        return p;
    }
    let (w, h) = (view.0.max(2.0), view.1.max(2.0));
    let style = core::TextStyle {
        size: (w.min(h) * 0.1).round(),
        weight: 900,
        fill: core::Paint::Solid(core::Color::WHITE),
        strokes: vec![core::Stroke { color: core::Color::BLACK, width: 0.08 }],
        ..Default::default()
    };
    let mut visual = core::Visual::default();
    visual.transform.y = -h / 6.0;
    let clip = core::Clip {
        id: core::Id("cover-title".into()),
        source: Source::Text(Box::new(core::TextContent { text: title.into(), style, word_art: None, ..Default::default() })),
        start: at,
        src_in: 0,
        src_out: 1_000_000,
        visual,
        ..Default::default()
    };
    let track = core::Track { id: core::Id("cover-title-track".into()), kind: TrackKind::Text, clips: vec![clip], ..Default::default() };
    p.tracks.push(track);
    p
}

fn gpu() -> Result<gfx::Gpu> {
    gfx::Gpu::new().map_err(|e| ExportError::Invalid(format!("显卡用不了：{e}")))
}

fn non_empty(p: &Project) -> Result<Us> {
    let total = core::duration(p);
    if total <= 0 {
        return Err(ExportError::Invalid("草稿是空的，没有东西可导".into()));
    }
    Ok(total)
}

pub fn export_cover(p: &Project, dir: &Path, at: Us, title: &str, out: &Path, font_dirs: &[PathBuf], size: Option<(u32, u32)>) -> Result<()> {
    export_cover_full(p, dir, at, title, out, font_dirs, size).map(|_| ())
}

pub fn export_cover_full(p: &Project, dir: &Path, at: Us, title: &str, out: &Path, font_dirs: &[PathBuf], size: Option<(u32, u32)>) -> Result<Vec<String>> {
    let tools = Tools::locate(None)?;
    let at = at.clamp(0, (non_empty(p)? - 1).max(0));
    let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
    let (tw, th) = size.unwrap_or((sw as u32, sh as u32));
    if !(16..=8192).contains(&tw) || !(16..=8192).contains(&th) {
        return Err(ExportError::Invalid(format!("封面大小不对：{tw}×{th}")));
    }
    let k = (tw as f64 / sw).max(th as f64 / sh);
    let up_even = |v: f64| ((v - 1e-6).ceil() as u32).div_ceil(2) * 2;
    let p = with_title_in(p, at, title, (tw as f64 / k, th as f64 / k));
    let mut video = ExportOptions::new(out).video_settings(&p);
    (video.width, video.height) = (up_even(sw * k).max(tw), up_even(sh * k).max(th));
    let gpu = gpu()?;
    let mut frames = ProjectFrames::new(&tools, &gpu, Arc::new(p), dir, &video, font_dirs).starting_at(at);
    cover_crop(&tools, &mut frames, 0, video.width, video.height, (tw, th), out)?;
    Ok(frames.warnings())
}

pub const GIF_WIDTH: u32 = 480;
pub const GIF_FPS: u32 = 12;
pub const GIF_MAX: Us = 300_000_000;

pub fn export_gif(p: &Project, dir: &Path, from: Us, to: Us, out: &Path, font_dirs: &[PathBuf], r: &Reporter) -> Result<()> {
    export_gif_with(p, dir, from, to, out, font_dirs, &GifOptions::default(), r)
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GifOptions {
    pub long: Option<u32>,
    pub fps: Option<u32>,
    pub frame: Option<(u32, u32)>,
    pub fill: crate::Fill,
}

#[allow(clippy::too_many_arguments)]
pub fn export_gif_with(p: &Project, dir: &Path, from: Us, to: Us, out: &Path, font_dirs: &[PathBuf], o: &GifOptions, r: &Reporter) -> Result<()> {
    let total = non_empty(p)?;
    let to = to.min(total);
    if from < 0 || to <= from {
        return Err(ExportError::Invalid("动图的起止不对：开头要比结尾早，而且在片子里".into()));
    }
    if to - from > GIF_MAX {
        return Err(ExportError::Invalid(format!("动图最长 {} 秒，长的导成视频", GIF_MAX / 1_000_000)));
    }
    let fps = o.fps.unwrap_or(GIF_FPS);
    if !(1..=30).contains(&fps) || o.long.is_some_and(|l| !(64..=2160).contains(&l)) {
        return Err(ExportError::Invalid(format!("动图设置不对：长边 {:?}、每秒 {fps} 张", o.long)));
    }
    crate::refuse_existing(out)?;
    let tools = Tools::locate(None)?;
    let mut opts = ExportOptions::new(out);
    (opts.frame, opts.fill) = (o.frame, o.fill);
    let mut video = opts.video_settings(p);
    let (vw, vh) = (video.width as f64, video.height as f64);
    let (w, h) = match o.long {
        None => {
            let w = GIF_WIDTH.min(video.width) & !1;
            (w, ((w as f64 * vh / vw).round() as u32 & !1).max(2))
        }
        Some(l) => {
            let k = l as f64 / vw.max(vh);
            (((vw * k / 2.0).round() as u32 * 2).max(2), ((vh * k / 2.0).round() as u32 * 2).max(2))
        }
    };
    (video.width, video.height, video.fps) = (w, h, crate::Fps::new(fps, 1));
    let gpu = gpu()?;
    let mut frames = ProjectFrames::new(&tools, &gpu, Arc::new(p.clone()), dir, &video, font_dirs).starting_at(from);
    let n = (((to - from) as f64 * fps as f64 / 1e6).round() as u64).max(1);
    let s = GifSettings { from: 0, to: n, film_fps: fps, fps, width: w };
    gif(&tools, &mut frames, w, h, &s, out, r)
}

pub fn export_project_audio(p: &Project, dir: &Path, format: AudioFormat, out: &Path, r: &Reporter) -> Result<()> {
    export_project_audio_with(p, dir, format, out, None, r)
}

pub fn export_project_audio_with(p: &Project, dir: &Path, format: AudioFormat, out: &Path, loudness: Option<f64>, r: &Reporter) -> Result<()> {
    let total = non_empty(p)?;
    let audible = p.tracks.iter().flat_map(|t| &t.clips).any(|c| c.source.has_audio() && !c.disabled && !c.audio.muted);
    if !audible {
        return Err(ExportError::Invalid("片子里没有声音".into()));
    }
    let tools = Tools::locate(None)?;
    let mut a = ProjectAudio::new(&tools, Arc::new(p.clone()), dir);
    let samples = yunxin_audio::frames_of(total, yunxin_audio::RATE).max(1) as u64;
    crate::export_audio(&tools, &mut a, samples, format, &AudioSettings { loudness, ..AudioSettings::default() }, out, r)
}

pub const STEMS: [&str; 4] = ["原片声", "人声", "音效", "配乐"];

pub fn stem_of(c: &core::Clip) -> &'static str {
    match &c.source {
        Source::Audio { path, .. } => {
            let p = path.replace('\\', "/");
            if p.contains("/sfx/") || p.starts_with("sfx/") {
                STEMS[2]
            } else if p.contains("/music/") || p.starts_with("music/") {
                STEMS[3]
            } else {
                STEMS[1]
            }
        }
        _ => STEMS[0],
    }
}

pub fn audio_stems(p: &Project) -> Vec<(&'static str, Project)> {
    STEMS
        .iter()
        .filter_map(|&stem| {
            let mut q = p.clone();
            let mut any = false;
            for c in q.tracks.iter_mut().filter(|t| core::query::track_audible(p, t) && matches!(t.kind, TrackKind::Video | TrackKind::Audio)).flat_map(|t| t.clips.iter_mut()) {
                if !c.source.has_audio() {
                    continue;
                }
                if stem_of(c) == stem {
                    any |= !c.disabled && !c.audio.muted && c.audio.volume > 0.0;
                } else {
                    c.audio.muted = true;
                }
            }
            any.then_some((stem, q))
        })
        .collect()
}

pub const RANGES_MAX: usize = 100;

pub fn join_ranges(p: &Project, ranges: &[(Us, Us)]) -> Result<Project> {
    let total = non_empty(p)?;
    if ranges.is_empty() || ranges.len() > RANGES_MAX {
        return Err(ExportError::Invalid(format!("要导的段数要在 1–{RANGES_MAX} 段：{}", ranges.len())));
    }
    let mut q = p.clone();
    q.timelines.clear();
    q.markers.clear();
    let mut clips = Vec::new();
    let mut at = 0;
    for (i, &(a, b)) in ranges.iter().enumerate() {
        let b = b.min(total);
        if a < 0 || b <= a {
            return Err(ExportError::Invalid(format!("第 {} 段的起止不对：开头要比结尾早，而且在片子里", i + 1)));
        }
        clips.push(core::Clip {
            id: core::Id(format!("range-{i}")),
            source: Source::Compound { tracks: p.tracks.clone() },
            start: at,
            src_in: a,
            src_out: b,
            ..Default::default()
        });
        at += b - a;
    }
    q.tracks = vec![core::Track { id: core::Id("ranges".into()), kind: TrackKind::Video, main: true, clips, ..Default::default() }];
    Ok(q)
}

pub fn cues_in(p: &Project, ranges: &[(Us, Us)]) -> Vec<Cue> {
    let all = project_cues(p);
    let total = core::duration(p);
    let mut out = Vec::new();
    let mut at = 0;
    for &(a, b) in ranges {
        let b = b.min(total);
        if a < 0 || b <= a {
            continue;
        }
        for c in all.iter().filter(|c| c.end > a && c.start < b) {
            out.push(Cue { start: at + c.start.max(a) - a, end: at + c.end.min(b) - a, text: c.text.clone() });
        }
        at += b - a;
    }
    out
}

pub fn transcript(cues: &[Cue]) -> String {
    let mut out = String::new();
    for c in cues {
        let t = clean(&c.text);
        if !t.is_empty() {
            out += &t;
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_and_vtt_format() {
        let cues = [
            Cue { start: 0, end: 1_500_000, text: "大家好\n\n欢迎".into() },
            Cue { start: 2_000_000, end: 2_000_000, text: "坏的".into() },
            Cue { start: 3_723_456_789, end: 3_724_000_000, text: "a --> b".into() },
        ];
        assert_eq!(srt(&cues), "1\n00:00:00,000 --> 00:00:01,500\n大家好\n欢迎\n\n2\n01:02:03,457 --> 01:02:04,000\na --> b\n\n");
        let v = vtt(&cues);
        assert!(v.starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:01.500\n"));
        assert!(v.contains("a -> b"));
    }

    fn json_project(v: serde_json::Value) -> Project {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn cues_from_caption_tracks() {
        let mut p = Project::new(1080, 1920, core::Fps::new(30, 1));
        let cue = |id: &str, start: i64, text: &str, second: Option<&str>, disabled: bool| {
            serde_json::json!({ "id": id, "start": start, "src_in": 0, "src_out": 1_000_000, "disabled": disabled,
                "source": { "type": "cue", "text": text, "second": second } })
        };
        let t = json_project(serde_json::json!({ "version": p.version, "stage": p.stage, "tracks": [
            { "id": "a", "kind": "caption", "clips": [cue("c2", 3_000_000, "第二句", Some("second"), false), cue("c1", 0, "第一句", None, false), cue("c3", 5_000_000, "停用", None, true)] },
            { "id": "b", "kind": "caption", "hidden": true, "clips": [cue("c4", 1_000_000, "藏起来", None, false)] }
        ] }));
        p.tracks = t.tracks;
        let c = project_cues(&p);
        assert_eq!(c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["第一句", "第二句\nsecond"]);
        assert_eq!((c[1].start, c[1].end), (3_000_000, 4_000_000));
        assert!(srt(&c).contains("第二句\nsecond"));
    }

    #[test]
    fn title_goes_on_top() {
        let p = Project::new(1080, 1920, core::Fps::new(30, 1));
        assert_eq!(with_title(&p, 0, "  ").tracks.len(), p.tracks.len());
        let t = with_title(&p, 2_000_000, "新店开业");
        let top = t.tracks.last().unwrap();
        assert_eq!(top.kind, TrackKind::Text);
        assert_eq!(top.clips[0].start, 2_000_000);
        assert!(matches!(&top.clips[0].source, Source::Text(x) if x.text == "新店开业"));
    }
}
