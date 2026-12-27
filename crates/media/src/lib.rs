
mod audio;
mod cache;
mod color;
mod frames;
mod probe;
mod proc;
mod proxy;
mod thumbs;
mod tools;
mod waveform;

pub use audio::{decode_audio, AudioOpts, AudioStream};
pub use cache::file_key;
pub use color::{FrameColor, Matrix};
pub use frames::{Frame, FrameIter, FrameOpts, PixFmt, Source};
pub use probe::{probe, AudioInfo, ColorInfo, MediaInfo, MediaKind, VideoInfo};
pub use proxy::{make_proxy, proxy_ready, ProxyOpts};
pub use thumbs::{filmstrip, Filmstrip};
pub use tools::Tools;
pub use waveform::{waveform, Peaks};

use std::fmt;

#[derive(Debug)]
pub enum MediaError {
    NotFound(String),
    Ffmpeg(String),
    Parse(String),
    Io(std::io::Error),
    Cancelled,
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MediaError::NotFound(s) => write!(f, "找不到: {s}"),
            MediaError::Ffmpeg(s) => write!(f, "ffmpeg 出错: {s}"),
            MediaError::Parse(s) => write!(f, "解析失败: {s}"),
            MediaError::Io(e) => write!(f, "读写失败: {e}"),
            MediaError::Cancelled => write!(f, "已取消"),
        }
    }
}

impl std::error::Error for MediaError {}

impl From<std::io::Error> for MediaError {
    fn from(e: std::io::Error) -> Self {
        MediaError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, MediaError>;
