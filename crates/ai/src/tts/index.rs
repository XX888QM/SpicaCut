
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use super::{make_voice, tts_error, units_of, wav, Speech, Tts, TtsProgress, Voice, VoiceRequest};
use crate::error::{AiError, ErrorKind};

const AUDIO: [&str; 4] = ["wav", "mp3", "m4a", "flac"];

static SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct LocalTts {
    pub home: PathBuf,
    pub voices: PathBuf,
    pub python: Option<PathBuf>,
    pub patience: Duration,
    pub seconds: u64,
    pub seed: u64,
}

impl LocalTts {
    pub fn new(home: impl Into<PathBuf>, voices: impl Into<PathBuf>) -> Self {
        Self { home: home.into(), voices: voices.into(), python: None, patience: Duration::from_secs(270), seconds: 120, seed: 11 }
    }

    fn python(&self) -> PathBuf {
        self.python.clone().unwrap_or_else(|| self.home.join(".venv/bin/python"))
    }

    pub fn validate(&self) -> Result<(), AiError> {
        if !self.home.is_absolute() || !self.voices.is_absolute() {
            return Err(tts_error(ErrorKind::BadRequest, "请选择配音程序和声音库的完整路径", "relative voice path"));
        }
        let python = self.python();
        if !python.is_file() {
            return Err(tts_error(ErrorKind::BadRequest, format!("本机没找到克隆配音的工具（{} 里没有 .venv/bin/python）", self.home.display()), "no python"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !python.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0) {
                return Err(tts_error(ErrorKind::BadRequest, "配音程序的 .venv/bin/python 没有执行权限", "python is not executable"));
            }
        }
        if !self.home.join("voice.py").is_file() {
            return Err(tts_error(ErrorKind::BadRequest, "本地配音程序目录里缺少 voice.py", "missing local script"));
        }
        if !self.voices.is_dir() {
            return Err(tts_error(ErrorKind::BadRequest, "本地声音库目录不存在，请重新选择", "missing voice library"));
        }
        Ok(())
    }

    fn library(&self) -> Result<Vec<String>, AiError> {
        let list = std::fs::read_dir(&self.voices).map_err(|e| tts_error(ErrorKind::BadRequest, format!("克隆声音的声音库文件夹打不开：{}", self.voices.display()), e.to_string()))?;
        let mut names: Vec<String> = list
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.') && Path::new(n).extension().is_some_and(|x| AUDIO.contains(&x.to_string_lossy().to_lowercase().as_str())))
            .collect();
        names.sort();
        Ok(names)
    }

    fn reference(&self, voice: &str) -> Result<PathBuf, AiError> {
        let lib = self.library()?;
        let name = if voice.is_empty() { lib.first().cloned() } else { lib.iter().find(|n| *n == voice).cloned() };
        let name = name.ok_or_else(|| tts_error(ErrorKind::BadRequest, if voice.is_empty() { "声音库里一个声音都没有".to_string() } else { format!("声音库里没有这个声音：{voice}") }, "no reference"))?;
        Ok(self.voices.join(name))
    }

    async fn ready(&self, reference: &Path) -> Result<(), AiError> {
        self.validate()?;
        let files = [self.home.join("voice.py"), reference.to_path_buf()];
        let mut cmd = tokio::process::Command::new("/bin/sh");
        cmd.args(["-c", r#"for f; do [ -f "$f" ] || exit 1; done"#, "sh"]).args(&files).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        match tokio::time::timeout(Duration::from_secs(5), cmd.status()).await {
            Err(_) => Err(tts_error(ErrorKind::Timeout, "NAS 没反应（配音模型在它上面）", "probe timeout")),
            Ok(Ok(s)) if s.success() => Ok(()),
            Ok(_) => Err(tts_error(ErrorKind::BadRequest, "本地配音程序里缺少 voice.py，或参考声音文件不可用", "missing local voice files")),
        }
    }

    async fn batch(&self, lines: &[String], voice: &str, progress: &(dyn Fn(TtsProgress) + Send + Sync), cancel: &CancellationToken) -> Result<(Vec<Option<Vec<f32>>>, String), AiError> {
        if cancel.is_cancelled() {
            return Err(AiError::cancelled());
        }
        let reference = self.reference(voice)?;
        self.ready(&reference).await?;
        let dir = std::env::temp_dir().join(format!("yunxin-index-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        let io = |e: std::io::Error| tts_error(ErrorKind::BadRequest, "克隆配音的临时文件写不了", e.to_string());
        std::fs::create_dir(&dir).map_err(io)?;
        let got = self.run(&dir, &reference, lines, progress, cancel).await;
        let out = got.map(|why| ((0..lines.len()).map(|i| std::fs::read(dir.join(format!("{i}.wav"))).ok().and_then(|b| wav::decode(&b))).collect(), why));
        let _ = std::fs::remove_dir_all(&dir);
        out
    }

    async fn run(&self, dir: &Path, reference: &Path, lines: &[String], progress: &(dyn Fn(TtsProgress) + Send + Sync), cancel: &CancellationToken) -> Result<String, AiError> {
        let io = |e: std::io::Error| tts_error(ErrorKind::BadRequest, "克隆配音的临时文件写不了", e.to_string());
        let job = dir.join("job.json");
        let task = json!({ "ref": reference, "out": dir, "lines": lines, "seconds": self.seconds, "seed": self.seed });
        std::fs::write(&job, task.to_string()).map_err(io)?;
        let total = lines.len();
        progress(TtsProgress { done: 0, total, message: "正在打开配音模型，大约半分钟".into() });
        let mut child = tokio::process::Command::new(self.python())
            .arg("voice.py")
            .arg(&job)
            .current_dir(&self.home)
            .envs([("PYTHONPATH", "."), ("HF_HUB_OFFLINE", "1"), ("TRANSFORMERS_OFFLINE", "1")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| tts_error(ErrorKind::BadRequest, "克隆配音的程序开不了", e.to_string()))?;
        let pid = child.id();
        let stop = || {
            if let Some(pid) = pid {
                let _ = std::process::Command::new("/bin/kill").args(["-KILL", &format!("-{pid}")]).stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
        };
        let mut err = BufReader::new(child.stderr.take().expect("stderr")).lines();
        let (mut done, mut last) = (0, String::new());
        let mut why = loop {
            let line = tokio::select! {
                _ = cancel.cancelled() => {
                    stop();
                    return Err(AiError::cancelled());
                }
                l = tokio::time::timeout(self.patience, async {
                    loop {
                        match err.next_line().await {
                            Ok(Some(l)) if l.trim_start().starts_with("@@") => return Some(l),
                            Ok(Some(l)) if !l.trim().is_empty() => last = l.trim().chars().take(200).collect(),
                            Ok(Some(_)) => {}
                            _ => return None,
                        }
                    }
                }) => l,
            };
            let Ok(line) = line else {
                stop();
                break format!("等了 {} 秒没动静（多半是 NAS 卡住了）", self.patience.as_secs());
            };
            let Some(line) = line else { break String::new() };
            let mut it = line.trim().trim_start_matches("@@").splitn(3, ' ');
            match (it.next(), it.next().and_then(|n| n.parse::<usize>().ok()), it.next().unwrap_or("")) {
                (Some("ready"), ..) => progress(TtsProgress { done, total, message: "声音准备好了，开始一句一句配".into() }),
                (Some("ok"), Some(i), secs) => {
                    done += 1;
                    progress(TtsProgress { done, total, message: format!("第 {}/{total} 句好了（{secs} 秒）", i + 1) });
                }
                (Some("fail"), Some(i), reason) => progress(TtsProgress { done, total, message: format!("第 {} 句没成：{reason}", i + 1) }),
                _ => {}
            }
        };
        let status = tokio::select! {
            _ = cancel.cancelled() => {
                stop();
                return Err(AiError::cancelled());
            }
            s = tokio::time::timeout(Duration::from_secs(10), child.wait()) => s,
        };
        match status {
            Ok(Ok(s)) if !s.success() && why.is_empty() => why = if last.is_empty() { format!("退出码 {}", s.code().unwrap_or(-1)) } else { last },
            Err(_) => stop(),
            _ => {}
        }
        Ok(why)
    }
}

struct Ready {
    lines: Vec<(String, Option<Vec<f32>>)>,
    why: String,
}

impl Tts for Ready {
    fn engine(&self) -> &'static str {
        "index"
    }
    fn all_or_nothing(&self) -> bool {
        false
    }
    async fn voices(&self, _: &CancellationToken) -> Result<Vec<Voice>, AiError> {
        Ok(vec![])
    }
    async fn speak_one(&self, text: &str, _: &str, _: f32, _: &CancellationToken) -> Result<Vec<f32>, AiError> {
        let why = if self.why.is_empty() { "没配出来" } else { &self.why };
        self.lines.iter().find(|(t, _)| t == text).and_then(|(_, x)| x.clone()).ok_or_else(|| tts_error(ErrorKind::BadRequest, why, "line failed"))
    }
}

impl Tts for LocalTts {
    fn engine(&self) -> &'static str {
        "index"
    }

    fn all_or_nothing(&self) -> bool {
        false
    }

    async fn voices(&self, cancel: &CancellationToken) -> Result<Vec<Voice>, AiError> {
        if cancel.is_cancelled() {
            return Err(AiError::cancelled());
        }
        self.validate()?;
        Ok(self
            .library()?
            .into_iter()
            .map(|f| {
                let stem = Path::new(&f).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| f.clone());
                Voice { name: format!("{}（真人声）", stem.trim_end_matches("-参考")), gender: None, sample: Some(self.voices.join(&f).to_string_lossy().into_owned()), engine: "index".into(), id: f }
            })
            .collect())
    }

    async fn speak_one(&self, text: &str, voice: &str, _speed: f32, cancel: &CancellationToken) -> Result<Vec<f32>, AiError> {
        let (mut got, why) = self.batch(&[text.to_string()], voice, &|_: TtsProgress| {}, cancel).await?;
        got.pop().flatten().ok_or_else(|| tts_error(ErrorKind::BadResponse, if why.is_empty() { "这句没配出来".to_string() } else { why }, "clone failed"))
    }

    async fn speak(&self, req: &VoiceRequest, progress: &(dyn Fn(TtsProgress) + Send + Sync), cancel: &CancellationToken) -> Result<Speech, AiError> {
        let says: Vec<String> = units_of(req).into_iter().map(|u| u.say).collect();
        if says.is_empty() || says.len() > super::MAX_SENTENCES {
            return make_voice(&Ready { lines: vec![], why: String::new() }, req, progress, cancel).await;
        }
        let (got, why) = self.batch(&says, &req.voice, progress, cancel).await?;
        if got.iter().all(Option::is_none) {
            return Err(tts_error(ErrorKind::BadResponse, format!("真人声一句都没配成{}", if why.is_empty() { String::new() } else { format!("（{why}）") }), "clone none"));
        }
        let ready = Ready { lines: says.into_iter().zip(got).collect(), why };
        make_voice(&ready, req, progress, cancel).await
    }
}
