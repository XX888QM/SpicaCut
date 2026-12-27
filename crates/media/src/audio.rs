use crate::proc::Proc;
use crate::{MediaError, Result, Tools};
use std::io::Read;
use std::path::Path;
use std::process::ChildStdout;

#[derive(Debug, Clone, Copy)]
pub struct AudioOpts {
    pub sample_rate: u32,
    pub channels: u32,
    pub from: f64,
    pub to: Option<f64>,
    pub stream: Option<u32>,
}

impl AudioOpts {
    pub fn new(sample_rate: u32, channels: u32) -> AudioOpts {
        AudioOpts { sample_rate, channels, from: 0.0, to: None, stream: None }
    }
}

pub struct AudioStream {
    proc: Option<Proc>,
    out: Option<ChildStdout>,
    pub sample_rate: u32,
    pub channels: u32,
}

impl AudioStream {
    pub fn open(tools: &Tools, path: &Path, o: &AudioOpts) -> Result<AudioStream> {
        if o.sample_rate == 0 || o.channels == 0 {
            return Err(MediaError::Parse("采样率、声道数不能为 0".into()));
        }
        let mut c = tools.ffmpeg();
        if o.from > 0.0 {
            c.arg("-ss").arg(format!("{:.6}", o.from));
        }
        c.arg("-i").arg(path);
        if let Some(to) = o.to {
            c.arg("-t").arg(format!("{:.6}", (to - o.from).max(0.0)));
        }
        c.args(["-map", &format!("0:a:{}", o.stream.unwrap_or(0)), "-vn", "-sn", "-dn", "-ac", &o.channels.to_string(), "-ar", &o.sample_rate.to_string()]);
        c.args(["-f", "f32le", "pipe:1"]);
        let mut p = Proc::spawn(c, false)?;
        Ok(AudioStream { out: p.child.stdout.take(), proc: Some(p), sample_rate: o.sample_rate, channels: o.channels })
    }

    pub fn read(&mut self, buf: &mut [f32]) -> Result<usize> {
        let Some(out) = self.out.as_mut() else { return Ok(0) };
        let mut bytes = vec![0u8; buf.len() * 4];
        let mut got = 0;
        while got < bytes.len() {
            match out.read(&mut bytes[got..])? {
                0 => break,
                n => got += n,
            }
        }
        let n = got / 4;
        for (d, c) in buf.iter_mut().zip(bytes[..n * 4].chunks_exact(4)) {
            *d = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        }
        if got < bytes.len() {
            self.out = None;
            if let Some(p) = self.proc.take() {
                p.finish()?;
            }
        }
        Ok(n)
    }
}

pub fn decode_audio(tools: &Tools, path: &Path, o: &AudioOpts) -> Result<Vec<f32>> {
    let mut s = AudioStream::open(tools, path, o)?;
    let mut all = Vec::new();
    let mut buf = vec![0f32; 65536];
    loop {
        let n = s.read(&mut buf)?;
        if n == 0 {
            return Ok(all);
        }
        all.extend_from_slice(&buf[..n]);
    }
}
