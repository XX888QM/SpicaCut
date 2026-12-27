
use asr::{Engine, Job, Local};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn first(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'))).unwrap_or(dir.into())
}

#[test]
#[ignore]
fn listen_stage_times() {
    let root = std::env::var_os("YUNXIN_SPEECH_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../语音识别"));
    let Ok(list) = std::env::var("YX_BENCH_WAVS") else { return eprintln!("没给 YX_BENCH_WAVS，跳过") };
    let runs: usize = std::env::var("YX_BENCH_RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let tmp = std::env::temp_dir().join(format!("yx-speed-asr-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut eng = Local::new(&first(&root.join("程序")).join("bin"), &asr::model_dir(&root), &root.join("有没有人说话/silero_vad.int8.onnx"), Some(&first(&root.join("对时间模型")))).unwrap();
    eng.temp = tmp.clone();
    if let Ok(t) = std::env::var("YX_BENCH_THREADS") {
        eng.threads = t.parse().unwrap();
    }
    for wav in list.split(',').filter(|s| !s.is_empty()) {
        let secs = asr::voice::read_wav(Path::new(wav)).unwrap().len() as f64 / 16000.0;
        for run in 0..runs {
            let marks: Arc<Mutex<Vec<(String, f64)>>> = Arc::default();
            let t0 = Instant::now();
            let m = marks.clone();
            let job = Job::with_progress(move |_, stage| {
                let mut l = m.lock().unwrap();
                if l.last().map(|x| x.0.as_str()) != Some(stage) {
                    l.push((stage.to_string(), t0.elapsed().as_secs_f64()));
                }
            });
            let chars = eng.transcribe(Path::new(wav), &job).unwrap();
            let total = t0.elapsed().as_secs_f64();
            let l = marks.lock().unwrap();
            let stages: Vec<serde_json::Value> = l.iter().enumerate().map(|(i, (s, at))| serde_json::json!({ "stage": s, "secs": l.get(i + 1).map_or(total, |n| n.1) - at })).collect();
            println!("{}", serde_json::json!({ "wav": wav, "audio": secs, "run": run, "total": total, "rtf": total / secs, "chars": chars.len(), "stages": stages }));
        }
    }
    std::fs::remove_dir_all(&tmp).unwrap();
}
