
use crate::{Ctx, Error, ErrorCode, Reporter, Result, Us, fail, sec};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

fn sibling_bin(name: &str) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let cand = exe.parent()?.join(if cfg!(windows) { format!("{name}.exe") } else { name.into() });
    cand.is_file().then(|| cand.to_string_lossy().into_owned())
}

pub fn ffmpeg_bin() -> String {
    std::env::var("YUNXIN_FFMPEG").ok().filter(|s| !s.is_empty()).or_else(|| sibling_bin("ffmpeg")).unwrap_or_else(|| "ffmpeg".into())
}
pub fn ffprobe_bin() -> String {
    std::env::var("YUNXIN_FFPROBE").ok().filter(|s| !s.is_empty()).or_else(|| sibling_bin("ffprobe")).unwrap_or_else(|| "ffprobe".into())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub w: u32,
    pub h: u32,
    pub rate: String,
    pub fps: f64,
}

fn ratio(r: &str) -> f64 {
    let mut it = r.split('/').map(|x| x.trim().parse::<f64>().unwrap_or(0.0));
    let (a, b) = (it.next().unwrap_or(0.0), it.next().unwrap_or(1.0));
    if b == 0.0 { 0.0 } else { a / b }
}

pub fn facts_of_stream(s: &serde_json::Value) -> Result<Facts> {
    let (Some(w), Some(h)) = (s["width"].as_u64(), s["height"].as_u64()) else { return fail("这个文件里没有画面") };
    let turned = s["side_data_list"].as_array().is_some_and(|l| l.iter().any(|d| (d["rotation"].as_f64().unwrap_or(0.0).abs() as i64) % 180 == 90));
    let real_s = s["r_frame_rate"].as_str().unwrap_or("0/0");
    let (avg, real) = (ratio(s["avg_frame_rate"].as_str().unwrap_or("0/0")), ratio(real_s));
    let rate = if real > 0.0 && real <= 120.1 && !(real > 31.0 && avg < real * 0.55) {
        real_s.to_string()
    } else if avg <= 31.0 {
        "30/1".into()
    } else if avg <= 61.0 {
        "60/1".into()
    } else {
        format!("{}/1", (avg.round() as u32).clamp(60, 120))
    };
    let (w, h) = if turned { (h, w) } else { (w, h) };
    Ok(Facts { w: w as u32, h: h as u32, fps: ratio(&rate), rate })
}

pub fn facts(file: &Path) -> Result<Facts> {
    let out = Command::new(ffprobe_bin())
        .args(["-v", "error", "-select_streams", "v:0", "-show_streams", "-of", "json"])
        .arg(file)
        .output()
        .ctx("ffprobe 跑不起来")?;
    if !out.status.success() {
        return fail(format!("读不出视频信息：{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ctx("ffprobe 输出看不懂")?;
    facts_of_stream(&v["streams"][0])
}

pub fn cut_input(file: &Path, from: Us, length: Option<Us>) -> Vec<String> {
    let mut a = vec!["-ss".into(), format!("{}", sec(from))];
    if let Some(l) = length {
        a.extend(["-t".into(), format!("{}", sec(l))]);
    }
    a.extend(["-i".into(), file.to_string_lossy().into_owned()]);
    a
}
pub fn steady_fps(f: &Facts) -> String {
    format!("fps=fps={}:start_time=0", f.rate)
}

fn stderr_tail(child: &mut Child) -> Arc<Mutex<String>> {
    let tail = Arc::new(Mutex::new(String::new()));
    if let Some(err) = child.stderr.take() {
        let t = tail.clone();
        thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(std::result::Result::ok) {
                let mut s = t.lock().unwrap();
                s.push_str(&line);
                s.push('\n');
                if s.len() > 4000 {
                    let cut = s.len() - 2000;
                    let cut = (cut..s.len()).find(|&i| s.is_char_boundary(i)).unwrap_or(cut);
                    s.drain(..cut);
                }
            }
        });
    }
    tail
}
fn last_line(tail: &Mutex<String>) -> String {
    tail.lock().unwrap().trim().lines().last().unwrap_or("").to_string()
}

pub fn tools() -> Result<yunxin_media::Tools> {
    let dir = std::env::var_os("YUNXIN_FFMPEG").and_then(|p| Path::new(&p).parent().map(Path::to_path_buf));
    yunxin_media::Tools::locate(dir.as_deref()).ctx("找不到 ffmpeg")
}

pub struct Frames {
    it: yunxin_media::FrameIter,
    pix: u8,
    buf: yunxin_media::Frame,
}

impl Frames {
    pub fn video(file: &Path, from: Us, length: Option<Us>, f: &Facts, w: u32, h: u32, pix: &str) -> Result<Frames> {
        let pix = match pix {
            "gray" => 1,
            "bgr24" => 3,
            "rgb24" => 4,
            "rgba" => 0,
            _ => return fail(format!("不认识的像素格式 {pix}")),
        };
        let src = yunxin_media::Source::open(&tools()?, file).ctx("画面读不出来")?;
        let exact = |t| {
            let grid = (sec(t) * f.fps).round() / f.fps;
            if f.fps == src.fps() && yunxin_core::secs(grid) == t { grid } else { sec(t) }
        };
        let to = length.map_or(src.info().duration, |l| exact(from.saturating_add(l)));
        let from = exact(from);
        let opts = yunxin_media::FrameOpts { width: w, height: h, fps: Some(f.fps), format: yunxin_media::PixFmt::Rgba, hw: cfg!(target_os = "macos") };
        let it = src.frames(from, to.max(from + 0.5 / f.fps), &opts).ctx("画面读不出来")?;
        Ok(Frames { it, pix, buf: yunxin_media::Frame { t: 0.0, width: w, height: h, format: yunxin_media::PixFmt::Rgba, data: vec![] } })
    }
}

pub fn from_rgba(rgba: &[u8], pix: &str) -> Vec<u8> {
    let px = rgba.chunks_exact(4);
    match pix {
        "bgr24" => px.flat_map(|p| [p[2], p[1], p[0]]).collect(),
        "rgb24" => px.flat_map(|p| [p[0], p[1], p[2]]).collect(),
        "gray" => px.map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8).collect(),
        _ => rgba.to_vec(),
    }
}

impl Iterator for Frames {
    type Item = Result<Vec<u8>>;
    fn next(&mut self) -> Option<Self::Item> {
        match self.it.read_into(&mut self.buf) {
            Ok(false) => None,
            Err(e) => Some(fail(format!("画面读不出来：{e}"))),
            Ok(true) => Some(Ok(from_rgba(&self.buf.data, ["rgba", "gray", "", "bgr24", "rgb24"][self.pix as usize]))),
        }
    }
}

pub fn run(args: &[String], total: u64, task: &str, r: &Reporter) -> Result<()> {
    r.check()?;
    let mut child = Command::new(ffmpeg_bin())
        .args(["-v", "error", "-nostdin", "-progress", "pipe:1", "-nostats"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ctx("ffmpeg 跑不起来")?;
    let tail = stderr_tail(&mut child);
    let out = BufReader::new(child.stdout.take().expect("stdout"));
    let mut stopped = false;
    for line in out.lines().map_while(std::result::Result::ok) {
        if r.is_cancelled() {
            stopped = true;
            let _ = child.kill();
            break;
        }
        if let Some(n) = line.strip_prefix("frame=").and_then(|n| n.trim().parse::<u64>().ok()) {
            r.report(task, n.min(total), total, "");
        }
    }
    let status = child.wait().ctx("ffmpeg 没跑完")?;
    if stopped || r.is_cancelled() {
        return Err(Error::new(ErrorCode::Cancelled, "停下了，片子没动"));
    }
    if !status.success() {
        let l = last_line(&tail);
        return fail(if l.contains("No space left") { "没做成：硬盘满了".into() } else { format!("没做成：{}", if l.is_empty() { status.to_string() } else { l }) });
    }
    r.report(task, total, total, "");
    Ok(())
}

pub fn cuts_in(d: &[f64], jump: f64) -> Vec<usize> {
    (1..d.len())
        .filter(|&k| {
            let around = [-3i64, -2, -1, 1, 2, 3].iter().filter_map(|o| d.get((k as i64 + o) as usize)).fold(0.0f64, |m, &v| m.max(v));
            d[k] > jump && d[k] > around * 2.2
        })
        .collect()
}

pub fn hard_cuts(file: &Path, from: Us, length: Option<Us>, f: &Facts, r: &Reporter) -> Result<(usize, Vec<usize>)> {
    let mut d = Vec::new();
    let mut last: Option<Vec<u8>> = None;
    for now in Frames::video(file, from, length, f, 64, 36, "rgb24")? {
        r.check()?;
        let now = now?;
        d.push(last.as_ref().map_or(0.0, |l| l.iter().zip(&now).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / l.len() as f64 / 255.0));
        last = Some(now);
    }
    Ok((d.len(), cuts_in(&d, 0.09)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_cut_only_on_sudden_jump() {
        assert_eq!(cuts_in(&[0.0, 0.01, 0.01, 0.4, 0.01, 0.01], 0.09), vec![3]);
        assert!(cuts_in(&[0.0, 0.2, 0.22, 0.2, 0.21, 0.2], 0.09).is_empty());
    }

    #[test]
    fn facts_rotation_and_rate() {
        let s = serde_json::json!({"width":1920,"height":1080,"r_frame_rate":"30000/1001","avg_frame_rate":"29.9/1","side_data_list":[{"rotation":-90}]});
        let f = facts_of_stream(&s).unwrap();
        assert_eq!((f.w, f.h, f.rate.as_str()), (1080, 1920, "30000/1001"));
        let s = serde_json::json!({"width":100,"height":100,"r_frame_rate":"120/1","avg_frame_rate":"25/1"});
        assert_eq!(facts_of_stream(&s).unwrap().rate, "30/1");
        let s120 = serde_json::json!({"width":1920,"height":1080,"r_frame_rate":"120/1","avg_frame_rate":"120/1"});
        let f120 = facts_of_stream(&s120).unwrap();
        assert_eq!((f120.rate.as_str(), f120.fps), ("120/1", 120.0));
        let s_ntsc = serde_json::json!({"width":1920,"height":1080,"r_frame_rate":"120000/1001","avg_frame_rate":"119.88/1"});
        assert_eq!(facts_of_stream(&s_ntsc).unwrap().rate, "120000/1001");
        let s_webm = serde_json::json!({"width":1920,"height":1080,"r_frame_rate":"1000/1","avg_frame_rate":"120/1"});
        assert_eq!(facts_of_stream(&s_webm).unwrap().rate, "120/1");
    }
}
