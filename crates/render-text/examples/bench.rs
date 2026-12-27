#[path = "../tests/common/test_fonts.rs"]
mod test_fonts;

use std::time::Instant;
use yunxin_render_text::presets::caption_look;
use yunxin_render_text::*;

fn main() {
    let f = test_fonts::fonts();
    let mut e = TextEngine::new(f);
    for (name, w) in [("1080x1920", 1080u32), ("2160x3840 (4K)", 2160)] {
        let mut style = CaptionStyle { text: caption_look("outline").unwrap(), highlight: Some(Rgba::css("#ffd400").unwrap()), ..CaptionStyle::default() };
        style.text.size = w as f32 * 0.052;
        let cue = Cue {
            text: "这台车开了三年只跑了两万公里，内饰跟新车一样干净。".into(),
            second: Some("Three years old, only 20,000 km, spotless inside.".into()),
            duration: 3_000_000,
            ..Cue::default()
        };
        let cap = |t| Caption { cue: &cue, t, style: &style, frame_w: w, anims: &[] };
        e.clear_cache();
        let t0 = Instant::now();
        e.draw_caption(&cap(0));
        let first = t0.elapsed();
        let t0 = Instant::now();
        let n = 1000;
        for _ in 0..n {
            std::hint::black_box(e.draw_caption(&cap(0)));
        }
        let cached = t0.elapsed() / n;
        let t0 = Instant::now();
        for i in 0..90 {
            std::hint::black_box(e.draw_caption(&cap(i * 33_333)));
        }
        let karaoke = t0.elapsed() / 90;
        let t0 = Instant::now();
        for i in 0..90 {
            std::hint::black_box(e.draw_caption(&cap(i * 33_333)));
        }
        let replay = t0.elapsed() / 90;
        println!("{name}: 第一次 {first:?}；缓存后每帧 {cached:?}；逐字高亮每帧 {karaoke:?}；重播每帧 {replay:?}");
    }
}
