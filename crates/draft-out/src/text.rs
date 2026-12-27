
use crate::Notes;
use serde_json::{json, Value};
use yunxin_core::{Color, Paint, TextAlign, TextStyle};

pub(crate) struct Glyph {
    pub glyph: Value,
    pub material: Value,
}

fn round4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn solid(c: Color) -> Value {
    let [r, g, b, a] = c.0.map(|v| v as f64 / 255.0);
    json!({ "alpha": a, "color": [r, g, b] })
}

pub(crate) fn glyph(s: &TextStyle, w: f64, h: f64, notes: &mut Notes, at: &str) -> Glyph {
    let fill = match &s.fill {
        Paint::Solid(c) => *c,
        Paint::Linear { stops, .. } => {
            notes.change("渐变色的字（剪映里用第一个颜色）", at);
            stops.first().map_or(Color::WHITE, |s| s.1)
        }
    };
    let mut strokes = s.strokes.iter().filter(|k| k.width > 0.0 && k.color.0[3] > 0);
    let strokes: Vec<Value> =
        strokes.next().map(|k| json!({ "width": k.width, "content": { "render_type": "solid", "solid": solid(k.color) } })).into_iter().collect();
    if s.strokes.len() > 1 {
        notes.change("多层描边（剪映里只有第一层）", at);
    }
    let shadow = s.shadows.iter().find(|d| d.color.0[3] > 0).map(|d| {
        let distance = d.x.hypot(d.y);
        let [r, g, b, a] = d.color.0.map(|v| round4(v as f64 / 255.0));
        json!({
            "alpha": a, "content": { "solid": { "color": [r, g, b] } },
            "distance": round4(distance * 100.0), "diffuse": round4(d.blur.max(0.0) / 6.0),
            "angle": if distance > 0.0 { round4((-d.y).atan2(d.x).to_degrees()) } else { -45.0 },
        })
    });
    if s.shadows.len() > 1 {
        notes.change("多层阴影、发光（剪映里只有第一层阴影）", at);
    }
    if s.background.is_some() {
        notes.lose("文字底框", at);
    }
    if s.vertical {
        notes.lose("竖排文字（剪映里是横排）", at);
    }
    if !s.font.is_empty() {
        notes.change(format!("字体「{}」（剪映里用它默认的字体）", s.font), at);
    }
    if (s.line_height - 1.2).abs() > 1e-6 {
        notes.change("行距（剪映里用它默认的）", at);
    }
    let size = round4(s.size * 144.0 / w.min(h).max(1.0)).max(1.0);
    let mut glyph = json!({
        "fill": { "alpha": 1, "content": { "render_type": "solid", "solid": solid(fill) } },
        "size": size, "bold": s.weight >= 600, "italic": s.italic, "underline": s.underline, "strokes": strokes,
    });
    if let Some(sh) = &shadow {
        glyph["shadows"] = json!([sh]);
    }
    let alignment = match s.align {
        TextAlign::Left => 0,
        TextAlign::Center => 1,
        TextAlign::Right => 2,
    };
    let check_flag = (if strokes.is_empty() { 7 } else { 15 }) | (if shadow.is_some() { 32 } else { 0 });
    Glyph { glyph, material: json!({ "alignment": alignment, "check_flag": check_flag, "letter_spacing": s.letter_spacing }) }
}
