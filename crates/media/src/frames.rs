use crate::probe::{probe, MediaInfo, MediaKind};
use crate::color::{to_frame_color, FrameColor};
use crate::proc::Proc;
use crate::{MediaError, Result, Tools};
use std::io::Read;
use std::path::Path;
use std::process::{ChildStdout, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixFmt {
    Rgba,
    Nv12,
}

impl PixFmt {
    pub fn frame_len(self, w: u32, h: u32) -> usize {
        let (w, h) = (w as usize, h as usize);
        match self {
            PixFmt::Rgba => w * h * 4,
            PixFmt::Nv12 => w * h * 3 / 2,
        }
    }
    fn ffmpeg_name(self) -> &'static str {
        match self {
            PixFmt::Rgba => "rgba",
            PixFmt::Nv12 => "nv12",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FrameOpts {
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub format: PixFmt,
    pub hw: bool,
}

impl FrameOpts {
    pub fn rgba(width: u32, height: u32) -> FrameOpts {
        FrameOpts { width, height, fps: None, format: PixFmt::Rgba, hw: cfg!(target_os = "macos") }
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub t: f64,
    pub width: u32,
    pub height: u32,
    pub format: PixFmt,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Source {
    tools: Tools,
    info: MediaInfo,
}

impl Source {
    pub fn open(tools: &Tools, path: &Path) -> Result<Source> {
        let info = probe(tools, path)?;
        if info.video.is_none() {
            return Err(MediaError::Parse(format!("没有画面: {}", path.display())));
        }
        Ok(Source { tools: tools.clone(), info })
    }

    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    pub fn fps(&self) -> f64 {
        self.info.video.as_ref().map_or(30.0, |v| v.fps)
    }

    pub fn video_duration(&self) -> f64 {
        self.info.video_duration
    }

    pub fn frames(&self, from: f64, to: f64, opts: &FrameOpts) -> Result<FrameIter> {
        let fps = opts.fps.unwrap_or_else(|| self.fps());
        if !fps.is_finite() || fps <= 0.0 || !from.is_finite() || to.is_nan() || to <= from.max(0.0) || opts.width == 0 || opts.height == 0 {
            return Err(MediaError::Parse(format!("出帧参数不对: {from}..{to} fps={fps} {}x{}", opts.width, opts.height)));
        }
        let from = from.max(0.0);
        let (mut w, mut h) = (opts.width, opts.height);
        if opts.format == PixFmt::Nv12 {
            (w, h) = ((w & !1).max(2), (h & !1).max(2));
        }
        let n = ((to - from) * fps - 1e-6).ceil().max(1.0) as u64;
        let mut it = FrameIter {
            src: self.clone(),
            proc: None,
            stdout: None,
            still: None,
            from,
            fps,
            n,
            idx: 0,
            w,
            h,
            format: opts.format,
            hw: opts.hw && self.hw_ok(),
        };
        if self.info.kind == MediaKind::Image {
            let mut p = Proc::spawn(it.command(false)?, false)?;
            let mut buf = vec![0u8; it.format.frame_len(w, h)];
            let got = p.child.stdout.take().expect("stdout").read_exact(&mut buf);
            p.finish()?;
            got?;
            it.still = Some(buf);
        } else {
            it.start(it.hw)?;
        }
        Ok(it)
    }

    pub fn frame_at(&self, t: f64, opts: &FrameOpts) -> Result<Frame> {
        let opts = &FrameOpts { hw: false, ..*opts };
        let fps = opts.fps.unwrap_or_else(|| self.fps());
        let last = (self.video_duration() - 1.0 / self.fps()).max(0.0);
        let t = if self.info.kind == MediaKind::Image { 0.0 } else { t.clamp(0.0, last) };
        self.frames(t, t + 0.5 / fps, &FrameOpts { fps: Some(fps), ..*opts })?
            .next()
            .unwrap_or_else(|| Err(MediaError::Ffmpeg(format!("{t} 秒处没有画面"))))
    }

    pub fn color(&self) -> FrameColor {
        FrameColor::of(self.info.video.as_ref().expect("video"))
    }

    fn hw_ok(&self) -> bool {
        let v = self.info.video.as_ref().expect("video");
        cfg!(target_os = "macos") && !v.pix_fmt.contains("422") && !v.pix_fmt.contains("444") && v.codec != "gif"
    }
}

pub struct FrameIter {
    src: Source,
    proc: Option<Proc>,
    stdout: Option<ChildStdout>,
    still: Option<Vec<u8>>,
    from: f64,
    fps: f64,
    n: u64,
    idx: u64,
    w: u32,
    h: u32,
    format: PixFmt,
    hw: bool,
}

impl FrameIter {
    pub fn len_hint(&self) -> u64 {
        self.n
    }

    pub fn is_hw(&self) -> bool {
        self.hw
    }

    fn command(&self, hw: bool) -> Result<Command> {
        let info = &self.src.info;
        let v = info.video.as_ref().expect("video");
        let mut c = self.src.tools.ffmpeg();
        let margin = self.from.min(0.1_f64.max(0.5 / v.fps));
        if hw {
            c.args(["-hwaccel", "videotoolbox", "-hwaccel_output_format", "videotoolbox_vld"]);
        }
        if info.kind != MediaKind::Image {
            if self.fps <= v.fps {
                c.args(["-copyts", "-start_at_zero"]);
            }
            c.args(["-noaccurate_seek", "-ss"]).arg(format!("{:.6}", self.from - margin));
        }
        c.arg("-i").arg(&info.decode_path);
        let (w, h) = (self.w, self.h);
        let mut limit = if info.kind == MediaKind::Image { 1 } else { self.n };
        let mut vf = Vec::new();
        if info.kind != MediaKind::Image {
            if self.fps <= v.fps {
                let shift = self.from + 0.5 / v.fps;
                let available = ((info.video_duration - self.from) * self.fps - 1e-6).ceil() as u64;
                if available > 0 && available <= limit && shift + (available - 1) as f64 / self.fps >= info.video_duration {
                    vf.push("tpad=stop_mode=clone:stop=1".into());
                    limit = available;
                }
                vf.push(format!("settb=1/1000000000,setpts=PTS-round({shift}/TB)-1,fps=fps={}:start_time=0:round=up", self.fps));
            } else {
                vf.push(format!("setpts=PTS-{margin:.6}/TB,fps=fps={}:start_time=0:round=near", self.fps));
            }
        }
        let vt_tonemap = hw && v.color.hdr && v.color.transfer.as_deref() == Some("smpte2084");
        if hw {
            let hdr = if vt_tonemap { ":color_matrix=bt709:color_primaries=bt709:color_transfer=bt709" } else { "" };
            vf.push(format!("scale_vt=w={w}:h={h}{hdr}"));
            vf.push(format!("hwdownload,format={}", if v.bit_depth > 8 { "p010le" } else { "nv12" }));
        }
        vf.extend(to_frame_color(v, w, h, v.color.hdr && !vt_tonemap, self.format.ffmpeg_name(), self.format == PixFmt::Nv12)?);
        c.args(["-an", "-sn", "-dn", "-vf", &vf.join(",")]);
        c.arg("-frames:v").arg(limit.to_string());
        c.args(["-f", "rawvideo", "pipe:1"]);
        Ok(c)
    }

    fn start(&mut self, hw: bool) -> Result<()> {
        let mut p = Proc::spawn(self.command(hw)?, false)?;
        self.stdout = p.child.stdout.take();
        self.proc = Some(p);
        self.hw = hw;
        Ok(())
    }

    pub fn read_into(&mut self, frame: &mut Frame) -> Result<bool> {
        if self.idx >= self.n {
            return Ok(false);
        }
        let len = self.format.frame_len(self.w, self.h);
        frame.data.resize(len, 0);
        if let Some(s) = &self.still {
            frame.data.copy_from_slice(s);
        } else {
            loop {
                let got = self.stdout.as_mut().map_or(Err(std::io::ErrorKind::UnexpectedEof.into()), |o| o.read_exact(&mut frame.data));
                match got {
                    Ok(()) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                        self.stdout = None;
                        let p = self.proc.take();
                        let done = p.map_or(Ok(()), Proc::finish);
                        if self.idx == 0 && self.hw {
                            self.start(false)?;
                            continue;
                        }
                        done?;
                        self.n = self.idx;
                        return Ok(false);
                    }
                    Err(e) => {
                        let err = self.proc.take().map(Proc::kill_and_stderr).unwrap_or_default();
                        return Err(MediaError::Ffmpeg(format!("{e}; {err}")));
                    }
                }
            }
        }
        frame.t = self.from + self.idx as f64 / self.fps;
        frame.width = self.w;
        frame.height = self.h;
        frame.format = self.format;
        self.idx += 1;
        Ok(true)
    }
}

impl Iterator for FrameIter {
    type Item = Result<Frame>;
    fn next(&mut self) -> Option<Result<Frame>> {
        let mut f = Frame { t: 0.0, width: 0, height: 0, format: self.format, data: Vec::new() };
        match self.read_into(&mut f) {
            Ok(true) => Some(Ok(f)),
            Ok(false) => None,
            Err(e) => {
                self.n = self.idx;
                Some(Err(e))
            }
        }
    }
}

pub(crate) fn write_jpeg(tools: &Tools, rgba: &[u8], w: u32, h: u32, dst: &Path) -> Result<()> {
    let mut c = tools.ffmpeg();
    c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "pipe:0", "-frames:v", "1", "-q:v", "4", "-f", "image2", "-y"]).arg(dst);
    let mut p = Proc::spawn(c, true)?;
    let mut stdin = p.child.stdin.take().expect("stdin");
    let wrote = std::io::Write::write_all(&mut stdin, rgba);
    drop(stdin);
    p.finish()?;
    wrote?;
    Ok(())
}
