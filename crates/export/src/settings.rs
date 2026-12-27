
use crate::{ExportError, Result};
pub use yunxin_core::Fps;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    P480,
    P720,
    P1080,
    K2,
    K4,
}

impl Resolution {
    pub fn short_side(self) -> u32 {
        match self {
            Resolution::P480 => 480,
            Resolution::P720 => 720,
            Resolution::P1080 => 1080,
            Resolution::K2 => 1440,
            Resolution::K4 => 2160,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    ProRes4444,
    HevcAlpha,
    Vp9,
    ProRes422Hq,
    Png,
}

impl Codec {
    pub fn alpha(self) -> bool {
        matches!(self, Codec::ProRes4444 | Codec::HevcAlpha | Codec::Vp9 | Codec::Png)
    }
    pub fn rgba(self) -> bool {
        self.alpha() || self == Codec::ProRes422Hq
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mov,
    Webm,
    Zip,
}

impl Container {
    pub(crate) fn ffmpeg_name(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mov | Container::Zip => "mov",
            Container::Webm => "webm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bitrate {
    Recommended,
    Higher,
    Lower,
    Master,
    Custom(u32),
    Cap(u32),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fill {
    #[default]
    Contain,
    Cover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderChoice {
    Auto,
    Software,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VideoSettings {
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub codec: Codec,
    pub container: Container,
    pub bitrate: Bitrate,
    pub encoder: EncoderChoice,
    pub fill: Fill,
}

const BPP_H264: f64 = 0.13;
fn saving(c: Codec) -> f64 {
    match c {
        Codec::Hevc | Codec::Vp9 => 0.7,
        Codec::HevcAlpha => 0.8,
        _ => 1.0,
    }
}

impl VideoSettings {
    pub fn preset(res: Resolution, aspect_w: u32, aspect_h: u32, fps: u32) -> VideoSettings {
        let short = res.short_side();
        let (aw, ah) = (aspect_w.max(1) as f64, aspect_h.max(1) as f64);
        let even = |x: f64| ((x / 2.0).round() as u32 * 2).max(2);
        let (width, height) = if aw <= ah { (short, even(short as f64 * ah / aw)) } else { (even(short as f64 * aw / ah), short) };
        VideoSettings { width, height, fps: Fps::new(fps, 1), codec: Codec::H264, container: Container::Mp4, bitrate: Bitrate::Recommended, encoder: EncoderChoice::Auto, fill: Fill::Contain }
    }

    pub fn bitrate_bps(&self) -> u64 {
        let rec = self.width as f64 * self.height as f64 * self.fps.as_f64() * BPP_H264 * saving(self.codec);
        let bps = match self.bitrate {
            Bitrate::Recommended => rec,
            Bitrate::Higher => rec * 1.6,
            Bitrate::Lower => rec * 0.6,
            Bitrate::Master => rec * 2.8,
            Bitrate::Custom(kbps) | Bitrate::Cap(kbps) => return kbps as u64 * 1000,
        };
        bps.clamp(1e6, 150e6) as u64
    }

    pub fn check(&self) -> Result<()> {
        let ok_side = |v: u32| (64..=8192).contains(&v) && v.is_multiple_of(2);
        if !ok_side(self.width) || !ok_side(self.height) {
            return Err(ExportError::Invalid(format!("宽高要是 64–8192 之间的偶数：{}×{}", self.width, self.height)));
        }
        let f = self.fps.as_f64();
        if self.fps.num == 0 || self.fps.den == 0 || !(1.0..=120.0).contains(&f) {
            return Err(ExportError::Invalid(format!("帧率要在 1–120：{}/{}", self.fps.num, self.fps.den)));
        }
        let fits = match self.codec {
            Codec::H264 | Codec::Hevc => matches!(self.container, Container::Mp4 | Container::Mov),
            Codec::ProRes4444 | Codec::HevcAlpha | Codec::ProRes422Hq => self.container == Container::Mov,
            Codec::Vp9 => self.container == Container::Webm,
            Codec::Png => matches!(self.container, Container::Zip | Container::Mov),
        };
        if !fits {
            return Err(ExportError::Invalid(format!(
                "{:?} 不能装进 {:?}：ProRes、HEVC 带透明用 .mov，VP9 用 .webm，PNG 序列用 .zip，H.264/HEVC 用 .mp4 或 .mov",
                self.codec, self.container
            )));
        }
        if self.codec == Codec::HevcAlpha && !cfg!(target_os = "macos") {
            return Err(ExportError::Invalid("HEVC 带透明只有 Mac 能导，换 ProRes 4444 或 VP9".into()));
        }
        if let Bitrate::Custom(k) | Bitrate::Cap(k) = self.bitrate {
            if !(100..=400_000).contains(&k) {
                return Err(ExportError::Invalid(format!("自定义码率要在 100–400000 kbps：{k}")));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_follow_short_side_and_aspect() {
        let v = VideoSettings::preset(Resolution::P1080, 9, 16, 30);
        assert_eq!((v.width, v.height), (1080, 1920));
        let h = VideoSettings::preset(Resolution::K4, 16, 9, 60);
        assert_eq!((h.width, h.height), (3840, 2160));
        let p = VideoSettings::preset(Resolution::P480, 9, 16, 30);
        assert_eq!((p.width, p.height), (480, 854));
        let s = VideoSettings::preset(Resolution::P720, 1, 1, 24);
        assert_eq!((s.width, s.height), (720, 720));
        let odd = VideoSettings::preset(Resolution::K2, 3, 4, 25);
        assert_eq!((odd.width, odd.height), (1440, 1920));
    }

    #[test]
    fn bitrate_levels() {
        let mut v = VideoSettings::preset(Resolution::P1080, 9, 16, 30);
        let rec = v.bitrate_bps();
        assert!((7_000_000..9_000_000).contains(&rec), "{rec}");
        v.bitrate = Bitrate::Higher;
        assert!(v.bitrate_bps() > rec);
        v.bitrate = Bitrate::Lower;
        assert!(v.bitrate_bps() < rec);
        v.bitrate = Bitrate::Custom(5000);
        assert_eq!(v.bitrate_bps(), 5_000_000);
        v.bitrate = Bitrate::Recommended;
        v.codec = Codec::Hevc;
        assert!(v.bitrate_bps() < rec);
        assert!(v.check().is_ok());
        v.width = 1081;
        assert!(v.check().is_err());
    }

    #[test]
    fn alpha_codecs_need_their_container_and_rates_go_to_120() {
        let mut v = VideoSettings::preset(Resolution::P1080, 9, 16, 120);
        assert!(v.check().is_ok());
        v.fps = Fps::new(30000, 1001);
        assert!(v.check().is_ok());
        v.fps = Fps::new(121, 1);
        assert!(v.check().is_err());
        v.fps = Fps::new(30, 1);
        for (codec, ok, bad) in [
            (Codec::ProRes4444, Container::Mov, Container::Mp4),
            (Codec::HevcAlpha, Container::Mov, Container::Webm),
            (Codec::Vp9, Container::Webm, Container::Mov),
            (Codec::H264, Container::Mp4, Container::Webm),
            (Codec::ProRes422Hq, Container::Mov, Container::Mp4),
            (Codec::Png, Container::Zip, Container::Mp4),
            (Codec::H264, Container::Mov, Container::Zip),
        ] {
            (v.codec, v.container) = (codec, ok);
            assert!(v.check().is_ok() || (codec == Codec::HevcAlpha && !cfg!(target_os = "macos")), "{codec:?}");
            v.container = bad;
            assert!(v.check().is_err(), "{codec:?} {bad:?}");
            assert_eq!(codec.alpha(), !matches!(codec, Codec::H264 | Codec::ProRes422Hq));
            assert_eq!(codec.rgba(), codec != Codec::H264);
        }
    }
}
