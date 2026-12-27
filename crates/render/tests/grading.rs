
use serde_json::Value;
use yunxin_core as core;
use yunxin_render::grading::{from_working, to_working, Grading};

fn refs() -> Value {
    serde_json::from_str(include_str!("golden/grade_refs.json")).unwrap()
}
fn rgb(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}
fn diff(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max)
}

#[test]
fn working_space_is_the_reference_one() {
    let r = refs();
    let (colors, working, shown) = (r["colors"].as_array().unwrap(), r["working"].as_array().unwrap(), r["shown"].as_array().unwrap());
    let (mut d_in, mut d_out) = (0.0f64, 0.0f64);
    for i in 0..colors.len() {
        d_in = d_in.max(diff(to_working(rgb(&colors[i])), rgb(&working[i])));
        d_out = d_out.max(diff(from_working(rgb(&working[i])), rgb(&shown[i])));
    }
    println!("进 ACEScct 最多差 {d_in:.2e}，回屏幕最多差 {d_out:.2e}");
    assert!(d_in < 1e-4 && d_out < 1e-4, "ACES 2.0 输出变换跟现版对不上：进 {d_in}、出 {d_out}");
}

#[test]
fn hsl_curves_wheels_match_the_reference() {
    let r = refs();
    let (colors, working) = (r["colors"].as_array().unwrap(), r["working"].as_array().unwrap());
    for c in r["cases"].as_array().unwrap() {
        let v: core::Visual = serde_json::from_value(c["visual"].clone()).unwrap();
        let g = Grading::of(&v).unwrap_or_else(|| panic!("{} 没烤出东西", c["name"]));
        let (mut d_op, mut d_all) = (0.0f64, 0.0f64);
        for i in 0..colors.len() {
            d_op = d_op.max(diff(g.apply_working(rgb(&working[i])), rgb(&c["working"][i])));
            let want = rgb(&c["out"][i]).map(|x| x.clamp(0.0, 1.0));
            d_all = d_all.max(diff(g.apply(rgb(&colors[i])), want));
        }
        println!("{}：ACEScct 里最多差 {d_op:.1e}，整条最多差 {:.2}/255", c["name"], d_all * 255.0);
        assert!(d_op < 2e-4 && d_all * 255.0 < 0.5, "{} 跟现版对不上：{d_op} / {}", c["name"], d_all * 255.0);
    }
}
