#![cfg(target_os = "macos")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yunxin_ai::tts::{wav, LocalTts, Tts, VoiceRequest};
use yunxin_ai::{CancellationToken, ErrorKind};

fn fake(name: &str) -> (PathBuf, LocalTts) {
    let root = std::env::temp_dir().join(format!("yx-index-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, lib) = (root.join("voice"), root.join("声音库"));
    std::fs::create_dir_all(home.join(".venv/bin")).unwrap();
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(home.join("voice.py"), "").unwrap();
    for f in ["G-知性干练女声-参考.wav", "老板.mp3", ".藏着.wav", "说明.txt"] {
        std::fs::write(lib.join(f), "").unwrap();
    }
    let tone: Vec<f32> = (0..19_200).map(|i| 0.3 * (i as f32 * 220.0 * std::f32::consts::TAU / 24_000.0).sin()).collect();
    std::fs::write(root.join("tone.wav"), wav::encode(&tone)).unwrap();
    let script = format!(
        r#"#!/bin/sh
log="{log}"
{{ echo "cwd=$(pwd)"; echo "env=$PYTHONPATH,$HF_HUB_OFFLINE,$TRANSFORMERS_OFFLINE"; echo "script=$1"; }} >> "$log"
out=$(plutil -extract out raw -o - "$2"); n=$(plutil -extract lines raw -o - "$2")
echo "ref=$(plutil -extract ref raw -o - "$2") n=$n seed=$(plutil -extract seed raw -o - "$2") seconds=$(plutil -extract seconds raw -o - "$2")" >> "$log"
echo "Loading checkpoints ..." >&2
echo "@@ready" >&2
i=0
while [ $i -lt $n ]; do
  line=$(plutil -extract lines.$i raw -o - "$2")
  case "$line" in
    *坏*) echo "@@fail $i 模拟没成" >&2 ;;
    *卡*) sleep 60 ;;
    *) cp "{tone}" "$out/$i.wav"; echo "@@ok $i 1" >&2 ;;
  esac
  i=$((i+1))
done
"#,
        log = root.join("calls.log").display(),
        tone = root.join("tone.wav").display()
    );
    let py = home.join(".venv/bin/python");
    std::fs::write(&py, script).unwrap();
    std::fs::set_permissions(&py, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    (root, LocalTts::new(home, lib))
}

fn log(root: &Path) -> String {
    std::fs::read_to_string(root.join("calls.log")).unwrap_or_default()
}

#[tokio::test]
async fn 声音库_一个文件一个声音() {
    let (root, tts) = fake("voices");
    let v = tts.voices(&CancellationToken::new()).await.unwrap();
    let got: Vec<(&str, &str)> = v.iter().map(|x| (x.id.as_str(), x.name.as_str())).collect();
    assert_eq!(got, [("G-知性干练女声-参考.wav", "G-知性干练女声（真人声）"), ("老板.mp3", "老板（真人声）")]);
    assert!(v.iter().all(|x| x.engine == "index"));
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn 照协议调_整段一次开模型_没成的句子跳过() {
    let (root, tts) = fake("speak");
    let said = std::sync::Mutex::new(Vec::<String>::new());
    let req = VoiceRequest { text: "第一句好了。第二句坏了。第三句也好了。".into(), voice: "老板.mp3".into(), ..Default::default() };
    let s = tts.speak(&req, &|p| said.lock().unwrap().push(p.message), &CancellationToken::new()).await.unwrap();
    assert_eq!((s.engine.as_str(), s.missed.as_slice(), s.sentences.len()), ("index", &[2usize][..], 2));
    assert!(s.seconds > 1.5 && s.seconds < 2.5, "两句 0.8 秒加句间空：{}", s.seconds);
    let l = log(&root);
    assert_eq!(l.matches("cwd=").count(), 1, "模型只开一次：{l}");
    assert!(l.contains(&format!("cwd={}", std::fs::canonicalize(&tts.home).unwrap().display())), "在本地程序文件夹里跑：{l}");
    assert!(l.contains("env=.,1,1"), "PYTHONPATH=. 不联网：{l}");
    assert!(l.contains("script=voice.py"), "使用指定目录下的脚本：{l}");
    assert!(l.contains(&format!("ref={}", tts.voices.join("老板.mp3").display())) && l.contains("n=3 seed=11 seconds=120"), "{l}");
    let said = said.into_inner().unwrap();
    assert!(said.iter().any(|m| m.contains("声音准备好了")) && said.iter().any(|m| m.contains("第 2 句没成：模拟没成")), "{said:?}");
    tts.speak(&VoiceRequest { text: "一句。".into(), ..Default::default() }, &|_| {}, &CancellationToken::new()).await.unwrap();
    assert!(log(&root).contains(&format!("ref={}", tts.voices.join("G-知性干练女声-参考.wav").display())));
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn 用不了的都说清楚() {
    let (root, mut tts) = fake("bad");
    let say = |t: &str| VoiceRequest { text: t.into(), voice: "老板.mp3".into(), ..Default::default() };
    let none = CancellationToken::new();
    let e = tts.speak(&say("就一句坏的。"), &|_| {}, &none).await.unwrap_err();
    assert!(e.message.contains("一句都没配成"), "{}", e.message);
    let e = tts.speak(&VoiceRequest { voice: "../别处.wav".into(), ..say("一句。") }, &|_| {}, &none).await.unwrap_err();
    assert!(e.message.contains("声音库里没有这个声音"), "{}", e.message);
    std::fs::remove_file(tts.home.join("voice.py")).unwrap();
    assert!(tts.voices(&none).await.unwrap_err().message.contains("voice.py"));
    let e = tts.speak(&say("一句。"), &|_| {}, &none).await.unwrap_err();
    assert!(e.message.contains("缺少 voice.py"), "{}", e.message);
    std::fs::write(tts.home.join("voice.py"), "").unwrap();
    tts.python = Some(root.join("没有这个程序"));
    assert!(tts.voices(&none).await.unwrap_err().message.contains("python"));
    let e = tts.speak(&say("一句。"), &|_| {}, &none).await.unwrap_err();
    assert!(e.message.contains("没找到克隆配音的工具") && e.kind == ErrorKind::BadRequest, "{}", e.message);
    assert_eq!(log(&root).matches("cwd=").count(), 1, "模型文件不全、程序没有时根本不开");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn 卡住了到点就停_叫停马上停() {
    let (root, mut tts) = fake("stuck");
    tts.patience = Duration::from_secs(1);
    let req = VoiceRequest { text: "这句卡住了。".into(), ..Default::default() };
    let t = Instant::now();
    let e = tts.speak(&req, &|_| {}, &CancellationToken::new()).await.unwrap_err();
    assert!(e.message.contains("等了 1 秒没动静"), "{}", e.message);
    assert!(t.elapsed() < Duration::from_secs(10), "没等那 60 秒：{:?}", t.elapsed());
    tts.patience = Duration::from_secs(60);
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        c2.cancel();
    });
    let t = Instant::now();
    let e = tts.speak(&req, &|_| {}, &cancel).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert!(t.elapsed() < Duration::from_secs(5));
    std::fs::remove_dir_all(root).unwrap();
}

fn assert_send<T: Send>(_: T) {}

#[allow(dead_code)]
fn 克隆配音的_future_都是_send(t: &LocalTts, r: &VoiceRequest, c: &CancellationToken) {
    let quiet = |_: yunxin_ai::tts::TtsProgress| {};
    assert_send(t.speak(r, &quiet, c));
    assert_send(t.voices(c));
    assert_send(t.speak_one("一句", "", 1.0, c));
}
