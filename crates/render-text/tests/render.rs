mod common;
use common::*;
use yunxin_render_text::presets::{caption_look, word_art, WORD_ART};
use yunxin_render_text::*;

fn line_texts(text: &str, lay: &Layout) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    lay.lines
        .iter()
        .map(|l| {
            let mut idx: Vec<usize> = lay.glyphs[l.glyphs.clone()].iter().map(|g| g.char_index).collect();
            idx.dedup();
            idx.iter().map(|&i| chars[i]).collect()
        })
        .collect()
}

#[test]
fn fonts_have_chinese_names() {
    let mut f = fonts();
    let fams = f.families();
    assert!(f.load_file("Cargo.toml").is_err());
    if !test_fonts::reference() {
        assert!(!fams.is_empty());
        for (family, display) in yunxin_render_text::fonts::CHINESE_NAMES {
            assert_eq!(f.display_name(family), *display);
        }
        for family in fams {
            assert_eq!(f.resolve(&family.family.to_lowercase()), Some(family.family));
        }
        return;
    }
    let names: Vec<&str> = fams.iter().map(|x| x.display.as_str()).collect();
    for want in ["思源黑体", "霞鹜文楷", "寒蝉半圆体", "站酷庆科黄油体", "霞鹜漫黑", "马善政楷书", "龙藏体", "得意黑", "站酷快乐体"] {
        assert!(names.contains(&want), "少了 {want}：{names:?}");
    }
    assert!(fams.iter().all(|x| x.bundled));
    assert_eq!(f.resolve("得意黑").as_deref(), Some("Smiley Sans"));
    assert_eq!(f.resolve("smiley sans").as_deref(), Some("Smiley Sans"));
    let noto = fams.iter().find(|x| x.family == "Noto Sans SC").unwrap();
    assert_eq!(noto.weights.len(), 9, "思源黑体是可变字体，100–900 都有");
}

#[test]
fn chinese_punctuation_never_starts_a_line() {
    let mut e = engine();
    let style = TextStyle { size: 40.0, ..TextStyle::default() };
    let text = "我们今天去看车，顺便聊聊价格。还有保险、保养和押金，都说清楚。";
    for w in [150.0, 200.0, 240.0, 290.0, 330.0, 410.0] {
        let lay = e.layout(text, &style, Fit { max: Some(w), balance: false });
        let lines = line_texts(text, &lay);
        assert!(lines.len() > 1);
        for l in &lines[1..] {
            let first = l.chars().next().unwrap();
            assert!(!"，。、".contains(first), "宽 {w} 时行首是标点：{lines:?}");
        }
        assert!(lay.width <= w + 0.5);
    }
}

#[test]
fn balanced_lines_are_even() {
    let mut e = engine();
    let style = TextStyle { size: 50.0, ..TextStyle::default() };
    let text = "这台车开了三年只跑了两万公里车况跟新车一样好";
    let plain = e.layout(text, &style, Fit { max: Some(900.0), balance: false });
    let even = e.layout(text, &style, Fit { max: Some(900.0), balance: true });
    assert_eq!(plain.lines.len(), even.lines.len());
    let spread = |l: &Layout| {
        let w: Vec<f32> = l.lines.iter().map(|x| x.w).collect();
        w.iter().cloned().fold(0.0, f32::max) - w.iter().cloned().fold(f32::MAX, f32::min)
    };
    assert!(spread(&even) < spread(&plain) / 2.0, "均衡后两行差 {} 原来 {}", spread(&even), spread(&plain));
    assert!(spread(&even) <= 2.5 * 50.0, "只在词边界断，最多差两个多字");
}

#[test]
fn spacing_height_and_align() {
    let mut e = engine();
    let s = TextStyle { size: 40.0, ..TextStyle::default() };
    let a = e.layout("一二三四", &s, Fit::default());
    let b = e.layout("一二三四", &TextStyle { letter_spacing: 0.5, ..s.clone() }, Fit::default());
    assert!((b.width - a.width - 3.0 * 20.0).abs() < 1.0, "字距：{} → {}", a.width, b.width);
    let c = e.layout("一\n二", &TextStyle { line_height: 2.0, ..s.clone() }, Fit::default());
    assert!((c.height - 160.0).abs() < 1.0);
    let r = e.layout("一二三\n四", &TextStyle { align: Align::Right, ..s.clone() }, Fit::default());
    assert!((r.lines[1].x + r.lines[1].w - r.width).abs() < 1.0);
    let m = e.layout("iPhone 15 只要 4999 元", &s, Fit::default());
    assert_eq!(m.lines.len(), 1);
    assert!(m.glyphs.iter().all(|g| g.id != 0), "有字没找到字形");
}

#[test]
fn vertical_columns_right_to_left() {
    let mut e = engine();
    let s = TextStyle { size: 40.0, vertical: true, ..TextStyle::default() };
    let lay = e.layout("春眠不觉晓，处处闻啼鸟。", &s, Fit { max: Some(240.0), balance: false });
    assert!(lay.vertical);
    assert!(lay.lines.len() >= 2);
    assert!(lay.lines[0].x > lay.lines[1].x, "第一列在右边");
    let col: Vec<&Glyph> = lay.glyphs[lay.lines[0].glyphs.clone()].iter().collect();
    assert!(col.windows(2).all(|w| w[1].y > w[0].y));
    for l in &lay.lines[1..] {
        let g = &lay.glyphs[l.glyphs.start];
        assert!(g.char_index != 5 && g.char_index != 11);
    }
}

#[test]
fn bold_italic_fall_back_to_fake() {
    let mut e = engine();
    let (regular, bold, sample) = if test_fonts::reference() {
        ("马善政楷书", "Noto Sans SC", "黑")
    } else {
        e.fonts.load_file("/System/Library/Fonts/STHeiti Light.ttc").unwrap();
        e.fonts.load_file("/System/Library/Fonts/Supplemental/Songti.ttc").unwrap();
        ("Heiti SC", "Songti SC", "山")
    };
    let s = TextStyle { families: vec![regular.into()], size: 40.0, weight: 800, italic: true, ..TextStyle::default() };
    let lay = e.layout("好", &s, Fit::default());
    assert!(lay.glyphs[0].fake_bold && lay.glyphs[0].fake_italic);
    let s = TextStyle { families: vec![bold.into()], size: 40.0, weight: 800, ..TextStyle::default() };
    assert!(!e.layout("好", &s, Fit::default()).glyphs[0].fake_bold);
    let thin = e.draw_text(sample, &TextStyle { size: 80.0, weight: 100, ..s.clone() }, Fit::default(), &[]);
    let fat = e.draw_text(sample, &TextStyle { size: 80.0, weight: 900, ..s }, Fit::default(), &[]);
    let ink = |p: &Pixmap| p.pixels().iter().map(|c| c.alpha() as u64).sum::<u64>();
    assert!(ink(&fat.image) > ink(&thin.image) * 2);
}

#[test]
fn color_emoji_when_system_has_one() {
    let path = "/System/Library/Fonts/Apple Color Emoji.ttc";
    if !std::path::Path::new(path).exists() {
        return;
    }
    let mut f = fonts();
    f.load_file(path).unwrap();
    let mut e = TextEngine::new(f);
    let d = e.draw_text("好车😀", &TextStyle { size: 60.0, ..TextStyle::default() }, Fit::default(), &[]);
    let colorful = d.image.pixels().iter().filter(|c| c.alpha() > 200 && (c.red() as i32 - c.blue() as i32).abs() > 60).count();
    assert!(colorful > 100, "emoji 应该是彩色的");
}

#[test]
fn per_char_animation_moves_glyphs_without_relayout() {
    let mut e = engine();
    let s = TextStyle { size: 60.0, ..TextStyle::default() };
    let p = e.prepare("逐字上浮", &s, Fit::default(), None);
    let a = anim::sample(&p.layout, &[(Phase::In, "rise:char", 0.3)]);
    let g = a.glyphs.unwrap();
    assert!(g[0].opacity > g[3].opacity);
    assert!(g[0].transform.ty.abs() < g[3].transform.ty.abs() || g[3].opacity == 0.0);
    let done = anim::sample(&p.layout, &[(Phase::In, "rise:char", 1.0)]).glyphs.unwrap();
    assert!(done.iter().all(|x| (x.opacity - 1.0).abs() < 1e-3 && x.transform.ty.abs() < 0.01));
    let tw = anim::sample(&p.layout, &[(Phase::In, "typewriter", 0.5)]).glyphs.unwrap();
    assert_eq!(tw.iter().filter(|x| x.opacity > 0.5).count(), 3);
    let whole = anim::sample(&p.layout, &[(Phase::In, "pop", 0.2)]);
    assert!(whole.glyphs.is_none() && whole.block.sx < 1.0);
    let d1 = e.draw(&p, Some(&g), &[]);
    let d2 = e.draw(&p, Some(&g), &[]);
    assert!(std::sync::Arc::ptr_eq(&d1.image, &d2.image));
}


#[test]
fn golden_vertical_caption_1080x1920() {
    let mut e = engine();
    let mut style = CaptionStyle { text: caption_look("outline").unwrap(), ..CaptionStyle::default() };
    style.text.size = 1080.0 * 0.052;
    let cue = Cue {
        text: "这台车开了三年只跑了两万公里，内饰跟新车一样干净。".into(),
        second: Some("Three years old, only 20,000 km, and the cabin is spotless.".into()),
        duration: 3_000_000,
        ..Cue::default()
    };
    let d = e.draw_caption(&Caption { cue: &cue, t: 1_000_000, style: &style, frame_w: 1080, anims: &[] });
    let mut f = frame(1080, 1920);
    place(&mut f, &d, 540.0, 960.0 + Place::Bottom.center_y(1080, 1920));
    golden("caption_1080x1920", &f);
}

#[test]
fn golden_word_art_title() {
    let mut e = engine();
    let mut f = frame(1080, 1920);
    let mut big = word_art("gold").unwrap();
    big.size = 150.0;
    let d = e.draw_text("星河租车", &big, Fit::default(), &[]);
    place(&mut f, &d, 540.0, 150.0);
    for (i, (id, name, _)) in WORD_ART.iter().enumerate() {
        let mut s = word_art(id).unwrap();
        s.size = 72.0;
        let d = e.draw_text(name, &s, Fit::default(), &[]);
        let (col, row) = (i % 2, i / 2);
        place(&mut f, &d, 280.0 + col as f32 * 520.0, 380.0 + row as f32 * 170.0);
    }
    golden("word_art", &f);
}

#[test]
fn golden_vertical_text() {
    let mut e = engine();
    let s = TextStyle {
        families: vec!["霞鹜文楷".into()],
        size: 90.0,
        vertical: true,
        letter_spacing: 0.08,
        line_height: 1.5,
        fill: Paint::Solid(Rgba::css("#fff6e0").unwrap()),
        strokes: vec![Stroke { color: Rgba::css("#3a2410").unwrap(), width: 0.05 }],
        shadows: vec![Shadow { color: Rgba::css("rgba(0,0,0,.5)").unwrap(), x: 0.03, y: 0.05, blur: 0.12 }],
        ..TextStyle::default()
    };
    let d = e.draw_text("春眠不觉晓，\n处处闻啼鸟。\n夜来风雨声，\n花落知多少。", &s, Fit::default(), &[]);
    let mut f = frame(1080, 1920);
    place(&mut f, &d, 540.0, 900.0);
    golden("vertical_text", &f);
}

#[test]
fn golden_karaoke_mid_word() {
    let mut e = engine();
    let mut style = CaptionStyle {
        text: caption_look("bold").unwrap(),
        highlight: Some(Rgba::css("#ffd400").unwrap()),
        ..CaptionStyle::default()
    };
    style.text.size = 64.0;
    let w = |t: &str, s: i64, e: i64| Word { text: t.into(), start: s * 1000, end: e * 1000 };
    let cue = Cue {
        text: "欢迎来到星河租车，今天看宝马".into(),
        words: vec![w("欢迎", 0, 400), w("来到", 400, 800), w("星河租车", 800, 1600), w("今天", 1800, 2200), w("看", 2200, 2400), w("宝马", 2400, 2800)],
        duration: 2_800_000,
        ..Cue::default()
    };
    let d = e.draw_caption(&Caption { cue: &cue, t: 1_100_000, style: &style, frame_w: 1080, anims: &[] });
    let fit = Fit { max: Some(1080.0 * style.max_width), balance: style.balance };
    let p = e.prepare(&cue.text, &style.text, fit, style.highlight);
    let states: Vec<_> = p.layout.glyphs.iter().map(|g| GlyphState {
        highlight: match g.char_index { 0..=4 => 1.0, 5 => 0.5, _ => 0.0 },
        ..GlyphState::default()
    }).collect();
    let clear = Mark { rect: Rect::from_xywh(0.0, 0.0, 4.0, 4.0).unwrap(), radius: 0.0, color: Rgba::CLEAR };
    let composite = e.draw(&p, Some(&states), &[clear]);
    assert_eq!(d.anchor, composite.anchor);
    assert!(d.image.data() == composite.image.data());
    let mut f = frame(1080, 600);
    place(&mut f, &d, 540.0, 300.0);
    golden("karaoke_mid_word", &f);
    for k in [Karaoke::Word, Karaoke::Box, Karaoke::Pop] {
        let st = CaptionStyle { karaoke: k, ..style.clone() };
        let d2 = e.draw_caption(&Caption { cue: &cue, t: 1_100_000, style: &st, frame_w: 1080, anims: &[] });
        assert!(d2.key != d.key);
    }
}

#[test]
fn crisp_at_4k() {
    let mut e = engine();
    let s = TextStyle { size: 3840.0 * 0.05, weight: 700, ..TextStyle::default() };
    let d = e.draw_text("清晰", &s, Fit::default(), &[]);
    let px = d.image.pixels();
    let solid = px.iter().filter(|c| c.alpha() == 255).count();
    let edge = px.iter().filter(|c| c.alpha() > 0 && c.alpha() < 255).count();
    assert!(edge > 0 && solid > edge * 4, "实心 {solid} 边缘 {edge}");
}


fn caption_lines(e: &mut TextEngine, text: &str) -> Vec<String> {
    let mut s = caption_look("outline").unwrap();
    s.size = 1080.0 * 0.052;
    let lay = e.layout(text, &s, Fit { max: Some(1080.0 * 0.84), balance: true });
    line_texts(text, &lay)
}

#[test]
fn caption_breaks_at_words_and_punctuation() {
    let mut e = engine();
    let l = caption_lines(&mut e, "这台车开了三年只跑了两万公里，内饰跟新车一样干净。");
    assert_eq!(l, ["这台车开了三年只跑了两万公里，", "内饰跟新车一样干净。"]);
    let l = caption_lines(&mut e, "我们的车都是准新车，里程不超过2万公里。");
    assert_eq!(l, ["我们的车都是准新车，", "里程不超过2万公里。"]);
    let l = caption_lines(&mut e, "取车的时候，记得先拍照还车之前，把油加满，这样就不会多花冤枉钱。");
    assert_eq!(l, ["取车的时候，记得先拍照", "还车之前，把油加满，", "这样就不会多花冤枉钱。"]);
    let l = caption_lines(&mut e, "一天只要99块，不对，一天只要88块，距离门店3.5 米，iPhone 15 Pro Max 用户也能扫码。");
    let joined = l.join("|");
    for whole in ["99块", "88块", "3.5 米", "iPhone"] {
        assert!(l.iter().any(|x| x.contains(whole)), "{whole} 被拆开了：{joined}");
    }
}

#[test]
fn golden_caption_line_breaks() {
    let mut e = engine();
    let mut style = CaptionStyle { text: caption_look("outline").unwrap(), ..CaptionStyle::default() };
    style.text.size = 1080.0 * 0.052;
    let mut f = frame(1080, 1920);
    let lines = [
        "这台车开了三年只跑了两万公里，内饰跟新车一样干净。",
        "我们的车都是准新车，里程不超过2万公里。",
        "取车的时候，记得先拍照还车之前，把油加满，这样就不会多花冤枉钱。",
    ];
    for (i, text) in lines.iter().enumerate() {
        let cue = Cue { text: text.to_string(), duration: 3_000_000, ..Cue::default() };
        let d = e.draw_caption(&Caption { cue: &cue, t: 0, style: &style, frame_w: 1080, anims: &[] });
        place(&mut f, &d, 540.0, 500.0 + i as f32 * 450.0);
    }
    golden("caption_line_breaks", &f);
}
