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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_quirky_streams() {
        let j = json!({
            "format": {"format_name": "mov,mp4", "duration": "41.27"},
            "streams": [
                {"codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}, "width": 300, "height": 300},
                {"codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 1080, "pix_fmt": "yuv420p10le",
                 "r_frame_rate": "60/1", "avg_frame_rate": "2850/97", "color_transfer": "arib-std-b67", "color_range": "tv",
                 "side_data_list": [{"side_data_type": "ICC Profile"}, {"side_data_type": "Display Matrix", "rotation": -90}]},
                {"codec_type": "audio", "codec_name": "aac", "sample_rate": "48000", "channels": 2, "channel_layout": "stereo",
                 "r_frame_rate": "0/0", "avg_frame_rate": "0/0"}
            ]
        });
        let i = parse(&j, Path::new("a.mov")).unwrap();
        assert_eq!(i.kind, MediaKind::Video);
        assert_eq!(i.video_duration, i.duration);
        assert!(serde_json::to_value(&i).unwrap().get("video_duration").is_none());
        let v = i.video.unwrap();
        assert_eq!(v.codec, "hevc");
        assert_eq!(v.rotation, 90);
        assert_eq!(v.display_size(), (1080, 1920));
        assert!(v.vfr && v.color.hdr && v.color.icc);
        assert_eq!(v.bit_depth, 10);
        assert_eq!(i.audio_streams.len(), 1);
        assert_eq!(i.audio.unwrap().sample_rate, 48000);
        assert!((i.duration - 41.27).abs() < 1e-9);
    }

    #[test]
    fn missing_average_rate_does_not_shorten_sparse_video() {
        for (avg, nominal, fps, end) in [("0/0", "0/0", 30.0, 1.0), ("N/A", "60/1", 60.0, 1.0), ("1e309/1", "0/0", 30.0, 1.0), ("30/1", "30/1", 30.0, 0.7)] {
            let j = json!({"format": {"duration": "1"}, "streams": [{"codec_type": "video", "nb_frames": "21",
                "r_frame_rate": nominal, "avg_frame_rate": avg}]});
            let info = parse(&j, Path::new("sparse.mp4")).unwrap();
            assert_eq!(info.video.unwrap().fps, fps);
            assert_eq!(info.video_duration, end);
        }
    }

    #[test]
    fn duration_tags_are_end_times_unless_written_as_statistics() {
        for (tags, end) in [
            (json!({"DURATION": "00:00:02.500000000"}), 2.5),
            (json!({"duration-eng": "00:00:02.000000000", "_STATISTICS_TAGS-eng": "BPS DURATION"}), 2.5),
            (json!({"DURATION": "broken"}), 9.0),
        ] {
            let j = json!({"format": {"duration": "9", "start_time": "0"}, "streams": [
                {"codec_type": "video", "start_time": "0.5", "r_frame_rate": "30/1", "avg_frame_rate": "30/1", "tags": tags}]});
            assert_eq!(parse(&j, Path::new("a.mkv")).unwrap().video_duration, end);
        }
    }

    #[test]
    fn video_end_is_guessed_only_when_the_stream_gives_no_length() {
        for (own, guessed) in [
            (json!({"duration": "2"}), false),
            (json!({"tags": {"DURATION": "00:00:02.000000000"}}), false),
            (json!({"nb_frames": "60"}), false),
            (json!({}), true),
            (json!({"tags": {"DURATION": "broken"}}), true),
        ] {
            let mut st = json!({"codec_type": "video", "r_frame_rate": "30/1", "avg_frame_rate": "30/1"});
            st.as_object_mut().unwrap().extend(own.as_object().unwrap().clone());
            let i = parse(&json!({"format": {"duration": "9"}, "streams": [st]}), Path::new("a.mkv")).unwrap();
            assert_eq!(i.video_end_guessed, guessed, "{own}");
            assert!(serde_json::to_value(&i).unwrap().get("video_end_guessed").is_none());
        }
    }

    #[test]
    fn kinds_and_fit() {
        let img = json!({"format": {"format_name": "png_pipe"}, "streams": [{"codec_type": "video", "codec_name": "png", "width": 640, "height": 480}]});
        let i = parse(&img, Path::new("x.png")).unwrap();
        assert_eq!(i.kind, MediaKind::Image);
        assert_eq!(i.video.as_ref().unwrap().fit_within(320, 320), (320, 240));
        let aud = json!({"format": {"format_name": "wav", "duration": "5"}, "streams": [{"codec_type": "audio", "codec_name": "pcm_s16le"}]});
        assert_eq!(parse(&aud, Path::new("x.wav")).unwrap().kind, MediaKind::Audio);
        assert!(parse(&json!({"format": {}, "streams": []}), Path::new("x")).is_err());
        assert!(parse(&json!({}), Path::new("x")).is_err());
    }
}

#[cfg(test)]
mod props_av_media_audio {
    use super::*;
    use serde_json::json;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
        fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
            &xs[self.below(xs.len())]
        }
    }

    fn odd(r: &mut Rng) -> Value {
        match r.below(14) {
            0 => Value::Null,
            1 => json!(""),
            2 => json!("unknown"),
            3 => json!("N/A"),
            4 => json!("0/0"),
            5 => json!("30000/1001"),
            6 => json!("1/0"),
            7 => json!("-5/2"),
            8 => json!("abc"),
            9 => json!(-3),
            10 => json!(0),
            11 => json!(1920),
            12 => json!("44100"),
            _ => json!(1e9),
        }
    }

    fn stream(r: &mut Rng) -> Value {
        let kinds = ["video", "audio", "subtitle", "data", "video"];
        let pix = ["yuv420p", "yuv420p10le", "yuv422p12le", "p010le", "gray", "rgba", "", "yuvj420p"];
        let tf = ["smpte2084", "arib-std-b67", "bt709", "unknown", "iec61966-2-1"];
        let mut st = json!({"codec_type": r.pick(&kinds)});
        for key in ["codec_name", "width", "height", "avg_frame_rate", "r_frame_rate", "nb_frames", "duration", "sample_rate", "channels", "bits_per_raw_sample", "channel_layout", "color_range", "color_space", "color_primaries"] {
            if r.below(3) != 0 {
                st[key] = odd(r);
            }
        }
        st["pix_fmt"] = json!(r.pick(&pix));
        st["color_transfer"] = json!(r.pick(&tf));
        if r.below(3) == 0 {
            st["disposition"] = json!({"attached_pic": r.below(2)});
        }
        if r.below(2) == 0 {
            st["side_data_list"] = json!([{"side_data_type": r.pick(&["Display Matrix", "ICC Profile", "x"]), "rotation": r.pick(&[-90.0, 90.0, 180.0, -180.0, 0.0, 45.0, 270.0, 450.0, -3600.0])}]);
        }
        if r.below(3) == 0 {
            st["tags"] = json!({"rotate": r.pick(&["90", "270", "-90", "0", "x", "180"]), "language": r.pick(&["und", "chi", "eng", ""])});
        }
        st
    }

    #[test]
    fn parse_is_self_consistent_for_any_probe_output() {
        let mut ok = 0;
        for seed in 1..=3000u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let streams: Vec<Value> = (0..r.below(4)).map(|_| stream(&mut r)).collect();
            let mut j = json!({"streams": streams});
            if r.below(5) != 0 {
                j["format"] = json!({"format_name": r.pick(&["mov,mp4", "image2", "png_pipe", "wav", "gif", ""]), "duration": odd(&mut r)});
            }
            let ctx = format!("seed {seed}: {j}");
            let path = Path::new(r.pick(&["a.mp4", "b.PNG", "c.heic", "d", "e.wav"]));
            let got = std::panic::catch_unwind(|| parse(&j, path));
            let got = got.unwrap_or_else(|_| panic!("{ctx} parse 崩了"));
            let has_media = j["streams"].as_array().unwrap().iter().any(|s| {
                (s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1)) || s["codec_type"] == "audio"
            });
            let Ok(i) = got else {
                assert!(!has_media, "{ctx} 有音视频流却报错");
                continue;
            };
            ok += 1;
            assert!(has_media, "{ctx} 没有音视频流却没报错");
            assert!(i.duration.is_finite() && (i.kind != MediaKind::Image || i.duration == 0.0), "{ctx} 时长 {}", i.duration);
            assert_eq!(i.audio.as_ref().map(|a| (&a.codec, a.sample_rate, a.channels)), i.audio_streams.first().map(|a| (&a.codec, a.sample_rate, a.channels)), "{ctx}");
            match (&i.video, i.kind) {
                (None, k) => assert_eq!(k, MediaKind::Audio, "{ctx}"),
                (Some(_), k) => assert_ne!(k, MediaKind::Audio, "{ctx}"),
            }
            if let Some(v) = &i.video {
                assert!(v.fps.is_finite() && v.fps > 0.0 && v.nominal_fps.is_finite() && v.nominal_fps > 0.0, "{ctx} 帧率 {} {}", v.fps, v.nominal_fps);
                assert_eq!(v.vfr, (v.fps - v.nominal_fps).abs() / v.nominal_fps > 0.01, "{ctx}");
                assert!([0, 90, 180, 270].contains(&v.rotation), "{ctx} 旋转 {}", v.rotation);
                assert_eq!(v.display_size(), if v.rotation % 180 == 90 { (v.height, v.width) } else { (v.width, v.height) }, "{ctx}");
                assert_eq!(v.color.hdr, matches!(v.color.transfer.as_deref(), Some("smpte2084" | "arib-std-b67")), "{ctx}");
                assert!([8, 10, 12].contains(&v.bit_depth) || v.bit_depth > 8, "{ctx} 位深 {}", v.bit_depth);
            }
        }
        assert!(ok > 1000, "合法的只有 {ok} 组");
    }

    #[test]
    fn rotation_is_one_of_four_and_both_encodings_agree() {
        let make = |side: Option<f64>, tag: Option<f64>| {
            let mut st = json!({"codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080, "avg_frame_rate": "30/1", "r_frame_rate": "30/1"});
            if let Some(d) = side {
                st["side_data_list"] = json!([{"side_data_type": "Display Matrix", "rotation": d}]);
            }
            if let Some(d) = tag {
                st["tags"] = json!({"rotate": d.to_string()});
            }
            parse(&json!({"format": {"format_name": "mov,mp4", "duration": "3"}, "streams": [st]}), Path::new("a.mp4")).unwrap().video.unwrap().rotation
        };
        for deg in -3600i64..=3600 {
            let d = deg as f64;
            let a = make(Some(d), None);
            assert!([0, 90, 180, 270].contains(&a), "逆时针 {deg} 度 -> {a}");
            assert_eq!(a, make(None, Some(-d)), "逆时针 {deg} 度 和 tags.rotate={} 不一致", -deg);
            if deg.rem_euclid(90) != 45 {
                assert_eq!(a, make(Some(d + 360.0), None), "{deg} 度加一圈结果变了");
                let want = ((-deg + 45).div_euclid(90) * 90).rem_euclid(360) as u32;
                assert_eq!(a, want, "{deg} 度");
            }
        }
    }

    #[test]
    fn rotation_survives_absurd_angles() {
        for deg in ["1e30", "-1e30", "99999999999999999999", "1e19", "-1e19", "4e17"] {
            let j = json!({"format": {"format_name": "mov,mp4", "duration": "3"}, "streams": [{"codec_type": "video", "codec_name": "h264", "width": 10, "height": 20, "tags": {"rotate": deg}}]});
            let got = std::panic::catch_unwind(|| parse(&j, Path::new("a.mp4")));
            let rot = got.unwrap_or_else(|_| panic!("rotate={deg} 时 parse 崩了")).unwrap().video.unwrap().rotation;
            assert!([0, 90, 180, 270].contains(&rot), "rotate={deg} -> {rot}");
        }
    }
}
