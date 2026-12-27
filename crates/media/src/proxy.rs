use crate::cache::part_path;
use crate::color::{to_frame_color, FrameColor};
use crate::probe::probe;
use crate::proc::Proc;
use crate::{MediaError, Result, Tools};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy)]
pub struct ProxyOpts {
    pub short_side: u32,
    pub kbps: u32,
}

impl Default for ProxyOpts {
    fn default() -> Self {
        ProxyOpts { short_side: 540, kbps: 2500 }
    }
}

pub fn proxy_ready(tools: &Tools, path: &Path) -> bool {
    static CHECKED: LazyLock<Mutex<HashMap<PathBuf, (SystemTime, u64, bool)>>> = LazyLock::new(Default::default);
    let Ok(meta) = path.metadata() else { return false };
    let Ok(time) = meta.modified() else { return false };
    if !meta.is_file() {
        return false;
    }
    if let Some(&(at, len, ready)) = CHECKED.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
        if (at, len) == (time, meta.len()) {
            return ready;
        }
    }
    let Ok(info) = probe(tools, path) else { return false };
    let ready = info.video.is_some_and(|v| !v.color.hdr);
    let mut checked = CHECKED.lock().unwrap_or_else(|e| e.into_inner());
    if checked.len() >= 1024 {
        checked.clear();
    }
    checked.insert(path.to_owned(), (time, meta.len(), ready));
    ready
}

pub fn make_proxy(tools: &Tools, src: &Path, dst: &Path, o: &ProxyOpts, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    let info = probe(tools, src)?;
    let v = info.video.as_ref().ok_or_else(|| MediaError::Parse(format!("没有画面: {}", src.display())))?;
    let (w, h) = v.display_size();
    let s = o.short_side.min(w.min(h)) as f64 / w.min(h).max(1) as f64;
    let even = |x: u32| ((x as f64 * s).round() as u32 & !1).max(2);
    let part = part_path(dst);
    let mut c = tools.ffmpeg();
    if cfg!(target_os = "macos") {
        c.args(["-hwaccel", "videotoolbox"]);
    }
    c.arg("-i").arg(&info.decode_path);
    c.args(["-map", "0:v:0", "-map", "0:a:0?", "-fps_mode", "passthrough"]);
    let col = FrameColor::of(v);
    c.args(["-vf", &to_frame_color(v, even(w), even(h), v.color.hdr, "yuv420p", true)?.join(",")]);
    c.args(col.encoder_tags());
    let enc = if cfg!(target_os = "macos") { "h264_videotoolbox" } else { "libx264" };
    c.args(["-c:v", enc, "-b:v", &format!("{}k", o.kbps), "-g", &format!("{}", v.fps.round().max(1.0) as u32)]);
    c.args(["-c:a", "aac", "-b:a", "128k", "-progress", "pipe:1", "-nostats", "-f", "mp4", "-y"]).arg(&part);
    let mut p = Proc::spawn(c, false)?;
    let out = BufReader::new(p.child.stdout.take().expect("stdout"));
    let fail = |e: MediaError| {
        let _ = std::fs::remove_file(&part);
        Err(e)
    };
    for line in out.lines() {
        if cancel.load(Ordering::Relaxed) {
            p.kill_and_stderr();
            return fail(MediaError::Cancelled);
        }
        let line = match line {
            Ok(l) => l,
            Err(e) => return fail(e.into()),
        };
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|x| x.trim().parse::<f64>().ok()) {
            if info.duration > 0.0 {
                progress((us / 1e6 / info.duration).clamp(0.0, 1.0));
            }
        }
    }
    if let Err(e) = p.finish() {
        return fail(e);
    }
    if cancel.load(Ordering::Relaxed) {
        return fail(MediaError::Cancelled);
    }
    if let Err(e) = std::fs::rename(&part, dst) {
        return fail(e.into());
    }
    progress(1.0);
    Ok(())
}
