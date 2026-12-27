
#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use std::path::{Path, PathBuf};
use yunxin_core::*;
use yunxin_migrate::convert::{convert, MediaInfo, Options};
use yunxin_migrate::film::parse_film;
use yunxin_render as gfx;

const W: u32 = 360;
const H: u32 = 640;

const KNOWN: &[&str] = &[];

fn import(name: &str, png: (u32, u32, &dyn Fn(u32, u32) -> [u8; 3]), img: &str) -> (Project, PathBuf) {
    let (w, h, f) = png;
    let px: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| f(x, y))).collect::<Vec<u8>>().chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    import_section(name, &format!(r#"<img id="p" src="assets/p.png#t=0,3" {img}>"#), Some((w as f64, h as f64)), &|dir| gfx::harness::write_png(&dir.join("assets/p.png"), w, h, &px).unwrap())
}

fn import_section(name: &str, section: &str, size: Option<(f64, f64)>, files: &dyn Fn(&Path)) -> (Project, PathBuf) {
    let dir = std::env::temp_dir().join(format!("yx-migrate-values-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    files(&dir);
    let html = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width={W}, height={H}"></head><body>
<section>{section}</section></body></html>"#
    );
    std::fs::write(dir.join("film.html"), &html).unwrap();
    let film = parse_film(&html);
    let opts = Options { draft_dir: dir.clone(), out_dir: dir.clone(), ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(10.0), size });
    (convert(&film, &opts, &mut probe).project, dir)
}

fn the_clip(p: &Project) -> &Clip {
    p.tracks.iter().flat_map(|t| &t.clips).next().expect("导进来有一段")
}

struct Painter {
    gpu: gfx::Gpu,
}
impl Painter {
    fn frame(&self, p: &Project, dir: &Path) -> Vec<u8> {
        let mut fonts = yunxin_render_text::FontLib::new();
        fonts.load_file(test_fonts::primary()).expect("读不到自带字体");
        let mut pr = gfx::ProjectRenderer::new(&self.gpu, fonts);
        let mut src = gfx::FileSources::new(dir);
        pr.render_at(p, 500_000, (W, H), &mut src).unwrap();
        pr.compositor().read_rgba().unwrap()
    }
}


const PATCHES: [[u8; 3]; 8] = [[200, 60, 40], [40, 160, 90], [50, 80, 200], [230, 200, 40], [128, 128, 128], [20, 20, 20], [240, 240, 240], [180, 100, 200]];

fn mat(m: [[f64; 3]; 3], c: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2])
}

fn css(f: &str, a: f64, c: [f64; 3]) -> [f64; 3] {
    let out = match f {
        "brightness" => c.map(|x| x * a),
        "contrast" => c.map(|x| (x - 0.5) * a + 0.5),
        "invert" => c.map(|x| x * (1.0 - a) + (1.0 - x) * a),
        "saturate" => mat([[0.213 + 0.787 * a, 0.715 - 0.715 * a, 0.072 - 0.072 * a], [0.213 - 0.213 * a, 0.715 + 0.285 * a, 0.072 - 0.072 * a], [0.213 - 0.213 * a, 0.715 - 0.715 * a, 0.072 + 0.928 * a]], c),
        "grayscale" => {
            let g = 1.0 - a;
            mat([[0.2126 + 0.7874 * g, 0.7152 - 0.7152 * g, 0.0722 - 0.0722 * g], [0.2126 - 0.2126 * g, 0.7152 + 0.2848 * g, 0.0722 - 0.0722 * g], [0.2126 - 0.2126 * g, 0.7152 - 0.7152 * g, 0.0722 + 0.9278 * g]], c)
        }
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
    };
    out.map(|x| x.clamp(0.0, 1.0))
}

#[test]
fn css_filter_colors_match_the_css_formulas() {
    let Ok(gpu) = gfx::Gpu::new() else { panic!("这台电脑开不了 GPU，比不了颜色") };
    let pt = Painter { gpu };
    let bands = |_: u32, y: u32| PATCHES[(y / 80) as usize];
    let (p, dir) = import("plain", (W, H, &bands), r#"style="left:0;top:0;width:360px;height:640px""#);
    let px = pt.frame(&p, &dir);
    let at = |px: &[u8], i: usize| -> [f64; 3] {
        let o = ((40 + 80 * i as u32) * W + W / 2) as usize * 4;
        [px[o] as f64, px[o + 1] as f64, px[o + 2] as f64]
    };
    for (i, c) in PATCHES.iter().enumerate() {
        let got = at(&px, i);
        let d = (0..3).map(|k| (got[k] - c[k] as f64).abs()).fold(0.0, f64::max);
        assert!(d <= 2.0, "不加滤镜第 {i} 块就差了 {d} 级（{got:?} 对 {c:?}），先查画面");
    }
    let _ = std::fs::remove_dir_all(&dir);

    let cases: [(&str, f64, &str); 12] = [
        ("brightness", 1.4, "brightness(1.4)"),
        ("brightness", 0.6, "brightness(60%)"),
        ("contrast", 1.5, "contrast(1.5)"),
        ("contrast", 0.6, "contrast(60%)"),
        ("saturate", 1.8, "saturate(1.8)"),
        ("saturate", 0.3, "saturate(30%)"),
        ("hue-rotate", 60.0, "hue-rotate(60deg)"),
        ("hue-rotate", -120.0, "hue-rotate(-120deg)"),
        ("grayscale", 0.7, "grayscale(0.7)"),
        ("grayscale", 1.0, "grayscale(100%)"),
        ("invert", 0.6, "invert(0.6)"),
        ("invert", 1.0, "invert(1)"),
    ];
    let (mut bad, mut known) = (Vec::new(), Vec::new());
    for (f, a, text) in cases {
        let (p, dir) = import(&text.replace(['(', ')', '%', '.'], "_"), (W, H, &bands), &format!(r#"style="left:0;top:0;width:360px;height:640px;filter:{text}""#));
        let px = pt.frame(&p, &dir);
        let mut worst = (0.0f64, 0usize, [0.0; 3], [0.0; 3]);
        for (i, c) in PATCHES.iter().enumerate() {
            let want = css(f, a, c.map(|x| x as f64 / 255.0)).map(|x| x * 255.0);
            let got = at(&px, i);
            let d = (0..3).map(|k| (got[k] - want[k]).abs()).fold(0.0, f64::max);
            if d > worst.0 {
                worst = (d, i, got, want);
            }
        }
        let line = format!("filter: {text} → 调节 {}：最差第 {} 块差 {:.0} 级（画出 {:?}，CSS 是 {:?}）", serde_json::to_string(&the_clip(&p).visual.adjust).unwrap(), worst.1, worst.0, worst.2.map(|x| x.round()), worst.3.map(|x| x.round()));
        judge(worst.0 <= 4.0, text, line, &mut bad, &mut known);
        let _ = std::fs::remove_dir_all(&dir);
    }
    report(&bad, &known);
}

fn judge(ok: bool, key: &str, line: String, bad: &mut Vec<String>, known: &mut Vec<String>) {
    match (ok, KNOWN.iter().any(|k| key.starts_with(k))) {
        (true, false) => println!("好 {line}"),
        (false, true) => known.push(line),
        (false, false) => bad.push(line),
        (true, true) => bad.push(format!("{line}：对上了，从 values.rs 的 KNOWN 里拿掉")),
    }
}

fn report(bad: &[String], known: &[String]) {
    for k in known {
        println!("已知没过 迁移 {k}");
    }
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}


fn box_of(px: &[u8], keep: impl Fn(&[u8]) -> bool) -> Option<(u32, u32, u32, u32)> {
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for y in 0..H {
        for x in 0..W {
            let o = ((y * W + x) * 4) as usize;
            if keep(&px[o..o + 4]) {
                let v = b.get_or_insert((x, y, x + 1, y + 1));
                *v = (v.0.min(x), v.1.min(y), v.2.max(x + 1), v.3.max(y + 1));
            }
        }
    }
    b
}

#[test]
fn css_box_and_opacity_land_where_css_puts_them() {
    let Ok(gpu) = gfx::Gpu::new() else { panic!("这台电脑开不了 GPU") };
    let pt = Painter { gpu };
    let red = |_: u32, _: u32| [255u8, 0, 0];
    let mut bad = Vec::new();
    for (style, want) in [
        ("left:40px;top:100px;width:200px;height:120px", (80, 100, 200, 220)),
        ("left:0;top:0;width:360px;height:640px", (0, 140, 360, 500)),
        ("left:40px;top:100px;width:200px;height:120px;object-fit:cover", (40, 100, 240, 220)),
        ("left:150px;top:300px;width:100px;height:100px;rotate:90deg", (150, 300, 250, 400)),
        ("left:40px;top:100px;width:200px;height:120px;rotate:90deg", (80, 100, 200, 220)),
        ("left:40px;top:100px;width:200px;height:120px;object-fit:cover;rotate:90deg", (80, 60, 200, 260)),
    ] {
        let (p, dir) = import("box", (100, 100, &red), &format!(r#"style="{style}""#));
        let got = box_of(&pt.frame(&p, &dir), |c| c[0] > 200 && c[1] < 60 && c[2] < 60);
        let ok = got.is_some_and(|g| [g.0.abs_diff(want.0), g.1.abs_diff(want.1), g.2.abs_diff(want.2), g.3.abs_diff(want.3)].iter().all(|d| *d <= 2));
        let line = format!("{style} → 变换 {}：画出来的框 {got:?}，CSS 是 {want:?}", serde_json::to_string(&the_clip(&p).visual.transform).unwrap());
        if ok { println!("好 {line}") } else { bad.push(line) }
        let _ = std::fs::remove_dir_all(&dir);
    }
    let (p, dir) = import("opacity", (100, 100, &red), r#"style="left:0;top:0;width:360px;height:640px;opacity:.5""#);
    let px = pt.frame(&p, &dir);
    let r = px[((320 * W + 180) * 4) as usize];
    let line = format!("opacity:.5 → {}：红是 {r}（CSS 是 128）", the_clip(&p).visual.opacity);
    if r.abs_diff(128) <= 3 { println!("好 {line}") } else { bad.push(line) }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}


#[test]
fn css_animation_translate_and_scale_land_where_css_puts_them() {
    let Ok(gpu) = gfx::Gpu::new() else { panic!("这台电脑开不了 GPU") };
    let pt = Painter { gpu };
    let (mut bad, mut known) = (Vec::new(), Vec::new());
    for (keys, want) in [
        ("from { translate: 0 0 } to { translate: 100px 50px }", (130, 125, 250, 245)),
        ("from { translate: 0 0 } to { translate: 20vw -10vh }", (116, 68, 236, 188)),
        ("from { translate: 0 } to { translate: -40px }", (60, 100, 180, 220)),
        ("from { scale: 1 } to { scale: 2 }", (50, 70, 230, 250)),
        ("from { scale: 1 1 } to { scale: 2 1 }", (50, 100, 230, 220)),
        ("from { scale: 100% } to { scale: 50% }", (95, 115, 185, 205)),
        ("from { translate: 0 0; scale: 1 } to { translate: 100px 0; scale: 2 }", (100, 70, 280, 250)),
    ] {
        let sec = format!(r#"<style>@keyframes mv {{ {keys} }}</style><img id="p" src="assets/p.png#t=0,3" style="left:40px;top:100px;width:200px;height:120px;animation: mv 1s linear both">"#);
        let (p, dir) = import_section("anim", &sec, Some((100.0, 100.0)), &|d| gfx::harness::write_png(&d.join("assets/p.png"), 100, 100, &[255u8, 0, 0, 255].repeat(100 * 100)).unwrap());
        let got = box_of(&pt.frame(&p, &dir), |c| c[0] > 200 && c[1] < 60 && c[2] < 60);
        let ok = got.is_some_and(|g| [g.0.abs_diff(want.0), g.1.abs_diff(want.1), g.2.abs_diff(want.2), g.3.abs_diff(want.3)].iter().all(|d| *d <= 2));
        let c = the_clip(&p);
        let ks: Vec<String> = [Prop::X, Prop::Y, Prop::ScaleX, Prop::ScaleY].iter().filter_map(|pr| c.keyframes.get(pr).map(|k| format!("{pr:?} {:?}", k.iter().map(|k| (k.at, (k.value * 1000.0).round() / 1000.0)).collect::<Vec<_>>()))).collect();
        judge(ok, keys, format!("动画 {keys} → 关键帧 {}：第 0.5 秒画出来的框 {got:?}，CSS 是 {want:?}", ks.join("；")), &mut bad, &mut known);
        let _ = std::fs::remove_dir_all(&dir);
    }
    report(&bad, &known);
}


fn pitches(px: &[u8]) -> (Option<u32>, Option<u32>) {
    let white = |x: u32, y: u32| px[((y * W + x) * 4 + 1) as usize] > 127;
    let row: Vec<bool> = (0..H).map(|y| (0..W).any(|x| white(x, y))).collect();
    let tops: Vec<u32> = (0..H).filter(|&y| row[y as usize] && (y == 0 || !row[y as usize - 1])).collect();
    let Some(&top) = tops.first() else { return (None, None) };
    let mid = (top + (top..H).find(|&y| !row[y as usize]).unwrap_or(H)) / 2;
    let starts: Vec<u32> = (0..W).filter(|&x| white(x, mid) && (x == 0 || !white(x - 1, mid))).collect();
    (starts.get(2).map(|s| s - starts[0]), tops.get(1).map(|t| t - top))
}

#[test]
fn text_style_matches_css_when_drawn() {
    let Ok(gpu) = gfx::Gpu::new() else { panic!("这台电脑开不了 GPU") };
    let pt = Painter { gpu };
    let (mut bad, mut known) = (Vec::new(), Vec::new());
    let font = r#"font: 700 80px/1.5 "Noto Sans SC", sans-serif"#;
    let px = "-webkit-text-stroke: 8px #f00; text-shadow: 12px 16px 4px #00f";
    let want = [80.0, 120.0, 4.0, 12.0, 16.0, 4.0];
    for (key, css) in [
        ("字幕 px", format!("{font}; color: #fff; {px}")),
        ("字幕 em", format!("{font}; color: #fff; -webkit-text-stroke: .1em #f00; text-shadow: .15em .2em .05em #00f")),
        ("字幕 描边阴影写在字号前面", format!("{px}; color: #fff; {font}")),
        ("字幕 行高写 px", format!(r#"font: 700 80px/120px "Noto Sans SC"; color: #fff; {px}"#)),
    ] {
        let vtt = format!("WEBVTT\n\nSTYLE\n::cue {{ {css} }}\n\nc1\n00:00:00.000 --> 00:00:03.000 line:50%\n口口\n口\n");
        let (p, dir) = import_section("cue", r#"<track kind="captions" src="c.vtt">"#, None, &|d| std::fs::write(d.join("c.vtt"), &vtt).unwrap());
        let t = &p.tracks.iter().find_map(|t| t.caption_style.as_ref()).expect("有字幕轨").text;
        let (s, k, sh) = (t.size, t.strokes.first(), t.shadows.first());
        let nums = [s, t.line_height * s, k.map_or(0.0, |k| k.width * s), sh.map_or(0.0, |h| h.x * s), sh.map_or(0.0, |h| h.y * s), sh.map_or(0.0, |h| h.blur * s)];
        let colors = t.fill == Paint::Solid(Color::WHITE) && t.strokes.len() == 1 && t.shadows.len() == 1 && k.is_some_and(|k| k.color.0 == [255, 0, 0, 255]) && sh.is_some_and(|h| h.color.0 == [0, 0, 255, 255]);
        let nums_ok = colors && nums.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.01);
        let px = pt.frame(&p, &dir);
        let d = |a: u32, b: u32| a as i64 - b as i64;
        let drawn = match (box_of(&px, |c| c[1] > 127), box_of(&px, |c| c[0] > 127), box_of(&px, |c| c[2] > 127 && c[0] <= 127)) {
            (Some(f), Some(o), Some(b)) => Some(([d(f.0, o.0), d(f.1, o.1), d(o.2, f.2), d(o.3, f.3)], [d(b.2, o.2), d(b.3, o.3)])),
            _ => None,
        };
        let (pitch, lines) = pitches(&px);
        let near = |got: Option<u32>, w: u32| got.is_some_and(|g| g.abs_diff(w) <= 1);
        let drawn_ok = drawn.is_some_and(|(side, off)| side.iter().all(|x| (x - 4).abs() <= 1) && (off[0] - 12).abs() <= 1 && (off[1] - 16).abs() <= 1) && near(pitch, 80) && near(lines, 120);
        let line = format!(
            "{key}（{css}）→ 字号 {s} 行高 {} 描边 {} 阴影 {}，折成 CSS 像素 {nums:.2?}（CSS 是 {want:?}）；画出来：描边往外（左上右下）、阴影偏（右下沿） {drawn:?}（CSS 4、(12, 16)），一行两字隔 {pitch:?}（CSS 80），两行隔 {lines:?}（CSS 120）",
            t.line_height,
            serde_json::to_string(&t.strokes).unwrap(),
            serde_json::to_string(&t.shadows).unwrap()
        );
        judge(nums_ok && drawn_ok, key, line, &mut bad, &mut known);
        let _ = std::fs::remove_dir_all(&dir);
    }
    let (p, dir) = import_section("text", r##"<iframe id="w" src="assets/saved/openfilm/text-1.html#t=0,3" overrides='[{"at":"h1","text":"口口","style":{"color":"#fff","fontSize":"80px"}}]'></iframe>"##, None, &|_| {});
    let Source::Text(t) = &the_clip(&p).source else { panic!("文字片段没带过来") };
    let (pitch, _) = pitches(&pt.frame(&p, &dir));
    let line = format!("文字片段 fontSize 80px → 字号 {}；画出来一行两字隔 {pitch:?}（CSS 80）", t.style.size);
    judge(t.style.size == 80.0 && pitch.is_some_and(|g| g.abs_diff(80) <= 1), "文字片段", line, &mut bad, &mut known);
    let _ = std::fs::remove_dir_all(&dir);
    report(&bad, &known);
}


fn effect<'a>(c: &'a Clip, name: &str) -> Option<&'a EffectRef> {
    c.visual.effects.iter().find(|e| e.name == name)
}

#[test]
fn written_mappings_keep_the_numbers() {
    let px = |_: u32, _: u32| [90u8, 90, 90];
    let (p, d) = import("blur", (W, H, &px), r#"style="left:0;top:0;width:360px;height:640px;filter:blur(8px)""#);
    assert_eq!((p.stage.width, p.stage.height), (W, H), "舞台就是现版的 viewport");
    assert_eq!(the_clip(&p).visual.adjust.blur, 8.0, "blur(8px) 在 {W} 宽的舞台上就是 8 舞台像素");
    let _ = std::fs::remove_dir_all(&d);
    let (p, d) = import("beauty", (W, H, &px), r#"style="--of-beauty-smooth: .45; --of-beauty-light: .3; --of-beauty-rosy: .5""#);
    let b = effect(the_clip(&p), "beauty").expect("美颜带过来了");
    assert_eq!((b.params.get("smooth"), b.params.get("whiten"), b.params.get("rosy"), b.params.get("sharpen")), (Some(&0.45), Some(&0.3), Some(&0.5), Some(&0.0)), "{b:?}");
    let _ = std::fs::remove_dir_all(&d);
    let (p, d) = import("chroma", (W, H, &px), r##"style="--of-cutout: 1; --of-cutout-mode: 3; --of-cutout-color: #3366cc; --of-cutout-key-tolerance: .5; --of-cutout-key-softness: .2; --of-cutout-despill: .7""##);
    let k = effect(the_clip(&p), "chroma_key").expect("绿幕带过来了");
    let want = [("color_rgb", 0x3366cc as f64), ("tolerance", 0.33), ("softness", 0.2), ("spill", 0.7)];
    for (key, v) in want {
        assert!(k.params.get(key).is_some_and(|x| (x - v).abs() < 1e-9), "chroma_key.{key} 要是 {v}：{k:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn speed_and_volume_keep_the_numbers() {
    let dir = std::env::temp_dir().join(format!("yx-migrate-values-{}-speed", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let html = r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=1080, height=1920"></head><body>
<section><video id="v" src="assets/a.mp4#t=1,5" speed="2" volume="0.5"></video><video id="m" src="assets/a.mp4#t=5,7" at="2" muted></video></section></body></html>"#;
    let film = parse_film(html);
    let opts = Options { draft_dir: dir.clone(), out_dir: dir.clone(), ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((1080.0, 1920.0)) });
    let p = convert(&film, &opts, &mut probe).project;
    let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
    let v = clips.iter().find(|c| c.src_in == 1_000_000).expect("倍速那段");
    assert_eq!(v.speed, Speed::Constant(2.0));
    assert_eq!((v.src_in, v.src_out, v.len()), (1_000_000, 5_000_000, 2_000_000));
    assert!((v.audio.volume - 0.5).abs() < 1e-9, "音量：{:?}", v.audio);
    let m = clips.iter().find(|c| c.src_in == 5_000_000).expect("静音那段");
    assert_eq!(m.audio.volume, 0.0, "muted 就是音量 0：{:?}", m.audio);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn out_of_range_font_weight_and_zero_size_are_clamped_on_import() {
    for (css, want) in [("1000", 900), ("1", 100), ("950", 900)] {
        for (n, rule) in [format!("font-weight: {css}; font-size: 0px"), format!("font: {css} 40px sans-serif")].iter().enumerate() {
            let section = format!(r#"<track kind="captions" src="assets/c.vtt"></section><section><iframe id="w" src="assets/saved/openfilm/text-1.html#t=0,2" overrides='[{{"at":"h1","text":"字","style":{{"fontWeight":"{css}","fontSize":"0px"}}}}]'></iframe>"#);
            let vtt = format!("WEBVTT\n\nSTYLE\n::cue {{ {rule}; }}\n\n00:00:00.000 --> 00:00:01.000\n字\n");
            let (p, dir) = import_section(&format!("weight-{css}-{n}"), &section, None, &|dir| std::fs::write(dir.join("assets/c.vtt"), &vtt).unwrap());
            let _ = std::fs::remove_dir_all(dir);
            let style = p.tracks.iter().find_map(|t| t.caption_style.as_ref()).expect("有字幕轨");
            assert_eq!(style.text.weight, want, "{rule}");
            assert!(style.text.size > 0.0, "{rule}");
            let text = p.tracks.iter().flat_map(|t| &t.clips).find_map(|c| match &c.source { Source::Text(t) => Some(t), _ => None }).expect("有文字片段");
            assert_eq!((text.style.weight, text.style.size), (want, TextStyle::default().size));
            Project::from_json(&p.to_json()).unwrap_or_else(|e| panic!("{}", e.message));
        }
    }
}
