
mod audio_out;
mod cache;
mod clock;
mod diff;
mod gpu;
mod media_clip;
mod player;
mod pool;
mod project_source;

#[cfg(target_os = "macos")]
mod native;

pub use diff::changed_ranges;
pub use gpu::{read_rgba, GpuContext};
pub use media_clip::MediaClip;
pub use player::{Player, PlayerConfig, Status};
pub use pool::TexturePool;
pub use project_source::{ProjectSource, ProxyLookup};
pub use yunxin_render::Compare;

#[cfg(target_os = "macos")]
pub use native::NativeSurface;

use std::sync::Arc;

pub use yunxin_core::{Fps, Us, SECOND};

pub const RATE: u32 = 48_000;

#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub texture: Option<wgpu::Texture>,
    #[allow(dead_code)]
    pub(crate) lease: Option<Arc<pool::Lease>>,
}

impl Frame {
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Frame {
        Frame { width, height, rgba, texture: None, lease: None }
    }
    pub fn from_texture(texture: wgpu::Texture) -> Frame {
        Frame { width: texture.width(), height: texture.height(), rgba: Vec::new(), texture: Some(texture), lease: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Play,
    Reverse,
    Scrub,
    Still,
}

pub trait FrameSource: Send + Sync {
    fn frame_at(&self, t: Us, want: Want, max_w: u32, max_h: u32) -> Result<Frame, String>;

    fn problem(&self) -> Option<String> {
        None
    }

    fn version(&self) -> u64 {
        0
    }
}

impl<T: FrameSource + ?Sized> FrameSource for Arc<T> {
    fn frame_at(&self, t: Us, want: Want, max_w: u32, max_h: u32) -> Result<Frame, String> {
        (**self).frame_at(t, want, max_w, max_h)
    }
    fn problem(&self) -> Option<String> {
        (**self).problem()
    }
    fn version(&self) -> u64 {
        (**self).version()
    }
}

pub trait AudioSource: Send {
    fn render(&mut self, start: i64, out: &mut [f32]);
}

impl<F: FnMut(i64, &mut [f32]) + Send> AudioSource for F {
    fn render(&mut self, start: i64, out: &mut [f32]) {
        self(start, out)
    }
}

pub trait FrameSink: Send + Sync {
    fn present(&self, frame: &Arc<Frame>, t: Us, full: bool) -> bool;
}

pub struct NoSink;

impl FrameSink for NoSink {
    fn present(&self, _: &Arc<Frame>, _: Us, _: bool) -> bool {
        true
    }
}

pub fn silence() -> Box<dyn AudioSource> {
    Box::new(|_: i64, out: &mut [f32]| out.fill(0.0))
}

pub(crate) fn us_to_samples(t: Us) -> f64 {
    t as f64 * RATE as f64 / SECOND as f64
}

pub(crate) fn samples_to_us(s: f64) -> Us {
    (s * SECOND as f64 / RATE as f64).round() as Us
}
