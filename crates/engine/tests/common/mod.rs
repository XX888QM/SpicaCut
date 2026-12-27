use std::path::PathBuf;

pub fn sample() -> PathBuf {
    let path = std::env::var_os("YX_E2E_SAMPLE")
        .or_else(|| std::env::var_os("YUNXIN_ASR_SAMPLE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/验收口播.mp4"));
    assert!(path.is_file(), "请用 YX_E2E_SAMPLE 指定验收口播视频，找不到 {}", path.display());
    path
}
