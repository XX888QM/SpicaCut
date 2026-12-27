
use crate::ffmpeg::{Facts, cut_input, facts, run, steady_fps};
use crate::{Error, Reporter, Result, Us};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Smooth {
    Blend,
    Flow,
}

pub fn target_rate(fps: f64, speed: f64) -> f64 {
    240f64.min((fps / speed.clamp(0.01, 1.0)).round())
}

pub fn filter(f: &Facts, mode: Smooth, rate: f64) -> String {
    let mi = match mode {
        Smooth::Flow => "mci:mc_mode=aobmc:me_mode=bidir:vsbmc=0:scd=fdiff",
        Smooth::Blend => "blend",
    };
    format!(
        "{},crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0,tpad=start_mode=clone:start=4,settb=1/90000,setpts='(T-{pad})/TB',minterpolate=fps={rate}:mi_mode={mi},trim=start={trim},setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop_duration=2,format=yuv420p",
        steady_fps(f),
        pad = 4.0 / f.fps,
        trim = -0.25 / rate,
    )
}

pub fn default_codec() -> Vec<String> {
    ["-c:v", "libx264", "-preset", "fast", "-crf", "16"].map(String::from).to_vec()
}

#[allow(clippy::too_many_arguments)]
pub fn interpolate(file: &Path, from: Us, length: Us, speed: f64, mode: Smooth, out: &Path, codec: &[String], r: &Reporter) -> Result<()> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if speed >= 0.999 {
        return Err(Error::invalid("慢放的片段才用得上补帧，先把速度调到 1 倍以下"));
    }
    if length <= 0 {
        return Err(Error::invalid("这一段太短了"));
    }
    let name = out.file_name().ok_or_else(|| Error::invalid(format!("补帧输出路径不对：{}", out.display())))?.to_string_lossy().into_owned();
    let f = facts(file)?;
    let rate = target_rate(f.fps, speed);
    let frames = ((crate::sec(length) * rate).round() as u64).max(1);
    let tmp = out.with_file_name(format!(".{name}.{}-{}.part.mp4", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut args = vec!["-y".to_string()];
    args.extend(cut_input(file, from, Some(length)));
    args.extend(["-vf".into(), filter(&f, mode, rate), "-map".into(), "0:v:0".into(), "-map".into(), "0:a:0?".into(), "-frames:v".into(), frames.to_string()]);
    args.extend(codec.iter().cloned());
    args.extend(["-g", &rate.round().to_string(), "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart", "-f", "mp4"].map(String::from));
    args.push(tmp.to_string_lossy().into_owned());
    let done = run(&args, frames, "补帧", r);
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, out) {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::new(crate::ErrorCode::Io, format!("保存补帧文件失败：{e}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_and_filter() {
        assert_eq!(target_rate(30.0, 0.5), 60.0);
        assert_eq!(target_rate(60.0, 0.1), 240.0);
        let f = Facts { w: 1920, h: 1080, rate: "30/1".into(), fps: 30.0 };
        let s = filter(&f, Smooth::Flow, 60.0);
        assert!(s.contains("minterpolate=fps=60:mi_mode=mci"), "{s}");
        assert!(filter(&f, Smooth::Blend, 60.0).contains("mi_mode=blend"));
    }
}
