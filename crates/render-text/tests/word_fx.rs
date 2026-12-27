
mod common;
use common::*;
use yunxin_render_text::*;

fn cue() -> Cue {
    let w = |s: i64| Word { text: "好".into(), start: s * 1000, end: (s + 500) * 1000 };
    Cue { text: "好好好好".into(), words: vec![w(0), w(500), w(1000), w(1500)], duration: 2_000_000, ..Cue::default() }
}

const YELLOW: [u8; 3] = [0xff, 0xd4, 0x00];

#[derive(Debug, Default, Clone, Copy)]
struct Cell {
    ink: f32,
    yellow: usize,
    dark: usize,
    area: usize,
    cy: f32,
}

fn cells(e: &mut TextEngine, k: Karaoke, t_ms: i64) -> Vec<Cell> {
    let style = CaptionStyle {
        text: TextStyle { size: 64.0, ..TextStyle::default() },
        highlight: Some(Rgba([YELLOW[0], YELLOW[1], YELLOW[2], 255])),
        karaoke: k,
        ..CaptionStyle::default()
    };
    let c = cue();
    let d = e.draw_caption(&Caption { cue: &c, t: t_ms * 1000, style: &style, frame_w: 1080, anims: &[] });
    let fit = Fit { max: Some(1080.0 * style.max_width), balance: style.balance };
    let lay = e.layout(&c.text, &style.text, fit);
    let (ox, oy) = (d.anchor.0 - d.size.0 / 2.0, d.anchor.1 - d.size.1 / 2.0);
    let img = d.image.as_ref();
    let (w, h) = (img.width() as i32, img.height() as i32);
    lay.glyphs
        .iter()
        .map(|g| {
            let (x0, x1) = ((ox + g.x).floor() as i32, (ox + g.x + g.advance).ceil() as i32);
            let mut c = Cell::default();
            let mut wy = 0.0;
            for y in 0..h {
                for x in x0.max(0)..x1.min(w) {
                    let p = img.pixel(x as u32, y as u32).unwrap().demultiply();
                    let a = p.alpha() as f32 / 255.0;
                    if a < 0.02 {
                        continue;
                    }
                    c.ink += a;
                    wy += a * y as f32;
                    let rgb = [p.red(), p.green(), p.blue()];
                    if p.alpha() > 128 && rgb[0] as i32 - rgb[2] as i32 > 80 {
                        c.yellow += 1;
                    }
                    if p.alpha() > 128 && rgb.iter().all(|v| *v < 60) {
                        c.dark += 1;
                    }
                    c.area += 1;
                }
            }
            c.cy = if c.ink > 0.0 { wy / c.ink - oy } else { 0.0 };
            c
        })
        .collect()
}

const NOW: i64 = 1200;

#[test]
fn reveal_fade_rise_pop_blur_hide_what_is_not_said_yet() {
    let mut e = engine();
    for k in [Karaoke::Reveal, Karaoke::Fade, Karaoke::Rise, Karaoke::PopIn, Karaoke::Blur] {
        let c = cells(&mut e, k, NOW);
        assert!(c[3].ink < 0.01 * c[0].ink, "{k:?}：没念到的第 3 个应该看不见：{:?}", c[3]);
        assert!(c[0].ink > 200.0, "{k:?}：念过的第 0 个要在：{:?}", c[0]);
    }
}

#[test]
fn fade_is_half_way_on_the_word_just_said() {
    let mut e = engine();
    let c = cells(&mut e, Karaoke::Fade, NOW);
    let k = c[2].ink / c[0].ink;
    assert!((0.3..0.95).contains(&k), "刚念到 0.2 秒（淡入 0.35 秒）的第 2 个应该半透明，墨是第 0 个的 {k:.2}");
    let r = cells(&mut e, Karaoke::Reveal, NOW);
    assert!(r[2].ink / r[0].ink > 0.85, "显现：念到就整个出来");
}

#[test]
fn rise_comes_up_from_below() {
    let mut e = engine();
    let c = cells(&mut e, Karaoke::Rise, 1080);
    assert!(c[2].cy > c[0].cy + 4.0, "升起：刚念到的第 2 个还在下面（重心 {} 对 {}）", c[2].cy, c[0].cy);
    let later = cells(&mut e, Karaoke::Rise, 1900);
    assert!((later[2].cy - later[0].cy).abs() < 1.5, "升起完了回到同一行");
}

#[test]
fn pop_starts_small() {
    let mut e = engine();
    let early = cells(&mut e, Karaoke::PopIn, 1040);
    let late = cells(&mut e, Karaoke::PopIn, 1900);
    assert!(early[2].ink < 0.5 * late[2].ink, "弹出：刚念到时又小又淡（{} 对 {}）", early[2].ink, late[2].ink);
}

#[test]
fn blur_is_soft_then_sharp() {
    let mut e = engine();
    let now = cells(&mut e, Karaoke::Blur, 1150);
    let later = cells(&mut e, Karaoke::Blur, 1900);
    assert!(now[2].area > later[2].area * 5 / 4, "模糊：刚念到时字摊得开（{} 点对 {} 点）", now[2].area, later[2].area);
    let fade = cells(&mut e, Karaoke::Fade, 1150);
    assert!(now[2].area > fade[2].area, "模糊不只是淡：比同一时刻的淡入摊得开");
}

#[test]
fn color_lights_every_word_said() {
    let mut e = engine();
    let c = cells(&mut e, Karaoke::Color, NOW);
    assert!(c[0].yellow > 50 && c[2].yellow > 50, "变色：念过的都是高亮色");
    assert!(c[3].yellow == 0 && c[3].ink > 200.0, "变色：没念到的照常白字");
}

#[test]
fn grow_and_bump_flash_the_color_then_settle() {
    let mut e = engine();
    for k in [Karaoke::Grow, Karaoke::Bump] {
        let c = cells(&mut e, k, 1150);
        assert!(c[2].yellow > 20, "{k:?}：刚念到的字带着高亮色：{:?}", c[2]);
        assert!(c[0].yellow == 0, "{k:?}：念完一会儿的回到原色：{:?}", c[0]);
        assert!(c[3].ink > 200.0, "{k:?}：没念到的照常在");
    }
    let b = cells(&mut e, Karaoke::Bump, 1150);
    assert!(b[2].cy < b[0].cy - 2.0, "跳：刚念到的字在上面（{} 对 {}）", b[2].cy, b[0].cy);
}

#[test]
fn mark_paints_behind_and_fades() {
    let mut e = engine();
    let c = cells(&mut e, Karaoke::Mark, 1050);
    assert!(c[2].yellow > 400, "记号笔：刚念到的字后面一块高亮色：{:?}", c[2]);
    assert!(c[2].dark > 20, "记号笔：字是黑的：{:?}", c[2]);
    assert!(c[0].yellow == 0 && c[0].dark == 0, "记号笔：念完 0.6 秒后褪干净：{:?}", c[0]);
}

#[test]
fn underline_under_words_said() {
    let mut e = engine();
    let c = cells(&mut e, Karaoke::Underline, NOW);
    assert!(c[0].yellow > 20 && c[2].yellow > 20, "下划线：念过的字下面一条高亮色的线");
    assert!(c[3].yellow == 0, "下划线：没念到的没有");
    assert!(c[0].cy > cells(&mut e, Karaoke::Sung, 0)[0].cy, "线在字下面，重心往下");
}

#[test]
fn every_kind_draws_differently() {
    let mut e = engine();
    let style = |k| CaptionStyle { highlight: Some(Rgba([255, 212, 0, 255])), karaoke: k, ..CaptionStyle::default() };
    let c = cue();
    let mut seen = std::collections::HashMap::new();
    for k in Karaoke::ALL {
        let s = style(k);
        let d = e.draw_caption(&Caption { cue: &c, t: 1_100_000, style: &s, frame_w: 1080, anims: &[] });
        let bytes = d.image.data().to_vec();
        if let Some(other) = seen.insert(bytes, k) {
            panic!("{k:?} 跟 {other:?} 画得一模一样");
        }
    }
}
