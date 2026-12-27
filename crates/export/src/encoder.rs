
use crate::settings::{Codec, EncoderChoice, VideoSettings};
use crate::Tools;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};

fn hardware(codec: Codec) -> &'static [&'static str] {
    match (std::env::consts::OS, codec) {
        ("macos", Codec::H264) => &["h264_videotoolbox"],
        ("macos", Codec::Hevc | Codec::HevcAlpha) => &["hevc_videotoolbox"],
        ("macos", Codec::ProRes4444 | Codec::ProRes422Hq) => &["prores_videotoolbox"],
        ("windows", Codec::H264) => &["h264_nvenc", "h264_qsv", "h264_amf"],
        ("windows", Codec::Hevc) => &["hevc_nvenc", "hevc_qsv", "hevc_amf"],
        ("linux", Codec::H264) => &["h264_nvenc"],
        ("linux", Codec::Hevc) => &["hevc_nvenc"],
        _ => &[],
    }
}

fn software(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "libx264",
        Codec::Hevc => "libx265",
        Codec::ProRes4444 | Codec::ProRes422Hq => "prores_ks",
        Codec::HevcAlpha => "hevc_videotoolbox",
        Codec::Vp9 => "libvpx-vp9",
        Codec::Png => "png",
    }
}

fn tried() -> &'static Mutex<HashMap<String, bool>> {
    static T: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    T.get_or_init(Default::default)
}

pub(crate) fn mark_broken(encoder: &str) {
    tried().lock().unwrap().remove(encoder);
}

pub(crate) fn works(tools: &Tools, encoder: &str) -> bool {
    if let Some(&ok) = tried().lock().unwrap().get(encoder) {
        return ok;
    }
    let probe = VideoSettings::preset(crate::Resolution::P720, 16, 9, 30);
    let mut cmd = crate::ffmpeg(tools);
    cmd.args(["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30", "-frames:v", "10", "-pix_fmt", "yuv420p"])
        .args(video_args(encoder, &probe))
        .args(["-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    if ok {
        tried().lock().unwrap().insert(encoder.to_string(), ok);
    }
    ok
}

pub(crate) fn encoders(codec: Codec, choice: EncoderChoice) -> impl Iterator<Item = &'static str> {
    let first = if choice == EncoderChoice::Auto { hardware(codec) } else { &[] };
    first.iter().copied().chain([software(codec)])
}

pub fn pick_encoder(tools: &Tools, codec: Codec, choice: EncoderChoice) -> String {
    if choice == EncoderChoice::Auto {
        if let Some(hw) = hardware(codec).iter().find(|e| works(tools, e)) {
            return hw.to_string();
        }
    }
    software(codec).to_string()
}

pub(crate) fn is_software(encoder: &str) -> bool {
    encoder.starts_with("lib") || encoder == "prores_ks" || encoder == "png"
}

fn h264_level(s: &VideoSettings) -> &'static str {
    let fs = (s.width as f64 / 16.0).ceil() * (s.height as f64 / 16.0).ceil();
    let mbps = fs * s.fps.as_f64();
    [("4.1", 245_760.0, 8_192.0), ("4.2", 522_240.0, 8_704.0), ("5.0", 589_824.0, 22_080.0), ("5.1", 983_040.0, 36_864.0)]
        .iter()
        .find(|&&(_, rate, size)| mbps <= rate && fs <= size)
        .map_or("5.2", |l| l.0)
}

fn alpha_filter(encoder: &str, codec: Codec) -> String {
    const TAGS: &str = "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709";
    let yuv = |pix: &str| format!("scale=out_color_matrix=bt709:out_range=tv,format={pix},{TAGS}");
    match (encoder, codec) {
        ("png", _) => "format=rgba".into(),
        ("prores_videotoolbox", Codec::ProRes4444) | ("hevc_videotoolbox", _) => format!("format=bgra,{TAGS}"),
        ("prores_videotoolbox", _) => yuv("p210le"),
        ("prores_ks", Codec::ProRes4444) => yuv("yuva444p10le"),
        ("prores_ks", _) => yuv("yuv422p10le"),
        _ => yuv("yuva420p"),
    }
}

pub fn video_args(encoder: &str, s: &VideoSettings) -> Vec<String> {
    let colour = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"].map(String::from);
    let gop = (s.fps.as_f64() * 2.0).round().max(1.0).to_string();
    if s.codec.alpha() || encoder.starts_with("prores") {
        let k = format!("{}k", (s.bitrate_bps() as f64 / 1000.0).round() as u64);
        let mut a: Vec<String> = vec!["-c:v".into(), encoder.into()];
        match encoder {
            "prores_videotoolbox" => a.extend(["-profile:v", if s.codec == Codec::ProRes4444 { "4444" } else { "hq" }].map(String::from)),
            "prores_ks" => a.extend(["-profile:v", if s.codec == Codec::ProRes4444 { "4444" } else { "3" }, "-vendor", "apl0"].map(String::from)),
            "png" => {
                a.extend(["-vf".to_string(), alpha_filter(encoder, s.codec)]);
                return a;
            }
            "hevc_videotoolbox" => a.extend(["-alpha_quality".into(), "0.75".into(), "-b:v".into(), k, "-tag:v".into(), "hvc1".into(), "-g".into(), gop]),
            _ => a.extend(["-b:v".into(), k, "-deadline".into(), "good".into(), "-cpu-used".into(), "4".into(), "-row-mt".into(), "1".into(), "-g".into(), gop]),
        }
        a.extend(["-vf".to_string(), alpha_filter(encoder, s.codec)]);
        a.extend(colour);
        return a;
    }
    let bits = s.bitrate_bps();
    let k = |b: f64| format!("{}k", (b / 1000.0).round() as u64);
    let b = bits as f64;
    let peak = if matches!(s.bitrate, crate::Bitrate::Cap(_)) { 1.0 } else { 1.5 };
    let rate = [ "-b:v".to_string(), k(b), "-maxrate".into(), k(b * peak), "-bufsize".into(), k(b * 2.0)];
    let hevc = encoder.starts_with("hevc_") || encoder == "libx265";
    let mut a: Vec<String> = vec!["-c:v".into(), encoder.into()];
    let maker = encoder.split_once('_').map(|(_, m)| m).unwrap_or(encoder);
    match maker {
        "videotoolbox" => {
            a.extend(["-b:v".to_string(), k(b)]);
            if !hevc {
                a.extend(["-profile:v".into(), "high".into(), "-level".into(), h264_level(s).into()]);
            }
        }
        "nvenc" => a.extend(["-preset", "p5", "-rc", "vbr"].map(String::from).into_iter().chain(rate.clone())),
        "qsv" => a.extend(["-preset", "medium"].map(String::from).into_iter().chain(rate.clone())),
        "amf" => a.extend(["-quality", "quality", "-rc", "vbr_peak"].map(String::from).into_iter().chain(rate.clone())),
        _ if encoder == "libx264" => {
            a.extend(["-preset", "fast", "-profile:v", "high"].map(String::from).into_iter().chain(rate.clone()));
        }
        _ if encoder == "libx265" => {
            a.extend(["-preset", "fast", "-x265-params", "log-level=error"].map(String::from).into_iter().chain(rate.clone()));
        }
        _ => a.extend(rate.clone()),
    }
    a.extend(["-g".to_string(), gop, "-pix_fmt".into(), if is_software(encoder) { "yuv420p" } else { "nv12" }.into()]);
    if hevc {
        a.extend(["-tag:v", "hvc1"].map(String::from));
    }
    a.extend(colour);
    let bsf = if hevc { "hevc_metadata" } else { "h264_metadata" };
    a.extend(["-bsf:v".to_string(), format!("{bsf}=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0")]);
    a
}

pub(crate) fn mark_straight_alpha(path: &std::path::Path) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let bad = |what: &str| std::io::Error::other(format!("HEVC 带透明：{what}"));
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let mut data = Vec::new();
    f.read_to_end(&mut data)?;
    let be32 = |p: usize| u32::from_be_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]) as usize;
    let find = |kind: &[u8], start: usize, end: usize| -> Option<(usize, usize)> {
        let mut p = start;
        while p + 8 <= end {
            let (mut size, mut head) = (be32(p), 8);
            if size == 1 && p + 16 <= end {
                size = u64::from_be_bytes(data[p + 8..p + 16].try_into().unwrap()) as usize;
                head = 16;
            } else if size == 0 {
                size = end - p;
            }
            if size < head || size > end - p {
                return None;
            }
            if &data[p + 4..p + 8] == kind {
                return Some((p + head, p + size));
            }
            p += size;
        }
        None
    };
    let mut b = (0, data.len());
    for kind in [&b"moov"[..], b"trak", b"mdia", b"minf", b"stbl", b"stsd"] {
        b = find(kind, b.0, b.1).ok_or_else(|| bad("找不到 stsd"))?;
    }
    let entry = find(b"hvc1", b.0 + 8, b.1).ok_or_else(|| bad("找不到 hvc1"))?;
    let (c0, c1) = find(b"hvcC", entry.0 + 78, entry.1).ok_or_else(|| bad("找不到 hvcC"))?;
    let c = &data[c0..c1];
    let mut p = 23;
    for _ in 0..*c.get(22).unwrap_or(&0) {
        if p + 3 > c.len() {
            break;
        }
        let (kind, count) = (c[p] & 63, u16::from_be_bytes([c[p + 1], c[p + 2]]));
        p += 3;
        for _ in 0..count {
            if p + 2 > c.len() {
                break;
            }
            let len = u16::from_be_bytes([c[p], c[p + 1]]) as usize;
            p += 2;
            if kind == 39 && len == 9 && p + 5 <= c.len() && c[p..p + 4] == [0x4e, 0x01, 165, 4] {
                match c[p + 4] {
                    0x10 => {
                        f.seek(SeekFrom::Start((c0 + p + 4) as u64))?;
                        return f.write_all(&[0]);
                    }
                    0 => return Ok(()),
                    _ => {}
                }
            }
            p += len;
        }
    }
    Err(bad("hvcC 里没有认得的透明度说明"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h264_level_follows_frame_rate() {
        let mut s = VideoSettings::preset(crate::Resolution::P1080, 9, 16, 30);
        assert_eq!(h264_level(&s), "4.1");
        s.fps = crate::Fps::new(60, 1);
        assert_eq!(h264_level(&s), "4.2");
        s.fps = crate::Fps::new(120, 1);
        assert_eq!(h264_level(&s), "5.1");
        let k4 = VideoSettings::preset(crate::Resolution::K4, 16, 9, 30);
        assert_eq!(h264_level(&k4), "5.1");
    }

    #[test]
    fn alpha_args_carry_straight_pixel_formats() {
        let mut s = VideoSettings::preset(crate::Resolution::P1080, 9, 16, 120);
        s.codec = Codec::ProRes4444;
        let a = video_args("prores_videotoolbox", &s).join(" ");
        assert!(a.contains("-profile:v 4444") && a.contains("format=bgra") && !a.contains("-bsf"), "{a}");
        s.codec = Codec::HevcAlpha;
        let a = video_args("hevc_videotoolbox", &s).join(" ");
        assert!(a.contains("-alpha_quality 0.75") && a.contains("-tag:v hvc1") && a.contains("-g 240") && !a.contains("-bsf"), "{a}");
        s.codec = Codec::Vp9;
        let a = video_args("libvpx-vp9", &s).join(" ");
        assert!(a.contains("format=yuva420p") && a.contains("-cpu-used 4"), "{a}");
        assert!(is_software("prores_ks") && is_software("libvpx-vp9") && !is_software("hevc_videotoolbox"));
        s.codec = Codec::ProRes422Hq;
        let a = video_args("prores_videotoolbox", &s).join(" ");
        assert!(a.contains("-profile:v hq") && a.contains("format=p210le") && a.contains("out_color_matrix=bt709"), "{a}");
        let a = video_args("prores_ks", &s).join(" ");
        assert!(a.contains("-profile:v 3") && a.contains("format=yuv422p10le") && !a.contains("yuva"), "{a}");
        s.codec = Codec::Png;
        assert_eq!(video_args("png", &s).join(" "), "-c:v png -vf format=rgba");
        assert!(is_software("png"));
    }

    #[test]
    fn args_carry_bitrate_gop_and_709_tags() {
        let mut s = VideoSettings::preset(crate::Resolution::P1080, 9, 16, 30);
        let a = video_args("h264_videotoolbox", &s).join(" ");
        assert!(a.contains("-b:v 8087k") && a.contains("-g 60") && a.contains("-profile:v high"), "{a}");
        assert!(a.contains("h264_metadata=colour_primaries=1") && a.contains("-color_trc bt709"), "{a}");
        s.codec = Codec::Hevc;
        let a = video_args("libx265", &s).join(" ");
        assert!(a.contains("-tag:v hvc1") && a.contains("hevc_metadata") && a.contains("-maxrate") && a.contains("yuv420p"), "{a}");
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;

    #[test]
    fn videotoolbox_is_picked_on_mac() {
        let t = Tools::locate(None).unwrap();
        assert_eq!(pick_encoder(&t, Codec::H264, EncoderChoice::Auto), "h264_videotoolbox");
        assert_eq!(pick_encoder(&t, Codec::Hevc, EncoderChoice::Auto), "hevc_videotoolbox");
        assert_eq!(pick_encoder(&t, Codec::Hevc, EncoderChoice::Software), "libx265");
    }
}
