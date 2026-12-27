use std::path::PathBuf;

pub fn fixture(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    if name == "real" {
        let dir = std::env::var_os("YX_E2E_DRAFT").map(PathBuf::from).unwrap_or_else(|| root.join(name));
        assert!(dir.join("film.html").is_file(), "请用 YX_E2E_DRAFT 指定包含 film.html 的验收口播旧草稿目录");
        return dir;
    }
    root.join(name)
}
