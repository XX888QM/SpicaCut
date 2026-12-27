
use crate::anim::{self, Phase};
use crate::layout::Fit;
use crate::raster::{GlyphState, Mark};
use crate::style::{Rgba, TextStyle};
use crate::{hash_of, put, Drawn, TextEngine};
use std::sync::Arc;
use tiny_skia::{Pixmap, Rect, Transform};

pub type Us = i64;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: Us,
    pub end: Us,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cue {
    pub text: String,
    pub words: Vec<Word>,
    pub second: Option<String>,
    pub duration: Us,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Karaoke {
    #[default]
    Sung,
    Word,
    Box,
    Pop,
    Color,
    Reveal,
    Fade,
    Rise,
    PopIn,
    Blur,
    Grow,
    Bump,
    Mark,
    Underline,
}

impl Karaoke {
    pub const ALL: [Karaoke; 14] = [
        Karaoke::Sung,
        Karaoke::Word,
        Karaoke::Box,
        Karaoke::Pop,
        Karaoke::Color,
        Karaoke::Reveal,
        Karaoke::Fade,
        Karaoke::Rise,
        Karaoke::PopIn,
        Karaoke::Blur,
        Karaoke::Grow,
        Karaoke::Bump,
        Karaoke::Mark,
        Karaoke::Underline,
    ];
    fn by_word(self) -> bool {
        matches!(self, Karaoke::Sung | Karaoke::Word | Karaoke::Box | Karaoke::Pop)
    }
}

fn ease_out(k: f32) -> f32 {
    crate::anim::bezier(0.0, 0.0, 0.58, 1.0, k)
}

fn word_fx(k: Karaoke, a: f32, g: &crate::layout::Glyph, st: &mut GlyphState, marks: &mut Vec<Mark>, color: Rgba) {
    let s = g.size;
    let p = |dur: f32| (a / dur).clamp(0.0, 1.0);
    let move_scale = |st: &mut GlyphState, sc: f32, dy: f32| {
        let (cx, cy) = g.center;
        st.transform = st.transform.pre_concat(Transform::from_translate(cx, cy + dy).pre_scale(sc, sc).pre_translate(-cx, -cy));
    };
    let future = a < 0.0;
    match k {
        Karaoke::Color => st.highlight = if future { 0.0 } else { 1.0 },
        Karaoke::Reveal => st.opacity *= if future { 0.0 } else { 1.0 },
        Karaoke::Fade => st.opacity *= if future { 0.0 } else { ease_out(p(0.35)) },
        Karaoke::Rise => {
            let e = crate::anim::bezier(0.2, 0.8, 0.2, 1.0, p(0.4));
            st.opacity *= if future { 0.0 } else { e };
            move_scale(st, 1.0, (1.0 - e) * 0.5 * s);
        }
        Karaoke::PopIn => {
            let e = crate::anim::bezier(0.3, 1.7, 0.5, 1.0, p(0.35));
            st.opacity *= if future { 0.0 } else { e.clamp(0.0, 1.0) };
            move_scale(st, 0.3 + 0.7 * e, 0.0);
        }
        Karaoke::Blur => {
            let e = ease_out(p(0.45));
            st.opacity *= if future { 0.0 } else { e };
            st.blur = (1.0 - e) * 0.25 * s;
        }
        Karaoke::Grow if !future => {
            let e = ease_out(p(0.5));
            move_scale(st, 1.2 - 0.2 * e, 0.0);
            st.tint = 1.0 - e;
        }
        Karaoke::Bump if !future => {
            let q = p(0.45);
            let up = if q < 0.35 { ease_out(q / 0.35) } else { 1.0 - ease_out((q - 0.35) / 0.65) };
            move_scale(st, 1.0 + 0.12 * up, -0.25 * s * up);
            st.tint = up;
        }
        Karaoke::Mark if !future => {
            let fade = 1.0 - ease_out(p(0.6));
            if let Some(r) = Rect::from_xywh(g.x, g.center.1 - 0.62 * s, g.advance, 1.24 * s) {
                let mut c = color;
                c.0[3] = (c.0[3] as f32 * fade).round() as u8;
                if c.0[3] > 0 {
                    marks.push(Mark { rect: r, radius: 0.0, color: c });
                }
            }
            st.tint = fade;
        }
        Karaoke::Underline if !future => {
            if let Some(r) = Rect::from_xywh(g.x, g.y + 0.12 * s, g.advance, 0.1 * s) {
                marks.push(Mark { rect: r, radius: 0.0, color });
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Top,
    Middle,
    Bottom,
}

impl Place {
    pub fn center_y(self, w: u32, h: u32) -> f32 {
        let tall = h > w;
        let at = match (self, tall) {
            (Place::Top, true) => 0.18,
            (Place::Bottom, true) => 0.72,
            (Place::Top, false) => 0.1,
            (Place::Bottom, false) => 0.88,
            (Place::Middle, _) => 0.5,
        };
        (at - 0.5) * h as f32
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptionStyle {
    pub text: TextStyle,
    pub second: Option<TextStyle>,
    pub highlight: Option<Rgba>,
    pub karaoke: Karaoke,
    pub max_width: f32,
    pub balance: bool,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        CaptionStyle {
            text: crate::presets::caption_look("outline").unwrap_or_default(),
            second: None,
            highlight: None,
            karaoke: Karaoke::Sung,
            max_width: 0.84,
            balance: true,
        }
    }
}

pub struct Caption<'a> {
    pub cue: &'a Cue,
    pub t: Us,
    pub style: &'a CaptionStyle,
    pub frame_w: u32,
    pub anims: &'a [(Phase, &'a str, f32)],
}

fn is_mark(c: char) -> bool {
    c.is_whitespace() || c.is_ascii_punctuation() || "，。、！？；：“”‘’（）《》【】「」…—·～".contains(c)
}

pub fn char_times(cue: &Cue) -> Vec<Option<(Us, Us, usize)>> {
    let chars: Vec<char> = cue.text.chars().collect();
    let mut out = vec![None; chars.len()];
    let mut at = 0;
    let mut any = false;
    for (wi, w) in cue.words.iter().enumerate() {
        let wc: Vec<char> = w.text.chars().filter(|c| !c.is_whitespace()).collect();
        if wc.is_empty() {
            continue;
        }
        let Some(i) = (at..chars.len()).find(|&i| chars[i..].starts_with(&wc)) else { continue };
        let timed: Vec<usize> = (i..i + wc.len()).filter(|&k| !is_mark(chars[k])).collect();
        let n = timed.len().max(1) as i64;
        for (j, &k) in timed.iter().enumerate() {
            let span = w.end - w.start;
            out[k] = Some((w.start + span * j as i64 / n, w.start + span * (j as i64 + 1) / n, wi));
        }
        at = i + wc.len();
        any = true;
    }
    if !any {
        let timed: Vec<usize> = (0..chars.len()).filter(|&k| !is_mark(chars[k])).collect();
        let n = timed.len().max(1) as i64;
        for (j, &k) in timed.iter().enumerate() {
            out[k] = Some((cue.duration * j as i64 / n, cue.duration * (j as i64 + 1) / n, j));
        }
    }
    out
}

impl TextEngine {
    pub fn draw_caption(&mut self, c: &Caption) -> Drawn {
        let st = c.style;
        let fit = Fit { max: Some(c.frame_w as f32 * st.max_width), balance: st.balance };
        let hl = st.highlight.map(|h| if matches!(st.karaoke, Karaoke::Box | Karaoke::Mark) { h.readable_on() } else { h });
        let p = self.prepare(&c.cue.text, &st.text, fit, hl);
        let a = anim::sample(&p.layout, c.anims);
        let mut states = a.glyphs.clone().unwrap_or_else(|| vec![GlyphState::default(); p.layout.glyphs.len()]);
        let mut marks = Vec::new();
        if let Some(color) = st.highlight {
            let times = char_times(c.cue);
            let t = c.t;
            let active_word = times.iter().flatten().find(|(s, e, _)| t >= *s && t < *e).map(|x| x.2);
            let mut lit_before = 0.0f32;
            let mut said_before: Us = 0;
            for (i, g) in p.layout.glyphs.iter().enumerate() {
                let tm = times.get(g.char_index).copied().flatten();
                if !st.karaoke.by_word() {
                    let s = tm.map_or(said_before, |x| x.0);
                    said_before = s;
                    word_fx(st.karaoke, (t - s) as f32 / 1e6, g, &mut states[i], &mut marks, color);
                    continue;
                }
                let h = match (st.karaoke, tm) {
                    (Karaoke::Sung, Some((s, e, _))) => ((t - s) as f32 / (e - s).max(1) as f32).clamp(0.0, 1.0),
                    (Karaoke::Sung, None) => lit_before,
                    (_, Some((_, _, w))) if Some(w) == active_word => 1.0,
                    _ => 0.0,
                };
                lit_before = if h >= 1.0 { 1.0 } else { 0.0 };
                states[i].highlight = h;
                if h >= 1.0 && st.karaoke == Karaoke::Pop {
                    let (cx, cy) = g.center;
                    states[i].transform = states[i].transform.pre_concat(
                        Transform::from_translate(cx, cy).pre_scale(1.08, 1.08).pre_translate(-cx, -cy),
                    );
                }
                if h >= 1.0 && st.karaoke == Karaoke::Box {
                    let s = g.size;
                    let r = Rect::from_xywh(g.x - 0.14 * s, g.center.1 - 0.62 * s, g.advance + 0.28 * s, 1.24 * s);
                    if let Some(r) = r {
                        let joined = marks.last_mut().and_then(|m: &mut Mark| {
                            (m.rect.top() == r.top() && (m.rect.right() - r.left()).abs() < 0.5 * s).then_some(m)
                        });
                        match joined {
                            Some(m) => m.rect = Rect::from_ltrb(m.rect.left(), r.top(), r.right(), r.bottom()).unwrap_or(m.rect),
                            None => marks.push(Mark { rect: r, radius: 0.18 * s, color }),
                        }
                    }
                }
            }
        }
        let any = a.glyphs.is_some() || st.highlight.is_some();
        let mut main = self.draw(&p, any.then_some(&states[..]), &marks);
        main.block = a.block;
        let Some(second) = c.cue.second.as_deref().filter(|s| !s.trim().is_empty()) else { return main };
        let s2 = st.second.clone().unwrap_or_else(|| TextStyle { size: st.text.size * 0.6, ..st.text.clone() });
        let p2 = self.prepare(second, &s2, fit, None);
        let a2 = anim::sample(&p2.layout, c.anims);
        let sub = self.draw(&p2, a2.glyphs.as_deref(), &[]);
        self.stack(&main, &sub, st.text.size * 0.15)
    }

    fn stack(&mut self, a: &Drawn, b: &Drawn, gap: f32) -> Drawn {
        let k = hash_of(&(a.key, b.key, gap.to_bits()));
        if let Some(d) = self.frames.get(&k) {
            return Drawn { block: a.block, ..d.clone() };
        }
        let (wa, ha) = a.size;
        let (wb, hb) = b.size;
        let pa = (-a.anchor.0, ha / 2.0 - a.anchor.1);
        let pb = (-b.anchor.0, ha + gap + hb / 2.0 - b.anchor.1);
        let h = ha + gap + hb;
        let [l, t, r, bt] = crate::raster::centered(
            [pa.0.min(pb.0).floor() as i32, pa.1.min(pb.1).floor() as i32, (pa.0 + a.image.width() as f32).max(pb.0 + b.image.width() as f32).ceil() as i32, (pa.1 + a.image.height() as f32).max(pb.1 + b.image.height() as f32).ceil() as i32],
            0.0,
            h / 2.0,
        )
        .map(|v| v as f32);
        let mut pm = Pixmap::new((r - l).max(1.0) as u32, (bt - t).max(1.0) as u32).expect("字幕图大小");
        for (img, p) in [(&a.image, pa), (&b.image, pb)] {
            crate::raster::blit(&mut pm, img, (p.0 - l).round() as i32, (p.1 - t).round() as i32);
        }
        let d = Drawn {
            image: Arc::new(pm),
            anchor: (-l, h / 2.0 - t),
            size: (wa.max(wb), h),
            block: a.block,
            scale: a.scale,
            key: k,
        };
        put(&mut self.frames, k, d.clone());
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_follow_words_and_skip_marks() {
        let cue = Cue {
            text: "大家好，欢迎".into(),
            words: vec![
                Word { text: "大家好".into(), start: 0, end: 300 },
                Word { text: "欢迎".into(), start: 500, end: 700 },
            ],
            second: None,
            duration: 800,
        };
        let t = char_times(&cue);
        assert_eq!(t[0], Some((0, 100, 0)));
        assert_eq!(t[2], Some((200, 300, 0)));
        assert_eq!(t[3], None);
        assert_eq!(t[5], Some((600, 700, 1)));
    }

    #[test]
    fn times_without_words_share_duration() {
        let cue = Cue { text: "一二，三四".into(), duration: 400, ..Default::default() };
        let t = char_times(&cue);
        assert_eq!(t[0], Some((0, 100, 0)));
        assert_eq!(t[2], None);
        assert_eq!(t[4], Some((300, 400, 3)));
    }

    #[test]
    fn safe_area() {
        assert_eq!(Place::Middle.center_y(1080, 1920), 0.0);
        assert!(Place::Bottom.center_y(1080, 1920) > 0.0);
        assert!(Place::Top.center_y(1080, 1920) < 0.0);
    }
}
