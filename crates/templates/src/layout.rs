
use crate::model::{Align, Flow, Justify, Kind, Len, Node, TextStyle};

pub trait Measure {
    fn width(&self, font: &str, weight: u16, text: &str, size: f32) -> f32;
    fn metrics(&self, _font: &str, _weight: u16) -> (f32, f32) {
        (0.88, 0.12)
    }
}

pub struct Approx;

impl Measure for Approx {
    fn width(&self, _font: &str, _weight: u16, text: &str, size: f32) -> f32 {
        text.chars().map(|c| if c.is_ascii() { if c == ' ' { 0.3 } else { 0.56 } } else { 1.0 }).sum::<f32>() * size
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLines {
    pub size: f32,
    pub lines: Vec<(String, f32)>,
}

#[derive(Clone, Debug)]
pub struct Placed<'a> {
    pub node: &'a Node,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub em: f32,
    pub text: Option<TextLines>,
    pub kids: Vec<Placed<'a>>,
}

pub struct Ctx<'m> {
    pub stage: (f32, f32),
    pub measure: &'m dyn Measure,
    pub font: String,
}

impl Ctx<'_> {
    pub fn font_of(&self, s: &TextStyle) -> String {
        if s.font == "$font" {
            self.font.clone()
        } else {
            s.font.clone()
        }
    }
    fn len(&self, l: &Len, base: f32, em: f32) -> f32 {
        l.at(base, em, self.stage)
    }
}

pub fn layout<'a>(root: &'a Node, cb: (f32, f32), ctx: &Ctx) -> Placed<'a> {
    let mut p = size(root, cb, Some(cb.0), Some(cb.1), 16.0, ctx);
    let (x, y) = abs_pos(root, cb, p.w, p.h, p.em, ctx);
    p.x = x;
    p.y = y;
    p
}

struct Edges {
    pad: [f32; 4],
    bor: [f32; 4],
}

fn edges(n: &Node, cbw: f32, em: f32, ctx: &Ctx) -> Edges {
    let pad = n.layout.padding.map(|l| ctx.len(&l, cbw, em));
    let bor = n.look.border.as_ref().map(|b| b.width.map(|l| ctx.len(&l, cbw, em))).unwrap_or([0.0; 4]);
    Edges { pad, bor }
}

#[allow(clippy::too_many_arguments)]
fn text_lines(n: &Node, text: &str, em_parent: f32, ctx: &Ctx, extra_w: f32, extra_h: f32, wrap: Option<f32>, parent_h: f32) -> TextLines {
    let s = n.text.clone().unwrap_or_default();
    let font = ctx.font_of(&s);
    let mut size = ctx.len(&s.size, em_parent, em_parent);
    let measure = |size: f32| -> (Vec<(String, f32)>, f32, f32) {
        let spacing = ctx.len(&s.spacing, 0.0, size);
        let lines: Vec<(String, f32)> = text
            .split('\n')
            .map(|l| {
                let n = l.chars().count() as f32;
                let w = if s.vertical { n * (size + spacing) } else { ctx.measure.width(&font, s.weight, l, size) + spacing * n };
                (l.to_string(), w)
            })
            .collect();
        let long = lines.iter().map(|l| l.1).fold(0.0, f32::max);
        let across = lines.len() as f32 * s.line_height * size;
        if s.vertical {
            (lines, across, long)
        } else {
            (lines, long, across)
        }
    };
    if let (Some(most), false) = (s.fit_lines, s.vertical) {
        let room = wrap.unwrap_or(f32::INFINITY) - extra_w;
        let base = size;
        let mut f = 1.0f32;
        loop {
            let size = base * f;
            let spacing = ctx.len(&s.spacing, 0.0, size);
            let width = |t: &str| ctx.measure.width(&font, s.weight, t, size) + spacing * t.chars().count() as f32;
            let lines = if most <= 1 { text.split('\n').map(String::from).collect() } else { wrap_text(text, room, f > 0.62, s.balance, &width) };
            let long = lines.iter().map(|l| width(l)).fold(0.0, f32::max);
            let tall = lines.len() as f32 * s.line_height * size;
            let fit_h = s.fit_box.or((s.fit_parent && parent_h > 0.0).then_some(parent_h));
            let ok = long <= room + 1.0 && lines.len() as u32 <= most.max(1) && fit_h.is_none_or(|b| tall + extra_h <= b + 1.0);
            if ok || f - 0.03 <= 0.16 {
                return TextLines { size, lines: lines.into_iter().map(|l| { let w = width(&l); (l, w) }).collect() };
            }
            f -= 0.03;
        }
    }
    let (_, w, h) = measure(size);
    if let Some(most) = s.max_h {
        if h + extra_h > most {
            size *= most / (h + extra_h);
        }
    } else if let Some(most) = s.max_w {
        if w + extra_w > most {
            size *= most / (w + extra_w);
        }
    }
    TextLines { size, lines: measure(size).0 }
}

fn no_start(c: char) -> bool {
    "，。、：；！？）」』》】…,.!?;:%".contains(c)
}

const UNIT1: &str = "元角块毛天日月年号时分秒岁个次件斤克米折人位条张台辆套盒瓶袋箱间层楼期名度倍成万千百亿周";
const UNIT2: [&str; 13] = ["公里", "公斤", "小时", "分钟", "平米", "千克", "毫升", "厘米", "千米", "万元", "周年", "个月", "星期"];

fn tokens(para: &str) -> Vec<String> {
    let cs: Vec<char> = para.chars().collect();
    let mut toks: Vec<String> = Vec::new();
    for (i, &c) in cs.iter().enumerate() {
        if no_start(c) && toks.last().is_some_and(|t| t.trim().is_empty()) {
            if let Some(j) = toks.iter().rposition(|t| !t.trim().is_empty()) {
                let spaces = toks.split_off(j + 1);
                toks[j].extend(spaces);
            }
        }
        let glue = match toks.last() {
            Some(t) => {
                let last = t.chars().last().unwrap_or(' ');
                let num = t.chars().any(|x| x.is_ascii_digit());
                no_start(c)
                    || (c.is_ascii_alphanumeric() && last.is_ascii_alphanumeric())
                    || (c.is_ascii_digit() && matches!(last, '.' | ',') && num)
                    || (num && last.is_ascii_digit() && (UNIT1.contains(c) || UNIT2.iter().any(|u| u.starts_with(c))))
                    || (c == ' ' && last.is_ascii_digit() && cs.get(i + 1).is_some_and(|n| !n.is_ascii() && !no_start(*n)))
                    || (num && last == ' ' && t.trim_end().ends_with(|x: char| x.is_ascii_digit()))
                    || (num && UNIT2.iter().any(|u| t.ends_with(u.chars().next().unwrap()) && u.ends_with(c) && u.chars().count() == 2))
                    || (c == '/' && num)
                    || (last == '/' && num)
            }
            None => false,
        };
        if glue {
            toks.last_mut().unwrap().push(c);
        } else {
            toks.push(c.to_string());
        }
    }
    toks
}

fn visible(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace() && !no_start(*c)).count()
}

fn no_orphan(lines: &mut [String], room: f32, width: &dyn Fn(&str) -> f32) {
    for i in 1..lines.len() {
        if visible(&lines[i]) != 1 {
            continue;
        }
        let mut prev = tokens(&lines[i - 1]);
        let Some(last) = prev.pop() else { continue };
        let rest = prev.concat();
        let moved = format!("{}{}", last.trim_start(), lines[i]);
        if visible(&rest) >= 2 && width(&moved) <= room {
            lines[i - 1] = rest.trim_end().to_string();
            lines[i] = moved;
        }
    }
}

pub fn wrap_text(text: &str, room: f32, keep: bool, balance: bool, width: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let toks = tokens(para);
        let greedy = |room: f32| -> Vec<String> {
            let mut lines: Vec<String> = Vec::new();
            let mut cur = String::new();
            for t in &toks {
                let next = format!("{cur}{t}");
                if !cur.is_empty() && width(next.trim_end()) > room {
                    lines.push(cur.trim_end().to_string());
                    cur = t.trim_start().to_string();
                } else {
                    cur = next;
                }
                if !keep && width(&cur) > room && cur.chars().count() > 1 {
                    let mut part = String::new();
                    for ch in cur.chars() {
                        if !part.is_empty() && !no_start(ch) && !ch.is_whitespace() && width(&format!("{part}{ch}")) > room {
                            lines.push(std::mem::take(&mut part));
                        }
                        part.push(ch);
                    }
                    cur = part;
                }
            }
            if !cur.is_empty() || lines.is_empty() {
                lines.push(cur.trim_end().to_string());
            }
            lines
        };
        let mut lines = greedy(room);
        if balance && lines.len() > 1 && room.is_finite() {
            let n = lines.len();
            let (mut lo, mut hi) = (room / n as f32 * 0.5, room);
            for _ in 0..14 {
                let mid = (lo + hi) / 2.0;
                if greedy(mid).len() <= n {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            lines = greedy(hi);
        }
        no_orphan(&mut lines, room, width);
        out.extend(lines);
    }
    out
}

fn text_box(t: &TextLines, s: &TextStyle) -> (f32, f32) {
    let long = t.lines.iter().map(|l| l.1).fold(0.0, f32::max);
    let across = t.lines.len() as f32 * s.line_height * t.size;
    if s.vertical {
        (across, long)
    } else {
        (long, across)
    }
}

fn natural(n: &Node) -> Option<(f32, f32)> {
    match n.kind {
        Kind::Vector { view_box, .. } => Some((view_box[2], view_box[3])),
        Kind::Sticker { .. } => Some((256.0, 256.0)),
        _ => None,
    }
}

fn size<'a>(n: &'a Node, cb: (f32, f32), fill_w: Option<f32>, fill_h: Option<f32>, em_parent: f32, ctx: &Ctx) -> Placed<'a> {
    let l = &n.layout;
    let em = em_parent;
    let e = edges(n, cb.0, em, ctx);
    let (ex_w, ex_h) = (e.pad[1] + e.pad[3] + e.bor[1] + e.bor[3], e.pad[0] + e.pad[2] + e.bor[0] + e.bor[2]);
    let margin = l.margin.map(|m| ctx.len(&m, cb.0, em));
    let max_w = l.max_width.filter(|v| v.pct == 0.0 || cb.0 > 0.0).map(|v| ctx.len(&v, cb.0, em));
    let max_h = l.max_height.filter(|v| v.pct == 0.0 || cb.1 > 0.0).map(|v| ctx.len(&v, cb.1, em));
    let mut w = l.width.map(|v| ctx.len(&v, cb.0, em));
    if w.is_none() && l.abs {
        if let (Some(a), Some(b)) = (l.left, l.right) {
            w = Some(cb.0 - ctx.len(&a, cb.0, em) - ctx.len(&b, cb.0, em) - margin[1] - margin[3]);
        }
    }
    if w.is_none() {
        w = fill_w;
    }
    let w = w.map(|w| max_w.map_or(w, |m| w.min(m)));
    let text = match &n.kind {
        Kind::Text { text, .. } => {
            let wrap = w.or(max_w).or(Some(cb.0 - margin[1] - margin[3]).filter(|x| *x > 0.0));
            Some(text_lines(n, text, em_parent, ctx, ex_w, ex_h, wrap, cb.1 - margin[0] - margin[2]))
        }
        _ => None,
    };
    let em = text.as_ref().map(|t| t.size).unwrap_or(em);
    let e = if text.is_some() { edges(n, cb.0, em, ctx) } else { e };
    let (ex_w, ex_h) = (e.pad[1] + e.pad[3] + e.bor[1] + e.bor[3], e.pad[0] + e.pad[2] + e.bor[0] + e.bor[2]);
    let mut w = w;
    let mut h = l.height.map(|v| ctx.len(&v, cb.1, em));
    if h.is_none() && l.abs {
        if let (Some(a), Some(b)) = (l.top, l.bottom) {
            h = Some(cb.1 - ctx.len(&a, cb.1, em) - ctx.len(&b, cb.1, em) - margin[0] - margin[2]);
        }
    }
    if h.is_none() {
        h = fill_h;
    }
    let mut h = h.map(|h| max_h.map_or(h, |m| h.min(m)));
    if let (None, None, Some((nw, nh))) = (w, h, natural(n)) {
        w = Some(nw);
        h = Some(nh);
    } else if let (Some(ww), None, Some((nw, nh))) = (w, h, natural(n)) {
        h = Some(ww * nh / nw);
    } else if let (None, Some(hh), Some((nw, nh))) = (w, h, natural(n)) {
        w = Some(hh * nw / nh);
    }

    if matches!(n.kind, Kind::Vector { .. }) {
        let (w, h) = (w.unwrap_or(300.0), h.unwrap_or(150.0));
        return Placed { node: n, x: 0.0, y: 0.0, w, h, em, text, kids: n.children.iter().map(vector_kid).collect() };
    }
    let inner_w = w.map(|w| (w - ex_w).max(0.0));
    let flow_kids: Vec<&Node> = n.children.iter().filter(|c| !c.layout.abs).collect();
    let mut kids: Vec<Placed> = Vec::new();
    let avail = (w.or(max_w).unwrap_or(cb.0 - margin[1] - margin[3]) - ex_w).max(0.0);
    let (cw, ch) = arrange(n, &flow_kids, inner_w, h.map(|h| (h - ex_h).max(0.0)), avail, em, ctx, &mut kids);
    let (tw, th) = text.as_ref().map(|t| text_box(t, n.text.as_ref().unwrap())).unwrap_or((0.0, 0.0));
    let w = w.unwrap_or_else(|| max_w.map_or(cw.max(tw) + ex_w, |m| (cw.max(tw) + ex_w).min(m)));
    let h = h.unwrap_or_else(|| max_h.map_or(ch.max(th) + ex_h, |m| (ch.max(th) + ex_h).min(m)));
    for k in &mut kids {
        k.x += e.bor[3] + e.pad[3];
        k.y += e.bor[0] + e.pad[0];
    }
    let pbox = (w - e.bor[1] - e.bor[3], h - e.bor[0] - e.bor[2]);
    let mut abs: Vec<(usize, Placed)> = Vec::new();
    for (i, c) in n.children.iter().enumerate().filter(|(_, c)| c.layout.abs) {
        let mut p = size(c, pbox, None, None, em, ctx);
        let (x, y) = abs_pos(c, pbox, p.w, p.h, em, ctx);
        p.x = x + e.bor[3];
        p.y = y + e.bor[0];
        abs.push((i, p));
    }
    let mut all = Vec::with_capacity(n.children.len());
    let mut flow = kids.into_iter();
    let mut abs = abs.into_iter().peekable();
    for (i, c) in n.children.iter().enumerate() {
        if c.layout.abs {
            if let Some((_, p)) = abs.next_if(|(j, _)| *j == i) {
                all.push(p);
            }
        } else if let Some(p) = flow.next() {
            all.push(p);
        }
    }
    Placed { node: n, x: 0.0, y: 0.0, w, h, em, text, kids: all }
}

fn vector_kid(n: &Node) -> Placed<'_> {
    Placed { node: n, x: 0.0, y: 0.0, w: 0.0, h: 0.0, em: 0.0, text: None, kids: n.children.iter().map(vector_kid).collect() }
}

fn abs_pos(n: &Node, cb: (f32, f32), w: f32, h: f32, em: f32, ctx: &Ctx) -> (f32, f32) {
    let l = &n.layout;
    let m = l.margin.map(|m| ctx.len(&m, cb.0, em));
    let x = match (l.left, l.right) {
        (Some(a), _) => ctx.len(&a, cb.0, em) + m[3],
        (None, Some(b)) => cb.0 - ctx.len(&b, cb.0, em) - w - m[1],
        _ => m[3],
    };
    let y = match (l.top, l.bottom) {
        (Some(a), _) => ctx.len(&a, cb.1, em) + m[0],
        (None, Some(b)) => cb.1 - ctx.len(&b, cb.1, em) - h - m[2],
        _ => m[0],
    };
    (x, y)
}

#[allow(clippy::too_many_arguments)]
fn arrange<'a>(n: &Node, kids: &[&'a Node], cw: Option<f32>, chh: Option<f32>, avail: f32, em: f32, ctx: &Ctx, out: &mut Vec<Placed<'a>>) -> (f32, f32) {
    let l = &n.layout;
    let cbw = cw.unwrap_or(avail);
    let cb = (cbw, chh.unwrap_or(0.0));
    let gap = ctx.len(&l.gap, cbw, em);
    let margins = |c: &Node| c.layout.margin.map(|m| ctx.len(&m, cbw, em));
    match l.flow {
        Flow::Block => {
            let mut y = 0.0f32;
            let mut wmax = 0.0f32;
            for c in kids {
                let m = margins(c);
                let fill = if c.layout.hug { None } else { cw.map(|w| w - m[1] - m[3]) };
                let mut p = size(c, cb, fill, None, em, ctx);
                y += m[0];
                p.x = m[3];
                p.y = y;
                y += p.h + m[2];
                wmax = wmax.max(p.w + m[1] + m[3]);
                out.push(p);
            }
            if cw.is_none() {
                for (p, c) in out.iter_mut().zip(kids) {
                    if !c.layout.hug && c.layout.width.is_none() && p.w < wmax {
                        let m = margins(c);
                        let mut q = size(c, (wmax, cb.1), Some(wmax - m[1] - m[3]), None, em, ctx);
                        q.x = p.x;
                        q.y = p.y;
                        *p = q;
                    }
                }
            }
            (wmax, y)
        }
        Flow::Row | Flow::Column => {
            let row = l.flow == Flow::Row;
            let align = l.align.unwrap_or(Align::Stretch);
            let mut items: Vec<Placed> = kids
                .iter()
                .map(|c| {
                    let m = margins(c);
                    let fill_w = if !row && align == Align::Stretch && !c.layout.hug { cw.map(|w| w - m[1] - m[3]) } else { None };
                    size(c, cb, fill_w, None, em, ctx)
                })
                .collect();
            let room_main = if row { cw } else { chh };
            let grow: f32 = kids.iter().map(|c| c.layout.grow).sum();
            if let (Some(room), true) = (room_main, grow > 0.0) {
                let fixed: f32 = items.iter().zip(kids).filter(|(_, c)| c.layout.grow <= 0.0).map(|(p, c)| {
                    let m = margins(c);
                    if row { p.w + m[1] + m[3] } else { p.h + m[0] + m[2] }
                }).sum::<f32>()
                    + gap * (items.len().saturating_sub(1)) as f32;
                let avail = (room - fixed).max(0.0);
                for (p, c) in items.iter_mut().zip(kids.iter()) {
                    if c.layout.grow > 0.0 {
                        let m = margins(c);
                        let share = avail * c.layout.grow / grow - if row { m[1] + m[3] } else { m[0] + m[2] };
                        *p = if row { size(c, cb, Some(share), None, em, ctx) } else { size(c, cb, Some(p.w), Some(share), em, ctx) };
                    }
                }
            }
            if row {
                let room = cw.unwrap_or(avail);
                let used: f32 = items.iter().zip(kids).map(|(p, c)| p.w + margins(c)[1] + margins(c)[3]).sum::<f32>() + gap * items.len().saturating_sub(1) as f32;
                let soft: f32 = items.iter().zip(kids).filter(|(_, c)| c.text.as_ref().is_some_and(|t| t.fit_lines.is_some())).map(|(p, _)| p.w).sum();
                if room > 0.0 && used > room + 0.5 && soft > 0.0 {
                    let k = ((soft - (used - room)) / soft).max(0.0);
                    for (p, c) in items.iter_mut().zip(kids.iter()) {
                        if c.text.as_ref().is_some_and(|t| t.fit_lines.is_some()) {
                            *p = size(c, cb, Some(p.w * k), None, em, ctx);
                        }
                    }
                }
            }
            let main: f32 = items.iter().zip(kids).map(|(p, c)| {
                let m = margins(c);
                if row { p.w + m[1] + m[3] } else { p.h + m[0] + m[2] }
            }).sum::<f32>()
                + gap * (items.len().saturating_sub(1)) as f32;
            let cross = items.iter().zip(kids).map(|(p, c)| {
                let m = margins(c);
                if row { p.h + m[0] + m[2] } else { p.w + m[1] + m[3] }
            }).fold(0.0, f32::max);
            let room_cross = if row { chh } else { cw }.unwrap_or(cross);
            if row {
                for (p, c) in items.iter_mut().zip(kids.iter()) {
                    let m = margins(c);
                    if (align == Align::Stretch || c.layout.stretch_self) && c.layout.height.is_none() && (p.h + m[0] + m[2] - room_cross).abs() > 0.5 {
                        *p = size(c, cb, Some(p.w), Some(room_cross - m[0] - m[2]), em, ctx);
                    }
                }
            }
            let over = room_main.map(|r| r - main).unwrap_or(0.0);
            let free = over.max(0.0);
            let n_items = items.len();
            let (mut at, step) = match l.justify.unwrap_or(Justify::Start) {
                Justify::Start => (0.0, gap),
                Justify::Center => (over / 2.0, gap),
                Justify::End => (over, gap),
                Justify::Between => (0.0, if n_items > 1 { gap + free / (n_items - 1) as f32 } else { gap }),
            };
            for (p, c) in items.iter_mut().zip(kids) {
                let m = margins(c);
                let (size_main, size_cross) = if row { (p.w, p.h) } else { (p.h, p.w) };
                let (m0, m1, c0, c1) = if row { (m[3], m[1], m[0], m[2]) } else { (m[0], m[2], m[3], m[1]) };
                let off = match if c.layout.stretch_self { Align::Stretch } else { align } {
                    Align::Start | Align::Stretch => c0,
                    Align::Center => (room_cross - size_cross - c0 - c1) / 2.0 + c0,
                    Align::End => room_cross - size_cross - c1,
                };
                at += m0;
                if row {
                    p.x = at;
                    p.y = off;
                } else {
                    p.x = off;
                    p.y = at;
                }
                at += size_main + m1 + step;
            }
            out.extend(items);
            if row {
                (main, cross)
            } else {
                (cross, main)
            }
        }
        Flow::Stack | Flow::Overlap => {
            let align = l.align.unwrap_or(Align::Stretch);
            let mut items: Vec<Placed> = kids
                .iter()
                .map(|c| {
                    let m = margins(c);
                    let fill = if align == Align::Stretch && !c.layout.hug { cw.map(|w| w - m[1] - m[3]) } else { None };
                    size(c, cb, fill, None, em, ctx)
                })
                .collect();
            let wmax = items.iter().map(|p| p.w).fold(0.0, f32::max);
            let room_w = cw.unwrap_or(wmax);
            let overlap = l.flow == Flow::Overlap;
            let total = if overlap {
                items.iter().map(|p| p.h).fold(0.0, f32::max)
            } else {
                items.iter().map(|p| p.h).sum::<f32>() + gap * items.len().saturating_sub(1) as f32
            };
            let room_h = chh.unwrap_or(total);
            let mut y = match l.justify.unwrap_or(Justify::Start) {
                Justify::Center => (room_h - total) / 2.0,
                Justify::End => room_h - total,
                _ => 0.0,
            };
            for (p, c) in items.iter_mut().zip(kids) {
                let m = margins(c);
                p.x = match align {
                    Align::Center => (room_w - p.w) / 2.0,
                    Align::End => room_w - p.w - m[1],
                    _ => m[3],
                };
                if overlap {
                    p.y = match l.justify.unwrap_or(Justify::Start) {
                        Justify::Center => (room_h - p.h) / 2.0,
                        Justify::End => room_h - p.h,
                        _ => 0.0,
                    };
                } else {
                    p.y = y + m[0];
                    y += p.h + gap;
                }
            }
            out.extend(items);
            (wmax, total)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Layout};

    fn w(s: &str) -> f32 {
        s.chars().map(|c| if c.is_ascii() { 0.5 } else { 1.0 }).sum()
    }

    #[test]
    fn 折行不拆数字和单位_不剩单个字() {
        let ok = |text: &str, room: f32, balance: bool| {
            let lines = wrap_text(text, room, true, balance, &w);
            for (i, l) in lines.iter().enumerate() {
                assert!(lines.len() == 1 || visible(l) > 1, "{text} 折成 {lines:?}：第 {} 行只剩一个字", i + 1);
                let first = l.chars().next().unwrap_or(' ');
                assert!(!(UNIT1.contains(first) && i > 0 && lines[i - 1].trim_end().ends_with(|c: char| c.is_ascii_digit())), "{text} 折成 {lines:?}：数字跟单位拆开了");
                assert!(!l.starts_with('/'), "{text} 折成 {lines:?}：斜杠到了行首");
            }
            lines
        };
        assert_eq!(ok("日租价398元", 5.0, false), ["日租价", "398元"]);
        assert_eq!(ok("汉兰达 2026 款", 4.0, false), ["汉兰达", "2026 款"]);
        assert_eq!(ok("现价39.9元/盒", 4.0, false), ["现价", "39.9元/盒"]);
        assert_eq!(ok("免费送3个月", 4.5, false), ["免费送", "3个月"]);
        assert_eq!(ok("百公里只要100公里", 6.0, false), ["百公里只要", "100公里"]);
        assert_eq!(ok("七座大空间行李也放得下好", 11.0, false), ["七座大空间行李也放得", "下好"]);
        assert_eq!(ok("手工桂花糕好", 5.0, false), ["手工桂花", "糕好"]);
        ok("这是一个特别特别长的标题用来看会不会挤出画面", 7.0, true);
    }

    fn text(s: &str, size: f32) -> Node {
        Node {
            kind: Kind::Text { text: s.into(), field: None },
            layout: Layout { hug: true, ..Default::default() },
            text: Some(TextStyle { size: Len::px(size), line_height: 1.0, ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn 居中的一列和自动缩小() {
        let mut big = text("新店开业", 100.0);
        big.text.as_mut().unwrap().max_w = Some(300.0);
        let col = Node {
            layout: Layout { abs: true, left: Some(Len::px(0.0)), right: Some(Len::px(0.0)), top: Some(Len::px(1000.0)), flow: Flow::Column, align: Some(Align::Center), gap: Len::px(20.0), ..Default::default() },
            children: vec![big, text("地址", 50.0)],
            ..Default::default()
        };
        let root = Node { children: vec![col], ..Default::default() };
        let ctx = Ctx { stage: (1080.0, 1920.0), measure: &Approx, font: "hei".into() };
        let p = layout(&root, (1080.0, 1920.0), &ctx);
        let c = &p.kids[0];
        assert_eq!((c.x, c.y, c.w), (0.0, 1000.0, 1080.0));
        let t = &c.kids[0];
        assert!((t.text.as_ref().unwrap().size - 75.0).abs() < 0.01);
        assert!((t.w - 300.0).abs() < 0.01);
        assert!((t.x - 390.0).abs() < 0.01);
        let s = &c.kids[1];
        assert!((s.y - (75.0 + 20.0)).abs() < 0.01);
        assert!((s.x - 490.0).abs() < 0.01);
    }

    #[test]
    fn 右下角定位和两头分开() {
        let chip = Node { layout: Layout { abs: true, right: Some(Len::px(60.0)), bottom: Some(Len::px(100.0)), width: Some(Len::px(200.0)), height: Some(Len::px(80.0)), ..Default::default() }, ..Default::default() };
        let row = Node {
            layout: Layout { abs: true, left: Some(Len::px(0.0)), width: Some(Len::px(1000.0)), flow: Flow::Row, justify: Some(Justify::Between), ..Default::default() },
            children: vec![text("甲", 100.0), text("乙", 100.0), text("丙", 100.0)],
            ..Default::default()
        };
        let root = Node { children: vec![chip, row], ..Default::default() };
        let ctx = Ctx { stage: (1080.0, 1920.0), measure: &Approx, font: "hei".into() };
        let p = layout(&root, (1080.0, 1920.0), &ctx);
        assert_eq!((p.kids[0].x, p.kids[0].y), (820.0, 1740.0));
        let xs: Vec<f32> = p.kids[1].kids.iter().map(|k| k.x).collect();
        assert_eq!(xs, vec![0.0, 450.0, 900.0]);
    }
}
