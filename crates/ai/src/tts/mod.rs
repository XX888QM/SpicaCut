
mod engines;
mod index;
pub mod text;
pub mod wav;

use std::future::Future;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

pub use engines::{tts_chars, SayTts};
pub use index::LocalTts;
pub use text::{caption_lines, scripted, sentences, spoken, to_cn, Cue, Unit};

use crate::error::{AiError, ErrorKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<String>,
    pub engine: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TtsProgress {
    pub done: usize,
    pub total: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceRequest {
    pub text: String,
    pub lines: Vec<Unit>,
    pub voice: String,
    pub speed: f32,
    pub read_numbers: bool,
    #[serde(skip)]
    pub retry_wait: Duration,
}

impl Default for VoiceRequest {
    fn default() -> Self {
        Self { text: String::new(), lines: vec![], voice: String::new(), speed: 1.0, read_numbers: true, retry_wait: Duration::from_secs(5) }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub wav: Vec<u8>,
    pub seconds: f64,
    pub sentences: Vec<Cue>,
    pub cues: Vec<Cue>,
    pub missed: Vec<usize>,
    pub engine: String,
    pub voice: String,
}

pub const MAX_SENTENCES: usize = 60;
pub const GAP: f64 = 0.28;

pub trait Tts: Send + Sync {
    fn engine(&self) -> &'static str;

    fn voices(&self, cancel: &CancellationToken) -> impl Future<Output = Result<Vec<Voice>, AiError>> + Send;

    fn speak_one(&self, text: &str, voice: &str, speed: f32, cancel: &CancellationToken) -> impl Future<Output = Result<Vec<f32>, AiError>> + Send;

    fn all_or_nothing(&self) -> bool {
        true
    }

    fn speak(&self, req: &VoiceRequest, progress: &(dyn Fn(TtsProgress) + Send + Sync), cancel: &CancellationToken) -> impl Future<Output = Result<Speech, AiError>> + Send
    where
        Self: Sized,
    {
        make_voice(self, req, progress, cancel)
    }
}

pub(crate) fn tts_error(kind: ErrorKind, message: impl Into<String>, detail: impl Into<String>) -> AiError {
    let mut e = AiError::new(kind, detail);
    e.message = message.into();
    e
}

pub fn units_of(req: &VoiceRequest) -> Vec<Unit> {
    let mut units = if req.lines.is_empty() { sentences(&req.text).into_iter().map(|s| Unit { say: s.clone(), show: s }).collect() } else { scripted(&req.lines) };
    if req.read_numbers {
        for u in &mut units {
            u.say = spoken(&u.say);
        }
    }
    units
}

async fn one_with_retry<T: Tts>(tts: &T, text: &str, req: &VoiceRequest, cancel: &CancellationToken) -> Result<Vec<f32>, AiError> {
    let mut tries = 0;
    loop {
        match tts.speak_one(text, &req.voice, req.speed, cancel).await {
            Ok(x) => return Ok(x),
            Err(e) => {
                let most = match e.kind {
                    ErrorKind::RateLimit => 14,
                    ErrorKind::Server | ErrorKind::Network | ErrorKind::Timeout | ErrorKind::BadResponse => 1,
                    _ => 0,
                };
                if e.final_ || tries >= most {
                    return Err(e);
                }
                tries += 1;
                tokio::select! {
                    _ = cancel.cancelled() => return Err(AiError::cancelled()),
                    _ = tokio::time::sleep(e.retry_after.unwrap_or(req.retry_wait)) => {}
                }
            }
        }
    }
}

pub async fn make_voice<T: Tts>(tts: &T, req: &VoiceRequest, progress: &(dyn Fn(TtsProgress) + Send + Sync), cancel: &CancellationToken) -> Result<Speech, AiError> {
    let units = units_of(req);
    if units.is_empty() {
        return Err(tts_error(ErrorKind::BadRequest, "还没写要配音的文字", "empty"));
    }
    if units.len() > MAX_SENTENCES {
        return Err(tts_error(ErrorKind::BadRequest, format!("一次最多 {MAX_SENTENCES} 句，现在有 {} 句，分几次配吧", units.len()), "too many"));
    }
    let total = units.len();
    let rate = wav::RATE as f64;
    let mut all: Vec<f32> = vec![];
    let mut sentences = vec![];
    let mut missed = vec![];
    for (i, u) in units.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(AiError::cancelled());
        }
        let got = match one_with_retry(tts, &u.say, req, cancel).await {
            Ok(x) => wav::tidy(&x),
            Err(e) if e.kind == ErrorKind::Cancelled => return Err(e),
            Err(e) if tts.all_or_nothing() && i == 0 => {
                let message = format!("第 {} 句没配成：{}", i + 1, e.message);
                return Err(AiError { message, ..e });
            }
            Err(e) if tts.all_or_nothing() => {
                progress(TtsProgress { done: sentences.len(), total, message: format!("第 {} 句没配成：{}；前面配好的留着，后面的没配", i + 1, e.message) });
                missed.extend(i + 1..=total);
                break;
            }
            Err(_) => None,
        };
        let Some(x) = got else {
            missed.push(i + 1);
            continue;
        };
        if !all.is_empty() {
            all.extend(std::iter::repeat_n(0.0, (rate * GAP).round() as usize));
        }
        let from = all.len() as f64 / rate;
        all.extend_from_slice(&x);
        sentences.push(Cue { from: text::r3(from), to: text::r3(all.len() as f64 / rate), text: u.show.clone() });
        progress(TtsProgress { done: sentences.len(), total, message: format!("第 {}/{total} 句好了", sentences.len()) });
    }
    if all.is_empty() {
        return Err(tts_error(ErrorKind::BadResponse, "一句都没配出来，再试一次；还不行就换个声音", "nothing"));
    }
    let cues = sentences.iter().flat_map(caption_lines).collect();
    Ok(Speech { seconds: (all.len() as f64 / rate * 1000.0).floor() / 1000.0, wav: wav::encode(&all), sentences, cues, missed, engine: tts.engine().into(), voice: req.voice.clone() })
}

pub async fn speak_or_say<T: Tts>(primary: &T, say: &SayTts, req: &VoiceRequest, progress: &(dyn Fn(TtsProgress) + Send + Sync), cancel: &CancellationToken) -> Result<(Speech, Option<String>), AiError> {
    match primary.speak(req, progress, cancel).await {
        Ok(s) => Ok((s, None)),
        Err(e) if e.kind == ErrorKind::Cancelled => Err(e),
        Err(e) => {
            let note = format!("这次是电脑自带的声音，不是真人声：{}", e.message);
            let fallback = VoiceRequest { voice: String::new(), ..req.clone() };
            let s = say.speak(&fallback, progress, cancel).await?;
            Ok((s, Some(note)))
        }
    }
}
