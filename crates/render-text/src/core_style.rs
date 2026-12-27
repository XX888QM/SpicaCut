
use crate::anim::Phase;
use crate::caption::{Caption, CaptionStyle, Cue, Karaoke, Word};
use crate::layout::Fit;
use crate::presets::word_art;
use crate::style::{Align, BoxStyle, Paint, Rgba, Shadow, Stroke, TextStyle};
use crate::{Drawn, TextEngine};
use yunxin_core as core;
use yunxin_core::query::AnimPhase;

fn rgba(c: core::Color) -> Rgba {
    Rgba(c.0)
}

fn paint(p: &core::Paint) -> Paint {
    match p {
        core::Paint::Solid(c) => Paint::Solid(rgba(*c)),
        core::Paint::Linear { angle, stops } => {
            Paint::Linear { angle: *angle as f32, stops: stops.iter().map(|(at, c)| (*at as f32, rgba(*c))).collect() }
        }
    }
}

pub fn text_style(s: &core::TextStyle, word_art_id: Option<&str>, scale: f32) -> TextStyle {
    let mut out = match word_art_id.and_then(word_art) {
        Some(w) => w,
        None => TextStyle {
            weight: s.weight,
            letter_spacing: s.letter_spacing as f32,
            line_height: s.line_height as f32,
            fill: paint(&s.fill),
            strokes: s.strokes.iter().map(|k| Stroke { color: rgba(k.color), width: k.width as f32 }).collect(),
            shadows: s
                .shadows
                .iter()
                .map(|k| Shadow { color: rgba(k.color), x: k.x as f32, y: k.y as f32, blur: k.blur as f32 })
                .collect(),
            background: s.background.as_ref().map(|b| BoxStyle {
                paint: paint(&b.paint),
                opacity: b.opacity as f32,
                radius: b.radius as f32,
                pad_x: b.pad_x as f32,
                pad_y: b.pad_y as f32,
            }),
            ..TextStyle::default()
        },
    };
    if !s.font.trim().is_empty() {
        out.families.insert(0, s.font.clone());
    }
    if word_art_id.is_some() && s.weight > 400 {
        out.weight = out.weight.max(s.weight);
    }
    out.size = (s.size as f32 * scale).max(1.0);
    out.italic |= s.italic;
    out.underline |= s.underline;
    out.vertical = s.vertical;
    out.align = match s.align {
        core::TextAlign::Left => Align::Left,
        core::TextAlign::Center => Align::Center,
        core::TextAlign::Right => Align::Right,
    };
    out
}

pub fn runs(r: &[core::TextRun]) -> Vec<crate::style::Run> {
    r.iter()
        .map(|x| crate::style::Run {
            from: x.from,
            to: x.to,
            family: x.font.clone().filter(|f| !f.trim().is_empty()),
            size: x.size.map(|v| v as f32),
            weight: x.weight,
            color: x.color.map(rgba),
        })
        .collect()
}

pub fn caption_style(c: &core::CaptionStyle, stage: (u32, u32), scale: f32) -> CaptionStyle {
    let text = text_style(&c.text, None, scale);
    CaptionStyle {
        second: c.second.as_ref().map(|s| text_style(s, None, scale)),
        text,
        highlight: c.highlight.map(rgba),
        karaoke: match c.karaoke {
            core::Karaoke::Sung => Karaoke::Sung,
            core::Karaoke::Word => Karaoke::Word,
            core::Karaoke::Box => Karaoke::Box,
            core::Karaoke::Pop => Karaoke::Pop,
            core::Karaoke::Color => Karaoke::Color,
            core::Karaoke::Reveal => Karaoke::Reveal,
            core::Karaoke::Fade => Karaoke::Fade,
            core::Karaoke::Rise => Karaoke::Rise,
            core::Karaoke::PopIn => Karaoke::PopIn,
            core::Karaoke::Blur => Karaoke::Blur,
            core::Karaoke::Grow => Karaoke::Grow,
            core::Karaoke::Bump => Karaoke::Bump,
            core::Karaoke::Mark => Karaoke::Mark,
            core::Karaoke::Underline => Karaoke::Underline,
        },
        max_width: c.max_width.map(|w| w as f32).unwrap_or(if stage.1 > stage.0 { 0.84 } else { 0.9 }),
        balance: c.balance,
    }
}

pub fn cue(c: &core::CueContent, duration: i64) -> Cue {
    Cue {
        text: c.text.clone(),
        words: c.words.iter().map(|w| Word { text: w.text.clone(), start: w.start, end: w.end }).collect(),
        second: c.second.clone(),
        duration,
    }
}

pub fn anims(layer: &core::Layer) -> Vec<(Phase, String, f32)> {
    layer
        .anims
        .iter()
        .map(|a| {
            let ph = match a.phase {
                AnimPhase::In => Phase::In,
                AnimPhase::Out => Phase::Out,
                AnimPhase::Loop => Phase::Loop,
            };
            (ph, a.name.clone(), a.progress as f32)
        })
        .collect()
}

impl TextEngine {
    pub fn draw_layer(&mut self, layer: &core::Layer, stage: (u32, u32), scale: f32) -> Option<Drawn> {
        let an = anims(layer);
        let an: Vec<(Phase, &str, f32)> = an.iter().map(|(p, n, k)| (*p, n.as_str(), *k)).collect();
        let mut d = match &layer.source {
            core::Source::Text(t) => {
                let base = layer.text_style.as_ref().unwrap_or(&t.style);
                let mut style = text_style(base, t.word_art.as_deref(), scale);
                style.runs = runs(&t.runs);
                let fit = Fit { max: t.max_width.map(|w| stage.0 as f32 * scale * w as f32), balance: false };
                Some(self.draw_text(&t.text, &style, fit, &an))
            }
            core::Source::Cue(c) => {
                let cs = layer.caption.clone().unwrap_or_default();
                let mut style = caption_style(&cs, stage, scale);
                if let Some(ts) = &layer.text_style {
                    style.text = text_style(ts, None, scale);
                }
                let cue = cue(c, layer.len);
                let frame_w = (stage.0 as f32 * scale).round() as u32;
                Some(self.draw_caption(&Caption { cue: &cue, t: if cue.words.is_empty() { layer.local } else { layer.source_time }, style: &style, frame_w, anims: &an }))
            }
            _ => None,
        };
        if let Some(d) = d.as_mut() {
            d.scale = scale;
        }
        d
    }
}
