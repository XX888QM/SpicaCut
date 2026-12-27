use std::path::{Path, PathBuf};

pub fn seed(cache: &Path) {
    let root = PathBuf::from(std::env::var_os("YX_E2E_TALK_FIXTURES").expect("请用 YX_E2E_TALK_FIXTURES 指定与验收口播对应的识别结果目录"));
    std::fs::create_dir_all(cache).unwrap();
    for name in ["chars.json", "voice.bin", "levels.bin"] {
        let src = root.join(format!("验收口播.{name}"));
        std::fs::copy(&src, cache.join(name)).unwrap_or_else(|e| panic!("读取 {} 失败：{e}", src.display()));
    }
}
