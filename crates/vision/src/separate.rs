
use crate::ffmpeg::ffmpeg_bin;
use crate::{Ctx, Error, ErrorCode, Reporter, Result, fail};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct Separator {
    pub bin: PathBuf,
    pub model_args: Vec<String>,
}

pub fn model_args(dir: &Path) -> Option<Vec<String>> {
    let names: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "onnx")).collect();
    let find = |test: &dyn Fn(&str) -> bool| names.iter().find(|p| test(&p.file_name().unwrap_or_default().to_string_lossy().to_lowercase())).cloned();
    let s = |p: PathBuf| p.to_string_lossy().into_owned();
    match (find(&|n| n.starts_with("vocals")), find(&|n| n.starts_with("accompaniment")), find(&|n| n.contains("uvr"))) {
        (Some(v), Some(a), _) => Some(vec![format!("--spleeter-vocals={}", s(v)), format!("--spleeter-accompaniment={}", s(a))]),
        (_, _, Some(u)) => Some(vec![format!("--uvr-model={}", s(u))]),
        _ => None,
    }
}

impl Separator {
    pub fn new(bin: &Path, model_dir: &Path) -> Result<Separator> {
        if !bin.is_file() {
            return Err(Error::not_found("人声分离的程序不见了，把软件重新装一遍"));
        }
        let Some(model_args) = model_args(model_dir) else { return Err(Error::not_found("这台电脑上还没装人声分离的模型，先到模型管理里下载")) };
        Ok(Separator { bin: bin.to_path_buf(), model_args })
    }

    pub fn split(&self, src: &Path, stream: usize, out_dir: &Path, threads: usize, r: &Reporter) -> Result<(PathBuf, PathBuf)> {
        std::fs::create_dir_all(out_dir).ctx("建不了输出文件夹")?;
        let [input, vocals, rest] = ["in.wav", "vocals.wav", "accompaniment.wav"].map(|n| out_dir.join(n));
        let done = (|| {
            r.report("人声分离", 0, 2, "读声音");
            wait(
                Command::new(ffmpeg_bin()).args(["-v", "error", "-nostdin", "-y", "-i"]).arg(src).args(["-vn", "-map", &format!("0:a:{stream}"), "-ac", "2", "-ar", "44100", "-c:a", "pcm_s16le"]).arg(&input),
                "声音读不出来",
                r,
            )?;
            r.report("人声分离", 1, 2, "分离人声和伴奏");
            wait(
                Command::new(&self.bin)
                    .args(&self.model_args)
                    .arg(format!("--num-threads={}", threads.max(1)))
                    .arg(format!("--input-wav={}", input.display()))
                    .arg(format!("--output-vocals-wav={}", vocals.display()))
                    .arg(format!("--output-accompaniment-wav={}", rest.display())),
                "人声分离没做成",
                r,
            )?;
            r.report("人声分离", 2, 2, "");
            if !vocals.is_file() || !rest.is_file() {
                return fail("人声分离没做成，换一段短一点的试试");
            }
            let n = wav_frames(&input)?;
            fit_len(&vocals, n)?;
            fit_len(&rest, n)?;
            Ok((vocals.clone(), rest.clone()))
        })();
        let _ = std::fs::remove_file(&input);
        if done.is_err() {
            let _ = std::fs::remove_file(&vocals);
            let _ = std::fs::remove_file(&rest);
        }
        done
    }
}

fn wav_data(f: &mut std::fs::File) -> Result<(u64, u64, u64)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut head = [0u8; 12];
    f.read_exact(&mut head).ctx("wav 读不出来")?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return fail("不是 wav 文件");
    }
    let (mut at, mut block) = (12u64, 0u64);
    loop {
        let mut c = [0u8; 8];
        f.seek(SeekFrom::Start(at)).ctx("wav 读不出来")?;
        f.read_exact(&mut c).ctx("wav 里没有声音数据")?;
        let size = u32::from_le_bytes([c[4], c[5], c[6], c[7]]) as u64;
        if &c[0..4] == b"fmt " {
            let mut fmt = [0u8; 16];
            f.read_exact(&mut fmt).ctx("wav 格式段坏了")?;
            block = u16::from_le_bytes([fmt[12], fmt[13]]) as u64;
        } else if &c[0..4] == b"data" {
            if block == 0 {
                return fail("wav 格式段坏了");
            }
            return Ok((block, at + 8, size));
        }
        at += 8 + size + (size & 1);
    }
}

pub fn wav_frames(path: &Path) -> Result<u64> {
    let (block, _, size) = wav_data(&mut std::fs::File::open(path).ctx("wav 打不开")?)?;
    Ok(size / block)
}

pub fn fit_len(path: &Path, frames: u64) -> Result<()> {
    use std::io::{Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path).ctx("wav 打不开")?;
    let (block, start, size) = wav_data(&mut f)?;
    if f.metadata().ctx("wav 读不出来")?.len() < start + size {
        return fail("wav 不完整");
    }
    let bytes = frames * block;
    if bytes == size {
        return Ok(());
    }
    if bytes > u32::MAX as u64 - start {
        return fail("声音太长，wav 装不下");
    }
    f.set_len(start + bytes).ctx("wav 写不进（硬盘满了？）")?;
    f.seek(SeekFrom::Start(start - 4)).ctx("wav 写不进")?;
    f.write_all(&(bytes as u32).to_le_bytes()).ctx("wav 写不进")?;
    f.seek(SeekFrom::Start(4)).ctx("wav 写不进")?;
    f.write_all(&((start + bytes - 8) as u32).to_le_bytes()).ctx("wav 写不进")?;
    Ok(())
}

fn wait(cmd: &mut Command, what: &str, r: &Reporter) -> Result<()> {
    r.check()?;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().ctx(&format!("{what}：程序跑不起来"))?;
    let err = child.stderr.take();
    let tail = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = err {
            let _ = std::io::Read::read_to_string(&mut e, &mut s);
        }
        s
    });
    loop {
        if let Some(status) = child.try_wait().ctx(what)? {
            let msg = tail.join().unwrap_or_default();
            if status.success() {
                return Ok(());
            }
            let last = msg.trim().lines().last().unwrap_or("").to_string();
            return fail(format!("{what}：{}", if last.is_empty() { status.to_string() } else { last }));
        }
        if r.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(ErrorCode::Cancelled, "停下了，没有分离"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
