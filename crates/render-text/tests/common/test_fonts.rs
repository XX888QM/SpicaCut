#![allow(dead_code)]
use std::path::PathBuf;
use yunxin_render_text::FontLib;

pub fn dirs() -> Vec<PathBuf> {
    std::env::var_os("YUNXIN_FONTS").as_deref().into_iter().flat_map(std::env::split_paths).filter(|p| !p.as_os_str().is_empty()).collect()
}

pub fn find(names: &[&str]) -> Option<PathBuf> {
    dirs().iter().flat_map(|dir| names.iter().map(move |name| dir.join(name))).find(|p| p.is_file())
}

pub fn primary() -> PathBuf {
    std::env::var_os("YX_E2E_FONT")
        .map(PathBuf::from)
        .or_else(|| find(&["NotoSansSC.ttf"]))
        .unwrap_or_else(|| PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"))
}

pub fn alternate() -> PathBuf {
    let base = primary();
    [
        find(&["SmileySans.woff2", "SmileySans-Oblique.ttf"]),
        Some(PathBuf::from("/System/Library/Fonts/Supplemental/Songti.ttc")),
        Some(PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc")),
    ]
    .into_iter()
    .flatten()
    .find(|p| p != &base && p.is_file())
    .expect("请用 YUNXIN_FONTS 指定含得意黑的字体包目录")
}

pub fn reference() -> bool {
    std::env::var_os("YX_E2E_FONT").is_none()
        && find(&["NotoSansSC.ttf"]).is_some()
        && find(&["LXGWWenKaiLite-Medium.ttf"]).is_some()
        && find(&["SmileySans.woff2", "SmileySans-Oblique.ttf"]).is_some()
}

pub fn fonts() -> FontLib {
    let mut f = FontLib::new();
    if std::env::var_os("YX_E2E_FONT").is_some() || find(&["NotoSansSC.ttf"]).is_none() {
        f.load_file(primary()).expect("请用 YX_E2E_FONT 指定中文字体文件，或用 YUNXIN_FONTS 指定字体包目录");
    }
    for dir in dirs() {
        f.load_dir(dir, true);
    }
    f
}

pub fn system_fonts() -> FontLib {
    let mut f = fonts();
    f.load_system();
    f
}

pub fn assert_text_coverage(name: &str, width: u32, bg: &[u8], expected: &[u8], actual: &[u8]) {
    let covered = |image: &[u8]| {
        assert_eq!(image.len(), bg.len());
        let mut cells = std::collections::HashSet::new();
        let w = width as usize;
        for (i, (p, q)) in image.chunks_exact(4).zip(bg.chunks_exact(4)).enumerate() {
            if p.iter().zip(q).any(|(x, y)| x.abs_diff(*y) > 24) {
                cells.insert((i % w / 64, i / w / 64));
            }
        }
        cells
    };
    let (expected, actual) = (covered(expected), covered(actual));
    assert!(actual.intersection(&expected).count() * 3 > actual.union(&expected).count() * 2, "{name} 文字位置跟标准图不符");
}
