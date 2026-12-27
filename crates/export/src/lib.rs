
mod audio;
mod encoder;
mod extras;
mod job;
mod proc;
mod project;
mod settings;
pub mod testkit;
mod verify;

pub use audio::{export_audio, AudioFormat, AudioSettings, SAMPLE_RATE};
pub use encoder::{pick_encoder, video_args};
pub use extras::{audio_stems, cover, cover_crop, cues_in, export_cover, export_cover_full, export_gif, export_gif_with, export_project_audio, export_project_audio_with, gif, join_ranges, project_cues, srt, stem_of, transcript, vtt, with_title, with_title_in, Cue, GifOptions, GifSettings, GIF_FPS, GIF_MAX, GIF_WIDTH, RANGES_MAX, STEMS};
pub use job::{export, lock_export_parts, ExportJob, FrameFactory, Summary};
pub use project::{build_mixer, build_mixer_cached, export_project, export_project_full, mask_rate_matches, picture_size, render_size, unpremultiply, AudioCache, ExportOptions, Exported, MediaSources, Notes, ProjectAudio, ProjectFrames};
pub use settings::{Bitrate, Codec, Container, EncoderChoice, Fill, Fps, Resolution, VideoSettings};
pub use verify::{probe, verify, Expect, ProbeInfo};

use std::fmt;
use std::io;
pub use yunxin_core::Reporter;
pub use yunxin_media::Tools;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba,
    Nv12,
}

impl PixelFormat {
    pub fn frame_len(self, w: u32, h: u32) -> usize {
        let (w, h) = (w as usize, h as usize);
        match self {
            PixelFormat::Rgba => w * h * 4,
            PixelFormat::Nv12 => w * h * 3 / 2,
        }
    }

    pub(crate) fn ffmpeg_name(self) -> &'static str {
        match self {
            PixelFormat::Rgba => "rgba",
            PixelFormat::Nv12 => "nv12",
        }
    }
}

pub trait FrameProducer: Send {
    fn format(&self) -> PixelFormat;
    fn frame(&mut self, index: u64, out: &mut [u8]) -> io::Result<()>;
}

pub trait AudioProducer: Send {
    fn read(&mut self, at: u64, out: &mut [f32]) -> io::Result<()>;
}

#[derive(Debug)]
pub enum ExportError {
    NotFound(String),
    Ffmpeg(String),
    Invalid(String),
    Io(io::Error),
    Cancelled,
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::NotFound(s) => write!(f, "找不到 {s}"),
            ExportError::Ffmpeg(s) => write!(f, "ffmpeg 出错：{s}"),
            ExportError::Invalid(s) => write!(f, "参数不对：{s}"),
            ExportError::Io(e) => write!(f, "读写出错：{e}"),
            ExportError::Cancelled => write!(f, "已取消"),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<yunxin_core::Error> for ExportError {
    fn from(e: yunxin_core::Error) -> Self {
        match e.code {
            yunxin_core::ErrorCode::Cancelled => ExportError::Cancelled,
            _ => ExportError::Invalid(e.message),
        }
    }
}

impl From<yunxin_media::MediaError> for ExportError {
    fn from(e: yunxin_media::MediaError) -> Self {
        match e {
            yunxin_media::MediaError::Cancelled => ExportError::Cancelled,
            yunxin_media::MediaError::Io(e) => ExportError::Io(e),
            yunxin_media::MediaError::NotFound(s) => ExportError::NotFound(s),
            other => ExportError::Ffmpeg(other.to_string()),
        }
    }
}

impl From<io::Error> for ExportError {
    fn from(e: io::Error) -> Self {
        ExportError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, ExportError>;

pub fn install_new(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    use std::fs;
    if fs::hard_link(src, dst).is_ok() {
        return Ok(());
    }
    let mut input = fs::File::open(src)?;
    let mut output = fs::File::create_new(dst)?;
    if let Err(e) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
        drop(output);
        let _ = fs::remove_file(dst);
        return Err(e);
    }
    Ok(())
}

pub(crate) fn already_exists(out: &std::path::Path) -> ExportError {
    ExportError::Io(io::Error::new(io::ErrorKind::AlreadyExists, format!("目标文件已存在，不会覆盖：{}", out.display())))
}

pub(crate) fn refuse_existing(out: &std::path::Path) -> Result<()> {
    if std::fs::symlink_metadata(out).is_ok() {
        return Err(already_exists(out));
    }
    Ok(())
}

pub(crate) fn install_final(src: &std::path::Path, dst: &std::path::Path) -> Result<()> {
    install_new(src, dst).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { already_exists(dst) } else { ExportError::Io(e) })
}

pub(crate) fn ffmpeg(tools: &Tools) -> std::process::Command {
    let mut c = std::process::Command::new(&tools.ffmpeg);
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]);
    c
}

pub fn parse_frame(s: &str) -> crate::Result<(u32, u32)> {
    let bad = || crate::ExportError::Invalid(format!("画面比例要写成「宽:高」，在 1:4 到 4:1 之间：{s}"));
    let (a, b) = s.split_once(':').ok_or_else(bad)?;
    let (a, b): (f64, f64) = (a.trim().parse().map_err(|_| bad())?, b.trim().parse().map_err(|_| bad())?);
    if !(a > 0.0 && b > 0.0 && a.is_finite() && b.is_finite()) || !(0.25..=4.0).contains(&(a / b)) {
        return Err(bad());
    }
    let scaled = (a * 100.0, b * 100.0);
    if scaled.0 < 1.0 || scaled.1 < 1.0 || scaled.0.max(scaled.1) > u32::MAX as f64 {
        return Err(bad());
    }
    Ok((scaled.0.round() as u32, scaled.1.round() as u32))
}
