
use serde_json::json;
use yunxin_core as core;
use yunxin_render::grading::Grading;
use yunxin_render::*;
use yunxin_render_text::FontLib;

fn visual(adjust: serde_json::Value) -> core::Visual {
    serde_json::from_value(json!({ "adjust": adjust })).unwrap()
}
fn grade(key: &str, v: f64) -> Grading {
    Grading::of(&visual(json!({ key: v }))).unwrap_or_else(|| panic!("{key} = {v} 没烤表"))
}
fn luma(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
fn chroma(c: [f64; 3]) -> f64 {
    c.iter().cloned().fold(f64::MIN, f64::max) - c.iter().cloned().fold(f64::MAX, f64::min)
}
fn grey(x: f64) -> [f64; 3] {
    [x; 3]
}

#[test]
fn zero_changes_nothing() {
    for k in ["whites", "blacks", "brilliance", "vibrance", "fade"] {
        assert!(Grading::of(&visual(json!({ k: 0.0 }))).is_none(), "{k} = 0 不该烤表");
    }
}

#[test]
fn whites_move_the_bright_end_more_than_the_middle() {
    let d = |g: &Grading, x: f64| luma(g.apply(grey(x))) - x;
    let up = grade("whites", 1.0);
    assert!(d(&up, 0.9) > 0.02, "白色 +1 近白没变亮：{}", d(&up, 0.9));
    assert!(d(&up, 0.9) > d(&up, 0.3) + 0.01, "白色 +1 近白 {} 没比暗处 {} 变得多", d(&up, 0.9), d(&up, 0.3));
    assert!(d(&up, 0.05).abs() < 0.01, "白色 +1 动了黑：{}", d(&up, 0.05));
    let down = grade("whites", -1.0);
    assert!(d(&down, 0.9) < -0.02, "白色 −1 近白没变暗：{}", d(&down, 0.9));
}

#[test]
fn blacks_move_the_dark_end_more_than_the_middle() {
    let d = |g: &Grading, x: f64| luma(g.apply(grey(x))) - x;
    let down = grade("blacks", -1.0);
    assert!(d(&down, 0.05) < -0.012, "黑色 −1 近黑没变暗：{}", d(&down, 0.05));
    assert!(d(&down, 0.05) < d(&down, 0.7) - 0.01, "黑色 −1 近黑 {} 没比亮处 {} 变得多", d(&down, 0.05), d(&down, 0.7));
    assert!(d(&down, 0.98).abs() < 0.01, "黑色 −1 动了白：{}", d(&down, 0.98));
    let up = grade("blacks", 1.0);
    assert!(d(&up, 0.05) > 0.025, "黑色 +1 近黑没提亮：{}", d(&up, 0.05));
}

#[test]
fn brilliance_moves_the_middle_and_keeps_the_ends() {
    let g = grade("brilliance", 1.0);
    let mid = luma(g.apply(grey(0.5))) - 0.5;
    assert!(mid > 0.02, "光感 +1 中灰没变亮：{mid}");
    assert!(luma(g.apply(grey(0.0))).abs() < 0.01, "光感动了黑");
    assert!((luma(g.apply(grey(1.0))) - 1.0).abs() < 0.01, "光感动了白");
    assert!(luma(grade("brilliance", -1.0).apply(grey(0.5))) < 0.48, "光感 −1 中灰没变暗");
    let both = Grading::of(&serde_json::from_value(json!({ "adjust": { "brilliance": 0.5 }, "wheels": { "midtones": { "level": 0.2 } } })).unwrap()).unwrap();
    assert!(luma(both.apply(grey(0.5))) > luma(grade("brilliance", 0.5).apply(grey(0.5))) + 0.005);
}

#[test]
fn vibrance_lifts_pale_colours_more_than_vivid_ones() {
    let (pale, vivid) = ([200.0 / 255.0, 165.0 / 255.0, 160.0 / 255.0], [220.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0]);
    let g = grade("vibrance", 1.0);
    let gain = |c: [f64; 3]| chroma(g.apply(c)) / chroma(c);
    assert!(gain(pale) > 1.05, "自然饱和度 +1 淡色没变艳：{}", gain(pale));
    assert!(gain(pale) > gain(vivid) + 0.03, "淡色 {} 没比艳色 {} 变得多", gain(pale), gain(vivid));
    let gr = g.apply(grey(0.5));
    assert!(chroma(gr) < 0.005, "灰变色了：{gr:?}");
    assert!(chroma(grade("vibrance", -1.0).apply(pale)) < chroma(pale) - 0.01, "自然饱和度 −1 没变淡");
}

#[test]
fn fade_lifts_black_dulls_white_and_drains_colour() {
    let g = grade("fade", 1.0);
    assert!(luma(g.apply(grey(0.0))) > 0.08, "褪色没提黑：{:?}", g.apply(grey(0.0)));
    assert!(luma(g.apply(grey(1.0))) < 0.97, "褪色没压白：{:?}", g.apply(grey(1.0)));
    let red = [220.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0];
    assert!(chroma(g.apply(red)) < chroma(red) - 0.05, "褪色颜色没变淡");
    let half = grade("fade", 0.5);
    assert!(luma(half.apply(grey(0.0))) < luma(g.apply(grey(0.0))));
}

#[test]
fn drawn_from_the_draft_like_the_cpu_says() {
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    for (k, v, colour) in [("whites", -1.0, [235u8, 215, 205]), ("blacks", 1.0, [20, 15, 12]), ("brilliance", 1.0, [120, 100, 90]), ("vibrance", 1.0, [200, 165, 160]), ("fade", 1.0, [200, 150, 120])] {
        let p = core::Project::from_json(
            &json!({ "version": 1, "stage": { "width": 16, "height": 16 }, "tracks": [{ "id": "t1", "kind": "video", "main": true, "clips": [
                { "id": "c", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "solid", "color": format!("#{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2]) },
                  "visual": { "adjust": { k: v } } }] }] })
            .to_string(),
        )
        .unwrap();
        r.render_at(&p, 0, (16, 16), &mut src).unwrap();
        let img = r.compositor().read_rgba().unwrap();
        let got = [img[(8 * 16 + 8) * 4], img[(8 * 16 + 8) * 4 + 1], img[(8 * 16 + 8) * 4 + 2]];
        let want = grade(k, v).apply(colour.map(|c| c as f64 / 255.0)).map(|x| (x * 255.0).round() as i32);
        let off = (0..3).map(|i| (got[i] as i32 - want[i]).abs()).max().unwrap();
        assert!(off <= 4, "{k} = {v}：画出 {got:?}，该是 {want:?}");
        assert!((0..3).any(|i| (got[i] as i32 - colour[i] as i32).abs() > 4), "{k} = {v}：画面没变 {got:?}");
    }
}


fn lum(c: [f64; 3]) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn clip_color(c: [f64; 3]) -> [f64; 3] {
    let l = lum(c);
    let (n, x) = (c.iter().cloned().fold(f64::MAX, f64::min), c.iter().cloned().fold(f64::MIN, f64::max));
    let mut o = c;
    if n < 0.0 {
        o = o.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 {
        o = o.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    o
}
fn set_lum(c: [f64; 3], l: f64) -> [f64; 3] {
    let d = l - lum(c);
    clip_color(c.map(|v| v + d))
}
fn set_sat(c: [f64; 3], s: f64) -> [f64; 3] {
    let (n, x) = (c.iter().cloned().fold(f64::MAX, f64::min), c.iter().cloned().fold(f64::MIN, f64::max));
    if x <= n {
        return [0.0; 3];
    }
    c.map(|v| (v - n) * s / (x - n))
}
fn sat(c: [f64; 3]) -> f64 {
    chroma(c)
}

#[test]
fn non_separable_blend_modes_follow_w3c() {
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(std::env::temp_dir());
    let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    let (base, top) = ([51u8, 153, 230], [204u8, 77, 51]);
    let (cb, cs) = (base.map(|v| v as f64 / 255.0), top.map(|v| v as f64 / 255.0));
    let cases: [(&str, [f64; 3]); 4] = [
        ("hue", set_lum(set_sat(cs, sat(cb)), lum(cb))),
        ("saturation", set_lum(set_sat(cb, sat(cs)), lum(cb))),
        ("color", set_lum(cs, lum(cb))),
        ("luminosity", set_lum(cb, lum(cs))),
    ];
    for (mode, want) in cases {
        let p = core::Project::from_json(
            &json!({ "version": 1, "stage": { "width": 16, "height": 16 }, "tracks": [
                { "id": "t1", "kind": "video", "main": true, "clips": [{ "id": "b", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "solid", "color": hex(base) } }] },
                { "id": "t2", "kind": "video", "clips": [{ "id": "s", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "solid", "color": hex(top) }, "visual": { "blend": mode } }] }] })
            .to_string(),
        )
        .unwrap();
        r.render_at(&p, 0, (16, 16), &mut src).unwrap();
        let img = r.compositor().read_rgba().unwrap();
        let got = [img[(8 * 16 + 8) * 4], img[(8 * 16 + 8) * 4 + 1], img[(8 * 16 + 8) * 4 + 2]];
        let want = want.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as i32);
        let off = (0..3).map(|i| (got[i] as i32 - want[i]).abs()).max().unwrap();
        assert!(off <= 2, "{mode}：画出 {got:?}，该是 {want:?}");
    }
    let (red, grey) = ([1.0, 0.0, 0.0], [0.5; 3]);
    let l = set_lum(red, lum(grey));
    assert!(l[0] > l[1] && (lum(l) - 0.5).abs() < 1e-9);
    assert!(set_lum(grey, lum(red)).iter().all(|v| (v - 0.3).abs() < 1e-9), "颜色模式：红底上的灰该是灰");
}
