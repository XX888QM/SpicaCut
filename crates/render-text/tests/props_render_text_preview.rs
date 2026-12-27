
mod common;
use common::*;
use yunxin_render_text::*;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() % 1_000_001) as f32 / 1_000_000.0 * (hi - lo)
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

const HAN: &[char] = &[
    '我', '们', '今', '天', '去', '看', '车', '顺', '便', '聊', '价', '格', '还', '有', '保', '险', '养', '和', '押', '金', '都', '说', '清', '楚', '这', '台', '开', '了',
    '三', '年', '只', '跑', '两', '万', '公', '里', '内', '饰', '跟', '新', '一', '样', '干', '净', '云', '鑫', '租', '元', '天', '好', '黑',
];
const CLOSE_PUNCT: &[char] = &['，', '。', '、', '！', '？', '；', '：', '）', '」', '》'];
const LATIN: &[&str] = &["iPhone", "SUV", "abc", "Hello", "WiFi", "4S", "ok"];

fn rand_text(r: &mut Rng, with_newline: bool) -> String {
    let n = r.range(1, 40);
    let mut s = String::new();
    let mut last_han = false;
    for _ in 0..n {
        match r.range(0, 9) {
            0..=5 => {
                s.push(*r.pick(HAN));
                last_han = true;
            }
            6 => {
                for _ in 0..r.range(1, 5) {
                    s.push(char::from(b'0' + r.range(0, 9) as u8));
                }
                last_han = false;
            }
            7 => {
                if last_han {
                    s.push(*r.pick(CLOSE_PUNCT));
                    last_han = false;
                }
            }
            8 => {
                s.push_str(*r.pick(LATIN));
                s.push(' ');
                last_han = false;
            }
            _ => {
                if with_newline && r.chance(50) && !s.ends_with('\n') && !s.is_empty() {
                    s.push('\n');
                    last_han = false;
                }
            }
        }
    }
    if s.trim().is_empty() {
        s = "好".into();
    }
    s
}

fn rand_style(r: &mut Rng) -> TextStyle {
    let fams: &[&[&str]] = &[&[], &["不存在的字体"], &["Noto Sans SC"], &["思源黑体"], &["霞鹜文楷"], &["得意黑"], &["Smiley Sans", "不存在的字体"]];
    TextStyle {
        families: r.pick(fams).iter().map(|s| s.to_string()).collect(),
        size: r.f(16.0, 90.0).round(),
        weight: *r.pick(&[300u16, 400, 500, 700, 900]),
        italic: r.chance(15),
        letter_spacing: *r.pick(&[0.0f32, 0.0, 0.05, 0.1, -0.03]),
        line_height: *r.pick(&[1.0f32, 1.2, 1.5, 2.0]),
        align: *r.pick(&[Align::Left, Align::Center, Align::Right]),
        ..TextStyle::default()
    }
}

fn adv_em(l: &Layout, size: f32) -> Vec<f32> {
    l.glyphs.iter().map(|g| g.advance / size).collect()
}

fn digits_case(fonts: &mut FontLib, r: &mut Rng, tag: &str, seed: u64) {
    let fams: &[&[&str]] = &[&[], &["不存在的字体"], &["Noto Sans SC"], &["思源黑体"], &["不存在的字体", "另一个没有的"]];
    let style = TextStyle { families: r.pick(fams).iter().map(|s| s.to_string()).collect(), size: *r.pick(&[20.0f32, 40.0, 64.0, 100.0]), ..TextStyle::default() };
    let mut text = String::new();
    let mut kinds = Vec::new();
    for _ in 0..r.range(2, 8) {
        text.push(*r.pick(&['价', '格', '元', '天', '车', '租', '万', '里']));
        kinds.push(true);
        for _ in 0..r.range(1, 5) {
            text.push(char::from(b'0' + r.range(0, 9) as u8));
            kinds.push(false);
        }
    }
    let lay = layout::layout(fonts, &text, &style, Fit::default());
    assert_eq!(lay.glyphs.len(), kinds.len(), "{tag} seed {seed}: {text:?} 字形数不对");
    let adv = adv_em(&lay, style.size);
    for ((a, han), g) in adv.iter().zip(&kinds).zip(&lay.glyphs) {
        if *han {
            assert!((0.95..=1.05).contains(a), "{tag} seed {seed}: {text:?} families={:?} 汉字宽 {a:.2} 格", style.families);
        } else {
            assert!((0.4..=0.7).contains(a), "{tag} seed {seed}: {text:?} families={:?} 数字宽 {a:.2} 格", style.families);
        }
        assert_ne!(g.id, 0, "{tag} seed {seed}: {text:?} 有字没找到字形");
    }
    assert!(lay.glyphs.iter().all(|g| g.font == lay.glyphs[0].font), "{tag} seed {seed}: {text:?} families={:?} 一句话混了几种字体", style.families);
}

#[test]
fn b010_digits_proportional_and_han_full_width_for_any_font_chain() {
    let st = TextStyle { families: vec!["不存在的字体".into()], size: 64.0, ..TextStyle::default() };
    let mut f = fonts();
    let lay = layout::layout(&mut f, "价格398元/天", &st, Fit::default());
    let adv = adv_em(&lay, 64.0);
    assert!((0.4..=0.7).contains(&adv[2]) && (0.95..=1.05).contains(&adv[0]));
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed);
        digits_case(&mut f, &mut r, "字体包", seed);
    }
    let mut sys = FontLib::new();
    sys.load_system();
    let has_cjk = sys.resolve("PingFang SC").is_some() || sys.resolve("Noto Sans SC").is_some() || sys.resolve("Microsoft YaHei").is_some();
    eprintln!("B010 系统字体段：{}", if has_cjk { "跑" } else { "这台机器系统里没有中文字体，跳过" });
    if has_cjk {
        for seed in 1..=200u64 {
            let mut r = Rng::new(seed + 10_000);
            let fams: &[&[&str]] = &[&[], &["不存在的字体"]];
            let style = TextStyle { families: r.pick(fams).iter().map(|s| s.to_string()).collect(), size: 64.0, ..TextStyle::default() };
            let text = "价格398元/天".to_string();
            let lay = layout::layout(&mut sys, &text, &style, Fit::default());
            let adv = adv_em(&lay, 64.0);
            assert_eq!(adv.len(), 8, "sys seed {seed}");
            for k in [0, 1, 5, 7] {
                assert!((0.95..=1.05).contains(&adv[k]), "sys seed {seed}: 汉字 {k} 宽 {:.2}", adv[k]);
            }
            for k in 2..5 {
                assert!((0.4..=0.7).contains(&adv[k]), "sys seed {seed}: 数字 {k} 宽 {:.2}", adv[k]);
            }
            assert!(lay.glyphs.iter().all(|g| g.font == lay.glyphs[0].font), "sys seed {seed}: 混了字体");
        }
    }
}

fn check_structure(tag: &str, seed: u64, text: &str, style: &TextStyle, fit: Fit, l: &Layout) {
    let ctx = || format!("{tag} seed {seed}: text={text:?} size={} align={:?} ls={} lh={} fit={fit:?} families={:?}", style.size, style.align, style.letter_spacing, style.line_height, style.families);
    let nchars = text.chars().count();
    assert!(l.width.is_finite() && l.height.is_finite() && l.width >= 0.0 && l.height >= 0.0, "{} 宽高不是有限非负数 {}x{}", ctx(), l.width, l.height);
    let mut next = 0;
    for (i, ln) in l.lines.iter().enumerate() {
        assert_eq!(ln.glyphs.start, next, "{} 第 {i} 行的字形范围没接上", ctx());
        assert!(ln.glyphs.end >= ln.glyphs.start);
        next = ln.glyphs.end;
        for g in &l.glyphs[ln.glyphs.clone()] {
            assert_eq!(g.line, i, "{} 字形记的行号不对", ctx());
        }
        assert!(ln.w.is_finite() && ln.w >= 0.0 && ln.w <= l.width + 0.01, "{} 第 {i} 行宽 {} 超过整体 {}", ctx(), ln.w, l.width);
    }
    assert_eq!(next, l.glyphs.len(), "{} 有字形不属于任何一行", ctx());
    for g in &l.glyphs {
        assert!(g.char_index < nchars.max(1), "{} char_index {} 超出 {nchars}", ctx(), g.char_index);
        assert!(g.x.is_finite() && g.y.is_finite() && g.advance.is_finite(), "{} 字形坐标不是有限数", ctx());
    }
    let mw = l.lines.iter().map(|x| x.w).fold(0.0f32, f32::max);
    if !l.vertical {
        assert!((l.width - mw).abs() < 0.01, "{} 整体宽 {} ≠ 最宽行 {mw}", ctx(), l.width);
        if let Some(last) = l.lines.last() {
            assert!((l.height - (last.y + last.h)).abs() < 0.01, "{} 整体高 {} ≠ 最后一行的底", ctx(), l.height);
        }
        assert!(l.glyphs.windows(2).all(|w| w[0].char_index <= w[1].char_index), "{} 字形的原文序号倒退了", ctx());
        assert!(l.lines.windows(2).all(|w| w[1].y >= w[0].y + w[0].h - 0.01), "{} 行叠在一起了", ctx());
        for ln in &l.lines {
            let want = match style.align {
                Align::Left => 0.0,
                Align::Center => (l.width - ln.w) * 0.5,
                Align::Right => l.width - ln.w,
            };
            assert!((ln.x - want).abs() < 0.01, "{} 行起点 {} 应为 {want}", ctx(), ln.x);
        }
    }
}

#[test]
fn layout_structure_holds_for_random_text_and_style() {
    let mut e = engine();
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed);
        let text = rand_text(&mut r, true);
        let style = rand_style(&mut r);
        let max = r.chance(70).then(|| style.size * r.f(2.5, 14.0));
        let fit = Fit { max, balance: r.chance(40) };
        let l = e.layout(&text, &style, fit);
        check_structure("横排", seed, &text, &style, fit, &l);
        assert!(!l.glyphs.is_empty(), "seed {seed}: {text:?} 一个字形都没有");
    }
}

#[test]
fn layout_of_empty_and_blank_text_is_empty_not_a_crash() {
    let mut e = engine();
    for text in ["", " ", "   ", "\n", "\n\n", " \n "] {
        for vertical in [false, true] {
            for balance in [false, true] {
                let style = TextStyle { size: 40.0, vertical, ..TextStyle::default() };
                let l = e.layout(text, &style, Fit { max: Some(200.0), balance });
                assert!(l.width.is_finite() && l.height.is_finite(), "{text:?} vertical={vertical} balance={balance}");
                assert!(l.glyphs.iter().all(|g| g.char_index <= text.chars().count()));
                let p = e.prepare(text, &style, Fit { max: Some(200.0), balance }, None);
                let d = e.draw(&p, None, &[]);
                assert!(d.image.width() >= 1 && d.image.height() >= 1, "{text:?} 画出来的图是空的");
            }
        }
    }
}

#[test]
fn wrapped_width_never_exceeds_max_width() {
    let mut e = engine();
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed ^ 0xABCD);
        let text = rand_text(&mut r, false).replace(' ', "");
        let mut style = rand_style(&mut r);
        style.letter_spacing = 0.0;
        let max = style.size * r.f(2.2, 16.0);
        for balance in [false, true] {
            let fit = Fit { max: Some(max), balance };
            let l = e.layout(&text, &style, fit);
            assert!(l.width <= max + 0.6, "seed {seed}: text={text:?} size={} max={max} balance={balance} -> width {} lines={}", style.size, l.width, l.lines.len());
        }
    }
}

#[test]
fn closing_punctuation_never_leads_a_line_or_column() {
    let mut e = engine();
    let bad: &[char] = &['，', '。', '、', '！', '？', '；', '：', '）', '」', '》'];
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed ^ 0x77);
        let text = rand_text(&mut r, false);
        let chars: Vec<char> = text.chars().collect();
        let mut style = rand_style(&mut r);
        style.letter_spacing = 0.0;
        let vertical = r.chance(30);
        style.vertical = vertical;
        let max = style.size * r.f(3.0, 14.0);
        let balance = !vertical && r.chance(50);
        let l = e.layout(&text, &style, Fit { max: Some(max), balance });
        for (i, ln) in l.lines.iter().enumerate().skip(1) {
            let Some(first) = l.glyphs.get(ln.glyphs.start) else { continue };
            let c = chars[first.char_index];
            assert!(!bad.contains(&c), "seed {seed}: text={text:?} vertical={vertical} balance={balance} max={max} size={} 第 {i} 行/列以 {c:?} 开头", style.size);
        }
    }
}

#[test]
fn fitting_text_is_laid_out_the_same_with_or_without_a_max_width() {
    let mut e = engine();
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0x5151);
        let text = rand_text(&mut r, true);
        let style = rand_style(&mut r);
        let free = e.layout(&text, &style, Fit::default());
        let roomy = free.width + style.size + r.f(1.0, 200.0);
        for balance in [false, true] {
            let l = e.layout(&text, &style, Fit { max: Some(roomy), balance });
            assert_eq!(l.glyphs.len(), free.glyphs.len(), "seed {seed}: text={text:?} balance={balance} 字形数变了");
            assert_eq!(l.lines.len(), free.lines.len(), "seed {seed}: text={text:?} balance={balance} 行数变了");
            assert!((l.width - free.width).abs() < 0.6 && (l.height - free.height).abs() < 0.6, "seed {seed}: text={text:?} balance={balance} 尺寸变了 {}x{} vs {}x{}", l.width, l.height, free.width, free.height);
        }
    }
}

#[test]
fn balanced_wrap_keeps_every_character_once_and_in_order() {
    let mut e = engine();
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0x9999);
        let text = rand_text(&mut r, false);
        let mut style = rand_style(&mut r);
        style.letter_spacing = 0.0;
        let max = style.size * r.f(4.0, 14.0);
        let plain = e.layout(&text, &style, Fit { max: Some(max), balance: false });
        let even = e.layout(&text, &style, Fit { max: Some(max), balance: true });
        let chars: Vec<char> = text.chars().collect();
        let uniq = |l: &Layout| {
            let mut v: Vec<usize> = l.glyphs.iter().map(|g| g.char_index).filter(|i| !chars[*i].is_whitespace()).collect();
            v.dedup();
            v
        };
        assert_eq!(uniq(&plain), uniq(&even), "seed {seed}: text={text:?} max={max}: 均衡前后排进去的字不一样");
        let lines_of = |l: &Layout| l.lines.len();
        assert!(lines_of(&even) >= 1 && lines_of(&plain) >= 1);
    }
}

#[test]
fn vertical_layout_columns_are_right_to_left_and_top_to_bottom() {
    let mut e = engine();
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0x1234);
        let text = rand_text(&mut r, true);
        let mut style = rand_style(&mut r);
        style.vertical = true;
        style.letter_spacing = 0.0;
        let max = r.chance(70).then(|| style.size * r.f(3.0, 12.0));
        let l = e.layout(&text, &style, Fit { max, balance: false });
        let ctx = format!("seed {seed}: text={text:?} size={} max={max:?}", style.size);
        assert!(l.vertical, "{ctx}");
        check_vertical(&ctx, &style, max, &l);
    }
}

fn check_vertical(ctx: &str, style: &TextStyle, max: Option<f32>, l: &Layout) {
    let step = style.size * (1.0 + style.letter_spacing);
    let mut next = 0;
    for ln in &l.lines {
        assert_eq!(ln.glyphs.start.min(l.glyphs.len()), if ln.glyphs.is_empty() { ln.glyphs.start } else { next }, "{ctx}: 列的字形范围没接上");
        if !ln.glyphs.is_empty() {
            next = ln.glyphs.end;
        }
    }
    assert!(l.lines.windows(2).all(|w| w[0].x > w[1].x), "{ctx}: 列不是从右往左");
    assert!((l.width - l.lines.len() as f32 * style.size * style.line_height).abs() < 0.01, "{ctx}: 总宽不是列数 × 列宽");
    for ln in &l.lines {
        let col: Vec<&Glyph> = l.glyphs[ln.glyphs.clone()].iter().collect();
        assert!(col.windows(2).all(|w| w[1].y >= w[0].y - 0.001), "{ctx}: 列里的字不是从上往下");
        assert!(ln.h <= l.height + 0.01, "{ctx}: 列比整体高");
        if let Some(m) = max {
            assert!(ln.h <= m.max(step) + step + 0.01, "{ctx}: 列高 {} 超过上限 {m}", ln.h);
        }
    }
}

#[test]
fn engine_layout_cache_is_transparent_even_across_a_full_flush() {
    let mut e = engine();
    let mut fresh = fonts();
    let mut samples = Vec::new();
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed ^ 0xCAFE);
        let text = rand_text(&mut r, true);
        let style = rand_style(&mut r);
        let fit = Fit { max: r.chance(60).then(|| style.size * r.f(3.0, 12.0)), balance: r.chance(40) };
        let want = layout::layout(&mut fresh, &text, &style, fit);
        let got = e.layout(&text, &style, fit);
        assert_eq!(*got, want, "seed {seed}: 第一次排和不走缓存的不一样 text={text:?}");
        assert_eq!(*e.layout(&text, &style, fit), want, "seed {seed}: 缓存命中的和第一次的不一样");
        samples.push((text, style, fit, want));
    }
    let base = TextStyle { size: 30.0, ..TextStyle::default() };
    for i in 0..600 {
        e.layout(&format!("填{i}"), &base, Fit::default());
    }
    for (k, (text, style, fit, want)) in samples.iter().enumerate() {
        assert_eq!(*e.layout(text, style, *fit), *want, "缓存清空后第 {k} 个样本变了 text={text:?}");
    }
    let t = "星河租车价格";
    let a = e.layout(t, &base, Fit::default());
    for st in [
        TextStyle { size: 31.0, ..base.clone() },
        TextStyle { letter_spacing: 0.1, ..base.clone() },
        TextStyle { line_height: 1.9, ..base.clone() },
    ] {
        let b = e.layout(t, &st, Fit::default());
        assert!(*a != *b, "样式变了排版没变（缓存键漏了字段）：{st:?}");
    }
    let (w1, w2) = (
        e.layout(t, &base, Fit { max: Some(100.0), balance: false }),
        e.layout(t, &base, Fit { max: Some(100.0), balance: true }),
    );
    let (w3, w4) = (e.layout(t, &base, Fit { max: Some(100.5), balance: false }), e.layout(t, &base, Fit { max: Some(100.0), balance: false }));
    assert_eq!(*w1, *w4);
    let _ = (w2, w3);
}

#[test]
fn layout_scales_linearly_with_font_size() {
    let mut e = engine();
    for seed in 1..=200u64 {
        let mut r = Rng::new(seed ^ 0x2468);
        let text = rand_text(&mut r, false);
        let mut style = rand_style(&mut r);
        style.size = r.f(20.0, 60.0).round();
        let k = *r.pick(&[2.0f32, 3.0, 4.0]);
        let a = e.layout(&text, &style, Fit::default());
        let b = e.layout(&text, &TextStyle { size: style.size * k, ..style.clone() }, Fit::default());
        let rel = |x: f32, y: f32| ((y / k) - x).abs() / x.max(1.0);
        assert!(rel(a.width, b.width) < 0.015 && rel(a.height, b.height) < 0.015, "seed {seed}: text={text:?} size={} ×{k}: {}x{} → {}x{}", style.size, a.width, a.height, b.width, b.height);
    }
}

fn rand_decorated(r: &mut Rng) -> TextStyle {
    rand_decorated_blur(r, (0.1, 0.4))
}

fn rand_decorated_blur(r: &mut Rng, blur: (f32, f32)) -> TextStyle {
    let mut s = rand_style(r);
    s.size = r.f(24.0, 70.0).round();
    s.fill = Paint::Solid(Rgba([255, 255, 255, 255]));
    for _ in 0..r.range(0, 2) {
        s.strokes.push(Stroke { color: Rgba([0, 0, 0, 255]), width: r.f(0.02, 0.15) });
    }
    for _ in 0..r.range(0, 2) {
        s.shadows.push(Shadow { color: Rgba([0, 0, 0, 200]), x: r.f(-0.2, 0.2), y: r.f(-0.2, 0.2), blur: if r.chance(30) { 0.0 } else { r.f(blur.0, blur.1) } });
    }
    if r.chance(30) {
        s.background = Some(BoxStyle { paint: Paint::Solid(Rgba([255, 0, 0, 255])), opacity: 1.0, radius: r.f(0.0, 0.3), pad_x: r.f(0.0, 0.5), pad_y: r.f(0.0, 0.3) });
    }
    s.underline = r.chance(20);
    s
}

fn max_alpha_on_border(p: &Pixmap) -> u8 {
    let (w, h) = (p.width(), p.height());
    let mut m = 0;
    for x in 0..w {
        m = m.max(p.pixel(x, 0).unwrap().alpha()).max(p.pixel(x, h - 1).unwrap().alpha());
    }
    for y in 0..h {
        m = m.max(p.pixel(0, y).unwrap().alpha()).max(p.pixel(w - 1, y).unwrap().alpha());
    }
    m
}

#[test]
fn drawn_image_contains_stroke_shadow_and_box_and_is_centered() {
    let mut e = engine();
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0xDEC0);
        let text = rand_text(&mut r, false);
        let style = rand_decorated(&mut r);
        let fit = Fit { max: r.chance(50).then(|| style.size * r.f(4.0, 12.0)), balance: false };
        let d = e.draw_text(&text, &style, fit, &[]);
        let ctx = format!("seed {seed}: text={text:?} size={} strokes={:?} shadows={:?} bg={:?} underline={}", style.size, style.strokes, style.shadows, style.background.is_some(), style.underline);
        let (w, h) = (d.image.width() as f32, d.image.height() as f32);
        assert!((d.anchor.0 - w / 2.0).abs() < 1.0 && (d.anchor.1 - h / 2.0).abs() < 1.0, "{ctx}: anchor {:?} 不在 {w}x{h} 的中心", d.anchor);
        let lay = e.layout(&text, &style, fit);
        assert_eq!(d.size, (lay.width, lay.height), "{ctx}");
        let edge = if style.background.is_some() { 0 } else { max_alpha_on_border(&d.image) };
        assert!(edge == 0, "{ctx}: 图的最外一圈有墨（alpha {edge}），墨被裁掉了；图 {w}x{h}");
    }
}

#[test]
fn tiny_shadow_blur_is_not_clipped_at_the_image_edge() {
    let mut e = engine();
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0x71E7);
        let text = rand_text(&mut r, false);
        let mut style = rand_decorated_blur(&mut r, (0.005, 0.04));
        style.background = None;
        style.shadows.truncate(1);
        if style.shadows.is_empty() {
            style.shadows.push(Shadow { color: Rgba([0, 0, 0, 200]), x: -0.1, y: 0.1, blur: 0.03 });
        }
        let d = e.draw_text(&text, &style, Fit::default(), &[]);
        let edge = max_alpha_on_border(&d.image);
        assert!(edge == 0, "seed {seed}: text={text:?} size={} shadow={:?} strokes={:?}: 图最外一圈有墨（alpha {edge}）", style.size, style.shadows, style.strokes);
    }
}

#[test]
fn animated_frame_adds_margin_but_keeps_the_ink_in_place() {
    let mut e = engine();
    for seed in 1..=100u64 {
        let mut r = Rng::new(seed ^ 0xA11);
        let text = rand_text(&mut r, false);
        let style = rand_decorated(&mut r);
        let p = e.prepare(&text, &style, Fit::default(), None);
        let plain = e.draw(&p, None, &[]);
        let still = e.draw(&p, Some(&vec![GlyphState::default(); p.layout.glyphs.len()]), &[]);
        let m = (style.size * 0.4).ceil() as i64;
        assert_eq!((still.image.width() as i64, still.image.height() as i64), (plain.image.width() as i64 + 2 * m, plain.image.height() as i64 + 2 * m), "seed {seed}: text={text:?}");
        assert!((still.anchor.0 - plain.anchor.0 - m as f32).abs() < 0.01 && (still.anchor.1 - plain.anchor.1 - m as f32).abs() < 0.01, "seed {seed}");
        let (pw, ph) = (plain.image.width() as usize, plain.image.height() as usize);
        let sw = still.image.width() as usize;
        let (a, b) = (plain.image.data(), still.image.data());
        let mut bad = 0;
        for y in 0..ph {
            for x in 0..pw {
                let i = (y * pw + x) * 4;
                let j = ((y + m as usize) * sw + x + m as usize) * 4;
                if a[i..i + 4] != b[j..j + 4] {
                    bad += 1;
                }
            }
        }
        assert_eq!(bad, 0, "seed {seed}: text={text:?} style={style:?}: 有 {bad} 个像素位置对不上");
    }
}

fn highlight_paths_case(levels: &[f32], tol: u8, tag: &str) {
    let mut e = engine();
    let clear_mark = Mark { rect: Rect::from_xywh(0.0, 0.0, 4.0, 4.0).unwrap(), radius: 0.0, color: Rgba::CLEAR };
    for seed in 1..=120u64 {
        let mut r = Rng::new(seed ^ 0xFA57);
        let text = rand_text(&mut r, false);
        let mut style = rand_decorated(&mut r);
        style.background = None;
        let hl = Rgba([255, 200, 0, 255]);
        let p = e.prepare(&text, &style, Fit::default(), Some(hl));
        let n = p.layout.glyphs.len();
        let almost = e.draw(&p, Some(&vec![GlyphState { highlight: 0.999, ..GlyphState::default() }; n]), &[]);
        let full = vec![GlyphState { highlight: 1.0, ..GlyphState::default() }; n];
        let lit = e.draw(&p, Some(&full), &[]);
        assert_ne!(lit.key, almost.key, "{tag} seed {seed}");
        assert!(lit.image.data() == e.draw(&p, Some(&full), &[clear_mark]).image.data(), "{tag} seed {seed}");
        let states: Vec<GlyphState> = (0..n).map(|_| GlyphState { highlight: *r.pick(levels), ..GlyphState::default() }).collect();
        let fast = e.draw(&p, Some(&states), &[]);
        let slow = e.draw(&p, Some(&states), &[clear_mark]);
        assert_eq!((fast.image.width(), fast.image.height()), (slow.image.width(), slow.image.height()), "{tag} seed {seed}");
        let diff = fast.image.data().iter().zip(slow.image.data()).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
        assert!(diff <= tol, "{tag} seed {seed}: text={text:?} states={:?}: 快路和慢路最大差 {diff}", states.iter().map(|s| s.highlight).collect::<Vec<_>>());
    }
}

#[test]
fn highlight_fast_path_matches_full_composite_while_wiping() {
    highlight_paths_case(&[0.0, 0.0, 0.3, 0.7], 3, "擦亮中");
}

#[test]
fn highlight_fast_path_matches_full_composite_when_fully_lit() {
    highlight_paths_case(&[0.0, 0.7, 1.0, 1.0], 8, "全亮");
}

#[test]
fn trailing_space_does_not_push_width_past_the_max() {
    let mut e = engine();
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0x5BAC);
        let text = rand_text(&mut r, false);
        let mut style = rand_style(&mut r);
        style.letter_spacing = 0.0;
        let max = style.size * r.f(2.2, 16.0);
        let l = e.layout(&text, &style, Fit { max: Some(max), balance: false });
        assert!(l.width <= max + 0.6, "seed {seed}: text={text:?} size={} families={:?} max={max} -> width {}", style.size, style.families, l.width);
    }
}

#[test]
fn rgba_serialization_roundtrips() {
    let mut r = Rng::new(7);
    for red in 0..=255u8 {
        for a in 0..=255u8 {
            let c = Rgba([red, r.range(0, 255) as u8, r.range(0, 255) as u8, a]);
            let s = serde_json::to_string(&c).unwrap();
            let back: Rgba = serde_json::from_str(&s).unwrap();
            assert_eq!(back, c, "{s}");
        }
    }
    for g in 0..=255u8 {
        for b in 0..=255u8 {
            let c = Rgba([r.range(0, 255) as u8, g, b, 255]);
            let back: Rgba = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
            assert_eq!(back, c);
        }
    }
    for v in 0..=0xFFFu32 {
        let c = Rgba::css(&format!("#{v:03x}")).unwrap();
        let (r4, g4, b4) = ((v >> 8) as u8, ((v >> 4) & 15) as u8, (v & 15) as u8);
        assert_eq!(c, Rgba([r4 * 17, g4 * 17, b4 * 17, 255]), "#{v:03x}");
    }
}

#[test]
fn rgba_alpha_scaling_is_bounded_and_monotonic() {
    for a in 0..=255u8 {
        let c = Rgba([10, 20, 30, a]);
        assert_eq!(c.alpha(1.0), c);
        assert_eq!(c.alpha(0.0).0[3], 0);
        assert_eq!(c.alpha(5.0), c, "k>1 要夹到 1");
        assert_eq!(c.alpha(-3.0).0[3], 0, "k<0 要夹到 0");
        let mut prev = 0u8;
        for step in 0..=50 {
            let v = c.alpha(step as f32 / 50.0).0[3];
            assert!(v >= prev && v <= a, "a={a} step={step}: {prev} -> {v}");
            prev = v;
        }
    }
}

#[test]
fn char_times_without_word_timing_tile_the_whole_duration() {
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed ^ 0xC0DE);
        let text = rand_text(&mut r, true);
        let duration = r.range(0, 20_000_000);
        let cue = Cue { text: text.clone(), words: vec![], second: None, duration };
        let t = caption::char_times(&cue);
        assert_eq!(t.len(), text.chars().count(), "seed {seed}");
        let spans: Vec<_> = t.iter().flatten().collect();
        let mut at = 0;
        for (k, s) in spans.iter().enumerate() {
            assert_eq!(s.0, at, "seed {seed}: text={text:?} duration={duration} 第 {k} 段没接上");
            assert!(s.1 >= s.0, "seed {seed}: 时间倒着走");
            assert_eq!(s.2, k, "seed {seed}: 词序号不是一个一个加");
            at = s.1;
        }
        if !spans.is_empty() {
            assert_eq!(at, duration, "seed {seed}: text={text:?} 没盖满整条时长");
        }
        for (c, x) in text.chars().zip(&t) {
            if c.is_whitespace() || "，。、！？；：）」》".contains(c) {
                assert!(x.is_none(), "seed {seed}: {c:?} 标点空格不该有时间");
            }
        }
    }
}

#[test]
fn char_times_with_word_timing_stay_inside_their_word() {
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed ^ 0xD00D);
        let n = r.range(1, 8);
        let mut text = String::new();
        let mut words = Vec::new();
        let mut at = 0i64;
        for _ in 0..n {
            let w: String = (0..r.range(1, 4)).map(|_| *r.pick(HAN)).collect();
            let (s, e) = (at + r.range(0, 300_000), at + r.range(300_000, 900_000));
            at = e;
            words.push(Word { text: w.clone(), start: s, end: e });
            text.push_str(&w);
            if r.chance(30) {
                text.push('，');
            }
        }
        let cue = Cue { text: text.clone(), words: words.clone(), second: None, duration: at };
        let t = caption::char_times(&cue);
        let mut last_word = 0;
        for x in t.iter().flatten() {
            let w = &words[x.2];
            assert!(x.0 >= w.start && x.1 <= w.end && x.0 <= x.1, "seed {seed}: text={text:?} 时间 {x:?} 出了词 {w:?}");
            assert!(x.2 >= last_word, "seed {seed}: 词序号倒退");
            last_word = x.2;
        }
    }
}

#[test]
fn every_karaoke_effect_draws_at_any_time_without_panicking() {
    let mut e = engine();
    for (k, ka) in Karaoke::ALL.iter().enumerate() {
        for seed in 1..=25u64 {
            let mut r = Rng::new(seed * 31 + k as u64);
            let text = rand_text(&mut r, false);
            let mut ts = rand_decorated(&mut r);
            ts.size = r.f(24.0, 60.0).round();
            let cue = Cue { text: text.clone(), words: vec![], second: r.chance(30).then(|| "second line".to_string()), duration: 3_000_000 };
            let style = CaptionStyle { text: ts, highlight: r.chance(80).then_some(Rgba([255, 200, 0, 255])), karaoke: *ka, max_width: 0.84, balance: r.chance(50), ..CaptionStyle::default() };
            let t = r.range(-1_000_000, 5_000_000);
            let d = e.draw_caption(&Caption { cue: &cue, t, style: &style, frame_w: 1080, anims: &[] });
            assert!(d.image.width() >= 1 && d.image.height() >= 1, "{ka:?} seed {seed}");
            assert!(d.anchor.0.is_finite() && d.anchor.1.is_finite() && d.size.0.is_finite(), "{ka:?} seed {seed}: text={text:?} t={t}");
        }
    }
}
