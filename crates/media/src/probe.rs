use crate::{proc, MediaError, Result, Tools};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

#[derive(Debug, Clone, Serialize)]
pub struct MediaInfo {
    pub path: PathBuf,
    pub decode_path: PathBuf,
    pub kind: MediaKind,
    pub duration: f64,
    #[serde(skip)]
    pub video_duration: f64,
    #[serde(skip)]
    pub video_end_guessed: bool,
    pub format: String,
    pub video: Option<VideoInfo>,
    pub audio: Option<AudioInfo>,
    pub audio_streams: Vec<AudioInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VideoInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub rotation: u32,
    pub fps: f64,
    pub nominal_fps: f64,
    pub vfr: bool,
    pub frame_count: Option<u64>,
    pub pix_fmt: String,
    pub bit_depth: u8,
    pub color: ColorInfo,
}

impl VideoInfo {
    pub fn display_size(&self) -> (u32, u32) {
        if self.rotation % 180 == 90 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }

    pub fn fit_within(&self, max_w: u32, max_h: u32) -> (u32, u32) {
        let (w, h) = self.display_size();
        let s = (max_w as f64 / w.max(1) as f64).min(max_h as f64 / h.max(1) as f64);
        let even = |v: f64| ((v.round() as u32) & !1).max(2);
        (even(w as f64 * s), even(h as f64 * s))
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ColorInfo {
    pub range: Option<String>,
    pub space: Option<String>,
    pub primaries: Option<String>,
    pub transfer: Option<String>,
    pub hdr: bool,
    pub icc: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub layout: Option<String>,
    pub language: Option<String>,
}

pub fn probe(tools: &Tools, path: &Path) -> Result<MediaInfo> {
    if !path.is_file() {
        return Err(MediaError::NotFound(path.display().to_string()));
    }
    let decode_path = still_to_png(path)?;
    let mut cmd = Command::new(&tools.ffprobe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(&decode_path);
    let out = proc::run(cmd)?;
    let json: Value = serde_json::from_slice(&out).map_err(|e| MediaError::Parse(e.to_string()))?;
    let mut info = parse(&json, path)?;
    info.decode_path = decode_path;
    Ok(info)
}

pub(crate) fn parse(json: &Value, path: &Path) -> Result<MediaInfo> {
    let empty = vec![];
    let streams = json["streams"].as_array().unwrap_or(&empty);
    let fmt = &json["format"];
    let format = s(&fmt["format_name"]).unwrap_or_default();
    let vs = streams.iter().find(|st| st["codec_type"] == "video" && st["disposition"]["attached_pic"].as_i64() != Some(1));
    let as_ = streams.iter().find(|st| st["codec_type"] == "audio");
    let video = vs.map(parse_video);
    let audio_streams: Vec<AudioInfo> = streams
        .iter()
        .filter(|st| st["codec_type"] == "audio")
        .map(|st| AudioInfo {
            codec: s(&st["codec_name"]).unwrap_or_default(),
            sample_rate: num(&st["sample_rate"]).unwrap_or(0.0) as u32,
            channels: num(&st["channels"]).unwrap_or(0.0) as u32,
            layout: s(&st["channel_layout"]),
            language: s(&st["tags"]["language"]).filter(|l| l != "und"),
        })
        .collect();
    let audio = audio_streams.first().cloned();
    let duration = num(&fmt["duration"])
        .or_else(|| vs.and_then(|v| num(&v["duration"])))
        .or_else(|| as_.and_then(|a| num(&a["duration"])))
        .unwrap_or(0.0);
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kind = match (&video, vs) {
        (None, _) if audio.is_some() => MediaKind::Audio,
        (None, _) => return Err(MediaError::Parse(format!("没有音视频流: {}", path.display()))),
        (Some(v), Some(st)) => {
            let still_fmt = format == "image2" || format.ends_with("_pipe");
            let still_ext = matches!(ext.as_str(), "heic" | "heif" | "avif" | "svg" | "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff");
            let one_frame = v.frame_count.is_none_or(|n| n <= 1) && duration <= 0.05;
            if v.codec != "gif" && (still_fmt || still_ext || (one_frame && st["duration"].is_null())) {
                MediaKind::Image
            } else {
                MediaKind::Video
            }
        }
        _ => unreachable!(),
    };
    let (video_duration, video_end_guessed) = if let (MediaKind::Video, Some(stream), Some(v)) = (kind, vs, &video) {
        let offset = num(&stream["start_time"]).zip(num(&fmt["start_time"])).map_or(0.0, |(a, b)| a - b);
        let span = num(&stream["duration"]).filter(|&d| d > 0.0).map(|d| d + offset)
            .or_else(|| tagged_end(&stream["tags"], offset, num(&fmt["start_time"]).unwrap_or(0.0)))
            .or_else(|| v.frame_count.filter(|&n| n > 0).zip(rational(&stream["avg_frame_rate"])).map(|(n, fps)| n as f64 / fps + offset))
            .filter(|d| d.is_finite() && *d > 0.0);
        let end = span.unwrap_or(duration);
        (if duration > 0.0 { end.min(duration) } else { end }, span.is_none())
    } else {
        (0.0, false)
    };
    Ok(MediaInfo {
        path: path.to_path_buf(),
        decode_path: path.to_path_buf(),
        kind,
        duration: if kind == MediaKind::Image { 0.0 } else { duration },
        video_duration,
        video_end_guessed,
        format,
        video,
        audio,
        audio_streams,
    })
}

fn tagged_end(tags: &Value, offset: f64, file_start: f64) -> Option<f64> {
    let tags = tags.as_object()?;
    let has = |prefix: &str| tags.iter().find(|(k, _)| k.to_ascii_lowercase().starts_with(prefix));
    let time = has("duration")?.1.as_str()?.split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.trim().parse::<f64>().ok()?))?;
    let from = if has("_statistics").is_some() { offset.max(-file_start) } else { -file_start };
    Some(time + from).filter(|&end| time > 0.0 && end > 0.0)
}

fn parse_video(st: &Value) -> VideoInfo {
    let pix_fmt = s(&st["pix_fmt"]).unwrap_or_default();
    let fps = rational(&st["avg_frame_rate"]);
    let nominal = rational(&st["r_frame_rate"]);
    let (fps, nominal) = match (fps, nominal) {
        (Some(a), Some(r)) => (a, r),
        (Some(a), None) => (a, a),
        (None, Some(r)) => (r, r),
        (None, None) => (30.0, 30.0),
    };
    let side = st["side_data_list"].as_array().cloned().unwrap_or_default();
    let ccw = side.iter().find_map(|d| num(&d["rotation"])).or_else(|| num(&st["tags"]["rotate"]).map(|r| -r)).unwrap_or(0.0);
    let rotation = ((-ccw % 360.0 / 90.0).round() as i32).rem_euclid(4) as u32 * 90;
    let transfer = s(&st["color_transfer"]);
    let depth = if pix_fmt.contains("12") {
        12
    } else if pix_fmt.contains("10") || pix_fmt.starts_with("p010") {
        10
    } else {
        num(&st["bits_per_raw_sample"]).map(|b| b as u8).filter(|b| *b > 8).unwrap_or(8)
    };
    VideoInfo {
        codec: s(&st["codec_name"]).unwrap_or_default(),
        width: num(&st["width"]).unwrap_or(0.0) as u32,
        height: num(&st["height"]).unwrap_or(0.0) as u32,
        rotation,
        fps,
        nominal_fps: nominal,
        vfr: (fps - nominal).abs() / nominal > 0.01,
        frame_count: num(&st["nb_frames"]).map(|n| n as u64),
        bit_depth: depth,
        color: ColorInfo {
            range: s(&st["color_range"]),
            space: s(&st["color_space"]),
            primaries: s(&st["color_primaries"]),
            hdr: matches!(transfer.as_deref(), Some("smpte2084" | "arib-std-b67")),
            transfer,
            icc: side.iter().any(|d| s(&d["side_data_type"]).is_some_and(|t| t.to_lowercase().contains("icc"))),
        },
        pix_fmt,
    }
}

fn s(v: &Value) -> Option<String> {
    v.as_str().filter(|x| !x.is_empty() && *x != "unknown" && *x != "N/A").map(str::to_string)
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|x| x.trim().parse().ok())).filter(|x: &f64| x.is_finite())
}

fn rational(v: &Value) -> Option<f64> {
    let t = v.as_str()?;
    let (a, b) = t.split_once('/').unwrap_or((t, "1"));
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0.0 && b > 0.0).then(|| a / b).filter(|f| f.is_finite() && *f > 0.0)
}

fn still_to_png(path: &Path) -> Result<PathBuf> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !cfg!(target_os = "macos") || !matches!(ext.as_str(), "heic" | "heif" | "avif" | "svg") {
        return Ok(path.to_path_buf());
    }
    let dst = crate::cache::cache_path(&std::env::temp_dir().join("yunxin-media"), "heic", &format!("{}.png", crate::cache::file_key(path)?))?;
    if !dst.is_file() {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let part = crate::cache::part_path(&dst).with_extension(format!("{seq}.png"));
        let mut cmd = Command::new("/usr/bin/sips");
        cmd.args(["-s", "format", "png"]).arg(path).arg("--out").arg(&part);
        if let Err(e) = proc::run(cmd).and_then(|_| Ok(std::fs::rename(&part, &dst)?)) {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    }
    Ok(dst)
}
