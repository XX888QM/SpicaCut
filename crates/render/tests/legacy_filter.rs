
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

const W: u32 = 360;
const H: u32 = 640;
const B: u32 = 20;

fn colors() -> Vec<[u8; 3]> {
    let mut v: Vec<[u8; 3]> = (0..216u32).map(|i| [(i % 6 * 51) as u8, (i / 6 % 6 * 51) as u8, (i / 36 * 51) as u8]).collect();
    v.extend([[200, 60, 40], [40, 160, 90], [50, 80, 200], [230, 200, 40], [128, 128, 128], [20, 20, 20], [240, 240, 240], [180, 100, 200]]);
    v.extend((0..=255).step_by(5).map(|g| [g as u8; 3]));
    v
}

fn mat(m: [[f64; 3]; 3], c: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2])
}

fn css(chain: &[(&str, f64)], mut c: [f64; 3]) -> [f64; 3] {
    for &(f, a) in chain {
        let g = 1.0 - a.min(1.0);
        c = match f {
            "brightness" => c.map(|x| x * a),
            "contrast" => c.map(|x| (x - 0.5) * a + 0.5),
            "saturate" => mat([[0.213 + 0.787 * a, 0.715 - 0.715 * a, 0.072 - 0.072 * a], [0.213 - 0.213 * a, 0.715 + 0.285 * a, 0.072 - 0.072 * a], [0.213 - 0.213 * a, 0.715 - 0.715 * a, 0.072 + 0.928 * a]], c),
            "sepia" => mat([[0.393 + 0.607 * g, 0.769 - 0.769 * g, 0.189 - 0.189 * g], [0.349 - 0.349 * g, 0.686 + 0.314 * g, 0.168 - 0.168 * g], [0.272 - 0.272 * g, 0.534 - 0.534 * g, 0.131 + 0.869 * g]], c),
            "hue-rotate" => {
                let (s, k) = a.to_radians().sin_cos();
                mat(
                    [
                        [0.213 + k * 0.787 - s * 0.213, 0.715 - k * 0.715 - s * 0.715, 0.072 - k * 0.072 + s * 0.928],
                        [0.213 - k * 0.213 + s * 0.143, 0.715 + k * 0.285 + s * 0.140, 0.072 - k * 0.072 - s * 0.283],
                        [0.213 - k * 0.213 - s * 0.787, 0.715 - k * 0.715 + s * 0.715, 0.072 + k * 0.928 + s * 0.072],
                    ],
                    c,
                )
            }
            _ => unreachable!(),
        }
        .map(|x| x.clamp(0.0, 1.0));
    }
    c
}

fn project(chain: &str) -> core::Project {
    let visual = if chain.is_empty() { String::new() } else { format!(r#","visual":{{"legacy_filter":{chain}}}"#) };
    let json = format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
          {{"id":"c","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"image","path":"cells.png"}}{visual}}}]}}]}}"##
    );
    core::Project::from_json(&json).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn legacy_css_chain_matches_css_within_3_levels() {
    let dir = std::env::temp_dir().join("yunxin-render-legacy");
    std::fs::create_dir_all(&dir).unwrap();
    let cs = colors();
    let img: Vec<u8> = (0..W * H).flat_map(|i| cs.get(((i / W / B) * (W / B) + i % W / B) as usize).copied().unwrap_or([0, 0, 0]).into_iter().chain([255])).collect();
    harness::write_png(&dir.join("cells.png"), W, H, &img).unwrap();
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(&dir);
    let mut draw = |r: &mut ProjectRenderer, p: &core::Project| {
        r.render_at(p, 0, (W, H), &mut src).unwrap();
        r.compositor().read_rgba().unwrap()
    };
    let cases: [&[(&str, f64)]; 8] = [
        &[("contrast", 1.5)],
        &[("contrast", 0.6)],
        &[("saturate", 1.8)],
        &[("saturate", 0.3)],
        &[("sepia", 0.8)],
        &[("brightness", 1.2), ("contrast", 1.5), ("saturate", 1.8)],
        &[("hue-rotate", 90.0), ("contrast", 1.5)],
        &[("contrast", 1.5), ("hue-rotate", 90.0)],
    ];
    let mut outs = Vec::new();
    for chain in cases {
        let px = draw(&mut r, &project(&serde_json::to_string(chain).unwrap()));
        let mut worst = 0.0f64;
        for (k, c) in cs.iter().enumerate() {
            let k = k as u32;
            let at = (((k / (W / B)) * B + B / 2) * W + (k % (W / B)) * B + B / 2) as usize * 4;
            let want = css(chain, c.map(|x| x as f64 / 255.0)).map(|x| x * 255.0);
            worst = (0..3).map(|i| (px[at + i] as f64 - want[i]).abs()).fold(worst, f64::max);
        }
        println!("{chain:?}：最差差 {worst:.1} 级");
        assert!(worst <= 3.0, "{chain:?} 跟 CSS 差 {worst:.1} 级");
        outs.push(px);
    }
    assert_ne!(outs[6], outs[7], "先后顺序应该算数");
    let plain = draw(&mut r, &project(""));
    r.set_compare(Some(Compare::All));
    assert_eq!(draw(&mut r, &project(r#"[["contrast",1.5],["saturate",1.8]]"#)), plain, "对比时还画了旧版滤镜");
}
