
use asr::{Char, Engine, Error, Job, Local};
use std::path::{Path, PathBuf};
use std::process::Command;

fn first(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'))).unwrap_or(dir.into())
}

fn setup(name: &str, with_fa: bool) -> Option<(Local, PathBuf, PathBuf)> {
    let root = std::env::var_os("YUNXIN_SPEECH_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../语音识别"));
    let sample = std::env::var_os("YX_E2E_SAMPLE").or_else(|| std::env::var_os("YUNXIN_ASR_SAMPLE")).map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures/验收口播.mp4"));
    if !sample.exists() || !asr::model_dir(&root).exists() {
        eprintln!("没有模型或样片，跳过");
        return None;
    }
    let tmp = std::env::temp_dir().join(format!("yx-asr-it-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let wav = tmp.join("audio.wav");
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&sample).args(["-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"]).arg(&wav).status().unwrap().success();
    assert!(ok, "ffmpeg 转不了样片");
    let fa = first(&root.join("对时间模型"));
    let mut eng = Local::new(&first(&root.join("程序")).join("bin"), &asr::model_dir(&root), &root.join("有没有人说话/silero_vad.int8.onnx"), with_fa.then_some(fa.as_path())).unwrap();
    std::fs::write(tmp.join("w.json"), r#"{"星合租车":"星河租车","云新":"云鑫"}"#).unwrap();
    eng.hotwords = asr::text::hotwords(&tmp.join("w.json"));
    eng.temp = tmp.clone();
    Some((eng, wav, tmp))
}

fn reference() -> Vec<Char> {
    let path = std::env::var_os("YX_E2E_ASR_REFERENCE").map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/新版口播.现版.json"));
    let data = std::fs::read(path).expect("请用 YX_E2E_ASR_REFERENCE 指定与口播样片对应的参考 JSON");
    let v: serde_json::Value = serde_json::from_slice(&data).unwrap();
    serde_json::from_value(v["chars"].clone()).unwrap()
}

fn sane(chars: &[Char]) {
    assert!(chars.iter().enumerate().all(|(i, c)| c.2 > c.1 && (i == 0 || c.1 >= chars[i - 1].1)), "时间要往前走、每个字有长度");
}

#[test]
fn same_as_current_app() {
    let Some((eng, wav, tmp)) = setup("full", true) else { return };
    let t = std::time::Instant::now();
    let got = eng.transcribe(&wav, &Job::new()).unwrap();
    eprintln!("用时 {:.2} 秒", t.elapsed().as_secs_f64());
    let want = reference();
    assert_eq!(want.len(), 131, "验收口播的参考字数不符");
    assert_eq!(got.len(), want.len());
    for (i, (a, b)) in got.iter().zip(&want).enumerate() {
        assert!(a.0 == b.0 && a.3 == b.3, "第 {} 个字或标点与参考不符", i + 1);
    }
    let worst = got.iter().zip(&want).map(|(a, b)| (a.1 - b.1).abs().max((a.2 - b.2).abs())).fold(0.0, f64::max);
    eprintln!("跟现版最大差 {worst:.3} 秒");
    assert!(worst <= 0.05);
    sane(&got);
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 2);
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn without_aligner_still_times_every_char() {
    let Some((eng, wav, tmp)) = setup("nofa", false) else { return };
    let got = eng.transcribe(&wav, &Job::new()).unwrap();
    let want = reference();
    assert_eq!(got.len(), want.len());
    sane(&got);
    let off: Vec<f64> = got.iter().zip(&want).map(|(a, b)| (a.1 - b.1).abs()).collect();
    let mean = off.iter().sum::<f64>() / off.len() as f64;
    eprintln!("没对时间模型：平均差 {mean:.3} 秒，最大 {:.3}", off.iter().cloned().fold(0.0, f64::max));
    assert!(mean < 0.5);
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn cancel_kills_quickly() {
    let Some((eng, wav, tmp)) = setup("cancel", true) else { return };
    let job = Job::new();
    let stop = job.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(800));
        stop.cancel();
    });
    let t = std::time::Instant::now();
    assert_eq!(eng.transcribe(&wav, &job), Err(Error::Cancelled));
    assert!(t.elapsed().as_secs_f64() < 2.0, "叫停后要马上停");
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 2, "取消了临时文件也要删");
    std::fs::remove_dir_all(&tmp).unwrap();
}
