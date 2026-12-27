
use asr::{Engine, Job, Local};
use std::path::{Path, PathBuf};

fn first(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir)
        .ok()
        .and_then(|d| d.flatten().map(|e| e.path()).find(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.')))
        .unwrap_or_else(|| dir.to_path_buf())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (wav, root) = (Path::new(&a[1]), Path::new(&a[2]));
    let mut eng = Local::new(
        &first(&root.join("程序")).join("bin"),
        &asr::model_dir(root),
        &root.join("有没有人说话/silero_vad.int8.onnx"),
        Some(&first(&root.join("对时间模型"))),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    if let Some(w) = a.get(3) {
        eng.hotwords = asr::text::hotwords(Path::new(w));
    }
    let job = Job::with_progress(|d, s| eprintln!("{:>3.0}% {s}", d * 100.0));
    let secs = asr::voice::read_wav(wav).map(|x| x.len() as f64 / 16000.0).unwrap_or(0.0);
    eprintln!("声音 {secs:.1} 秒，估计要 {} 秒", eng.estimate(secs));
    let t = std::time::Instant::now();
    let chars = eng.transcribe(wav, &job).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("用时 {:.2} 秒，{} 个字", t.elapsed().as_secs_f64(), chars.len());
    println!("{}", serde_json::json!({ "chars": chars }));
}
