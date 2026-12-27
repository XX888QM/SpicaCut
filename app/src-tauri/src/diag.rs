
use crate::error::{CmdError, Res};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static FILE: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());
const MAX: u64 = 5 << 20;

pub fn init(data: &Path) {
    let dir = data.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if FILE.set(dir.join("app.log")).is_err() {
        return;
    }
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let p = info.payload();
        let msg = p
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let at = info
            .location()
            .map(|l| format!("（{}:{}）", l.file(), l.line()))
            .unwrap_or_default();
        let th = std::thread::current();
        line(
            "崩溃",
            &format!("线程 {}：{msg}{at}", th.name().unwrap_or("?")),
        );
        prev(info);
    }));
    line(
        "启动",
        &format!(
            "{} {}（{} {}）",
            crate::PRODUCT_NAME,
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
}

pub fn line(kind: &str, msg: &str) {
    let text = format!(
        "{} [{kind}] {msg}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f")
    );
    eprint!("{text}");
    let Some(f) = FILE.get() else { return };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(f).is_ok_and(|m| m.len() > MAX) {
        let _ = std::fs::rename(f, f.with_file_name("app.1.log"));
    }
    if let Ok(mut out) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(f)
    {
        let _ = out.write_all(text.as_bytes());
    }
}

pub fn pack(
    logs: &Path,
    out_dir: &Path,
    info: &Value,
    settings: &Value,
    secrets: &[String],
) -> Res<PathBuf> {
    let hide = |text: String| {
        secrets
            .iter()
            .filter(|s| s.len() >= 6)
            .fold(text, |t, s| t.replace(s.as_str(), "***"))
    };
    let mut settings = settings.clone();
    if let Some(ai) = settings.get_mut("ai").and_then(Value::as_object_mut) {
        ai.remove("keys");
        if let Some(Value::String(u)) = ai.get_mut("baseUrl") {
            u.truncate(u.find('?').unwrap_or(u.len()));
        }
    }
    let mut files: Vec<(String, String)> = vec![
        ("info.json".into(), serde_json::to_string_pretty(info)?),
        (
            "settings.json".into(),
            serde_json::to_string_pretty(&settings)?,
        ),
    ];
    let mut logs_in: Vec<PathBuf> = std::fs::read_dir(logs)
        .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    logs_in.retain(|p| p.extension().is_some_and(|e| e == "log"));
    logs_in.sort();
    for p in logs_in {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let bytes = std::fs::read(&p)?;
        files.push((
            format!("logs/{name}"),
            String::from_utf8_lossy(&bytes).into_owned(),
        ));
    }
    std::fs::create_dir_all(out_dir)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let out = crate::export::unique(out_dir.join(format!("{}诊断包-{stamp}.zip", crate::PRODUCT_NAME)));
    let zerr = |e: zip::result::ZipError| CmdError::new("io", format!("诊断包没打成：{e}"));
    let mut z = zip::ZipWriter::new(std::fs::File::create(&out)?);
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in files {
        z.start_file(name, opt).map_err(zerr)?;
        z.write_all(hide(text).as_bytes())?;
    }
    z.finish().map_err(zerr)?;
    line("诊断包", &out.display().to_string());
    Ok(out)
}
