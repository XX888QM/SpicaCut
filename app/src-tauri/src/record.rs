
use crate::error::{CmdError, Res};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use yunxin_core::Us;

pub type Sink = Box<dyn FnMut(&[f32]) + Send>;
pub type Stop = Box<dyn FnOnce() + Send>;
pub type Mic = Arc<dyn Fn(Sink) -> Result<(u32, Stop), String> + Send + Sync>;

pub fn cpal_mic() -> Mic {
    Arc::new(|mut sink: Sink| {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
            let open = || -> Result<(cpal::Stream, u32), String> {
                let dev = cpal::default_host()
                    .default_input_device()
                    .ok_or("这台电脑没找到麦克风")?;
                let cfg = dev
                    .default_input_config()
                    .map_err(|e| format!("麦克风打不开：{e}"))?;
                let (ch, rate) = (cfg.channels().max(1) as usize, cfg.sample_rate());
                let err = |e: cpal::Error| crate::diag::line("出错", &format!("录音出错：{e}"));
                let stream = match cfg.sample_format() {
                    cpal::SampleFormat::F32 => dev.build_input_stream::<f32, _, _>(
                        cfg.into(),
                        move |d: &[f32], _: &_| sink(&mono(d, ch, |v| v)),
                        err,
                        None,
                    ),
                    cpal::SampleFormat::I16 => dev.build_input_stream::<i16, _, _>(
                        cfg.into(),
                        move |d: &[i16], _: &_| sink(&mono(d, ch, |v| v as f32 / 32768.0)),
                        err,
                        None,
                    ),
                    f => return Err(format!("麦克风的格式 {f:?} 还不支持")),
                }
                .map_err(|e| format!("麦克风打不开（系统设置里给 {} 麦克风权限了吗）：{e}", crate::lang::product_name()))?;
                stream.play().map_err(|e| format!("麦克风开不了：{e}"))?;
                Ok((stream, rate))
            };
            match open() {
                Ok((stream, rate)) => {
                    let _ = ready_tx.send(Ok(rate));
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        });
        let rate = ready_rx
            .recv()
            .map_err(|_| "麦克风没打开".to_string())??;
        Ok((
            rate,
            Box::new(move || {
                let _ = stop_tx.send(());
            }) as Stop,
        ))
    })
}

pub fn fake_mic() -> Mic {
    Arc::new(|mut sink: Sink| {
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let o2 = on.clone();
        let mut next = std::time::Instant::now();
        let worker = std::thread::spawn(move || {
            let mut n = 0u64;
            while o2.load(std::sync::atomic::Ordering::Relaxed) {
                let block: Vec<f32> = (0..160)
                    .map(|i| ((n + i) as f32 * 440.0 * std::f32::consts::TAU / 16000.0).sin() * 0.5)
                    .collect();
                n += 160;
                sink(&block);
                next += std::time::Duration::from_millis(10);
                std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
            }
        });
        Ok((
            16000,
            Box::new(move || {
                on.store(false, std::sync::atomic::Ordering::Relaxed);
                let _ = worker.join();
            }) as Stop,
        ))
    })
}

pub fn default_mic() -> Mic {
    #[cfg(debug_assertions)]
    if std::env::var("YUNXIN_FAKE_MIC").is_ok_and(|v| v == "1") {
        return fake_mic();
    }
    cpal_mic()
}

fn mono<T: Copy>(d: &[T], ch: usize, f: impl Fn(T) -> f32) -> Vec<f32> {
    d.chunks(ch)
        .map(|c| c.iter().map(|v| f(*v)).sum::<f32>() / c.len() as f32)
        .collect()
}

pub fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 1 | (1 << 16), rate, rate * 2, 2 | (16 << 16)] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    b
}

struct Take {
    id: String,
    at: Us,
    path: PathBuf,
    approved: bool,
    rate: u32,
    buf: Arc<Mutex<Vec<f32>>>,
    stop: Stop,
}

pub struct Recorded {
    pub path: PathBuf,
    pub at: Us,
    pub len: Us,
}

pub struct Recorder {
    mic: Mic,
    cur: Mutex<Option<Take>>,
}

impl Recorder {
    pub fn new(mic: Mic) -> Recorder {
        Recorder {
            mic,
            cur: Mutex::new(None),
        }
    }

    pub fn start(&self, id: &str, dir: &Path, at: Us, path: Option<&str>) -> Res<PathBuf> {
        self.start_checked(id, dir, at, path, false)
    }

    pub fn start_checked(&self, id: &str, dir: &Path, at: Us, path: Option<&str>, approved: bool) -> Res<PathBuf> {
        let mut cur = self.cur.lock().unwrap_or_else(|e| e.into_inner());
        if cur.is_some() {
            return Err(CmdError::busy("正在录音，先停下"));
        }
        let (path, approved) = match path {
            Some(p) => {
                let raw = crate::export::out_path(Some(p), &["wav"], dir, "")?;
                if raw.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
                    return Err(CmdError::invalid("保存位置不能是符号链接"));
                }
                if approved {
                    (raw, true)
                } else {
                    (crate::export::unique(raw), false)
                }
            }
            None => {
                let name = format!("录音 {}", chrono::Local::now().format("%m-%d %H.%M.%S"));
                (crate::export::out_path(None, &["wav"], &dir.join("assets/录音"), &name)?, false)
            }
        };
        let buf: Arc<Mutex<Vec<f32>>> = Arc::default();
        let b2 = buf.clone();
        let (rate, stop) = (self.mic)(Box::new(move |s: &[f32]| {
            b2.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(s)
        }))
        .map_err(|m| CmdError::new("denied", m))?;
        *cur = Some(Take {
            id: id.into(),
            at: at.max(0),
            path: path.clone(),
            approved,
            rate: rate.max(1),
            buf,
            stop,
        });
        Ok(path)
    }

    pub fn stop(&self, id: &str) -> Res<Recorded> {
        let take = {
            let mut cur = self.cur.lock().unwrap_or_else(|e| e.into_inner());
            match cur.take() {
                Some(t) if t.id == id => t,
                other => {
                    *cur = other;
                    return Err(CmdError::invalid("这个草稿没在录音"));
                }
            }
        };
        (take.stop)();
        let samples = std::mem::take(&mut *take.buf.lock().unwrap_or_else(|e| e.into_inner()));
        if samples.len() < take.rate as usize / 10 {
            return Err(CmdError::invalid("没录到声音（不到 0.1 秒）"));
        }
        if take.path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(CmdError::invalid("保存位置不能是符号链接"));
        }
        let bytes = wav(&samples, take.rate);
        let path = if take.approved {
            crate::dirs::write_atomic(&take.path, &bytes)?;
            take.path
        } else {
            use std::io::Write;
            let parent = take.path.parent().unwrap_or_else(|| Path::new("."));
            std::fs::create_dir_all(parent)?;
            let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
            tmp.write_all(&bytes)?;
            tmp.as_file().sync_all()?;
            match tmp.persist_noclobber(&take.path) {
                Ok(_) => take.path,
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let next = crate::export::unique(take.path);
                    e.file.persist_noclobber(&next).map_err(|err| err.error)?;
                    next
                }
                Err(e) => return Err(e.error.into()),
            }
        };
        Ok(Recorded {
            path,
            at: take.at,
            len: (samples.len() as f64 * 1e6 / take.rate as f64).round() as Us,
        })
    }

    pub fn recording(&self) -> Option<String> {
        self.cur
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|t| t.id.clone())
    }
}

impl crate::App {
    pub fn record_start(&self, id: &str, path: Option<&str>) -> Res<String> {
        let dir = self.store.dir(id)?;
        self.sessions.project(id)?;
        let at = self
            .preview
            .get()
            .filter(|pv| pv.current().as_deref() == Some(id))
            .and_then(|pv| {
                let mut pos = None;
                pv.with(id, |p| pos = Some(p.status().pos)).ok()?;
                pos
            })
            .unwrap_or(0);
        let approved = path.is_some_and(|p| self.take_approved_save(Path::new(p)));
        Ok(self.recorder.start_checked(id, &dir, at, path, approved)?.display().to_string())
    }

    pub fn record_stop(&self, id: &str) -> Res<serde_json::Value> {
        let r = self.recorder.stop(id)?;
        let dir = self.store.dir(id)?;
        let p = self.sessions.project(id)?;
        let rel = r
            .path
            .strip_prefix(&dir)
            .map(|x| x.display().to_string())
            .unwrap_or_else(|_| r.path.display().to_string());
        let free = p.tracks.iter().find(|t| {
            t.kind == yunxin_core::TrackKind::Audio
                && t.name == "录音"
                && !t.locked
                && t.clips.iter().all(|c| c.end() <= r.at || c.start >= r.at + r.len)
        });
        let mut ops = Vec::new();
        let track = match free {
            Some(t) => t.id.0.clone(),
            None => {
                let tid = format!("rec{}", crate::dirs::now_ms());
                ops.push(serde_json::json!({ "op": "add_track", "kind": "audio", "name": "录音", "id": tid }));
                tid
            }
        };
        ops.push(serde_json::json!({ "op": "add_clip", "track": track, "clip": {
            "start": r.at, "src_in": 0, "src_out": r.len, "source": { "type": "audio", "path": rel, "duration": r.len } } }));
        let ops: Vec<yunxin_core::Op> = serde_json::from_value(serde_json::Value::Array(ops))?;
        let c = self.sessions.apply(id, &ops, crate::editor::By::Ui)?;
        let clip = c.created.last().cloned().unwrap_or_default();
        Ok(serde_json::json!({ "path": r.path.display().to_string(), "clip": clip }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::App;
    use serde_json::json;

    #[test]
    fn records_into_assets_at_the_playhead() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let mut app = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        app.recorder = Recorder::new(fake_mic());
        let id = app.store.create(Some("录音"), crate::new_project).unwrap().id;
        let dir = app.store.dir(&id).unwrap();

        let p = app.recorder.start(&id, &dir, 2_000_000, None).unwrap();
        assert!(p.starts_with(dir.join("assets/录音")) && p.extension().unwrap() == "wav");
        assert_eq!(app.recorder.start(&id, &dir, 0, None).unwrap_err().code, "busy");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let got = app.record_stop(&id).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert!(bytes.len() > 44 + 16000 / 10 * 2);

        let proj = app.sessions.project(&id).unwrap();
        let track = proj.tracks.iter().find(|t| t.name == "录音").unwrap();
        let clip = &track.clips[0];
        assert_eq!(json!(clip.id.0), got["clip"]);
        assert_eq!(clip.start, 2_000_000);
        assert!(matches!(&clip.source, yunxin_core::Source::Audio { path, .. } if path.starts_with("assets/录音/")));

        app.recorder.start(&id, &dir, 2_100_000, None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        app.record_stop(&id).unwrap();
        let proj = app.sessions.project(&id).unwrap();
        assert_eq!(proj.tracks.iter().filter(|t| t.name == "录音").count(), 2);
        assert_eq!(app.record_stop(&id).unwrap_err().code, "invalid");

        let existing = t.path().join("已有声音.wav");
        std::fs::write(&existing, b"keep-me").unwrap();
        let next = app.record_start(&id, existing.to_str()).unwrap();
        assert_ne!(Path::new(&next), existing);
        std::thread::sleep(std::time::Duration::from_millis(160));
        let stopped = app.record_stop(&id).unwrap();
        assert_eq!(std::fs::read(&existing).unwrap(), b"keep-me");
        assert!(Path::new(stopped["path"].as_str().unwrap()).is_file());
        #[cfg(unix)]
        {
            let link = t.path().join("软链录音.wav");
            std::os::unix::fs::symlink(&existing, &link).unwrap();
            assert_eq!(app.record_start(&id, link.to_str()).unwrap_err().code, "invalid");
        }
    }

    #[test]
    fn fake_input_does_not_add_sink_latency_to_each_block() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};
        let frames = Arc::new(AtomicUsize::new(0));
        let samples = frames.clone();
        let start = Instant::now();
        let (rate, stop) = fake_mic()(Box::new(move |block| {
            samples.fetch_add(block.len(), Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(6));
        })).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        stop();
        let recorded = frames.load(Ordering::Relaxed) as f64 / rate as f64;
        let elapsed = start.elapsed().as_secs_f64();
        assert!((recorded - elapsed).abs() < 0.08, "录到 {recorded}s，实际 {elapsed}s");
    }

    #[test]
    fn wav_header_is_right() {
        let w = wav(&[0.0, 1.0, -1.0], 48000);
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 48000);
        assert_eq!(i16::from_le_bytes([w[46], w[47]]), 32767);
    }
}
