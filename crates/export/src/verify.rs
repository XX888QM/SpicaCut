
use crate::{ExportError, Result, Tools};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamInfo {
    pub kind: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub packets: u64,
    pub duration: f64,
    pub start: f64,
    pub primaries: String,
    pub transfer: String,
    pub matrix: String,
    pub range: String,
    pub sample_rate: u32,
    pub channels: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProbeInfo {
    pub duration: f64,
    pub streams: Vec<StreamInfo>,
}

impl ProbeInfo {
    pub fn stream(&self, kind: &str) -> Option<&StreamInfo> {
        self.streams.iter().find(|s| s.kind == kind)
    }
}

pub fn probe(tools: &Tools, path: &Path) -> Result<ProbeInfo> {
    let out = Command::new(&tools.ffprobe)
        .args(["-v", "error", "-count_packets", "-show_entries"])
        .arg("format=duration:stream=codec_type,codec_name,width,height,r_frame_rate,nb_read_packets,duration,start_time,color_primaries,color_transfer,color_space,color_range,sample_rate,channels")
        .args(["-of", "default"])
        .arg(path)
        .output()?;
    if !out.status.success() {
        return Err(ExportError::Ffmpeg(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    Ok(parse(&String::from_utf8_lossy(&out.stdout)))
}

fn parse(text: &str) -> ProbeInfo {
    let mut info = ProbeInfo::default();
    let mut cur: Option<StreamInfo> = None;
    for line in text.lines() {
        match line.trim() {
            "[STREAM]" => cur = Some(StreamInfo::default()),
            "[/STREAM]" => info.streams.extend(cur.take()),
            l => {
                let Some((k, v)) = l.split_once('=') else { continue };
                let f = || v.parse::<f64>().unwrap_or(0.0);
                match (&mut cur, k) {
                    (None, "duration") => info.duration = f(),
                    (Some(s), "codec_type") => s.kind = v.into(),
                    (Some(s), "codec_name") => s.codec = v.into(),
                    (Some(s), "width") => s.width = f() as u32,
                    (Some(s), "height") => s.height = f() as u32,
                    (Some(s), "r_frame_rate") => {
                        s.fps = v.split_once('/').map_or(0.0, |(a, b)| a.parse::<f64>().unwrap_or(0.0) / b.parse::<f64>().unwrap_or(1.0).max(1e-9))
                    }
                    (Some(s), "nb_read_packets") => s.packets = v.parse().unwrap_or(0),
                    (Some(s), "duration") => s.duration = f(),
                    (Some(s), "start_time") => s.start = f(),
                    (Some(s), "color_primaries") => s.primaries = v.into(),
                    (Some(s), "color_transfer") => s.transfer = v.into(),
                    (Some(s), "color_space") => s.matrix = v.into(),
                    (Some(s), "color_range") => s.range = v.into(),
                    (Some(s), "sample_rate") => s.sample_rate = f() as u32,
                    (Some(s), "channels") => s.channels = f() as u32,
                    _ => {}
                }
            }
        }
    }
    info
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expect {
    pub frames: u64,
    pub fps: crate::Fps,
    pub width: u32,
    pub height: u32,
    pub audio: bool,
}

fn lumas(tools: &Tools, path: &Path, tail: bool) -> Result<Vec<f64>> {
    let mut c = Command::new(&tools.ffmpeg);
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    if tail {
        c.args(["-sseof", "-1"]);
    }
    c.arg("-i").arg(path).args(["-vf", "scale=64:64,format=gray", "-an"]);
    if !tail {
        c.args(["-frames:v", "1"]);
    }
    let out = c.args(["-f", "rawvideo", "-"]).output()?;
    if !out.status.success() {
        return Err(ExportError::Ffmpeg(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    Ok(out.stdout.chunks_exact(64 * 64).map(|f| f.iter().map(|&v| v as f64).sum::<f64>() / f.len() as f64).collect())
}

const BLACK: f64 = 20.0;

const AUDIO_PACKET: f64 = 1024.0 / crate::SAMPLE_RATE as f64;

pub fn verify(tools: &Tools, path: &Path, e: &Expect) -> Result<Vec<String>> {
    let info = probe(tools, path)?;
    let mut bad = Vec::new();
    let frame = 1.0 / e.fps.as_f64();
    let want = e.frames as f64 * frame;
    if (info.duration - want).abs() > frame + 0.03 {
        bad.push(format!("时长 {:.3} 秒，应为 {want:.3} 秒", info.duration));
    }
    let want_streams = 1 + e.audio as usize;
    if info.streams.len() != want_streams {
        bad.push(format!("有 {} 条流，应为 {want_streams} 条", info.streams.len()));
    }
    let Some(v) = info.stream("video") else {
        bad.push("没有画面".into());
        return Ok(bad);
    };
    if v.packets != e.frames {
        bad.push(format!("画面 {} 帧，应为 {} 帧", v.packets, e.frames));
    }
    if (v.width, v.height) != (e.width, e.height) {
        bad.push(format!("画面 {}×{}，应为 {}×{}", v.width, v.height, e.width, e.height));
    }
    if (v.fps - e.fps.as_f64()).abs() > 0.01 {
        bad.push(format!("帧率 {}，应为 {}", v.fps, e.fps.as_f64()));
    }
    if (v.primaries.as_str(), v.transfer.as_str(), v.matrix.as_str(), v.range.as_str()) != ("bt709", "bt709", "bt709", "tv") {
        bad.push(format!("色彩标记不是 BT.709 限定范围：{} / {} / {} / {}", v.primaries, v.transfer, v.matrix, v.range));
    }
    match (e.audio, info.stream("audio")) {
        (true, Some(a)) => {
            if a.sample_rate != crate::SAMPLE_RATE || a.channels != 2 {
                bad.push(format!("声音 {} Hz {} 声道，应为 48000 Hz 立体声", a.sample_rate, a.channels));
            }
            let (vs, ve) = (v.start, v.start + v.duration);
            let (as_, ae) = (a.start, a.start + a.duration);
            if (vs - as_).abs() > frame || ve - ae > frame || ae - ve > frame.max(AUDIO_PACKET) {
                bad.push(format!("音画不同步：画面 {vs:.3}–{ve:.3} 秒，声音 {as_:.3}–{ae:.3} 秒"));
            }
        }
        (true, None) => bad.push("没有声音轨".into()),
        _ => {}
    }
    if lumas(tools, path, false)?.first().is_none_or(|&l| l < BLACK) {
        bad.push("第一帧是黑的".into());
    }
    if lumas(tools, path, true)?.last().is_none_or(|&l| l < BLACK) {
        bad.push("最后一帧是黑的".into());
    }
    Ok(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_default_output() {
        let t = "[STREAM]\ncodec_type=video\ncodec_name=h264\nwidth=1080\nheight=1920\nr_frame_rate=30/1\nnb_read_packets=900\nduration=30.000000\nstart_time=0.000000\ncolor_primaries=bt709\n[/STREAM]\n[STREAM]\ncodec_type=audio\nsample_rate=48000\nchannels=2\nduration=30.000000\n[/STREAM]\n[FORMAT]\nduration=30.010000\n[/FORMAT]\n";
        let p = parse(t);
        assert_eq!(p.streams.len(), 2);
        assert_eq!(p.duration, 30.01);
        let v = p.stream("video").unwrap();
        assert_eq!((v.width, v.packets, v.fps), (1080, 900, 30.0));
        assert_eq!(p.stream("audio").unwrap().sample_rate, 48000);
        for invalid in ["N/A", "63.5", "-1"] {
            assert_eq!(parse(&t.replace("nb_read_packets=900", &format!("nb_read_packets={invalid}"))).stream("video").unwrap().packets, 0);
        }
    }
}
