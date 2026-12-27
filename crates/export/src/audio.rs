
use crate::proc::run;
use crate::{ffmpeg, AudioProducer, ExportError, Reporter, Result, Tools};
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;

pub const SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Clone, PartialEq)]
pub struct AudioSettings {
    pub bitrate_kbps: u32,
    pub loudness: Option<f64>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        AudioSettings { bitrate_kbps: 192, loudness: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    Mp3,
    Wav,
    M4a,
}

fn write_pcm(producer: &mut dyn AudioProducer, samples: u64, loudness: Option<f64>, path: &Path, r: &Reporter, mixed: &mut u64) -> Result<()> {
    const BLOCK: u64 = 4800;
    let mut all = vec![0f32; samples as usize * 2];
    let blocks = samples.div_ceil(BLOCK);
    for (k, block) in all.chunks_mut(BLOCK as usize * 2).enumerate() {
        r.check()?;
        producer.read(k as u64 * BLOCK, block)?;
        if k as u64 >= *mixed {
            *mixed = k as u64 + 1;
            r.report("混音", *mixed, blocks, "");
        }
    }
    if let Some(target) = loudness {
        yunxin_audio::loudness::normalize(&mut all, 2, SAMPLE_RATE, target, -1.0);
    }
    let mut w = BufWriter::with_capacity(1 << 20, fs::File::create(path)?);
    for block in all.chunks(1 << 16) {
        w.write_all(&block.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
    }
    w.flush()?;
    Ok(())
}

const PCM_IN: [&str; 7] = ["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"];

fn encode_pcm(tools: &Tools, pcm: &Path, codec: &[String], format: &str, out: &Path) -> Result<()> {
    let tmp = pcm.with_extension("audio-part");
    let mut cmd = ffmpeg(tools);
    cmd.args(PCM_IN).arg(pcm);
    cmd.args(codec).args(["-ar", "48000", "-ac", "2", "-f", format]).arg(&tmp);
    run(cmd)?;
    fs::rename(&tmp, out)?;
    Ok(())
}

fn aac(settings: &AudioSettings, encoder: &str) -> Vec<String> {
    vec!["-c:a".into(), encoder.into(), "-b:a".into(), format!("{}k", settings.bitrate_kbps)]
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn encode_track(tools: &Tools, producer: &mut dyn AudioProducer, samples: u64, settings: &AudioSettings, out: &Path, opus: bool, r: &Reporter, mixed: &mut u64) -> Result<()> {
    let pcm = out.with_extension("f32");
    let (first, format) = if opus { (aac(settings, "libopus"), "webm") } else { (aac(settings, "aac_at"), "ipod") };
    let mut result = write_pcm(producer, samples, settings.loudness, &pcm, r, mixed).and_then(|_| encode_pcm(tools, &pcm, &first, format, out));
    if !opus && matches!(result, Err(ExportError::Ffmpeg(_))) {
        result = encode_pcm(tools, &pcm, &aac(settings, "aac"), "ipod", out);
    }
    let _ = fs::remove_file(&pcm);
    result
}

pub fn export_audio(tools: &Tools, producer: &mut dyn AudioProducer, samples: u64, format: AudioFormat, settings: &AudioSettings, out: &Path, r: &Reporter) -> Result<()> {
    if samples == 0 {
        return Err(ExportError::Invalid("声音时长是 0".into()));
    }
    crate::refuse_existing(out)?;
    let tmp = (0..1000).find_map(|i| {
        let dir = out.with_file_name(format!(".yx-audio-{}-{i}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => Some(Ok(dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
            Err(e) => Some(Err(e)),
        }
    }).ok_or_else(|| ExportError::Invalid("无法创建声音临时目录".into()))??;
    let encoded = tmp.join("audio");
    let result = if format == AudioFormat::M4a {
        encode_track(tools, producer, samples, settings, &encoded, false, r, &mut 0)
    } else {
        let pcm = tmp.join("audio.f32");
        let (codec, fmt): (Vec<String>, &str) = match format {
            AudioFormat::Mp3 => (vec!["-c:a".into(), "libmp3lame".into(), "-b:a".into(), format!("{}k", settings.bitrate_kbps)], "mp3"),
            _ => (vec!["-c:a".into(), "pcm_s16le".into()], "wav"),
        };
        write_pcm(producer, samples, settings.loudness, &pcm, r, &mut 0).and_then(|_| encode_pcm(tools, &pcm, &codec, fmt, &encoded))
    }.and_then(|_| crate::install_final(&encoded, out));
    let _ = fs::remove_dir_all(tmp);
    result
}
