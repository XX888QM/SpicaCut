use std::sync::Mutex;
use std::time::Duration;
use yunxin_ai::tts::*;
use yunxin_ai::{AiError, CancellationToken, ErrorKind};

fn tone(secs: f32) -> Vec<u8> {
    let n = (wav::RATE as f32 * secs) as usize;
    let mut x = vec![0.0f32; 2400];
    x.extend((0..n).map(|i| 0.3 * (i as f32 * 300.0 * std::f32::consts::TAU / wav::RATE as f32).sin()));
    x.extend(vec![0.0f32; 4800]);
    wav::encode(&x)
}

#[derive(Default)]
struct VoiceStub(Mutex<Vec<(String, String, f32)>>);

impl Tts for VoiceStub {
    fn engine(&self) -> &'static str {
        "local"
    }

    async fn voices(&self, _: &CancellationToken) -> Result<Vec<Voice>, AiError> {
        Ok(vec![])
    }

    async fn speak_one(&self, text: &str, voice: &str, speed: f32, _: &CancellationToken) -> Result<Vec<f32>, AiError> {
        self.0.lock().unwrap().push((text.into(), voice.into(), speed));
        if text.starts_with("坏") {
            return Err(AiError::new(ErrorKind::BadRequest, "invalid"));
        }
        Ok(wav::decode(&tone(0.4)).unwrap())
    }
}

fn req(text: &str) -> VoiceRequest {
    VoiceRequest { text: text.into(), retry_wait: Duration::from_millis(10), ..Default::default() }
}

fn quiet(_: TtsProgress) {}

#[tokio::test]
async fn 逐句配_接起来_给每句时间() {
    let tts = VoiceStub::default();
    let seen = Mutex::new(vec![]);
    let progress = |p: TtsProgress| seen.lock().unwrap().push(p.message);
    let r = VoiceRequest { voice: "local".into(), speed: 1.2, ..req("周末想出去玩，没车怎么办？来云鑫，一天398元。电话13800001111") };
    let s = tts.speak(&r, &progress, &CancellationToken::new()).await.unwrap();

    {
        let got = tts.0.lock().unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[1], ("来云鑫，一天三百九十八元。".into(), "local".into(), 1.2));
        assert_eq!(got[2].0, "电话幺三八零零零零幺幺幺幺");
    }

    assert_eq!(s.sentences.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["周末想出去玩，没车怎么办？", "来云鑫，一天398元。", "电话13800001111"]);
    assert_eq!(s.sentences[0].from, 0.0);
    for w in s.sentences.windows(2) {
        assert!((w[1].from - w[0].to - GAP).abs() < 0.002, "{w:?}");
    }
    assert!((s.sentences[0].to - s.sentences[0].from) < 0.75, "前后的静音掐掉了");
    assert!((s.seconds - s.sentences[2].to).abs() < 0.002);
    let pcm = wav::decode(&s.wav).unwrap();
    assert!((pcm.len() as f64 / wav::RATE as f64 - s.seconds).abs() < 0.002);
    assert!(s.cues.len() >= s.sentences.len());
    assert!(s.missed.is_empty());
    assert_eq!((s.engine.as_str(), s.voice.as_str()), ("local", "local"));
    assert_eq!(*seen.lock().unwrap(), ["第 1/3 句好了", "第 2/3 句好了", "第 3/3 句好了"]);
}

#[tokio::test]
async fn 部分失败保留已完成句子_取消不再合成() {
    let tts = VoiceStub::default();
    let cancel = CancellationToken::new();
    let s = tts.speak(&req("第一句。坏句子。第三句。"), &quiet, &cancel).await.unwrap();
    assert_eq!(s.sentences.len(), 1);
    assert_eq!(s.missed, [2, 3]);
    cancel.cancel();
    let err = tts.speak(&req("取消。"), &quiet, &cancel).await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
    assert_eq!(tts.0.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn 没字和太多句都说清楚() {
    let tts = VoiceStub::default();
    let e = tts.speak(&req("。。。"), &quiet, &CancellationToken::new()).await.unwrap_err();
    assert_eq!(e.message, "还没写要配音的文字");
    let e = tts.speak(&req(&"一句。".repeat(61)), &quiet, &CancellationToken::new()).await.unwrap_err();
    assert_eq!(e.message, "一次最多 60 句，现在有 61 句，分几次配吧");
}

#[tokio::test]
async fn 念的和显示的分开给() {
    let tts = VoiceStub::default();
    let r = VoiceRequest { lines: vec![Unit { say: "幺三八".into(), show: "138".into() }], read_numbers: false, ..req("") };
    let s = tts.speak(&r, &quiet, &CancellationToken::new()).await.unwrap();
    assert_eq!(tts.0.lock().unwrap()[0].0, "幺三八");
    assert_eq!(s.sentences[0].text, "138");
}

static SAY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn say_leftovers() -> usize {
    let prefix = format!("yunxin-say-{}-", std::process::id());
    std::fs::read_dir(std::env::temp_dir()).unwrap().filter(|f| f.as_ref().is_ok_and(|f| f.file_name().to_string_lossy().starts_with(&prefix))).count()
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn 电脑声音_真配一句_文件删掉() {
    let _one = SAY_LOCK.lock().await;
    let say = SayTts::new();
    let voices = say.voices(&CancellationToken::new()).await.unwrap();
    if voices.is_empty() {
        eprintln!("这台电脑没有中文声音，跳过");
        return;
    }
    if voices.iter().any(|v| v.id.starts_with("Tingting")) {
        assert!(voices[0].id.starts_with("Tingting"), "婷婷排第一");
        assert_eq!(voices[0].name, "电脑声音 婷婷（女）");
    }
    let s = say.speak(&VoiceRequest { voice: "Tingting".into(), ..req("你好，一天398元。") }, &quiet, &CancellationToken::new()).await.unwrap();
    assert!(s.seconds > 0.5, "{}", s.seconds);
    assert_eq!(s.sentences[0].text, "你好，一天398元。");
    assert_eq!(say_leftovers(), 0, "临时文件删掉了");
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn 本机合成失败就换电脑声音() {
    let _one = SAY_LOCK.lock().await;
    let say = SayTts::new();
    if say.voices(&CancellationToken::new()).await.unwrap().is_empty() {
        return;
    }
    let (s, note) = speak_or_say(&VoiceStub::default(), &say, &req("坏句子。"), &quiet, &CancellationToken::new()).await.unwrap();
    assert_eq!(s.engine, "say");
    assert!(note.is_some_and(|s| s.contains("这次是电脑自带的声音")));
    assert_eq!(say_leftovers(), 0);
}

fn assert_send<T: Send>(_: T) {}

#[allow(dead_code)]
fn 配音的_future_都是_send(s: &VoiceStub, say: &SayTts, r: &VoiceRequest, cancel: &CancellationToken) {
    assert_send(s.speak(r, &quiet, cancel));
    assert_send(say.speak(r, &quiet, cancel));
    assert_send(s.voices(cancel));
    assert_send(speak_or_say(s, say, r, &quiet, cancel));
}
