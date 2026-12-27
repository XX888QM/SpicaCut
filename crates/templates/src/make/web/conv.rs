
use super::css::{self, Decl, Sheet};
use super::html::{El, H};
use super::val::{self, len, words};
use std::collections::HashMap;
use crate::model::*;

pub const THEME: &[&str] = &["a", "b", "ink", "bg", "font", "accent", "onaccent"];

const INHERIT: &[&str] = &[
    "color", "font-family", "font-weight", "letter-spacing", "line-height", "text-align", "white-space", "writing-mode", "-webkit-text-stroke-width", "-webkit-text-stroke-color", "paint-order", "text-shadow",
    "fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-dasharray", "visibility",
];

pub struct Conv<'a> {
    pub sheet: &'a Sheet,
    pub defaults: HashMap<String, String>,
    pub field: Option<String>,
    pub found: Vec<(String, String)>,
    pub kit: bool,
}

#[derive(Clone)]
pub struct Inh {
    pub vars: HashMap<String, String>,
    pub props: HashMap<String, String>,
    pub font_size: f32,
    pub color: Color,
    pub box_h: Option<f32>,
    pub in_box: bool,
}

impl Inh {
    pub fn root(vars: HashMap<String, String>) -> Inh {
        Inh { vars, props: HashMap::new(), font_size: 16.0, color: Color::BLACK, box_h: None, in_box: false }
    }
}

pub fn resolve(v: &str, vars: &HashMap<String, String>, depth: usize) -> String {
    if depth > 8 || !v.contains("var(") {
        return v.to_string();
    }
    let mut out = String::new();
    let mut rest = v;
    while let Some(i) = rest.find("var(") {
        out.push_str(&rest[..i]);
        let body_start = i + 4;
        let mut d = 1;
        let mut end = body_start;
        for (j, c) in rest[body_start..].char_indices() {
            match c {
                '(' => d += 1,
                ')' => {
                    d -= 1;
                    if d == 0 {
                        end = body_start + j;
                        break;
                    }
                }
                _ => {}
            }
        }
        let body = &rest[body_start..end];
        let (name, fb) = match body.find(',') {
            Some(k) => (body[..k].trim(), Some(body[k + 1..].trim())),
            None => (body.trim(), None),
        };
        let key = name.trim_start_matches("--");
        let rep = if THEME.contains(&key) && !vars.contains_key("__concrete") {
            format!("${key}")
        } else if key == "clip-length" {
            "1cl".to_string()
        } else if let Some(v) = vars.get(key) {
            resolve(v, vars, depth + 1)
        } else {
            fb.map(|f| resolve(f, vars, depth + 1)).unwrap_or_default()
        };
        out.push_str(&rep);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

pub fn font_key(f: &str) -> String {
    let f = f.trim();
    if f.contains("$font") {
        return "$font".into();
    }
    for (needle, key) in [("Smiley", "smiley"), ("KuaiLe", "kuaile"), ("Songti", "song"), ("STSong", "song"), ("Kaiti", "kai"), ("KaiTi", "kai"), ("DIN", "num"), ("Georgia", "serif"), ("Helvetica", "sans"), ("PingFang", "hei"), ("YaHei", "hei")] {
        if f.contains(needle) {
            return key.into();
        }
    }
    "hei".into()
}

fn expand(m: &mut HashMap<String, String>, d: &Decl) {
    let v = d.value.trim().to_string();
    let ws = words(&v);
    let set4 = |m: &mut HashMap<String, String>, pre: &str, post: &str, ws: &[String]| {
        let f = match ws.len() {
            1 => [0, 0, 0, 0],
            2 => [0, 1, 0, 1],
            3 => [0, 1, 2, 1],
            _ => [0, 1, 2, 3],
        };
        for (i, side) in ["top", "right", "bottom", "left"].iter().enumerate() {
            if let Some(x) = ws.get(f[i]) {
                m.insert(format!("{pre}{side}{post}"), x.clone());
            }
        }
    };
    match d.name.as_str() {
        "inset" => set4(m, "", "", &ws),
        "padding" => set4(m, "padding-", "", &ws),
        "margin" => set4(m, "margin-", "", &ws),
        "border" | "outline" => {
            let side = if d.name == "border" { vec!["top", "right", "bottom", "left"] } else { vec!["outline"] };
            for s in side {
                let pre = if s == "outline" { "outline".to_string() } else { format!("border-{s}") };
                border_side(m, &pre, &ws);
            }
        }
        n if n.starts_with("border-") && ["top", "right", "bottom", "left"].contains(&&n[7..]) => border_side(m, n, &ws),
        "border-width" => set4(m, "border-", "-width", &ws),
        "border-color" => set4(m, "border-", "-color", &ws),
        "border-radius" => {
            let ws: Vec<String> = ws.into_iter().take_while(|w| w != "/").collect();
            let f = match ws.len() {
                1 => [0, 0, 0, 0],
                2 => [0, 1, 0, 1],
                3 => [0, 1, 2, 1],
                _ => [0, 1, 2, 3],
            };
            for (i, c) in ["top-left", "top-right", "bottom-right", "bottom-left"].iter().enumerate() {
                if let Some(x) = ws.get(f[i]) {
                    m.insert(format!("border-{c}-radius"), x.clone());
                }
            }
        }
        "place-items" => {
            let ws: Vec<String> = ws.into_iter().filter(|w| w != "unsafe" && w != "safe").collect();
            m.insert("align-items".into(), ws[0].clone());
            m.insert("justify-items".into(), ws.get(1).unwrap_or(&ws[0]).clone());
        }
        "place-content" => {
            m.insert("align-content".into(), ws[0].clone());
            m.insert("justify-content".into(), ws.get(1).unwrap_or(&ws[0]).clone());
        }
        "font" => {
            let mut i = 0;
            while i < ws.len() && (ws[i] == "bold" || ws[i] == "normal" || ws[i] == "italic" || ws[i].parse::<f32>().is_ok()) {
                if ws[i] == "bold" || ws[i].parse::<f32>().is_ok() {
                    m.insert("font-weight".into(), ws[i].clone());
                }
                i += 1;
            }
            if let Some(sz) = ws.get(i) {
                let (s, lh) = sz.split_once('/').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((sz.clone(), None));
                m.insert("font-size".into(), s);
                if let Some(lh) = lh {
                    m.insert("line-height".into(), lh);
                }
                m.insert("font-family".into(), ws[i + 1..].join(" "));
            }
        }
        "-webkit-text-stroke" => {
            for w in &ws {
                if len(w, 0.0).is_some() && w.chars().next().map(|c| c.is_ascii_digit() || c == '.').unwrap_or(false) {
                    m.insert("-webkit-text-stroke-width".into(), w.clone());
                } else {
                    m.insert("-webkit-text-stroke-color".into(), w.clone());
                }
            }
            if ws.len() == 1 {
                m.insert("-webkit-text-stroke-color".into(), "currentColor".into());
            }
        }
        "-webkit-mask" => {
            m.insert("mask".into(), v);
        }
        "-webkit-background-clip" => {
            m.insert("background-clip".into(), v);
        }
        "background" => {
            m.insert("background".into(), v);
            m.remove("background-color");
            m.remove("background-position");
            m.remove("background-size");
        }
        "animation" => {
            m.insert("animation".into(), v);
            m.remove("animation-delay");
        }
        _ => {
            m.insert(d.name.clone(), v);
        }
    }
}

fn border_side(m: &mut HashMap<String, String>, pre: &str, ws: &[String]) {
    let mut width = None;
    let mut style = None;
    let mut color = None;
    for w in ws {
        if ["solid", "dashed", "dotted", "none"].contains(&w.as_str()) {
            style = Some(w.clone());
        } else if w.chars().next().map(|c| c.is_ascii_digit() || c == '.').unwrap_or(false) {
            width = Some(w.clone());
        } else {
            color = Some(w.clone());
        }
    }
    m.insert(format!("{pre}-width"), width.unwrap_or_else(|| "3px".into()));
    m.insert(format!("{pre}-style"), style.unwrap_or_else(|| "solid".into()));
    m.insert(format!("{pre}-color"), color.unwrap_or_else(|| "currentColor".into()));
}

fn attr_decls(e: &El) -> Vec<Decl> {
    const P: &[&str] = &["fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-dasharray", "opacity", "paint-order", "fill-opacity", "stroke-opacity", "vector-effect"];
    e.attrs.iter().filter(|(k, _)| P.contains(&k.as_str())).map(|(k, v)| Decl { name: k.clone(), value: v.clone(), important: false }).collect()
}

pub fn computed(sheet: &Sheet, chain: &[(&El, usize)], pseudo: Option<&str>, inh: &Inh) -> (HashMap<String, String>, Inh) {
    let e = chain.last().unwrap().0;
    let inline = if pseudo.is_none() { e.attr("style").map(css::decls).unwrap_or_default() } else { vec![] };
    let attrs = if pseudo.is_none() { attr_decls(e) } else { vec![] };
    let ds = css::cascade(sheet, chain, pseudo, &inline, &attrs);
    let mut vars = inh.vars.clone();
    for d in ds.iter().filter(|d| d.name.starts_with("--")) {
        vars.insert(d.name.trim_start_matches("--").to_string(), d.value.clone());
    }
    let mut m: HashMap<String, String> = inh.props.clone();
    for d in ds.iter().filter(|d| !d.name.starts_with("--")) {
        let v = resolve(&d.value, &vars, 0);
        expand(&mut m, &Decl { name: d.name.clone(), value: v, important: d.important });
    }
    let fs = m
        .get("font-size")
        .and_then(|v| {
            let v = v.trim();
            if let Some(p) = v.strip_suffix('%') {
                return p.parse::<f32>().ok().map(|p| p / 100.0 * inh.font_size);
            }
            val::len(v, inh.font_size).map(|l| l.at(inh.font_size, inh.font_size, (1080.0, 1920.0)))
        })
        .unwrap_or(inh.font_size);
    let fs = if let Some(v) = m.get("font-size").filter(|v| v.ends_with("vh") || v.ends_with("vw")) {
        let (n, u) = val::split_unit(v).unwrap_or((0.0, ""));
        let stage = vars.get("__stage").and_then(|s| s.split_once('x')).map(|(a, b)| (a.parse().unwrap_or(1080.0), b.parse().unwrap_or(1920.0))).unwrap_or((1080.0f32, 1920.0f32));
        if u == "vh" { n * stage.1 / 100.0 } else { n * stage.0 / 100.0 }
    } else {
        fs
    };
    let deflt = |n: &str| vars.get(n).cloned();
    let color = m.get("color").and_then(|c| val::color(c, &inh.color, &deflt)).unwrap_or_else(|| inh.color.clone());
    let mut props = HashMap::new();
    for k in INHERIT {
        if let Some(v) = m.get(*k) {
            props.insert(k.to_string(), v.clone());
        }
    }
    props.remove("font-size");
    m.insert("__fs".into(), fs.to_string());
    let kid = Inh { vars, props, font_size: fs, color: color.clone(), box_h: None, in_box: false };
    (m, kid)
}

fn lenv(m: &HashMap<String, String>, k: &str, em: f32) -> Option<Len> {
    m.get(k).and_then(|v| len(v, em))
}

fn ease(s: &str) -> [f32; 4] {
    match s {
        "linear" => ease::LINEAR,
        "ease" => ease::EASE,
        "ease-in" => ease::IN,
        "ease-out" => ease::OUT,
        "ease-in-out" => ease::IN_OUT,
        s if s.starts_with("cubic-bezier(") => {
            let v: Vec<f32> = s[13..s.len() - 1].split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() == 4 {
                [v[0], v[1], v[2], v[3]]
            } else {
                ease::EASE
            }
        }
        _ => ease::EASE,
    }
}

fn is_ease(s: &str) -> bool {
    ["linear", "ease", "ease-in", "ease-out", "ease-in-out"].contains(&s) || s.starts_with("cubic-bezier(") || s.starts_with("steps(")
}

impl Conv<'_> {
    fn colr(&self, s: &str, cur: &Color) -> Option<Color> {
        let d = |n: &str| self.defaults.get(n).cloned();
        val::color(s, cur, &d)
    }

    fn props(&self, ds: &[Decl], vars: &HashMap<String, String>, em: f32, cur: &Color, dash0: f32) -> Props {
        let mut p = Props::default();
        for d in ds {
            let v = resolve(&d.value, vars, 0);
            let ws = words(&v);
            match d.name.as_str() {
                "opacity" => p.opacity = v.trim().parse().ok(),
                "translate" => {
                    let a = ws.first().and_then(|w| len(w, em)).unwrap_or_default();
                    let b = ws.get(1).and_then(|w| len(w, em)).unwrap_or_default();
                    p.translate = Some([a, b]);
                }
                "scale" => {
                    let a: f32 = ws.first().and_then(|w| w.parse().ok()).unwrap_or(1.0);
                    let b: f32 = ws.get(1).and_then(|w| w.parse().ok()).unwrap_or(a);
                    p.scale = Some([a, b]);
                }
                "rotate" => p.rotate = deg(&v),
                "--fx-blur" => p.blur = len(&v, em).map(|l| l.px),
                "--fx-ry" => p.flip = deg(&v),
                "filter" => {
                    for f in val::filters(&v, em, cur, &|n: &str| self.defaults.get(n).cloned()) {
                        match f {
                            Filter::Blur { r } => p.blur = Some(r.px),
                            Filter::Brightness { v } => p.brightness = Some(v),
                            _ => {}
                        }
                    }
                }
                "clip-path" => p.clip = val::clip(&v, em),
                "stroke-dashoffset" => p.draw = v.trim().parse::<f32>().ok().map(|o| (1.0 - o / dash0.max(1e-6)).clamp(0.0, 1.0)),
                "offset-distance" => p.offset = v.trim().trim_end_matches('%').parse::<f32>().ok().map(|x| x / 100.0),
                "background-position" => {
                    let ws = words(&v);
                    p.fill_pos = Some([ws.first().and_then(|w| len(w, em)).unwrap_or_default(), ws.get(1).and_then(|w| len(w, em)).unwrap_or_default()]);
                }
                "background" | "background-color" => p.fill_color = self.colr(&v, cur),
                _ => {}
            }
        }
        p
    }

    pub fn anims(&self, m: &HashMap<String, String>, vars: &HashMap<String, String>, em: f32, cur: &Color, dash0: f32) -> Vec<Anim> {
        let Some(a) = m.get("animation") else { return vec![] };
        if a.trim() == "none" {
            return vec![];
        }
        let delays: Vec<String> = m.get("animation-delay").map(|d| css::split_top(d, ',')).unwrap_or_default();
        let mut out = Vec::new();
        for (i, one) in css::split_top(a, ',').iter().enumerate() {
            let mut times = Vec::new();
            let mut an = Anim { name: String::new(), delay: At::default(), dur: At::default(), ease: ease::EASE, count: 1.0, forever: false, alternate: false, reverse: false, hold_before: false, hold_after: false, keys: vec![] };
            for w in words(one) {
                if let Some(t) = val::time(&w) {
                    times.push(t);
                } else if is_ease(&w) {
                    an.ease = ease(&w);
                } else if w == "infinite" {
                    an.forever = true;
                } else if let Ok(n) = w.parse::<f64>() {
                    an.count = n;
                } else if w == "alternate" {
                    an.alternate = true;
                } else if w == "reverse" {
                    an.reverse = true;
                } else if w == "alternate-reverse" {
                    an.alternate = true;
                    an.reverse = true;
                } else if w == "both" {
                    an.hold_before = true;
                    an.hold_after = true;
                } else if w == "forwards" {
                    an.hold_after = true;
                } else if w == "backwards" {
                    an.hold_before = true;
                } else if w != "normal" && w != "none" && w != "running" {
                    an.name = w;
                }
            }
            an.dur = times.first().copied().unwrap_or_default();
            an.delay = times.get(1).copied().unwrap_or_default();
            if let Some(d) = delays.get(i).or(delays.last()).and_then(|d| val::time(d)) {
                an.delay = d;
            }
            let Some(stops) = self.sheet.keyframes.get(&an.name) else { continue };
            for (ats, ds) in stops {
                let props = self.props(ds, vars, em, cur, dash0);
                for at in ats {
                    an.keys.push(Key { at: *at, props: props.clone() });
                }
            }
            an.keys.sort_by(|a, b| a.at.total_cmp(&b.at));
            out.push(an);
        }
        out
    }

    pub fn element(&mut self, chain: &mut Vec<(&El, usize)>, inh: &Inh, pseudo: Option<&str>) -> Option<Node> {
        let e = chain.last().unwrap().0;
        if ["style", "script", "title", "meta", "br"].contains(&e.tag.as_str()) {
            return None;
        }
        let (m, kid_inh) = computed(self.sheet, chain, pseudo, inh);
        if m.get("display").map(|d| d == "none").unwrap_or(false) {
            return None;
        }
        if pseudo.is_some() && !m.contains_key("content") {
            return None;
        }
        if self.kit && m.get("visibility").is_some_and(|v| v == "hidden") {
            return None;
        }
        let fs = kid_inh.font_size;
        let cur = kid_inh.color.clone();
        let mut n = Node::default();
        if self.kit {
            n.class = e.attr("class").unwrap_or_default().to_string();
        }
        let in_svg = chain.iter().rev().skip(1).any(|(x, _)| x.tag == "svg");
        let tag = e.tag.as_str();

        let text_kids: String = if pseudo.is_some() {
            m.get("content").map(|c| c.trim_matches('"').to_string()).unwrap_or_default()
        } else {
            let mut s = String::new();
            let mut has_el = false;
            for k in &e.kids {
                match k {
                    H::Text(t) => s.push_str(t),
                    H::El(x) if x.tag == "br" => s.push('\n'),
                    H::El(_) => has_el = true,
                }
            }
            if has_el {
                String::new()
            } else {
                s
            }
        };
        let pre = m.get("white-space").map(|w| w.starts_with("pre")).unwrap_or(false);
        let text_clean = if pre { text_kids.trim().to_string() } else { text_kids.split('\n').map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n").trim().to_string() };
        if in_svg || tag == "svg" {
            n.kind = match tag {
                "svg" => {
                    let vb: Vec<f32> = e.attr("viewBox").map(|v| v.split([' ', ',']).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
                    let aw: Option<f32> = e.attr("width").and_then(|v| v.parse().ok());
                    let ah: Option<f32> = e.attr("height").and_then(|v| v.parse().ok());
                    let view_box = if vb.len() == 4 { [vb[0], vb[1], vb[2], vb[3]] } else { [0.0, 0.0, aw.unwrap_or(300.0), ah.unwrap_or(150.0)] };
                    if let Some(w) = aw {
                        n.layout.width = Some(Len::px(w));
                    }
                    if let Some(h) = ah {
                        n.layout.height = Some(Len::px(h));
                    }
                    Kind::Vector { view_box, stretch: e.attr("preserveAspectRatio") == Some("none"), slice: e.attr("preserveAspectRatio").is_some_and(|p| p.contains("slice")) }
                }
                "path" => Kind::Path { d: e.attr("d").unwrap_or("").to_string() },
                "circle" => Kind::Circle { cx: fa(e, "cx"), cy: fa(e, "cy"), r: fa(e, "r") },
                "ellipse" => Kind::Ellipse { cx: fa(e, "cx"), cy: fa(e, "cy"), rx: fa(e, "rx"), ry: fa(e, "ry") },
                "rect" => Kind::Rect { x: fa(e, "x"), y: fa(e, "y"), w: fa(e, "width"), h: fa(e, "height"), rx: fa(e, "rx") },
                "polygon" | "polyline" => {
                    let nums: Vec<f32> = e.attr("points").unwrap_or("").split([' ', ',']).filter_map(|x| x.parse().ok()).collect();
                    Kind::Polygon { points: nums.chunks(2).filter(|c| c.len() == 2).map(|c| [c[0], c[1]]).collect() }
                }
                "line" => Kind::Path { d: format!("M{} {}L{} {}", fa(e, "x1"), fa(e, "y1"), fa(e, "x2"), fa(e, "y2")) },
                _ => Kind::Box,
            };
            if tag != "svg" {
                n.look.origin = [Len::px(0.0), Len::px(0.0)];
                if let Some(t) = e.attr("transform") {
                    n.look.matrix = Some(svg_transform(t));
                }
            }
        } else if let (true, Some(slot)) = (self.kit, e.attr("data-slot").and_then(|v| v.parse().ok())) {
            let fit = if m.get("object-fit").is_some_and(|f| f == "contain") { Fit::Contain } else { Fit::Cover };
            n.kind = Kind::Media { slot, fit };
        } else if !text_clean.is_empty() || (pseudo.is_none() && e.classes().iter().any(|c| c.len() >= 2 && c.starts_with('t') && c[1..].parse::<u32>().is_ok())) {
            let field = if self.kit {
                e.attr("data-field").map(String::from)
            } else {
                e.classes().iter().find_map(|c| c.strip_prefix('t').and_then(|x| x.parse::<u32>().ok())).filter(|_| pseudo.is_none()).and_then(|k| self.field.as_ref().map(|p| format!("{p}.{k}")))
            };
            if let Some(f) = &field {
                self.found.push((f.clone(), text_clean.clone()));
            }
            n.kind = Kind::Text { text: text_clean.clone(), field };
        }

        let l = &mut n.layout;
        let pos = m.get("position").map(String::as_str).unwrap_or("static");
        l.abs = pos == "absolute" || pos == "fixed";
        l.left = lenv(&m, "left", fs);
        l.top = lenv(&m, "top", fs);
        l.right = lenv(&m, "right", fs);
        l.bottom = lenv(&m, "bottom", fs);
        let wv = m.get("width").cloned().unwrap_or_default();
        if wv == "max-content" || wv == "fit-content" {
            l.hug = true;
        } else if let Some(w) = len(&wv, fs) {
            l.width = Some(w);
        }
        if let Some(h) = lenv(&m, "height", fs) {
            l.height = Some(h);
        }
        for (i, s) in ["top", "right", "bottom", "left"].iter().enumerate() {
            l.margin[i] = lenv(&m, &format!("margin-{s}"), fs).unwrap_or_default();
            l.padding[i] = lenv(&m, &format!("padding-{s}"), fs).unwrap_or_default();
        }
        let display = m.get("display").map(String::as_str).unwrap_or(match tag {
            "div" | "p" => "block",
            _ => "inline",
        });
        let inline_tag = ["span", "b", "i", "a", "svg", "img", "em", "strong"].contains(&tag);
        if (inline_tag && !["block", "flex", "grid"].contains(&display)) || tag == "svg" {
            l.hug = true;
        }
        if m.get("align-self").map(|a| a == "stretch").unwrap_or(false) {
            l.stretch_self = true;
        }
        l.grow = m
            .get("flex-grow")
            .and_then(|g| g.parse().ok())
            .or_else(|| m.get("flex").and_then(|f| words(f).first().and_then(|g| g.parse().ok())))
            .unwrap_or(0.0);
        l.max_width = lenv(&m, "max-width", fs);
        l.max_height = lenv(&m, "max-height", fs);
        if self.kit && e.attr("data-hug").is_some() {
            l.hug = true;
        }
        l.gap = lenv(&m, "gap", fs).unwrap_or_default();
        let al = |v: Option<&String>| -> Option<Align> {
            v.map(|s| match s.trim_start_matches("unsafe ").trim() {
                "center" => Align::Center,
                "flex-end" | "end" => Align::End,
                "flex-start" | "start" => Align::Start,
                _ => Align::Stretch,
            })
        };
        match display {
            "flex" | "inline-flex" => {
                l.flow = if m.get("flex-direction").map(|d| d == "column").unwrap_or(false) { Flow::Column } else { Flow::Row };
                l.align = al(m.get("align-items")).or(Some(Align::Stretch));
                l.justify = m.get("justify-content").map(|j| justify(j));
            }
            "grid" | "inline-grid" => {
                if m.get("grid-auto-flow").map(|g| g == "column").unwrap_or(false) {
                    l.flow = Flow::Row;
                    l.align = al(m.get("align-items"));
                    l.justify = m.get("justify-content").map(|j| justify(j));
                } else {
                    l.flow = Flow::Stack;
                    l.align = al(m.get("justify-items"));
                    let center = m.get("align-items").map(|a| a.contains("center")).unwrap_or(false) || m.get("align-content").map(|a| a.contains("center")).unwrap_or(false);
                    l.justify = center.then_some(Justify::Center);
                    if m.get("justify-content").map(|a| a.contains("center")).unwrap_or(false) && l.align.is_none() {
                        l.align = Some(Align::Center);
                    }
                }
            }
            _ => {}
        }

        let deflt = |k: &str| self.defaults.get(k).cloned();
        let lk = &mut n.look;
        let text_clip = m.get("background-clip").map(|v| v.contains("text")).unwrap_or(false);
        let mut fills = m.get("background").map(|b| val::background(b, fs, &cur, &deflt)).unwrap_or_default();
        if let Some(c) = m.get("background-color").and_then(|c| self.colr(c, &cur)) {
            fills.push(Fill { paint: Paint::Solid { color: c }, pos: Default::default(), size: None, tile: false });
        }
        if let Some(sz) = m.get("background-size") {
            let ws = words(sz);
            if let Some(f) = fills.first_mut() {
                f.size = Some([len(&ws[0], fs).unwrap_or(Len::pct(100.0)), ws.get(1).and_then(|w| len(w, fs)).unwrap_or(Len::pct(100.0))]);
                f.tile = true;
            }
        }
        if let Some(p) = m.get("background-position") {
            if let Some(f) = fills.first_mut() {
                f.pos = val::pos2(&words(p), fs);
            }
        }
        let mut text_gradient = None;
        if text_clip {
            text_gradient = fills.first().map(|f| f.paint.clone());
            fills.clear();
        }
        lk.fill = fills;
        let mut bw = [Len::default(); 4];
        let mut bcol = None;
        let mut dashed = false;
        for (i, s) in ["top", "right", "bottom", "left"].iter().enumerate() {
            if m.get(&format!("border-{s}-style")).map(|v| v != "none").unwrap_or(false) {
                bw[i] = lenv(&m, &format!("border-{s}-width"), fs).unwrap_or_default();
                bcol = bcol.or_else(|| m.get(&format!("border-{s}-color")).and_then(|c| self.colr(c, &cur)));
                dashed |= m.get(&format!("border-{s}-style")).map(|v| v == "dashed").unwrap_or(false);
            } else if let Some(w) = lenv(&m, &format!("border-{s}-width"), fs) {
                bw[i] = w;
            }
        }
        if bw.iter().any(|w| !w.is_zero()) {
            lk.border = Some(Border { width: bw, color: bcol.unwrap_or_else(|| cur.clone()), dashed });
        }
        if m.get("outline-style").map(|v| v != "none").unwrap_or(false) {
            if let Some(w) = lenv(&m, "outline-width", fs) {
                lk.outline = Some(Border { width: [w; 4], color: m.get("outline-color").and_then(|c| self.colr(c, &cur)).unwrap_or_else(|| cur.clone()), dashed: false });
            }
        }
        for (i, c) in ["top-left", "top-right", "bottom-right", "bottom-left"].iter().enumerate() {
            lk.radius[i] = lenv(&m, &format!("border-{c}-radius"), fs).unwrap_or_default();
        }
        if let Some(s) = m.get("box-shadow") {
            lk.shadows = val::shadows(s, fs, &cur, &deflt);
        }
        if !in_svg || tag == "svg" {
            lk.opacity = m.get("opacity").and_then(|o| o.parse().ok()).unwrap_or(1.0);
        } else if let Some(o) = e.attr("opacity").and_then(|o| o.parse().ok()) {
            lk.opacity = o;
        } else if let Some(o) = m.get("opacity").and_then(|o| o.parse().ok()) {
            lk.opacity = o;
        }
        lk.clip_children = m.get("overflow").map(|o| o == "hidden").unwrap_or(false) && pseudo.is_none() && !chain.is_empty() && tag != "svg";
        lk.clip = m.get("clip-path").and_then(|c| val::clip(c, fs));
        if let Some(mk) = m.get("mask") {
            lk.mask = val::background(mk, fs, &cur, &deflt);
        }
        if let Some(f) = m.get("filter") {
            lk.filters = val::filters(f, fs, &cur, &deflt);
        }
        lk.blend = m.get("mix-blend-mode").cloned();
        if let Some(t) = m.get("translate") {
            let ws = words(t);
            lk.translate = [ws.first().and_then(|w| len(w, fs)).unwrap_or_default(), ws.get(1).and_then(|w| len(w, fs)).unwrap_or_default()];
        }
        if let Some(r) = m.get("rotate").and_then(|r| deg(r)) {
            lk.rotate = r;
        }
        if let Some(s) = m.get("scale") {
            let ws = words(s);
            let a: f32 = ws.first().and_then(|w| w.parse().ok()).unwrap_or(1.0);
            lk.scale = [a, ws.get(1).and_then(|w| w.parse().ok()).unwrap_or(a)];
        }
        if let Some(t) = m.get("transform").filter(|t| *t != "none" && !in_svg) {
            lk.matrix = Some(css_transform(t, fs));
        }
        if let Some(o) = m.get("transform-origin") {
            let ws = words(o);
            let p = val::pos2(&ws, fs);
            lk.origin = if ws.len() == 1 { [p[0], Len::pct(50.0)] } else { p };
        }
        if let Some(p) = m.get("offset-path") {
            if let Some(d) = p.strip_prefix("path(").and_then(|x| x.strip_suffix(')')) {
                lk.motion_path = Some(d.trim().trim_matches('\'').trim_matches('"').to_string());
            }
        }
        if in_svg && tag != "svg" && !matches!(n.kind, Kind::Box) {
            let fill = m.get("fill").map(String::as_str).unwrap_or("#000");
            let fo: f32 = m.get("fill-opacity").and_then(|v| v.parse().ok()).unwrap_or(1.0);
            lk.paint = if fill == "none" { None } else { self.colr(fill, &cur).map(|c| Paint::Solid { color: alpha(c, fo) }) };
            if let Some(s) = m.get("stroke").filter(|s| *s != "none") {
                let so: f32 = m.get("stroke-opacity").and_then(|v| v.parse().ok()).unwrap_or(1.0);
                if let Some(c) = self.colr(s, &cur) {
                    let dash: Vec<f32> = m.get("stroke-dasharray").map(|d| d.split([' ', ',']).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
                    lk.stroke = Some(Stroke {
                        color: alpha(c, so),
                        width: m.get("stroke-width").and_then(|w| w.trim_end_matches("px").parse().ok()).unwrap_or(1.0),
                        dash,
                        cap: m.get("stroke-linecap").cloned().unwrap_or_default(),
                        join: m.get("stroke-linejoin").cloned().unwrap_or_default(),
                        fixed_width: m.get("vector-effect").map(|v| v == "non-scaling-stroke").unwrap_or(false),
                        under: m.get("paint-order").map(|v| v.starts_with("stroke")).unwrap_or(false),
                    });
                }
            }
        }

        let dash0 = m.get("stroke-dasharray").and_then(|d| d.split([' ', ',']).find_map(|x| x.parse::<f32>().ok())).unwrap_or(1.0);
        let path_len: f32 = e.attr("pathLength").and_then(|v| v.parse().ok()).unwrap_or(0.0);
        n.anims = self.anims(&m, &kid_inh.vars, fs, &cur, if path_len > 0.0 { dash0.max(1e-6) } else { dash0 });
        if self.kit {
            n.anims.extend(crate::make::kit::data_in_out(e.attr("data-in"), e.attr("data-out")));
        }
        if n.anims.iter().any(|a| a.keys.iter().any(|k| k.props.draw.is_some())) {
            if let Some(s) = &mut n.look.stroke {
                s.dash.clear();
            }
        }

        if let Kind::Text { .. } = n.kind {
            let mut st = TextStyle { font: font_key(m.get("font-family").map(String::as_str).unwrap_or("")), size: Len::px(fs), color: cur.clone(), ..Default::default() };
            st.weight = m.get("font-weight").map(|w| if w == "bold" { 700 } else { w.parse().unwrap_or(400) }).unwrap_or(400);
            st.gradient = text_gradient;
            if text_clip || m.get("color").map(|c| c == "transparent").unwrap_or(false) && st.gradient.is_none() {
                st.color = Color::CLEAR;
            }
            if let Some(w) = m.get("-webkit-text-stroke-width").and_then(|w| len(w, 0.0)).filter(|w| !w.is_zero()) {
                let c = m.get("-webkit-text-stroke-color").and_then(|c| self.colr(c, &cur)).unwrap_or_else(|| cur.clone());
                st.stroke = Some((w, c));
            }
            st.stroke_under = m.get("paint-order").map(|p| p.starts_with("stroke")).unwrap_or(false);
            if let Some(s) = m.get("text-shadow") {
                st.shadows = val::shadows(s, 0.0, &cur, &deflt);
            }
            st.spacing = m.get("letter-spacing").and_then(|s| len(s, 0.0)).unwrap_or_default();
            st.line_height = match m.get("line-height") {
                Some(v) if v.ends_with("px") => v.trim_end_matches("px").parse::<f32>().unwrap_or(fs) / fs,
                Some(v) => v.parse().unwrap_or(1.2),
                None => 1.2,
            };
            st.vertical = m.get("writing-mode").map(|w| w.starts_with("vertical")).unwrap_or(false);
            st.align = m.get("text-align").and_then(|a| match a.as_str() {
                "center" => Some(Align::Center),
                "right" | "end" => Some(Align::End),
                _ => None,
            });
            st.max_w = e.attr("data-w").and_then(|v| v.parse().ok());
            st.max_h = e.attr("data-h").and_then(|v| v.parse().ok());
            if self.kit {
                st.fit_lines = e.attr("data-fit").and_then(|v| v.parse().ok());
                st.fit_box = inh.box_h;
                st.fit_parent = inh.box_h.is_none() && inh.in_box;
                st.balance = st.fit_lines.is_some_and(|k| k > 1);
            }
            n.text = Some(st);
        }

        let mut kids = Vec::new();
        let el_kids: Vec<&El> = e.kids.iter().filter_map(|k| if let H::El(x) = k { Some(x) } else { None }).collect();
        let mut kid_inh = kid_inh;
        if self.kit && e.attr("data-box").is_some() {
            kid_inh.box_h = n.layout.height.filter(|h| h.pct == 0.0 && h.vw == 0.0 && h.vh == 0.0).map(|h| h.px);
            kid_inh.in_box = true;
        }
        if pseudo.is_none() {
            chain_pseudo(self, chain, &kid_inh, "before", &mut kids);
            if !matches!(n.kind, Kind::Text { .. }) {
                let mut overlap = 0;
                for (i, k) in el_kids.iter().enumerate() {
                    chain.push((k, i));
                    let ga = {
                        let (km, _) = computed(self.sheet, chain, None, &kid_inh);
                        km.contains_key("grid-area")
                    };
                    if let Some(c) = self.element(chain, &kid_inh, None) {
                        overlap += ga as usize;
                        kids.push(c);
                    }
                    chain.pop();
                }
                if overlap > 0 && n.layout.flow == Flow::Stack {
                    n.layout.flow = Flow::Overlap;
                }
            }
            chain_pseudo(self, chain, &kid_inh, "after", &mut kids);
        }
        n.children = kids;
        Some(n)
    }
}

fn chain_pseudo(c: &mut Conv, chain: &mut Vec<(&El, usize)>, inh: &Inh, which: &str, out: &mut Vec<Node>) {
    if let Some(n) = c.element(chain, inh, Some(which)) {
        out.push(n);
    }
}

fn justify(j: &str) -> Justify {
    match j {
        "center" => Justify::Center,
        "space-between" => Justify::Between,
        "flex-end" | "end" => Justify::End,
        _ => Justify::Start,
    }
}

fn alpha(c: Color, k: f32) -> Color {
    match c {
        Color::Rgba([r, g, b, a]) if k < 1.0 => Color::Rgba([r, g, b, (a as f32 * k).round() as u8]),
        c => c,
    }
}

fn fa(e: &El, k: &str) -> f32 {
    e.attr(k).and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0)
}

pub fn deg(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("deg") {
        v.parse().ok()
    } else if let Some(v) = s.strip_suffix("turn") {
        v.parse::<f32>().ok().map(|x| x * 360.0)
    } else {
        s.parse().ok()
    }
}

pub fn css_transform(s: &str, em: f32) -> [f32; 6] {
    let mut m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    for w in words(s) {
        let Some((name, arg)) = w.split_once('(') else { continue };
        let args: Vec<String> = arg.trim_end_matches(')').split(',').map(|x| x.trim().to_string()).collect();
        let px = |i: usize| args.get(i).and_then(|a| len(a, em)).map(|l| l.px).unwrap_or(0.0);
        let num = |i: usize, d: f32| args.get(i).and_then(|a| a.parse::<f32>().ok()).unwrap_or(d);
        let t = match name {
            "translate" => [1.0, 0.0, 0.0, 1.0, px(0), px(1)],
            "translateX" => [1.0, 0.0, 0.0, 1.0, px(0), 0.0],
            "translateY" => [1.0, 0.0, 0.0, 1.0, 0.0, px(0)],
            "scale" => [num(0, 1.0), 0.0, 0.0, num(1, num(0, 1.0)), 0.0, 0.0],
            "scaleX" => [num(0, 1.0), 0.0, 0.0, 1.0, 0.0, 0.0],
            "scaleY" => [1.0, 0.0, 0.0, num(0, 1.0), 0.0, 0.0],
            "rotate" => {
                let (sn, cs) = deg(&args[0]).unwrap_or(0.0).to_radians().sin_cos();
                [cs, sn, -sn, cs, 0.0, 0.0]
            }
            "skewX" => [1.0, 0.0, deg(&args[0]).unwrap_or(0.0).to_radians().tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, deg(&args[0]).unwrap_or(0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => continue,
        };
        m = crate::frame::mul(&m, &t);
    }
    m
}

pub fn svg_transform(s: &str) -> [f32; 6] {
    let mut m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut rest = s;
    while let Some(o) = rest.find('(') {
        let name = rest[..o].trim().trim_start_matches(',').trim();
        let c = rest[o..].find(')').map(|j| o + j).unwrap_or(rest.len());
        let a: Vec<f32> = rest[o + 1..c].split([' ', ',']).filter_map(|x| x.parse().ok()).collect();
        let g = |i: usize| a.get(i).copied().unwrap_or(0.0);
        let t = match name {
            "translate" => [1.0, 0.0, 0.0, 1.0, g(0), g(1)],
            "scale" => [g(0), 0.0, 0.0, if a.len() > 1 { g(1) } else { g(0) }, 0.0, 0.0],
            "rotate" => {
                let r = g(0).to_radians();
                let (sn, cs) = r.sin_cos();
                let (cx, cy) = (g(1), g(2));
                [cs, sn, -sn, cs, cx - cs * cx + sn * cy, cy - sn * cx - cs * cy]
            }
            "matrix" => [g(0), g(1), g(2), g(3), g(4), g(5)],
            _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        };
        m = crate::frame::mul(&m, &t);
        rest = &rest[(c + 1).min(rest.len())..];
    }
    m
}
