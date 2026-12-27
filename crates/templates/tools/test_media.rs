use std::path::{Path, PathBuf};
use std::process::Command;

pub fn app_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find(|p| p.ends_with("crates")).unwrap().join("../app")
}

pub fn photo(index: usize) -> PathBuf {
    let path = app_root().join(format!("ui/src/api/mock-media/t{}.jpg", 5 + index % 4));
    assert!(path.is_file(), "缺少测试图片 {}", path.display());
    path
}

pub fn reference(id: &str, cover: bool) -> PathBuf {
    let lib = std::env::var_os("YUNXIN_LIBRARY").map(PathBuf::from).unwrap_or_else(|| app_root().join("src-tauri/library"));
    let old = if cover { format!("templates/yx-{id}/poster.jpg") } else { format!("examples/templates/yx-{id}.mp4") };
    if lib.join(&old).is_file() {
        return lib.join(old);
    }
    lib.join(if cover { format!("thumbs/templates/{id}.jpg") } else { format!("templates/{id}.mp4") })
}

pub fn tone(ffmpeg: &Path, out: &Path, seconds: f64) {
    let status = Command::new(ffmpeg).args(["-nostdin", "-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:sample_rate=48000:duration={seconds}"))
        .arg(out).status().unwrap();
    assert!(status.success(), "无法生成测试音 {}", out.display());
}
