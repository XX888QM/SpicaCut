
mod history;
use history::Request;
use crate::error::{CmdError, Res};
use crate::Emit;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use yunxin_core::{Progress, Project, Reporter};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportOptions {
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub codec: Option<VideoCodec>,
    #[serde(default)]
    pub alpha: Option<AlphaFormat>,
    #[serde(default)]
    pub quality: Option<Quality>,
    #[serde(default)]
    pub range: Option<(i64, i64)>,
    #[serde(default)]
    pub timeline: Option<String>,
    #[serde(default)]
    pub frame: Option<String>,
    #[serde(default)]
    pub fill: Option<Fill>,
    #[serde(default)]
    pub bitrate: Option<f64>,
    #[serde(default)]
    pub size_mb: Option<f64>,
    #[serde(default)]
    pub audio: Option<bool>,
    #[serde(default)]
    pub loudness: Option<f64>,
    #[serde(default)]
    pub sidecar: Option<SubFormat>,
    #[serde(default)]
    pub cover: Option<bool>,
    #[serde(default)]
    pub cover_indices: Option<Vec<usize>>,
    #[serde(skip)]
    pub cover_files: Vec<(usize, PathBuf)>,
    #[serde(default)]
    pub ranges: Option<Vec<(i64, i64)>>,
    #[serde(default)]
    pub workers: Option<usize>,
    #[serde(default)]
    pub cover_first: Option<bool>,
    #[serde(default)]
    pub template_clip: Option<String>,
    #[serde(default)]
    pub template_scale: Option<f64>,
    #[serde(skip)]
    pub sidecar_path: Option<PathBuf>,
    #[serde(skip)]
    pub cover_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fill {
    Contain,
    Cover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubFormat {
    Srt,
    Vtt,
    Txt,
}

impl SubFormat {
    pub fn ext(self) -> &'static str {
        match self {
            SubFormat::Srt => "srt",
            SubFormat::Vtt => "vtt",
            SubFormat::Txt => "txt",
        }
    }
    pub fn parse(s: &str) -> Res<SubFormat> {
        match s {
            "srt" => Ok(SubFormat::Srt),
            "vtt" => Ok(SubFormat::Vtt),
            "txt" => Ok(SubFormat::Txt),
            f => Err(CmdError::invalid(format!("不认识的字幕格式：{f}（srt、vtt 或 txt）"))),
        }
    }
    pub fn text(self, cues: &[yunxin_export::Cue]) -> String {
        match self {
            SubFormat::Srt => yunxin_export::srt(cues),
            SubFormat::Vtt => yunxin_export::vtt(cues),
            SubFormat::Txt => yunxin_export::transcript(cues),
        }
    }
}

pub fn parse_frame(s: &str) -> Res<(u32, u32)> {
    yunxin_export::parse_frame(s).map_err(from_export)
}

pub fn pick_timeline(p: Project, timeline: Option<&str>, range: bool) -> Res<(Project, String)> {
    let Some(id) = timeline else {
        let name = p.name.clone();
        return Ok((p, name));
    };
    let Some(t) = p.timelines.iter().find(|t| t.id.0 == id) else {
        return Err(CmdError::invalid(format!("草稿里没有这条时间线：{id}")));
    };
    let Some(body) = &t.body else {
        let name = p.name.clone();
        return Ok((p, name));
    };
    if range {
        return Err(CmdError::invalid("只导一段时只能导眼前这条时间线"));
    }
    let name = format!("{} {}", p.name, t.name);
    if body.cover.as_ref().is_some_and(|c| !c.designs.is_empty()) && p.all_clips().iter().any(|c| c.face_mask.is_some()) {
        let select = yunxin_core::Op::SwitchTimeline { timeline: t.id.clone() };
        return Ok((yunxin_core::apply(&p, &[select])?.project, name));
    }
    Ok((p.timeline_project(&t.id.clone())?, name))
}

pub fn with_side_files(mut o: ExportOptions, output: &Path) -> ExportOptions {
    let stem = output.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = output.parent().map(Path::to_path_buf).unwrap_or_default();
    o.sidecar_path = o.sidecar.map(|f| unique(dir.join(format!("{stem}.{}", f.ext()))));
    o.cover_path = (o.cover == Some(true) && o.cover_indices.is_none()).then(|| unique(dir.join(format!("{stem}-封面.jpg"))));
    o.cover_files = o.cover_indices.iter().flatten().map(|&i| (i, dir.join(format!("{stem}-封面 {}.jpg", i + 1)))).collect();
    o
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    #[default]
    H264,
    Hevc,
    Prores422hq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlphaFormat {
    Prores4444,
    HevcAlpha,
    Vp9,
    Png,
}

impl AlphaFormat {
    pub fn ext(self) -> &'static str {
        match self {
            AlphaFormat::Vp9 => "webm",
            AlphaFormat::Png => "zip",
            _ => "mov",
        }
    }
}

fn rate_of(f: f64) -> Res<yunxin_export::Fps> {
    if !(1.0..=120.0).contains(&f) {
        return Err(CmdError::invalid(format!("帧率要在 1–120：{f}")));
    }
    let ntsc = [24, 30, 48, 60, 120].into_iter().find(|&n| (f - n as f64 * 1000.0 / 1001.0).abs() < 0.01);
    Ok(match ntsc {
        Some(n) => yunxin_export::Fps::new(n * 1000, 1001),
        None => yunxin_export::Fps::new(f.round() as u32, 1),
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    #[default]
    Normal,
    High,
    Master,
}

type JobLabel = &'static str;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportJob {
    pub job: String,
    pub id: String,
    pub output: String,
    #[serde(deserialize_with = "history::label")]
    pub kind: JobLabel,
    #[serde(deserialize_with = "history::label")]
    pub state: JobLabel,
    pub progress: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta_sec: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queued: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    pub created_at: u64,
    pub retryable: bool,
    pub interrupted: bool,
    #[serde(default)]
    pub restored: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persistence_error: Option<String>,
    #[serde(skip)]
    request: Option<Arc<Request>>,
}

pub trait Exporter: Send + Sync {
    fn ready(&self) -> bool;
    fn run(
        &self,
        project: &Project,
        project_dir: &Path,
        options: &ExportOptions,
        output: &Path,
        r: &Reporter,
    ) -> Res<Vec<String>>;
}

pub fn to_export_options(o: &ExportOptions, output: &Path) -> Res<yunxin_export::ExportOptions> {
    use yunxin_export::{Bitrate, Codec, Container, Resolution};
    if let Some((a, b)) = o.range {
        if a < 0 || b <= a {
            return Err(CmdError::invalid("导出的一段起止不对：开头要比结尾早"));
        }
    }
    let mut e = yunxin_export::ExportOptions::new(output);
    e.resolution = match (o.width, o.height) {
        (Some(w), Some(h)) => Some(match w.min(h) {
            0..=600 => Resolution::P480,
            601..=900 => Resolution::P720,
            901..=1260 => Resolution::P1080,
            1261..=1800 => Resolution::K2,
            _ => Resolution::K4,
        }),
        _ => None,
    };
    if o.workers.unwrap_or(0) > 8 {
        return Err(CmdError::invalid("渲染线程数要在 1–8 之间，或用 0 自动选择"));
    }
    e.workers = o.workers.unwrap_or(0);
    if o.cover_first == Some(true) && (o.alpha.is_some() || o.codec == Some(VideoCodec::Prores422hq)) {
        return Err(CmdError::invalid("封面当第一帧只支持 H.264 或 HEVC"));
    }
    if let Some(id) = &o.template_clip {
        if id.is_empty() || o.alpha.is_none() || o.range.is_some() || o.ranges.is_some() || o.frame.is_some() || !(0.5..=2.0).contains(&o.template_scale.unwrap_or(1.0)) {
            return Err(CmdError::invalid("单独导出模板要选透明格式和 0.5–2 倍，不能同时指定范围和画面比例"));
        }
    } else if o.template_scale.is_some() {
        return Err(CmdError::invalid("请先选择模板片段"));
    }
    e.range = o.range;
    e.fps = o.fps.map(rate_of).transpose()?;
    if o.alpha.is_some() && o.codec.is_some() {
        return Err(CmdError::invalid("透明视频的编码由 alpha 定，别再给 codec"));
    }
    e.codec = match (o.alpha, o.codec.unwrap_or_default()) {
        (Some(AlphaFormat::Prores4444), _) => Codec::ProRes4444,
        (Some(AlphaFormat::HevcAlpha), _) => Codec::HevcAlpha,
        (Some(AlphaFormat::Vp9), _) => Codec::Vp9,
        (Some(AlphaFormat::Png), _) => Codec::Png,
        (None, VideoCodec::H264) => Codec::H264,
        (None, VideoCodec::Hevc) => Codec::Hevc,
        (None, VideoCodec::Prores422hq) => Codec::ProRes422Hq,
    };
    e.bitrate = match (o.bitrate, o.quality.unwrap_or_default()) {
        (Some(mbps), _) if !(0.1..=200.0).contains(&mbps) => return Err(CmdError::invalid(format!("码率要在 0.1–200 Mb/s：{mbps}"))),
        (Some(mbps), _) => Bitrate::Custom((mbps * 1000.0).round() as u32),
        (None, Quality::Normal) => Bitrate::Recommended,
        (None, Quality::High) => Bitrate::Higher,
        (None, Quality::Master) => Bitrate::Master,
    };
    if o.bitrate.is_some() && o.size_mb.is_some() {
        return Err(CmdError::invalid("指定码率和目标大小只能选一个"));
    }
    if let Some(mb) = o.size_mb {
        if !(0.1..=100_000.0).contains(&mb) {
            return Err(CmdError::invalid(format!("目标大小要在 0.1–100000 MB：{mb}")));
        }
    }
    if (o.bitrate.is_some() || o.size_mb.is_some()) && (matches!(o.alpha, Some(AlphaFormat::Prores4444 | AlphaFormat::Png)) || o.codec == Some(VideoCodec::Prores422hq)) {
        return Err(CmdError::invalid("ProRes、PNG 序列不按码率编，指定码率、目标大小对它们没用"));
    }
    if o.size_mb.is_some() && o.alpha.is_some() {
        return Err(CmdError::invalid("目标大小只对 H.264 / HEVC"));
    }
    e.frame = o.frame.as_deref().map(parse_frame).transpose()?;
    e.fill = match o.fill {
        Some(Fill::Cover) => yunxin_export::Fill::Cover,
        _ => yunxin_export::Fill::Contain,
    };
    if let Some(l) = o.loudness {
        if !(-70.0..=-5.0).contains(&l) {
            return Err(CmdError::invalid(format!("响度要在 -70 到 -5 LUFS：{l}")));
        }
    }
    e.audio = match o.audio {
        Some(false) => None,
        _ => Some(yunxin_export::AudioSettings { loudness: o.loudness, ..Default::default() }),
    };
    if o.range.is_some() && o.ranges.is_some() {
        return Err(CmdError::invalid("只导一段（range）和几段接起来（ranges）只能选一个"));
    }
    if let Some(v) = &o.ranges {
        if v.is_empty() || v.len() > yunxin_export::RANGES_MAX || v.iter().any(|&(a, b)| a < 0 || b <= a) {
            return Err(CmdError::invalid(format!("几段接起来：1–{} 段，每段开头要比结尾早", yunxin_export::RANGES_MAX)));
        }
    }
    let ext = output
        .extension()
        .map(|x| x.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    e.container = match ext.as_str() {
        "mov" => Container::Mov,
        "webm" => Container::Webm,
        "zip" => Container::Zip,
        _ => Container::Mp4,
    };
    if let Some(a) = o.alpha {
        if ext != a.ext() {
            return Err(CmdError::invalid(format!("这种透明视频要存成 .{}", a.ext())));
        }
    } else if e.container == Container::Webm {
        return Err(CmdError::invalid(".webm 只用来存透明的 VP9（alpha: \"vp9\"）"));
    } else if e.container == Container::Zip {
        return Err(CmdError::invalid(".zip 只用来存 PNG 序列（alpha: \"png\"）"));
    } else if e.codec == Codec::ProRes422Hq && ext != "mov" {
        return Err(CmdError::invalid("ProRes 422 HQ 要存成 .mov"));
    }
    Ok(e)
}

#[derive(Default)]
pub struct ProjectExporter {
    pub font_dirs: Vec<PathBuf>,
    pub config: Option<Arc<dyn Fn() -> yunxin_engine::Config + Send + Sync>>,
}

impl Exporter for ProjectExporter {
    fn ready(&self) -> bool {
        true
    }
    fn run(
        &self,
        project: &Project,
        project_dir: &Path,
        options: &ExportOptions,
        output: &Path,
        r: &Reporter,
    ) -> Res<Vec<String>> {
        let cfg = self.config.as_ref().map(|f| f()).unwrap_or_else(|| yunxin_engine::Config {
            font_dirs: self.font_dirs.clone(),
            ..Default::default()
        });
        let font_dirs = if cfg.font_dirs.is_empty() { self.font_dirs.clone() } else { cfg.font_dirs.clone() };
        let mut o = to_export_options(options, output)?;
        o.font_dirs.clone_from(&font_dirs);
        let joined = if let Some(id) = &options.template_clip {
            let (_, c) = yunxin_core::query::find_clip(project, &yunxin_core::Id(id.clone()))
                .filter(|(_, c)| !c.disabled && matches!(c.source, yunxin_core::Source::Template { .. }))
                .ok_or_else(|| CmdError::invalid("找不到这个模板片段"))?;
            let mut q = project.clone();
            q.tracks = vec![yunxin_core::Track {
                id: yunxin_core::Id("template-track".into()), main: true, kind: yunxin_core::TrackKind::Video,
                clips: vec![yunxin_core::Clip { transition: None, ..c.clone() }], ..Default::default()
            }];
            let scale = options.template_scale.unwrap_or(1.0);
            let even = |n: u32| ((n as f64 * scale / 2.0).round() * 2.0) as u32;
            o.dimensions = Some((even(q.stage.width), even(q.stage.height)));
            o.range = Some((c.start, c.start + c.len()));
            o.audio = None;
            Some(q)
        } else {
            options.ranges.as_ref().map(|v| yunxin_export::join_ranges(project, v)).transpose().map_err(from_export)?
        };
        let film = joined.as_ref().unwrap_or(project);
        let make_cover = |path: &Path, size: Option<(u32, u32)>| {
            use yunxin_engine::cover;
            if let Some(d) = cover::design_for(project, size) {
                cover::export_design(project, project_dir, d, path, size, &font_dirs)
            } else {
                cover::export(project, project_dir, crate::preview::cover_time(project), &cover::CoverText::of(project), path, &font_dirs, size)
            }
        };
        let mut warnings = Vec::new();
        let _first = if options.cover_first == Some(true) {
            let video = o.video_settings(film);
            video.check().map_err(from_export)?;
            let temp = tempfile::tempdir()?;
            let path = temp.path().join("first.png");
            warnings.extend(make_cover(&path, Some((video.width, video.height)))?);
            o.first_frame = Some(path);
            Some(temp)
        } else { None };
        if let Some(mb) = options.size_mb {
            o.bitrate = size_bitrate(mb, film, o.range, o.audio.is_some())?;
        }
        let checked = yunxin_engine::out::export_project_checked(
            film,
            project_dir,
            &o,
            yunxin_engine::out::FaceCheck::Auto(&cfg),
            r,
        )?;
        warnings.extend(checked.warnings);
        if let (Some(fmt), Some(path)) = (options.sidecar, &options.sidecar_path) {
            let cues = match (&options.ranges, options.range) {
                (Some(v), _) => yunxin_export::cues_in(project, v),
                (None, Some(one)) => yunxin_export::cues_in(project, &[one]),
                (None, None) => yunxin_export::project_cues(project),
            };
            if cues.is_empty() {
                warnings.push("片子里没有字幕，字幕文件没出".into());
            } else {
                if let Err(e) = write_new(path, fmt.text(&cues).as_bytes()) {
                    warnings.push(format!("字幕文件没出来：{}", e.message));
                }
            }
        }
        for (index, path) in options.cover_path.iter().map(|p| (None, p)).chain(options.cover_files.iter().map(|(i, p)| (Some(*i), p))) {
            let save = || -> Res<Vec<String>> {
                let temp = tempfile::tempdir()?;
                let jpg = temp.path().join("cover.jpg");
                let w = if let Some(i) = index {
                    let d = project.cover.as_ref().and_then(|c| c.designs.get(i)).ok_or_else(|| CmdError::invalid("找不到选中的封面"))?;
                    yunxin_engine::cover::export_design(project, project_dir, d, &jpg, None, &font_dirs)?
                } else {
                    make_cover(&jpg, None)?
                };
                write_new(path, &std::fs::read(jpg)?)?;
                Ok(w)
            };
            match save() {
                Ok(w) => warnings.extend(w),
                Err(e) => warnings.push(format!("封面图没出来：{}", e.message)),
            }
        }
        Ok(warnings)
    }
}

pub fn size_bitrate(mb: f64, film: &Project, range: Option<(i64, i64)>, audio: bool) -> Res<yunxin_export::Bitrate> {
    let total = yunxin_core::duration(film);
    let us = match range {
        Some((a, b)) => b.min(total) - a,
        None => total,
    };
    let secs = us.max(1) as f64 / 1e6;
    let audio_bps = if audio { 192_000.0 } else { 0.0 };
    let bps = ((mb * 1e6 * 8.0 * 0.995) / secs - audio_bps) * 0.95;
    if bps < 100_000.0 {
        let least = ((100_000.0 / 0.95 + audio_bps) * secs / 8.0 / 0.995 / 1e6 * 10.0).ceil() / 10.0;
        return Err(CmdError::invalid(format!("目标大小太小了：{:.0} 秒的片子至少要 {least} MB", secs.ceil())));
    }
    Ok(yunxin_export::Bitrate::Cap(((bps / 1000.0).floor() as u32).min(400_000)))
}

pub fn from_export(e: yunxin_export::ExportError) -> CmdError {
    match e {
        yunxin_export::ExportError::Cancelled => CmdError::new("cancelled", "已停止"),
        yunxin_export::ExportError::Invalid(m) => CmdError::invalid(m),
        e => CmdError::new("io", e.to_string()),
    }
}

type Jobs = Arc<Mutex<JobTable>>;

#[derive(Default)]
struct JobTable {
    entries: HashMap<String, (ExportJob, Reporter)>,
    outputs: HashMap<String, (FileIdentity, Option<FileIdentity>)>,
    events: VecDeque<(ExportJob, bool)>,
    emitting: bool,
}

#[derive(Clone, PartialEq)]
struct FileIdentity {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    file: (u64, u64, i64, i64),
    #[cfg(not(unix))]
    file: (std::time::SystemTime, String),
}

fn file_identity(path: &Path) -> Option<FileIdentity> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || !path.is_absolute() {
        return None;
    }
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    #[cfg(not(unix))]
    let file = (meta.created().ok()?, yunxin_media::file_key(path).ok()?);
    Some(FileIdentity { len: meta.len(), modified: meta.modified().ok()?, file })
}

impl ExportJob {
    pub(crate) fn subtitle(&self) -> Option<&Path> {
        self.files.iter().map(Path::new).find(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("srt" | "vtt")))
    }
}

impl std::ops::Deref for JobTable {
    type Target = HashMap<String, (ExportJob, Reporter)>;
    fn deref(&self) -> &Self::Target { &self.entries }
}

impl std::ops::DerefMut for JobTable {
    fn deref_mut(&mut self) -> &mut Self::Target { &mut self.entries }
}

pub struct Exports {
    exporter: Arc<dyn Exporter>,
    jobs: Jobs,
    next: AtomicU64,
    history: Option<PathBuf>,
    emit: Emit,
    queue: std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
}

pub fn unique(path: PathBuf) -> PathBuf {
    available(path, |_| false)
}

fn available(path: PathBuf, reserved: impl Fn(&Path) -> bool) -> PathBuf {
    let free = |p: &Path| p.symlink_metadata().is_err() && !reserved(p);
    if free(&path) {
        return path;
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mp4".into());
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}).{ext}")))
        .find(|p| free(p))
        .expect("总有不重名的")
}

pub(crate) fn path_key(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.to_lowercase().nfc().collect()
}

fn reserved(jobs: &HashMap<String, (ExportJob, Reporter)>, p: &Path) -> bool {
    let key = path_key(&p.to_string_lossy());
    jobs.values().any(|(j, _)| j.state == "running" && (path_key(&j.output) == key || j.files.iter().any(|f| path_key(f) == key)))
}

fn write_new(path: &Path, bytes: &[u8]) -> Res<()> {
    use std::io::Write;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    tmp.write_all(bytes)?;
    tmp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn out_path(given: Option<&str>, exts: &[&str], default_dir: &Path, stem: &str) -> Res<PathBuf> {
    match given {
        Some(o) => {
            let p = PathBuf::from(o);
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase);
            if !p.is_absolute() || !ext.is_some_and(|e| exts.contains(&e.as_str())) {
                let list: Vec<String> = exts.iter().map(|e| format!(".{e}")).collect();
                return Err(CmdError::invalid(format!(
                    "存的位置要是完整路径，文件名以 {} 结尾",
                    list.join(" 或 ")
                )));
            }
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|_| CmdError::invalid("要存的文件夹建不了，换个地方"))?;
            }
            Ok(p)
        }
        None => {
            std::fs::create_dir_all(default_dir)?;
            Ok(unique(default_dir.join(format!(
                "{}.{}",
                safe_name(stem),
                exts[0]
            ))))
        }
    }
}

fn safe_name(name: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if n.trim().is_empty() {
        "未命名".into()
    } else {
        n.trim().into()
    }
}

fn notify<'a>(jobs: &'a Jobs, emit: &Emit, mut all: std::sync::MutexGuard<'a, JobTable>, job: ExportJob, finished: bool) {
    all.events.push_back((job, finished));
    if all.emitting { return; }
    all.emitting = true;
    while let Some((snapshot, done)) = all.events.pop_front() {
        drop(all);
        let payload = serde_json::to_value(snapshot).unwrap_or_default();
        if done {
            emit("export:progress", payload.clone());
            emit("export:finished", payload);
        } else {
            emit("export:progress", payload);
        }
        all = jobs.lock().unwrap_or_else(|e| e.into_inner());
    }
    all.emitting = false;
}

fn update(jobs: &Jobs, emit: &Emit, job: &str, f: impl FnOnce(&mut ExportJob)) {
    let mut all = jobs.lock().unwrap_or_else(|e| e.into_inner());
    let Some((j, _)) = all.get_mut(job) else { return };
    let running = j.state == "running";
    f(j);
    let finished = running && j.state != "running";
    let snapshot = j.clone();
    notify(jobs, emit, all, snapshot, finished);
}

impl Exports {
    pub fn new(exporter: Arc<dyn Exporter>, emit: Emit) -> Exports {
        let (queue, pending) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::spawn(move || {
            for work in pending {
                work();
            }
        });
        Exports {
            exporter,
            jobs: Arc::default(),
            next: AtomicU64::new(1),
            history: None,
            emit,
            queue,
        }
    }

    pub fn ready(&self) -> bool {
        self.exporter.ready()
    }

    pub fn output_for(options: &ExportOptions, name: &str, default_dir: &Path) -> Res<PathBuf> {
        let exts: &[&str] = match (options.alpha, options.codec) {
            (Some(a), _) => &[a.ext()],
            (None, Some(VideoCodec::Prores422hq)) => &["mov"],
            (None, _) => &["mp4", "mov"],
        };
        let out = out_path(options.output.as_deref(), exts, default_dir, name)?;
        to_export_options(options, &out)?;
        Ok(out)
    }

    pub fn start(
        &self,
        id: &str,
        project: Project,
        project_dir: PathBuf,
        options: ExportOptions,
        output: PathBuf,
    ) -> ExportJob {
        let exporter = self.exporter.clone();
        self.spawn_with(id, "video", output, Some(Request::Video(Box::new(options))), move |out, r, opts| {
            exporter.run(&project, &project_dir, opts, out, r)
        })
    }

    pub fn spawn(
        &self,
        id: &str,
        kind: &'static str,
        output: PathBuf,
        work: impl FnOnce(&Path, &Reporter) -> Res<Vec<String>> + Send + 'static,
    ) -> ExportJob {
        self.spawn_with(id, kind, output, None, move |p, r, _| work(p, r))
    }

    fn spawn_with(
        &self,
        id: &str,
        kind: &'static str,
        output: PathBuf,
        request: Option<Request>,
        work: impl FnOnce(&Path, &Reporter, &ExportOptions) -> Res<Vec<String>> + Send + 'static,
    ) -> ExportJob {
        let mut all = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let output = available(output, |p| reserved(&all, p));
        let options = match &request {
            Some(Request::Video(o)) => (**o).clone(),
            _ => ExportOptions::default(),
        };
        let mut options = with_side_files(options, &output);
        let mut files = Vec::new();
        for p in [&mut options.sidecar_path, &mut options.cover_path].into_iter().flatten().chain(options.cover_files.iter_mut().map(|(_, p)| p)) {
            *p = available(p.clone(), |candidate| reserved(&all, candidate));
            files.push(p.display().to_string());
        }
        let mut first = self.record(id, kind, output.display().to_string(), request);
        first.queued = all.values().any(|(j, _)| j.state == "running");
        first.files = files;
        let history = self.history.clone();
        first.save(history.as_deref());
        let job = first.job.clone();
        let (jobs, emit) = (self.jobs.clone(), self.emit.clone());
        let started = Arc::new(std::sync::OnceLock::<Instant>::new());
        let clock = started.clone();
        let (j2, e2, name) = (Arc::downgrade(&jobs), emit.clone(), job.clone());
        let last = Mutex::new(None::<(Instant, bool)>);
        let r = Reporter::new(move |p: &Progress| {
            if kind == "video" && p.task == "混音" { return; }
            let now = Instant::now();
            let complete = p.total > 0 && p.done >= p.total;
            {
                let mut prev = last.lock().unwrap_or_else(|e| e.into_inner());
                if prev.is_some_and(|(at, done)| (done || !complete) && now.duration_since(at).as_millis() < 100) {
                    return;
                }
                *prev = Some((now, complete));
            }
            let f = p.fraction();
            let secs = now.duration_since(*clock.get_or_init(Instant::now)).as_secs_f64();
            let Some(j2) = j2.upgrade() else { return };
            update(&j2, &e2, &name, |j| {
                j.progress = f.clamp(0.0, 1.0);
                j.eta_sec = (f > 0.01).then(|| secs * (1.0 - f) / f);
                j.fps = (kind != "audio" && p.total > 0 && secs > 0.5).then(|| p.done as f64 / secs);
            });
        });
        all.insert(job.clone(), (first.clone(), r.clone()));
        let task = move || {
            {
                let mut list = jobs.lock().unwrap_or_else(|e| e.into_inner());
                let j = &mut list.get_mut(&job).expect("任务已登记").0;
                if j.state != "running" {
                    return;
                }
                if j.queued {
                    j.queued = false;
                    let started_job = j.clone();
                    notify(&jobs, &emit, list, started_job, false);
                }
            }
            started.get_or_init(Instant::now);
            let res = if r.is_cancelled() {
                Err(CmdError::new("cancelled", "已停止"))
            } else if output.symlink_metadata().is_ok() {
                Err(CmdError::invalid("排队期间已有同名文件，请重新导出"))
            } else {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&output, &r, &options)))
                    .unwrap_or_else(|_| Err(CmdError::new("io", "导出意外中断，请重试")))
            };
            let sidecar_failed = res.as_ref().is_ok_and(|w| w.iter().any(|s| s.contains("字幕文件没出")));
            if res.is_ok() {
                if let Some(main) = file_identity(&output) {
                    let subtitle = options.sidecar_path.as_deref().filter(|_| !sidecar_failed).and_then(file_identity);
                    jobs.lock().unwrap_or_else(|e| e.into_inner()).outputs.insert(job.clone(), (main, subtitle));
                }
            }
            update(&jobs, &emit, &job, |j| {
                j.files.retain(|f| Path::new(f).is_file() && !(sidecar_failed && options.sidecar_path.as_deref() == Some(Path::new(f))));
                match &res {
                Ok(w) => {
                    j.state = "done";
                    j.progress = 1.0;
                    j.eta_sec = None;
                    j.warnings = w.clone();
                }
                Err(e) if e.code == "cancelled" || r.is_cancelled() => j.state = "cancelled",
                Err(e) => {
                    j.state = "failed";
                    j.error = Some(e.message.clone());
                }
                }
                j.finish(history.as_deref());
            });
        };
        self.queue.send(Box::new(task)).expect("导出队列已关闭");
        notify(&self.jobs, &self.emit, all, first.clone(), false);
        first
    }

    fn verified_job(&self, matches_job: impl Fn(&ExportJob) -> bool, subtitles: bool) -> Res<ExportJob> {
        let stale = || CmdError::new("stale", "导出文件已被移动或更改，请重新导出后再试");
        let (task, (main, subtitle)) = {
            let all = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let mut found = all.values().map(|(j, _)| j).filter(|j| !j.restored && j.state == "done" && matches_job(j));
            let j = found.next().ok_or_else(|| CmdError::invalid("只能打开本次已导出的文件"))?;
            if found.next().is_some() {
                return Err(stale());
            }
            (j.clone(), all.outputs.get(&j.job).cloned().ok_or_else(stale)?)
        };
        if file_identity(Path::new(&task.output)) != Some(main) || (subtitles && task.subtitle().is_some_and(|p| {
            subtitle.is_none() || file_identity(p) != subtitle
        })) {
            return Err(stale());
        }
        Ok(task)
    }

    pub(crate) fn verify_output(&self, id: &str, job: &str) -> Res<ExportJob> {
        self.verified_job(|j| j.id == id && j.job == job && j.kind == "video", true)
    }

    pub(crate) fn verify_playback(&self, job: Option<&str>, path: &str) -> Res<()> {
        self.verified_job(|j| j.output == path && job.is_none_or(|key| key == j.job), false).map(|_| ())
    }

    pub fn cancel(&self, job: &str) -> Res<()> {
        let mut all = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let (j, r) = all.get_mut(job).ok_or_else(|| CmdError::not_found("没有这个导出任务"))?;
        r.cancel();
        if j.queued && j.state == "running" {
            j.queued = false;
            j.state = "cancelled";
            j.files.clear();
            j.finish(self.history.as_deref());
            let cancelled = j.clone();
            notify(&self.jobs, &self.emit, all, cancelled, true);
        }
        Ok(())
    }

    pub fn jobs(&self) -> Vec<ExportJob> {
        let mut v: Vec<ExportJob> = self
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|j| j.0.clone())
            .collect();
        v.sort_by_key(|j| j.job[1..].parse::<u64>().unwrap_or(0));
        v
    }

    pub fn wait(&self, job: &str) -> Option<ExportJob> {
        loop {
            let j = self
                .jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(job)
                .map(|j| j.0.clone())?;
            if j.state != "running" {
                return Some(j);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct GifMore {
    #[serde(default)]
    pub long: Option<u32>,
    #[serde(default)]
    pub fps: Option<u32>,
    #[serde(default)]
    pub frame: Option<String>,
    #[serde(default)]
    pub fill: Option<Fill>,
}

fn pieces(p: Project, ranges: Option<Vec<(i64, i64)>>) -> Res<(Project, Option<Vec<(i64, i64)>>)> {
    match ranges {
        None => Ok((p, None)),
        Some(v) => {
            let q = yunxin_export::join_ranges(&p, &v).map_err(from_export)?;
            Ok((q, Some(v)))
        }
    }
}

impl crate::App {
    fn export_fonts(&self) -> Vec<PathBuf> {
        vec![crate::models::font_dir(self.models.store())]
    }

    fn export_source(&self, id: &str, timeline: &mut Option<String>, ranges: bool, retrying: bool) -> Res<(Project, String, PathBuf)> {
        let project = self.sessions.project(id)?;
        if timeline.is_none() && !project.timelines.is_empty() {
            if retrying {
                return Err(CmdError::invalid("草稿的时间线已变化，请在导出页重新选择时间线"));
            }
            *timeline = project.active_timeline().map(|i| project.timelines[i].id.0.clone());
        }
        let (p, name) = pick_timeline(project, timeline.as_deref(), ranges)?;
        Ok((p, name, self.store.dir(id)?))
    }

    pub(crate) fn video_job(&self, id: &str, options: &mut ExportOptions, retrying: bool) -> Res<ExportJob> {
        let ranges = options.range.is_some() || options.ranges.is_some();
        let (project, name, dir) = self.export_source(id, &mut options.timeline, ranges, retrying)?;
        if let Some(indices) = &options.cover_indices {
            let count = project.cover.as_ref().map_or(0, |c| c.designs.len());
            if indices.is_empty() || indices.len() > count || indices.iter().enumerate().any(|(n, &i)| i >= count || indices[..n].contains(&i)) {
                return Err(CmdError::invalid("请重新选择要另存的封面"));
            }
        }
        let output = Exports::output_for(options, &name, &self.export_dir())?;
        Ok(self.exports.start(id, project, dir, std::mem::take(options), output))
    }

    pub fn export_subtitles_more(&self, id: &str, format: &str, path: Option<&str>, ranges: Option<Vec<(i64, i64)>>, timeline: Option<&str>) -> Res<String> {
        let fmt = SubFormat::parse(format)?;
        let (p, name, _) = self.export_source(id, &mut timeline.map(str::to_owned), ranges.is_some(), false)?;
        if let Some(rs) = &ranges {
            let total = yunxin_core::duration(&p);
            if rs.is_empty() || rs.len() > yunxin_export::RANGES_MAX || rs.iter().any(|&(a, b)| a < 0 || b <= a || b > total) {
                return Err(CmdError::invalid("字幕范围要在片内，最多 100 段"));
            }
        }
        let cues = match &ranges {
            Some(v) => yunxin_export::cues_in(&p, v),
            None => yunxin_export::project_cues(&p),
        };
        if cues.is_empty() {
            return Err(CmdError::invalid(if ranges.is_some() { "选的这几段里没有字幕" } else { "片子里没有字幕" }));
        }
        let out = out_path(path, &[fmt.ext()], &self.export_dir(), &name)?;
        let all = self.exports.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let out = available(out, |p| reserved(&all, p));
        write_new(&out, fmt.text(&cues).as_bytes())?;
        Ok(out.display().to_string())
    }

    pub fn export_audio_more(&self, id: &str, format: &str, path: Option<&str>, ranges: Option<Vec<(i64, i64)>>, loudness: Option<f64>, timeline: Option<&str>) -> Res<String> {
        self.audio_job(id, format, path, ranges, loudness, timeline.map(str::to_owned), None, false).map(|j| j.output)
    }

    fn audio_job(&self, id: &str, format: &str, path: Option<&str>, ranges: Option<Vec<(i64, i64)>>, loudness: Option<f64>, mut timeline: Option<String>, stem: Option<String>, retrying: bool) -> Res<ExportJob> {
        let (fmt, ext) = audio_format(format)?;
        check_loudness(loudness)?;
        let (p, name, dir) = self.export_source(id, &mut timeline, ranges.is_some(), retrying)?;
        let p = match &stem {
            Some(key) => yunxin_export::audio_stems(&p).into_iter().find(|(n, _)| *n == key)
                .ok_or_else(|| CmdError::invalid("这条声音分轨已不存在"))?.1,
            None => p,
        };
        let request = Request::Audio { format: format.into(), ranges: ranges.clone(), loudness, timeline, stem };
        let (p, _) = pieces(p, ranges)?;
        let out = out_path(path, &[ext], &self.export_dir(), &name)?;
        let job = self.exports.spawn_with(id, "audio", out, Some(request), move |out, r, _| {
            yunxin_export::export_project_audio_with(&p, &dir, fmt, out, loudness, r).map(|_| Vec::new()).map_err(from_export)
        });
        Ok(job)
    }

    pub fn export_audio_stems(&self, id: &str, format: &str, folder: Option<&str>, name_hint: Option<&str>, ranges: Option<Vec<(i64, i64)>>, loudness: Option<f64>, timeline: Option<&str>) -> Res<Vec<String>> {
        let (fmt, ext) = audio_format(format)?;
        check_loudness(loudness)?;
        let mut timeline = timeline.map(str::to_owned);
        let (p, name, dir) = self.export_source(id, &mut timeline, ranges.is_some(), false)?;
        let name = name_hint.map(safe_name).unwrap_or(name);
        let stems = yunxin_export::audio_stems(&p);
        if stems.is_empty() {
            return Err(CmdError::invalid("片子里没有声音"));
        }
        let into = match folder {
            Some(f) if !Path::new(f).is_absolute() => return Err(CmdError::invalid("存的文件夹要是完整路径")),
            Some(f) => PathBuf::from(f),
            None => self.export_dir(),
        };
        let mut out = Vec::new();
        for (stem, q) in stems {
            let (q, _) = pieces(q, ranges.clone())?;
            let file = out_path(None, &[ext], &into, &format!("{name} - {stem}"))?;
            let d = dir.clone();
            let request = Request::Audio { format: format.into(), ranges: ranges.clone(), loudness, timeline: timeline.clone(), stem: Some(stem.into()) };
            let job = self.exports.spawn_with(id, "audio", file, Some(request), move |o, r, _| {
                yunxin_export::export_project_audio_with(&q, &d, fmt, o, loudness, r).map(|_| Vec::new()).map_err(from_export)
            });
            out.push(job.output);
        }
        Ok(out)
    }

    pub fn export_gif_more(&self, id: &str, from: i64, to: i64, path: Option<&str>, more: GifMore, timeline: Option<&str>) -> Res<String> {
        self.gif_job(id, from, to, path, more, timeline.map(str::to_owned), false).map(|j| j.output)
    }

    fn gif_job(&self, id: &str, from: i64, to: i64, path: Option<&str>, more: GifMore, mut timeline: Option<String>, retrying: bool) -> Res<ExportJob> {
        if from < 0 || to <= from {
            return Err(CmdError::invalid("动图的起止不对：开头要比结尾早"));
        }
        if to - from > yunxin_export::GIF_MAX {
            return Err(CmdError::invalid(format!("动图最长 {} 秒，长的导成视频", yunxin_export::GIF_MAX / 1_000_000)));
        }
        if more.long.is_some_and(|l| !(64..=2160).contains(&l)) || more.fps.is_some_and(|f| !(1..=30).contains(&f)) {
            return Err(CmdError::invalid("动图的长边要在 64–2160 像素、每秒 1–30 张"));
        }
        let o = yunxin_export::GifOptions {
            long: more.long,
            fps: more.fps,
            frame: more.frame.as_deref().map(parse_frame).transpose()?,
            fill: if more.fill == Some(Fill::Cover) { yunxin_export::Fill::Cover } else { yunxin_export::Fill::Contain },
        };
        let (p, name, dir) = self.export_source(id, &mut timeline, false, retrying)?;
        let out = out_path(path, &["gif"], &self.export_dir(), &name)?;
        let fonts = self.export_fonts();
        let request = Request::Gif { from, to, more, timeline };
        let cfg = yunxin_engine::out::face_config();
        let job = self.exports.spawn_with(id, "gif", out, Some(request), move |out, r, _| {
            yunxin_engine::out::export_gif_checked(&p, &dir, from, to, out, &fonts, &o, yunxin_engine::out::FaceCheck::Auto(&cfg), r).map(|_| Vec::new()).map_err(CmdError::from)
        });
        Ok(job)
    }
}

const PLAYABLE: &[&str] = &["mp4", "mov", "webm", "m4a", "mp3", "wav", "gif"];

pub fn play(path: &str) -> Res<()> {
    play_with(path, crate::commands::open)
}

pub fn play_with(path: &str, open: impl FnOnce(&str) -> Res<()>) -> Res<()> {
    let p = Path::new(path);
    let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    if !p.is_absolute() || p.is_symlink() || !p.is_file() || !PLAYABLE.contains(&ext.as_str()) {
        return Err(CmdError::invalid(format!("这个文件放不了：{path}")));
    }
    open(path)
}

fn audio_format(format: &str) -> Res<(yunxin_export::AudioFormat, &'static str)> {
    match format {
        "m4a" => Ok((yunxin_export::AudioFormat::M4a, "m4a")),
        "mp3" => Ok((yunxin_export::AudioFormat::Mp3, "mp3")),
        "wav" => Ok((yunxin_export::AudioFormat::Wav, "wav")),
        f => Err(CmdError::invalid(format!("不认识的声音格式：{f}（m4a、mp3 或 wav）"))),
    }
}

fn check_loudness(l: Option<f64>) -> Res<()> {
    match l {
        Some(v) if !(-70.0..=-5.0).contains(&v) => Err(CmdError::invalid(format!("响度要在 -70 到 -5 LUFS：{v}"))),
        _ => Ok(()),
    }
}
