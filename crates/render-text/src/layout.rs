
use crate::fonts::FontLib;
use crate::style::{Align, TextStyle};
use cosmic_text::{fontdb, Attrs, Buffer, CacheKeyFlags, Family, Metrics, Shaping, Style, Weight, Wrap};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub font: fontdb::ID,
    pub id: u16,
    pub size: f32,
    pub weight: u16,
    pub fake_bold: bool,
    pub fake_italic: bool,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    pub line: usize,
    pub char_index: usize,
    pub center: (f32, f32),
    pub color: Option<crate::style::Rgba>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub glyphs: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub glyphs: Vec<Glyph>,
    pub lines: Vec<Line>,
    pub width: f32,
    pub height: f32,
    pub size: f32,
    pub vertical: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fit {
    pub max: Option<f32>,
    pub balance: bool,
}

fn vertical_form(c: char) -> char {
    match c {
        '，' => '︐',
        '、' => '︑',
        '。' => '︒',
        '：' => '︓',
        '；' => '︔',
        '！' => '︕',
        '？' => '︖',
        '「' => '﹁',
        '」' => '﹂',
        '『' => '﹃',
        '』' => '﹄',
        '（' => '︵',
        '）' => '︶',
        '《' => '︽',
        '》' => '︾',
        '【' => '︻',
        '】' => '︼',
        '…' => '︙',
        '—' => '︱',
        _ => c,
    }
}

fn no_start(c: char) -> bool {
    "，。、：；！？）」』》】…,.!?;:︐︑︒︓︔︕︖︶﹂﹄︾︼︙".contains(c)
}

pub fn layout(fonts: &mut FontLib, text: &str, style: &TextStyle, fit: Fit) -> Layout {
    if style.vertical {
        let mapped: String = text.chars().map(vertical_form).collect();
        return vertical(fonts, &mapped, style, fit.max);
    }
    if let (Some(max), true) = (fit.max, fit.balance) {
        if let Some(l) = balanced(fonts, text, style, max) {
            return l;
        }
    }
    let mut buf = shape(fonts, text, style);
    buf.set_size(fit.max, None);
    if let (Some(max), true) = (fit.max, fit.balance) {
        let n = count_lines(&mut buf, fonts);
        if n > 1 {
            let (mut lo, mut hi) = (max / n as f32 * 0.8, max);
            for _ in 0..12 {
                let mid = (lo + hi) / 2.0;
                buf.set_size(Some(mid), None);
                if count_lines(&mut buf, fonts) <= n {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            buf.set_size(Some(hi + 0.5), None);
        }
    }
    buf.shape_until_scroll(&mut fonts.sys, false);
    horizontal(fonts, &buf, text, style)
}

fn plain(fonts: &mut FontLib, text: &str, style: &TextStyle) -> Layout {
    let mut buf = shape(fonts, text, style);
    buf.set_size(None, None);
    buf.shape_until_scroll(&mut fonts.sys, false);
    horizontal(fonts, &buf, text, style)
}

fn balanced(fonts: &mut FontLib, text: &str, style: &TextStyle, max: f32) -> Option<Layout> {
    let one = plain(fonts, text, style);
    if one.width <= max {
        return Some(one);
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let (mut left, mut right) = (vec![f32::NAN; n], vec![f32::NAN; n]);
    for g in &one.glyphs {
        let i = g.char_index;
        left[i] = if left[i].is_nan() { g.x } else { left[i].min(g.x) };
        right[i] = if right[i].is_nan() { g.x + g.advance } else { right[i].max(g.x + g.advance) };
    }
    for i in 0..n {
        if left[i].is_nan() {
            left[i] = if i > 0 { right[i - 1] } else { 0.0 };
        }
        if right[i].is_nan() {
            right[i] = left[i];
        }
    }
    let spacing = style.letter_spacing * style.size;
    let width = |a: usize, b: usize| {
        let mut e = b;
        while e > a && chars[e - 1].is_whitespace() {
            e -= 1;
        }
        if e == a {
            0.0
        } else {
            right[e - 1] - left[a] - spacing
        }
    };
    let words = |a: usize, b: usize| chars[a..b].iter().filter(|c| !c.is_whitespace() && !crate::breaks::is_punct(**c)).count();
    let mut cuts: Vec<usize> = Vec::new();
    let mut ps = 0;
    while ps <= n {
        let pe = (ps..n).find(|&i| chars[i] == '\n').unwrap_or(n);
        if width(ps, pe) > max {
            let mut pts = vec![(ps, true)];
            pts.extend(crate::breaks::candidates(&chars[ps..pe]).iter().map(|b| (ps + b.at, b.after_punct)));
            pts.push((pe, true));
            let m = pts.len();
            let fits = |i: usize, j: usize| width(pts[i].0, pts[j].0) <= max;
            let mut lines = vec![usize::MAX; m];
            lines[0] = 0;
            for j in 1..m {
                for i in 0..j {
                    if lines[i] != usize::MAX && fits(i, j) {
                        lines[j] = lines[j].min(lines[i] + 1);
                    }
                }
            }
            let k = lines[m - 1];
            if k == usize::MAX {
                return None;
            }
            let target = width(ps, pe) / k as f32;
            let mut cost = vec![vec![f32::INFINITY; m]; k + 1];
            let mut from = vec![vec![0usize; m]; k + 1];
            cost[0][0] = 0.0;
            for l in 1..=k {
                for j in 1..m {
                    for i in 0..j {
                        if !cost[l - 1][i].is_finite() || !fits(i, j) {
                            continue;
                        }
                        let w = width(pts[i].0, pts[j].0);
                        let mut c = ((w - target) / target).powi(2);
                        if !pts[j].1 {
                            c += 0.3;
                        }
                        if words(pts[i].0, pts[j].0) <= 2 {
                            c += 50.0;
                        }
                        if cost[l - 1][i] + c < cost[l][j] {
                            cost[l][j] = cost[l - 1][i] + c;
                            from[l][j] = i;
                        }
                    }
                }
            }
            let mut j = m - 1;
            let mut here = Vec::new();
            for l in (1..=k).rev() {
                j = from[l][j];
                if l > 1 {
                    here.push(pts[j].0);
                }
            }
            here.reverse();
            cuts.extend(here);
        }
        ps = pe + 1;
    }
    let mut out = String::new();
    let mut map = Vec::new();
    let mut ci = cuts.iter().peekable();
    for (i, c) in chars.iter().enumerate() {
        if ci.peek() == Some(&&i) {
            ci.next();
            if out.ends_with(|x: char| x.is_whitespace() && x != '\n') {
                out.pop();
                map.pop();
            }
            out.push('\n');
            map.push(i);
        }
        out.push(*c);
        map.push(i);
    }
    let mut lay = plain(fonts, &out, style);
    for g in &mut lay.glyphs {
        g.char_index = map.get(g.char_index).copied().unwrap_or(g.char_index);
    }
    Some(lay)
}

fn count_lines(buf: &mut Buffer, fonts: &mut FontLib) -> usize {
    buf.shape_until_scroll(&mut fonts.sys, false);
    buf.layout_runs().count()
}

fn shape(fonts: &mut FontLib, text: &str, style: &TextStyle) -> Buffer {
    let mut chain: Vec<String> =
        style.families.iter().map(|f| fonts.resolve(f).unwrap_or_else(|| f.clone())).collect();
    if chain.is_empty() {
        chain.push("Noto Sans SC".to_string());
    }
    for f in ["Noto Sans SC", "PingFang SC", "Microsoft YaHei"] {
        if let Some(r) = fonts.resolve(f).filter(|r| !chain.contains(r)) {
            chain.push(r);
        }
    }
    let nchars = text.chars().count();
    let mut run_of: Vec<Option<usize>> = vec![None; nchars];
    for (k, r) in style.runs.iter().enumerate() {
        for slot in run_of.iter_mut().take(r.to.min(nchars)).skip(r.from) {
            *slot = Some(k);
        }
    }
    let own: Vec<Option<usize>> = style
        .runs
        .iter()
        .map(|r| {
            let f = fonts.resolve(r.family.as_deref()?)?;
            Some(chain.iter().position(|x| *x == f).unwrap_or_else(|| {
                chain.push(f);
                chain.len() - 1
            }))
        })
        .collect();
    let mut spans: Vec<(Range<usize>, usize, Option<usize>, u16)> = Vec::new();
    for (ci, (i, ch)) in text.char_indices().enumerate() {
        let run = run_of.get(ci).copied().flatten();
        let weight = run.and_then(|k| style.runs[k].weight).unwrap_or(style.weight);
        let fam = if ch.is_whitespace() || ch.is_control() {
            spans.last().filter(|s| s.2 == run).map(|s| s.1).unwrap_or(0)
        } else {
            let mine = run.and_then(|k| own[k]).filter(|&f| fonts.family_for(&chain[f..=f], ch, weight, style.italic).is_some());
            mine.unwrap_or_else(|| fonts.family_for(&chain, ch, weight, style.italic).unwrap_or(0))
        };
        match spans.last_mut() {
            Some(s) if s.1 == fam && s.2 == run => s.0.end = i + ch.len_utf8(),
            _ => spans.push((i..i + ch.len_utf8(), fam, run, weight)),
        }
    }
    let face: Vec<u16> = spans.iter().map(|s| fonts.face_weight(&chain[s.1], s.3, style.italic)).collect();
    let size = style.size.max(1.0);
    let lh = style.line_height.max(0.5);
    let attrs = |fam: usize, run: Option<usize>, w: u16| {
        let a = Attrs::new()
            .family(Family::Name(&chain[fam]))
            .weight(Weight(w))
            .style(if style.italic { Style::Italic } else { Style::Normal })
            .letter_spacing(style.letter_spacing)
            .metadata(run.map_or(0, |k| k + 1));
        match run.and_then(|k| style.runs[k].size).filter(|m| *m > 0.0) {
            Some(m) => a.metrics(Metrics::new(size * m, size * m * lh)),
            None => a,
        }
    };
    let mut buf = Buffer::new(&mut fonts.sys, Metrics::new(size, size * lh));
    buf.set_wrap(Wrap::WordOrGlyph);
    let base_w = fonts.face_weight(&chain[0], style.weight, style.italic);
    buf.set_rich_text(
        spans.iter().zip(&face).map(|((r, f, run, _), w)| (&text[r.clone()], attrs(*f, *run, *w))),
        &attrs(0, None, base_w),
        Shaping::Advanced,
        None,
    );
    buf
}

fn char_map(text: &str) -> Vec<usize> {
    let mut m = vec![0; text.len() + 1];
    let mut n = 0;
    for (i, c) in text.char_indices() {
        for k in 0..c.len_utf8() {
            m[i + k] = n;
        }
        n += 1;
    }
    m[text.len()] = n;
    m
}

fn para_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

fn glyph_of(fonts: &mut FontLib, g: &cosmic_text::LayoutGlyph, style: &TextStyle) -> (bool, bool, Option<crate::style::Rgba>) {
    let run = g.metadata.checked_sub(1).and_then(|k| style.runs.get(k));
    let want = run.and_then(|r| r.weight).unwrap_or(style.weight);
    let face_w = fonts.sys.db().face(g.font_id).map(|f| f.weight.0).unwrap_or(400);
    let fake_bold = want >= 600 && face_w + 150 < want && !fonts.is_variable(g.font_id);
    (fake_bold, g.cache_key_flags.contains(CacheKeyFlags::FAKE_ITALIC), run.and_then(|r| r.color))
}


fn horizontal(fonts: &mut FontLib, buf: &Buffer, text: &str, style: &TextStyle) -> Layout {
    let size = style.size;
    let cmap = char_map(text);
    let starts = para_starts(text);
    let spacing = style.letter_spacing * size;
    let mut glyphs = Vec::new();
    let mut lines = Vec::new();
    let runs: Vec<_> = buf
        .layout_runs()
        .map(|r| (r.line_i, r.line_y, r.line_top, r.line_height, r.glyphs.to_vec()))
        .collect();
    for (line_i, line_y, top, lh, gs) in runs {
        let first = glyphs.len();
        let start = starts.get(line_i).copied().unwrap_or(0);
        let mut last = None;
        let mut w: f32 = 0.0;
        for g in &gs {
            let (fake_bold, fake_italic, color) = glyph_of(fonts, g, style);
            let x = g.x + g.font_size * g.x_offset;
            let y = line_y + g.y - g.font_size * g.y_offset;
            let byte = (start + g.start).min(text.len());
            let tail = text.get(byte..).unwrap_or_default();
            if !tail.starts_with(char::is_whitespace) {
                w = w.max(g.x + g.w);
                last = Some((g, tail));
            }
            glyphs.push(Glyph {
                font: g.font_id,
                id: g.glyph_id,
                size: g.font_size,
                weight: g.font_weight.0,
                fake_bold,
                fake_italic,
                x,
                y,
                advance: g.w,
                line: lines.len(),
                char_index: cmap[byte],
                center: (x + (g.w - spacing).max(0.0) / 2.0, y - 0.38 * g.font_size),
                color,
            });
        }
        if let Some((g, tail)) = last {
            w -= spacing;
            if tail.starts_with(['，', '。', '、', '；', '：']) {
                w -= (g.w - spacing) / 2.0;
            }
        }
        lines.push(Line { x: 0.0, y: top, w: w.max(0.0), h: lh, glyphs: first..glyphs.len() });
    }
    let width = lines.iter().map(|l| l.w).fold(0.0, f32::max);
    let height = lines.last().map(|l| l.y + l.h).unwrap_or(0.0);
    let k = match style.align {
        Align::Left => 0.0,
        Align::Center => 0.5,
        Align::Right => 1.0,
    };
    for l in &mut lines {
        let dx = (width - l.w) * k;
        l.x = dx;
        for g in &mut glyphs[l.glyphs.clone()] {
            g.x += dx;
            g.center.0 += dx;
        }
    }
    Layout { glyphs, lines, width, height, size, vertical: false }
}

fn vertical(fonts: &mut FontLib, text: &str, style: &TextStyle, max_h: Option<f32>) -> Layout {
    let size = style.size;
    let mut buf = shape(fonts, text, style);
    buf.set_size(None, None);
    buf.shape_until_scroll(&mut fonts.sys, false);
    let cmap = char_map(text);
    let starts = para_starts(text);
    let step = size * (1.0 + style.letter_spacing);
    let mut cells: Vec<(usize, usize, Vec<cosmic_text::LayoutGlyph>, usize)> = Vec::new();
    let mut col = 0;
    let mut row = 0;
    let runs: Vec<_> = buf.layout_runs().map(|r| (r.line_i, r.glyphs.to_vec())).collect();
    let mut last_line = None;
    for (line_i, mut gs) in runs {
        if last_line.is_some() {
            col += 1;
            row = 0;
        }
        last_line = Some(line_i);
        gs.sort_by_key(|g| g.start);
        let mut i = 0;
        while i < gs.len() {
            let start = gs[i].start;
            let mut j = i;
            while j < gs.len() && gs[j].start == start {
                j += 1;
            }
            let byte = starts.get(line_i).copied().unwrap_or(0) + start;
            let ch = text[byte.min(text.len())..].chars().next().unwrap_or(' ');
            if let Some(max) = max_h {
                if row > 0 && (row + 1) as f32 * step - size * style.letter_spacing > max && !no_start(ch) {
                    col += 1;
                    row = 0;
                }
            }
            cells.push((col, row, gs[i..j].to_vec(), cmap[byte.min(text.len())]));
            row += 1;
            i = j;
        }
    }
    let ncol = if cells.is_empty() { 0 } else { col + 1 };
    let colw = size * style.line_height;
    let mut col_h = vec![0.0f32; ncol];
    for (c, r, _, _) in &cells {
        col_h[*c] = col_h[*c].max((*r + 1) as f32 * step - size * style.letter_spacing);
    }
    let height = col_h.iter().copied().fold(0.0, f32::max);
    let width = ncol as f32 * colw;
    let k = match style.align {
        Align::Left => 0.0,
        Align::Center => 0.5,
        Align::Right => 1.0,
    };
    let mut glyphs = Vec::new();
    let mut lines: Vec<Line> = (0..ncol)
        .map(|c| Line {
            x: (ncol - 1 - c) as f32 * colw,
            y: (height - col_h[c]) * k,
            w: colw,
            h: col_h[c],
            glyphs: 0..0,
        })
        .collect();
    for (c, r, gs, ci) in cells {
        let x0 = gs.first().map(|g| g.x).unwrap_or(0.0);
        let cw = gs.iter().map(|g| g.x + g.w).fold(x0, f32::max) - x0 - size * style.letter_spacing;
        let cx = lines[c].x + colw / 2.0;
        let top = lines[c].y + r as f32 * step;
        for g in &gs {
            let (fake_bold, fake_italic, color) = glyph_of(fonts, g, style);
            let x = cx - cw / 2.0 + (g.x - x0) + g.font_size * g.x_offset;
            let y = top + 0.88 * size - g.font_size * g.y_offset;
            if lines[c].glyphs.is_empty() {
                lines[c].glyphs = glyphs.len()..glyphs.len();
            }
            glyphs.push(Glyph {
                font: g.font_id,
                id: g.glyph_id,
                size: g.font_size,
                weight: g.font_weight.0,
                fake_bold,
                fake_italic,
                x,
                y,
                advance: step,
                line: c,
                char_index: ci,
                center: (cx, top + size / 2.0),
                color,
            });
            lines[c].glyphs.end = glyphs.len();
        }
    }
    Layout { glyphs, lines, width, height, size, vertical: true }
}
