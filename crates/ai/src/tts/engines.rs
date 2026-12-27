
use std::future::Future;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use super::{tts_error, wav, Tts, Voice};
use crate::error::{AiError, ErrorKind};

async fn guard<T>(cancel: &CancellationToken, wait: Duration, f: impl Future<Output = T>) -> Result<T, AiError> {
    tokio::select! {
        _ = cancel.cancelled() => Err(AiError::cancelled()),
        r = tokio::time::timeout(wait, f) => r.map_err(|_| tts_error(ErrorKind::Timeout, "配音等太久没回应，再试一次。", "tts timeout")),
    }
}

fn unreadable() -> AiError {
    tts_error(ErrorKind::BadResponse, "配出来的声音文件读不了，再试一次。", "wav unreadable")
}

pub fn tts_chars(text: &str) -> u64 {
    text.chars().map(|c| if ('\u{4e00}'..='\u{9fff}').contains(&c) { 2 } else { 1 }).sum()
}


const SAY: &str = "/usr/bin/say";
const SAY_NAMES: [(&str, &str); 9] = [("Tingting", "婷婷（女）"), ("Eddy", "Eddy（男）"), ("Flo", "Flo（女）"), ("Grandma", "奶奶"), ("Grandpa", "爷爷"), ("Reed", "Reed（男）"), ("Rocko", "Rocko（男）"), ("Sandy", "Sandy（女）"), ("Shelley", "Shelley（女）")];

#[derive(Debug, Default)]
pub struct SayTts {
    names: OnceLock<Vec<String>>,
}

impl SayTts {
    pub fn new() -> Self {
        Self::default()
    }

    async fn names(&self) -> Vec<String> {
        if let Some(n) = self.names.get() {
            return n.clone();
        }
        let out = tokio::process::Command::new(SAY).args(["-v", "?"]).stdin(Stdio::null()).stderr(Stdio::null()).output().await;
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let mut names: Vec<String> = vec![];
        for line in text.lines() {
            let Some((head, _)) = line.split_once('#') else { continue };
            let mut words: Vec<&str> = head.split_whitespace().collect();
            if words.pop() != Some("zh_CN") || words.is_empty() {
                continue;
            }
            let name = words.join(" ");
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.sort_by_key(|n| !n.starts_with("Tingting"));
        self.names.get_or_init(|| names).clone()
    }
}

fn short_name(full: &str) -> &str {
    full.split_whitespace().next().unwrap_or(full)
}

static SEQ: AtomicU64 = AtomicU64::new(0);

impl Tts for SayTts {
    fn engine(&self) -> &'static str {
        "say"
    }

    fn all_or_nothing(&self) -> bool {
        false
    }

    async fn voices(&self, _cancel: &CancellationToken) -> Result<Vec<Voice>, AiError> {
        Ok(self
            .names()
            .await
            .into_iter()
            .map(|full| {
                let short = short_name(&full);
                let shown = SAY_NAMES.iter().find(|(n, _)| *n == short).map_or(short, |(_, z)| z);
                let gender = if shown.contains('女') || shown == "奶奶" { Some("female".into()) } else if shown.contains('男') || shown == "爷爷" { Some("male".into()) } else { None };
                Voice { name: format!("电脑声音 {shown}"), gender, sample: None, engine: "say".into(), id: full }
            })
            .collect())
    }

    async fn speak_one(&self, text: &str, voice: &str, speed: f32, cancel: &CancellationToken) -> Result<Vec<f32>, AiError> {
        let names = self.names().await;
        let Some(name) = names.iter().find(|n| *n == voice).or_else(|| names.iter().find(|n| short_name(n) == voice)).or(names.first()) else {
            return Err(tts_error(ErrorKind::BadRequest, "电脑里没有中文声音：到“系统设置 → 辅助功能 → 朗读内容”下载一个", "no zh_CN voice"));
        };
        let file = std::env::temp_dir().join(format!("yunxin-say-{}-{}.wav", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        let mut cmd = tokio::process::Command::new(SAY);
        cmd.arg("-v").arg(name).arg("-o").arg(&file).args(["--file-format=WAVE", "--data-format=LEI16@24000"]);
        if speed != 1.0 {
            cmd.arg("-r").arg(format!("{}", (175.0 * speed.clamp(0.5, 2.0)).round()));
        }
        let run = async {
            let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true).spawn()?;
            if let Some(mut input) = child.stdin.take() {
                input.write_all(text.as_bytes()).await?;
            }
            child.wait_with_output().await
        };
        let got = guard(cancel, Duration::from_secs(60), run).await;
        let bytes = std::fs::read(&file);
        let _ = std::fs::remove_file(&file);
        let out = got?.map_err(|e| tts_error(ErrorKind::BadRequest, "电脑自带的配音用不了（这台电脑没有 say 命令）。", e.to_string()))?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr).chars().take(200).collect::<String>();
            return Err(tts_error(ErrorKind::Server, "电脑自带的配音没配成，再试一次。", why));
        }
        wav::decode(&bytes.map_err(|_| unreadable())?).ok_or_else(unreadable)
    }
}
