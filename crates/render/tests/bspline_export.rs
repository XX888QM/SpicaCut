
use serde_json::json;
use yunxin_core as core;
use yunxin_render::grading::Grading;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/ui/src/editor/props/bspline.fixture.json");

const CURVES: &[(&str, &[[f64; 2]])] = &[
    ("两个点", &[[0.0, 0.2], [1.0, 0.8]]),
    ("一个点，两头补上", &[[0.5, 0.65]]),
    ("S 形 5 点", &[[0.0, 0.0], [0.25, 0.18], [0.5, 0.5], [0.75, 0.82], [1.0, 1.0]]),
    ("S 形 4 点", &[[0.0, 0.05], [0.3, 0.2], [0.7, 0.85], [1.0, 0.95]]),
    ("压暗", &[[0.0, 0.0], [0.5, 0.3], [1.0, 1.0]]),
    ("中间一段平的", &[[0.0, 0.0], [0.2, 0.4], [0.4, 0.4], [0.6, 0.4], [1.0, 1.0]]),
    ("一串在一条直线上", &[[0.0, 0.0], [0.2, 0.3], [0.4, 0.6], [0.6, 0.9], [1.0, 1.0]]),
    ("很陡", &[[0.0, 0.0], [0.45, 0.02], [0.55, 0.98], [1.0, 1.0]]),
    ("先冲上去再平", &[[0.0, 0.0], [0.1, 0.6], [0.15, 0.62], [0.9, 0.65], [1.0, 1.0]]),
    ("两点挨得很近", &[[0.0, 0.0], [0.5, 0.3], [0.502, 0.7], [1.0, 1.0]]),
    ("挨得太近只留前一个", &[[0.0, 0.0], [0.5, 0.3], [0.5005, 0.9], [1.0, 1.0]]),
    ("乱序、出界、往下走", &[[0.7, 0.6], [0.3, 0.5], [1.2, 0.9], [-0.1, 0.1], [0.5, 0.4]]),
    ("小数多", &[[0.0, 0.1], [0.123456789, 0.387654321], [0.87654321, 0.912345678], [1.0, 1.0]]),
    ("直线，不改", &[[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]),
];

#[test]
fn fixture_is_current() {
    let xs: Vec<f64> = (0..=64).map(|k| k as f64 / 64.0).collect();
    let curves: Vec<_> = CURVES
        .iter()
        .map(|&(name, points)| {
            let mut v = core::Visual::default();
            v.curves.master = points.to_vec();
            let g = Grading::of(&v);
            let ys: Vec<f64> = xs.iter().map(|&x| g.as_ref().map_or(x, |g| g.apply_working([x; 3])[0])).collect();
            json!({ "name": name, "points": points, "ys": ys })
        })
        .collect();
    let now = serde_json::to_string_pretty(&json!({ "xs": xs, "curves": curves })).unwrap() + "\n";
    if std::env::var_os("UPDATE").is_some() {
        std::fs::write(FILE, &now).unwrap();
    }
    assert!(std::fs::read_to_string(FILE).unwrap_or_default() == now, "bspline.fixture.json 过期了，重新生成：cd crates/render && UPDATE=1 cargo test --test bspline_export");
}
