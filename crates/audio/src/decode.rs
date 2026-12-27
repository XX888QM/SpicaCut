
use crate::{Error, ErrorCode, Result};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn ffmpeg() -> Command {
    let mut c = Command::new(std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into()));
    c.args(["-nostdin", "-v", "error", "-hide_banner"]);
    c
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

fn check(out: std::process::Output) -> Result<Vec<u8>> {
    if !out.status.success() {
        return Err(Error::new(ErrorCode::Io, format!("ffmpeg 处理声音失败：{}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    Ok(out.stdout)
}

fn io(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::NotFound {
        return Error::new(ErrorCode::Io, "找不到 ffmpeg，请确认它装好了（或用 FFMPEG 环境变量指明位置）");
    }
    Error::new(ErrorCode::Io, format!("读写声音失败：{e}"))
}

pub fn decode(path: &Path, rate: u32, channels: u16) -> Result<Vec<f32>> {
    let out = ffmpeg()
        .arg("-i")
        .arg(path)
        .args(["-vn", "-map", "0:a:0", "-ac", &channels.to_string(), "-ar", &rate.to_string(), "-f", "f32le", "-"])
        .stdin(Stdio::null())
        .output()
        .map_err(io)?;
    Ok(floats(&check(out)?))
}

pub fn filter(x: &[f32], channels: u16, rate: u32, af: &str) -> Result<Vec<f32>> {
    let (ch, sr) = (channels.to_string(), rate.to_string());
    let mut child = ffmpeg()
        .args(["-f", "f32le", "-ac", &ch, "-ar", &sr, "-i", "pipe:0", "-af", af, "-ac", &ch, "-ar", &sr, "-f", "f32le", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(io)?;
    let mut stdin = child.stdin.take().expect("stdin");
    let bytes: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
    let writer = std::thread::spawn(move || stdin.write_all(&bytes));
    let mut got = Vec::new();
    child.stdout.take().expect("stdout").read_to_end(&mut got).map_err(io)?;
    let out = child.wait_with_output().map_err(io)?;
    let _ = writer.join();
    check(std::process::Output { stdout: got, ..out }).map(|b| floats(&b))
}

pub fn write_wav(path: &Path, x: &[f32], channels: u16, rate: u32) -> Result<()> {
    let data = (x.len() * 4) as u32;
    let mut b = Vec::with_capacity(44 + x.len() * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * channels as u32 * 4).to_le_bytes());
    b.extend_from_slice(&(channels * 4).to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for v in x {
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, b).map_err(io)
}
