use crate::session::{oops, Reply, Session};
use serde_json::{json, Value};
use yunxin_ai::tts::{self, LocalTts, SayTts, Speech, Tts, TtsProgress, VoiceRequest};
use yunxin_ai::CancellationToken;
use yunxin_core::{secs, to_secs, Clip, CueInput, Error, ErrorCode, Id, Op, Reporter, Result, TrackKind, Us};

pub trait Speaker: Send + Sync {
    fn voices(&self) -> Result<Vec<Value>>;
    fn speak(&self, req: &VoiceRequest, r: &Reporter) -> Result<(Speech, Option<String>)>;
}

#[derive(Default)]
pub struct AiSpeaker {
    pub clone: Option<LocalTts>,
    pub say: SayTts,
}

impl AiSpeaker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_clone(mut self, clone: LocalTts) -> Self {
        self.clone = Some(clone);
        self
    }
}

fn ai_err(e: yunxin_ai::AiError) -> Error {
    if e.kind == yunxin_ai::ErrorKind::Cancelled {
        Error::new(ErrorCode::Cancelled, "已取消")
    } else {
        Error::new(ErrorCode::Io, e.message)
    }
}

fn block<T: Send>(r: &Reporter, f: impl FnOnce(CancellationToken) -> std::result::Result<T, yunxin_ai::AiError> + Send) -> Result<T> {
    let cancel = CancellationToken::new();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                if r.is_cancelled() {
                    cancel.cancel();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        let got = f(cancel.clone());
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        got
    })
    .map_err(ai_err)
}

fn rt() -> std::result::Result<tokio::runtime::Runtime, yunxin_ai::AiError> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| yunxin_ai::AiError::new(yunxin_ai::ErrorKind::Network, e.to_string()))
}

impl Speaker for AiSpeaker {
    fn voices(&self) -> Result<Vec<Value>> {
        let tag = |prefix: &str, list: Vec<tts::Voice>| list.into_iter().map(move |v| json!({ "id": format!("{prefix}{}", v.id), "name": v.name, "gender": v.gender, "sample": v.sample, "engine": v.engine })).collect::<Vec<_>>();
        let r = Reporter::silent();
        let mut out = Vec::new();
        let mut why = None;
        if let Some(t) = &self.clone {
            match block(&r, |c| rt()?.block_on(t.voices(&c))) {
                Ok(v) => out.extend(tag("lib:", v)),
                Err(e) => why = Some(e.message),
            }
        }
        out.extend(tag("say:", block(&r, |c| rt()?.block_on(self.say.voices(&c)))?));
        if let Some(w) = why {
            out.push(json!({ "id": "", "name": format!("真人声现在用不了：{w}。会先用电脑声音代替"), "engine": "" }));
        }
        Ok(out)
    }

    fn speak(&self, req: &VoiceRequest, r: &Reporter) -> Result<(Speech, Option<String>)> {
        let progress = |p: TtsProgress| r.report("AI 配音", p.done as u64, p.total as u64, &p.message);
        let (kind, voice) = req.voice.split_once(':').unwrap_or(("", req.voice.as_str()));
        let kind = kind.to_string();
        let req = VoiceRequest { voice: voice.to_string(), ..req.clone() };
        block(r, |c| {
            rt()?.block_on(async {
                match (kind.as_str(), &self.clone) {
                    ("say", ..) => self.say.speak(&req, &progress, &c).await.map(|s| (s, None)),
                    ("lib" | "", Some(t)) if kind == "lib" || req.voice.is_empty() => tts::speak_or_say(t, &self.say, &req, &progress, &c).await,
                    ("lib", None) => self.say.speak(&VoiceRequest { voice: String::new(), ..req.clone() }, &progress, &c).await.map(|s| (s, Some("这台电脑没设克隆声音，这次是电脑自带的声音".to_string()))),
                    ("", _) => self.say.speak(&req, &progress, &c).await.map(|s| (s, None)),
                    _ => self.say.speak(&VoiceRequest { voice: String::new(), ..req.clone() }, &progress, &c).await.map(|s| (s, Some("原来的声音不可用，这次是电脑自带的声音".to_string()))),
                }
            })
        })
    }
}

impl Session {
    fn speaker(&self) -> Result<&dyn Speaker> {
        self.speaker.as_deref().map(|s| s as &dyn Speaker).ok_or_else(|| oops("AI 配音还没设置好（软件里没有可用的声音来源）"))
    }

    pub fn make_voices(&self) -> Result<Reply> {
        let list = self.speaker()?.voices()?;
        let lines = list.iter().map(|v| format!("{}  {}", v["id"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or(""))).collect();
        Ok(Reply::new(lines, json!({ "voices": list })))
    }

    pub fn make_voice(&mut self, text: &str, voice: Option<&str>, at: Option<f64>, captions: bool, r: &Reporter) -> Result<Reply> {
        self.make_voice_with(text, voice, at, captions, false, r)
    }

    pub fn make_voice_with(&mut self, text: &str, voice: Option<&str>, at: Option<f64>, captions: bool, hold: bool, r: &Reporter) -> Result<Reply> {
        let start = match at {
            Some(s) if s >= 0.0 => Some(secs(s)),
            Some(_) => return Err(oops("at 要是片子里的秒数")),
            None => None,
        };
        let before = self.editor.depth();
        let got = self.voice_over(text, voice, start, captions, ("配音", "配音字幕"), if hold { Some(&[]) } else { None }, r);
        if got.is_err() {
            while self.editor.depth() > before {
                self.undo()?;
            }
            return got;
        }
        if self.editor.squash(before, "AI 配音") {
            self.autosave()?;
        }
        got
    }

    fn shots_from(&self, start: Us) -> Vec<Id> {
        let Some(main) = self.project().tracks.iter().find(|t| t.main) else { return vec![] };
        let after: Vec<Id> = main.clips.iter().filter(|c| c.end() > start).map(|c| c.id.clone()).collect();
        if after.is_empty() {
            main.clips.iter().max_by_key(|c| c.end()).map(|c| vec![c.id.clone()]).unwrap_or_default()
        } else {
            after
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn voice_over(&mut self, text: &str, voice: Option<&str>, start: Option<Us>, captions: bool, tracks: (&str, &str), fit: Option<&[Id]>, r: &Reporter) -> Result<Reply> {
        let n = tts::sentences(text).len();
        if n == 0 {
            return Err(oops("还没写要配音的文字"));
        }
        if n > tts::MAX_SENTENCES {
            return Err(oops(format!("一次最多 {} 句，现在有 {n} 句，分几次配吧", tts::MAX_SENTENCES)));
        }
        let req = VoiceRequest { text: text.into(), voice: voice.unwrap_or("").into(), ..Default::default() };
        let (speech, note) = self.speaker()?.speak(&req, r)?;
        let first: String = text.chars().filter(|c| c.is_alphanumeric()).take(8).collect();
        let rel = (1..).map(|k| format!("assets/云鑫/配音/{first}{}.wav", if k == 1 { String::new() } else { format!("-{k}") })).find(|x| !self.abs(x).exists()).unwrap_or_default();
        crate::session::write_atomic(&self.abs(&rel), &speech.wav)?;
        let source = self.source_of(&rel)?;
        let len = source.duration().ok_or_else(|| oops("配出来的声音打不开"))?;
        let start = start.unwrap_or_else(|| self.project().tracks.iter().filter(|t| t.kind != TrackKind::Caption).flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap_or(0));
        let fitted = match fit {
            Some([]) => self.fit_to_voice(&self.shots_from(start), start + len)?,
            Some(shots) => self.fit_to_voice(shots, start + len)?,
            None => None,
        };
        let p = self.project();
        let end = start + len;
        let free = |kind: TrackKind, name: &str| {
            p.tracks.iter().find(|t| t.kind == kind && t.name == name && !t.locked && t.clips.iter().all(|c| c.end() <= start || c.start >= end)).map(|t| t.id.clone())
        };
        let fresh = |base: &str| Id((1..).map(|k| format!("{base}{k}")).find(|x| !p.id_taken(x)).unwrap_or_default());
        let mut ops = Vec::new();
        let track = free(TrackKind::Audio, tracks.0).unwrap_or_else(|| {
            let id = fresh("dub");
            ops.push(Op::AddTrack { kind: TrackKind::Audio, at: Some(0), name: tracks.0.into(), id: Some(id.clone()) });
            id
        });
        let mut clip = Clip::new(Id::default(), source, start, 0, len);
        clip.name = format!("配音：{first}");
        ops.push(Op::AddClip { track, clip });
        let mut cues = 0;
        if captions {
            let cap = free(TrackKind::Caption, tracks.1).unwrap_or_else(|| {
                let id = fresh("dubcap");
                ops.push(Op::AddTrack { kind: TrackKind::Caption, at: None, name: tracks.1.into(), id: Some(id.clone()) });
                id
            });
            for c in &speech.cues {
                let (s, e) = (start + secs(c.from), (start + secs(c.to)).min(end));
                let shown = c.text.trim_end_matches(['。', '，', ',', '；', ';']).to_string();
                if e > s && shown.chars().any(char::is_alphanumeric) {
                    ops.push(Op::AddCue { track: cap.clone(), cue: CueInput { start: s, end: e, text: shown, ..Default::default() }, id: None });
                    cues += 1;
                }
            }
        }
        let notes: Vec<String> = ops.iter().map(|_| "AI 配音".to_string()).collect();
        self.apply_noted(&ops, &notes, "AI 配音")?;
        let mut out = vec![format!(
            "配好了：{} 句，{:.1} 秒，从第 {:.1} 秒开始{}",
            speech.sentences.len(),
            to_secs(len),
            to_secs(start),
            if cues > 0 { format!("，{cues} 条字幕") } else { String::new() }
        )];
        out.extend(fitted);
        if let Some(n) = &note {
            out.push(n.clone());
        }
        if !speech.missed.is_empty() {
            out.push(format!("第 {} 句没配出来，跳过了", speech.missed.iter().map(|k| k.to_string()).collect::<Vec<_>>().join("、")));
        }
        Ok(Reply::new(out, json!({ "file": rel, "start": to_secs(start), "seconds": to_secs(len), "cues": cues, "engine": speech.engine, "voice": speech.voice, "note": note })))
    }
}
