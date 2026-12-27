
use crate::style::{Align, BoxStyle, Paint, Rgba, Shadow, Stroke, TextStyle};

const SMILEY: &[&str] = &["Smiley Sans", "PingFang SC", "Microsoft YaHei", "Noto Sans SC"];
const ROUND: &[&str] = &["ZCOOL KuaiLe", "Smiley Sans", "PingFang SC", "Microsoft YaHei"];
const PLAIN: &[&str] = &["PingFang SC", "Microsoft YaHei", "Noto Sans SC"];
const SONG: &[&str] = &["Songti SC", "STSong", "Noto Serif SC", "SimSun"];

pub const WORD_ART: &[(&str, &str, &str)] = &[
    ("outline", "白字黑边", "什么画面上都看得清"),
    ("pop", "黄字黑边", "热闹，抓眼睛"),
    ("tag-red", "红底白字", "促销、特价"),
    ("tag-yellow", "黄底黑字", "提示、重点"),
    ("tag-leaf", "叶绿招牌", "清爽，像店招"),
    ("marker", "荧光笔", "划重点"),
    ("gold", "鎏金", "贵气，适合片名"),
    ("chrome", "银亮", "冷、有质感"),
    ("sunset", "晚霞", "橙到粉的渐变"),
    ("lagoon", "海水", "蓝到绿的渐变"),
    ("neon-pink", "霓虹粉", "夜店、夜景"),
    ("neon-green", "霓虹绿", "亮、有科技感"),
    ("block-red", "立体红", "大标题，喜庆"),
    ("block-blue", "立体蓝", "大标题，稳重"),
    ("shift", "错位", "红蓝错开，年轻"),
    ("hollow", "空心字", "只有一圈边"),
    ("cute", "奶糖", "圆滚滚，适合吃的、孩子"),
    ("paper", "报纸", "宋体，像老报纸的标题"),
];

pub const WORD_ART_EN: &[(&str, &str, &str)] = &[
    ("outline", "White Outline", "Readable on any picture"),
    ("pop", "Yellow Pop", "Lively, eye-catching"),
    ("tag-red", "Red Tag", "Sales, deals"),
    ("tag-yellow", "Yellow Tag", "Tips, key points"),
    ("tag-leaf", "Green Sign", "Clean, like a shop sign"),
    ("marker", "Highlighter", "Mark key points"),
    ("gold", "Gold", "Luxurious, for titles"),
    ("chrome", "Chrome", "Cool, metallic"),
    ("sunset", "Sunset", "Orange-to-pink gradient"),
    ("lagoon", "Lagoon", "Blue-to-green gradient"),
    ("neon-pink", "Neon Pink", "Nightlife, night scenes"),
    ("neon-green", "Neon Green", "Bright, techy"),
    ("block-red", "3D Red", "Big titles, festive"),
    ("block-blue", "3D Blue", "Big titles, steady"),
    ("shift", "Offset", "Red-blue offset, youthful"),
    ("hollow", "Hollow", "Outline only"),
    ("cute", "Candy", "Round and soft, for food and kids"),
    ("paper", "Newspaper", "Serif, like an old headline"),
];

fn c(s: &str) -> Rgba {
    Rgba::css(s).unwrap_or(Rgba::CLEAR)
}
fn sh(x: f32, y: f32, blur: f32, color: &str) -> Shadow {
    Shadow { color: c(color), x, y, blur }
}
fn st(css_width: f32, color: &str) -> Stroke {
    Stroke { color: c(color), width: css_width / 2.0 }
}
fn bx(paint: Paint, pad_y: f32, pad_x: f32, radius: f32) -> Option<BoxStyle> {
    Some(BoxStyle { paint, opacity: 1.0, radius, pad_x, pad_y })
}
fn deep(color: &str, n: usize, step: f32) -> Vec<Shadow> {
    (1..=n).map(|i| sh(i as f32 * step, i as f32 * step, 0.0, color)).collect()
}
fn neon(a: &str, b: &str, b2: &str, d: &str) -> Vec<Shadow> {
    vec![sh(0.0, 0.0, 0.06, a), sh(0.0, 0.0, 0.16, b), sh(0.0, 0.0, 0.38, b2), sh(0.0, 0.0, 0.7, d)]
}

pub fn word_art(id: &str) -> Option<TextStyle> {
    let mut s = TextStyle {
        families: SMILEY.iter().map(|x| x.to_string()).collect(),
        weight: 800,
        letter_spacing: 0.02,
        line_height: 1.15,
        align: Align::Center,
        ..TextStyle::default()
    };
    let fam = |list: &[&str]| list.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let solid = |x: &str| Paint::Solid(c(x));
    match id {
        "outline" => s.strokes = vec![st(0.13, "#141414")],
        "pop" => {
            s.fill = solid("#ffd60a");
            s.strokes = vec![st(0.14, "#1a1204")];
            s.shadows = vec![sh(0.06, 0.08, 0.0, "#1a1204")];
        }
        "tag-red" | "tag-yellow" => {
            s.families = fam(PLAIN);
            let red = id == "tag-red";
            s.fill = solid(if red { "#ffffff" } else { "#1c1500" });
            s.background = bx(solid(if red { "#e5252a" } else { "#ffd60a" }), 0.12, 0.42, if red { 0.16 } else { 0.1 });
        }
        "tag-leaf" => {
            s.families = fam(PLAIN);
            s.fill = solid("#172000");
            s.background = bx(Paint::linear(180.0, &[("#c8ee53", None), ("#9cca1f", None)]), 0.14, 0.5, 0.6);
        }
        "marker" => {
            s.families = fam(PLAIN);
            s.fill = solid("#14170b");
            let g = Paint::linear(
                176.0,
                &[("transparent", Some(0.12)), ("#d7f36a", Some(0.13)), ("#c4ea42", Some(0.88)), ("transparent", Some(0.89))],
            );
            s.background = bx(g, 0.06, 0.4, 0.3);
        }
        "gold" => {
            s.families = fam(SONG);
            s.weight = 900;
            s.fill = Paint::linear(
                180.0,
                &[
                    ("#fff6d0", Some(0.08)),
                    ("#f3cf6b", Some(0.38)),
                    ("#b9832a", Some(0.56)),
                    ("#ffe9a6", Some(0.78)),
                    ("#c98f33", Some(1.0)),
                ],
            );
            s.shadows = vec![sh(0.0, 0.03, 0.0, "#5a3508"), sh(0.0, 0.06, 0.1, "rgb(0 0 0 / 0.6)")];
        }
        "chrome" => {
            s.fill = Paint::linear(
                180.0,
                &[
                    ("#ffffff", Some(0.1)),
                    ("#cfd6df", Some(0.42)),
                    ("#7d8896", Some(0.54)),
                    ("#eef2f6", Some(0.74)),
                    ("#a5aebb", Some(1.0)),
                ],
            );
            s.shadows = vec![sh(0.0, 0.025, 0.0, "#2b323c"), sh(0.0, 0.06, 0.1, "rgb(0 0 0 / 0.55)")];
        }
        "sunset" => {
            s.fill = Paint::linear(120.0, &[("#ffd166", Some(0.0)), ("#ff7b54", Some(0.45)), ("#f5418f", Some(1.0))]);
            s.shadows = vec![sh(0.0, 0.04, 0.07, "rgb(40 0 30 / 0.65)")];
        }
        "lagoon" => {
            s.fill = Paint::linear(120.0, &[("#9bf6e1", Some(0.0)), ("#2fc3f0", Some(0.5)), ("#4a6cf7", Some(1.0))]);
            s.shadows = vec![sh(0.0, 0.04, 0.07, "rgb(0 12 50 / 0.7)")];
        }
        "neon-pink" => {
            s.fill = solid("#fff0f8");
            s.shadows = neon("#ff5cb3", "#ff2d95", "#ff2d95", "#c4007a");
        }
        "neon-green" => {
            s.fill = solid("#f6ffe4");
            s.shadows = neon("#c5f04a", "#8ad100", "#6db800", "#3f7a00");
        }
        "block-red" => {
            s.fill = solid("#fff3d6");
            s.shadows = deep("#c3131a", 8, 0.014);
        }
        "block-blue" => s.shadows = deep("#1a48c9", 8, 0.014),
        "shift" => s.shadows = vec![sh(-0.045, -0.02, 0.0, "#00d9e8"), sh(0.045, 0.03, 0.0, "#ff2e63")],
        "hollow" => {
            s.families = fam(PLAIN);
            s.weight = 900;
            s.fill = Paint::Solid(Rgba::CLEAR);
            s.strokes = vec![st(0.035, "#ffffff")];
            s.shadows = vec![sh(0.0, 0.02, 0.05, "rgb(0 0 0 / 0.6)")];
            s.letter_spacing = 0.06;
        }
        "cute" => {
            s.families = fam(ROUND);
            s.weight = 400;
            s.fill = solid("#ff7aa2");
            s.strokes = vec![st(0.16, "#ffffff")];
            s.shadows = vec![sh(0.0, 0.05, 0.03, "rgb(190 60 110 / 0.5)")];
        }
        "paper" => {
            s.families = fam(SONG);
            s.weight = 900;
            s.fill = solid("#241b12");
            s.background = bx(solid("#f1e6cf"), 0.12, 0.4, 0.0);
            s.letter_spacing = 0.08;
        }
        _ => return None,
    }
    Some(s)
}

pub const CAPTION_LOOKS: &[(&str, &str)] = &[
    ("outline", "描边"),
    ("bar", "黑条"),
    ("bold", "粗描边"),
    ("yellow", "黄字"),
    ("clean", "干净"),
    ("soft-box", "半透明圆框"),
    ("white-box", "白底"),
    ("yellow-box", "黄底"),
    ("news", "新闻条"),
    ("variety", "综艺"),
    ("pink", "粉字白边"),
    ("blue-edge", "蓝边"),
    ("gold", "金字"),
    ("block", "硬阴影"),
    ("neon", "霓虹"),
    ("cinema", "电影"),
    ("type", "打字机"),
    ("thin", "细体"),
];

pub const CAPTION_LOOKS_EN: &[(&str, &str)] = &[
    ("outline", "Outline"),
    ("bar", "Black Bar"),
    ("bold", "Bold Outline"),
    ("yellow", "Yellow"),
    ("clean", "Clean"),
    ("soft-box", "Soft Box"),
    ("white-box", "White Box"),
    ("yellow-box", "Yellow Box"),
    ("news", "News Bar"),
    ("variety", "Variety Show"),
    ("pink", "Pink"),
    ("blue-edge", "Blue Edge"),
    ("gold", "Gold"),
    ("block", "Hard Shadow"),
    ("neon", "Neon"),
    ("cinema", "Cinema"),
    ("type", "Typewriter"),
    ("thin", "Thin"),
];

pub fn caption_look(id: &str) -> Option<TextStyle> {
    let mut s = TextStyle {
        families: vec!["Noto Sans SC".into()],
        weight: 500,
        letter_spacing: 0.04,
        line_height: 1.45,
        ..TextStyle::default()
    };
    let solid = |x: &str| Paint::Solid(c(x));
    let boxed = |color: &str, opacity: f32, radius: f32, pad_x: f32, pad_y: f32| {
        Some(BoxStyle { paint: solid(color), opacity, radius, pad_x, pad_y })
    };
    let font = |s: &mut TextStyle, weight: u16, spacing: f32| {
        s.weight = weight;
        s.letter_spacing = spacing;
    };
    match id {
        "outline" => {
            s.strokes = vec![st(0.055, "rgba(0,0,0,0.84)")];
            s.shadows = vec![sh(0.0, 0.05, 0.22, "rgba(0,0,0,0.72)")];
        }
        "bar" => s.background = boxed("#000000", 0.62, 0.08, 0.4, 0.12),
        "bold" | "yellow" => {
            if id == "bold" {
                font(&mut s, 800, 0.01);
            } else {
                s.weight = 700;
                s.fill = solid("#ffe14d");
            }
            s.strokes = vec![st(if id == "bold" { 0.08 } else { 0.075 }, "#000000")];
            s.shadows = vec![sh(0.0, 0.03, 0.08, "rgba(0,0,0,0.6)")];
        }
        "clean" => s.shadows = vec![sh(0.0, 0.04, 0.2, "rgba(0,0,0,0.62)")],
        "soft-box" => {
            s.weight = 600;
            s.background = boxed("#000000", 0.38, 0.45, 0.6, 0.14);
        }
        "white-box" => {
            s.weight = 700;
            s.fill = solid("#111111");
            s.background = boxed("#ffffff", 0.95, 0.14, 0.45, 0.1);
        }
        "yellow-box" => {
            s.weight = 800;
            s.fill = solid("#111111");
            s.background = boxed("#ffd400", 1.0, 0.1, 0.45, 0.1);
        }
        "news" => {
            font(&mut s, 700, 0.02);
            s.background = boxed("#d81f2a", 1.0, 0.0, 0.5, 0.12);
        }
        "variety" => {
            font(&mut s, 900, 0.02);
            s.fill = solid("#ffe14d");
            s.strokes = vec![st(0.1, "#e8263f")];
            s.shadows = vec![sh(0.04, 0.07, 0.0, "rgba(60,0,10,0.85)")];
        }
        "pink" => {
            font(&mut s, 900, 0.02);
            s.fill = solid("#ff5fa2");
            s.strokes = vec![st(0.09, "#ffffff")];
            s.shadows = vec![sh(0.0, 0.06, 0.12, "rgba(120,0,60,0.55)")];
        }
        "blue-edge" => {
            font(&mut s, 800, 0.02);
            s.strokes = vec![st(0.09, "#1f6bff")];
            s.shadows = vec![sh(0.0, 0.05, 0.1, "rgba(0,20,80,0.6)")];
        }
        "gold" => {
            font(&mut s, 800, 0.03);
            s.fill = solid("#ffd77a");
            s.strokes = vec![st(0.07, "#4a2c00")];
            s.shadows = vec![sh(0.0, 0.05, 0.14, "rgba(0,0,0,0.6)")];
        }
        "block" => {
            font(&mut s, 900, 0.01);
            s.strokes = vec![st(0.06, "#111111")];
            s.shadows = vec![sh(0.05, 0.08, 0.0, "#111111")];
        }
        "neon" => {
            font(&mut s, 600, 0.06);
            s.fill = solid("#f2feff");
            s.shadows = vec![sh(0.0, 0.0, 0.35, "#00e1ff")];
        }
        "cinema" => {
            s.families = SONG.iter().map(|x| x.to_string()).chain(["Noto Sans SC".to_string()]).collect();
            font(&mut s, 400, 0.08);
            s.fill = solid("#f3efe4");
            s.shadows = vec![sh(0.0, 0.04, 0.25, "rgba(0,0,0,0.75)")];
        }
        "type" => {
            s.families = vec!["Menlo".into(), "Consolas".into(), "Courier New".into(), "Noto Sans SC".into()];
            font(&mut s, 500, 0.02);
            s.background = boxed("#000000", 0.8, 0.04, 0.35, 0.08);
        }
        "thin" => {
            font(&mut s, 300, 0.12);
            s.shadows = vec![sh(0.0, 0.03, 0.18, "rgba(0,0,0,0.55)")];
        }
        _ => return None,
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_presets_exist() {
        assert_eq!(WORD_ART.len(), 18);
        assert_eq!(CAPTION_LOOKS.len(), 18);
        assert!(WORD_ART.iter().all(|(id, _, _)| WORD_ART_EN.iter().any(|e| e.0 == *id)) && WORD_ART_EN.len() == WORD_ART.len());
        assert!(CAPTION_LOOKS.iter().all(|(id, _)| CAPTION_LOOKS_EN.iter().any(|e| e.0 == *id)) && CAPTION_LOOKS_EN.len() == CAPTION_LOOKS.len());
        for (id, _, _) in WORD_ART {
            assert!(word_art(id).is_some(), "{id}");
        }
        for (id, _) in CAPTION_LOOKS {
            assert!(caption_look(id).is_some(), "{id}");
        }
        assert!(word_art("nope").is_none());
        let s = word_art("gold").unwrap();
        let back: TextStyle = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.families, s.families);
    }

    #[test]
    fn css_colors() {
        assert_eq!(Rgba::css("#fff"), Some(Rgba::WHITE));
        assert_eq!(Rgba::css("rgb(0 0 0 / .5)"), Some(Rgba([0, 0, 0, 128])));
        assert_eq!(Rgba::css("rgba(255,0,0,1)"), Some(Rgba([255, 0, 0, 255])));
        assert_eq!(Rgba::css("transparent"), Some(Rgba::CLEAR));
        assert_eq!(Rgba::css("red"), None);
    }
}
