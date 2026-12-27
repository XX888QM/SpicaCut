
use super::css::split_top;
use crate::model::{At, ClipShape, Color, Fill, Filter, Len, Paint, Shadow, Stop};

pub fn words(s: &str) -> Vec<String> {
    split_top(s.trim(), ' ').into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

pub fn len(s: &str, em: f32) -> Option<Len> {
    let s = s.trim();
    if s == "auto" || s.is_empty() || s == "none" {
        return None;
    }
    if let Some(inner) = s.strip_prefix("calc(").and_then(|x| x.strip_suffix(')')) {
        return calc_len(inner, em);
    }
    let (num, unit) = split_unit(s)?;
    Some(match unit {
        "" | "px" => Len::px(num),
        "%" => Len::pct(num),
        "em" if em > 0.0 => Len::px(num * em),
        "em" => Len::em(num),
        "rem" => Len::px(num * 100.0),
        "vw" => Len { vw: num, ..Default::default() },
        "vmin" => Len::px(num * 10.8),
        "vmax" => Len::px(num * 19.2),
        "vh" => Len { vh: num, ..Default::default() },
        "deg" => Len::px(num),
        _ => return None,
    })
}

pub fn split_unit(s: &str) -> Option<(f32, &str)> {
    let s = s.trim();
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+')).unwrap_or(s.len());
    let num: f32 = s[..end].parse().ok()?;
    Some((num, &s[end..]))
}

fn calc_len(s: &str, em: f32) -> Option<Len> {
    let toks = calc_tokens(s);
    let mut out = Len::default();
    let mut sign = 1.0;
    let mut i = 0;
    while i < toks.len() {
        match toks[i].as_str() {
            "+" => sign = 1.0,
            "-" => sign = -1.0,
            t => {
                let mut v = len(t, em).or_else(|| t.parse::<f32>().ok().map(Len::px))?;
                while i + 2 < toks.len() + 1 && toks.get(i + 1).map(|x| x == "*" || x == "/").unwrap_or(false) {
                    let k: f32 = toks.get(i + 2)?.parse().ok()?;
                    v = if toks[i + 1] == "*" { v.scale(k) } else { v.scale(1.0 / k) };
                    i += 2;
                }
                out = out.add(&v.scale(sign));
                sign = 1.0;
            }
        }
        i += 1;
    }
    Some(out)
}

fn calc_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            ' ' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            '*' | '/' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                out.push(c.to_string());
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn time(s: &str) -> Option<At> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("calc(").and_then(|x| x.strip_suffix(')')) {
        let toks = calc_tokens(inner);
        let mut out = At::default();
        let mut sign = 1.0;
        let mut i = 0;
        while i < toks.len() {
            match toks[i].as_str() {
                "+" => sign = 1.0,
                "-" => sign = -1.0,
                t => {
                    let mut v = time(t)?;
                    while toks.get(i + 1).map(|x| x == "*" || x == "/").unwrap_or(false) {
                        let k: f64 = toks.get(i + 2)?.parse().ok()?;
                        let k = if toks[i + 1] == "*" { k } else { 1.0 / k };
                        v = At { secs: v.secs * k, len: v.len * k };
                        i += 2;
                    }
                    out = At { secs: out.secs + sign * v.secs, len: out.len + sign * v.len };
                    sign = 1.0;
                }
            }
            i += 1;
        }
        return Some(out);
    }
    if let Some(v) = s.strip_suffix("ms") {
        return v.parse::<f64>().ok().map(|x| At::secs(x / 1000.0));
    }
    if let Some(v) = s.strip_suffix("cl") {
        return v.parse::<f64>().ok().map(|x| At { secs: 0.0, len: x });
    }
    if let Some(v) = s.strip_suffix('s') {
        return v.parse::<f64>().ok().map(At::secs);
    }
    None
}

pub fn named(s: &str) -> Option<[u8; 4]> {
    Some(match s {
        "transparent" => [0, 0, 0, 0],
        "white" => [255, 255, 255, 255],
        "black" => [0, 0, 0, 255],
        "red" => [255, 0, 0, 255],
        _ => return None,
    })
}

pub fn color(s: &str, current: &Color, vars: &dyn Fn(&str) -> Option<String>) -> Option<Color> {
    let s = s.trim();
    if s == "currentColor" || s == "currentcolor" {
        return Some(current.clone());
    }
    if let Some(v) = s.strip_prefix('$') {
        return Some(Color::Var(v.to_string()));
    }
    if s.starts_with('#') {
        return Color::hex(s);
    }
    if let Some(c) = named(s) {
        return Some(Color::Rgba(c));
    }
    if let Some(inner) = s.strip_prefix("color-mix(").and_then(|x| x.strip_suffix(')')) {
        let parts = split_top(inner, ',');
        let a = words(parts.get(1)?);
        let b = words(parts.get(2)?);
        let k = a.get(1).and_then(|p| p.trim_end_matches('%').parse::<f32>().ok()).unwrap_or(50.0) / 100.0;
        let fix = |c: Color| match c {
            Color::Var(n) => vars(&n).and_then(|v| Color::hex(&v)),
            c => Some(c),
        };
        let ca = fix(color(&a[0], current, vars)?)?.rgba()?;
        let cb = fix(color(&b[0], current, vars)?)?.rgba()?;
        let (aa, ab) = (ca[3] as f32 / 255.0 * k, cb[3] as f32 / 255.0 * (1.0 - k));
        let a = aa + ab;
        let m = |i: usize| if a > 0.0 { ((ca[i] as f32 * aa + cb[i] as f32 * ab) / a).round() as u8 } else { 0 };
        return Some(Color::Rgba([m(0), m(1), m(2), (a * 255.0).round() as u8]));
    }
    let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.strip_suffix(')')?;
    let (rgb, alpha) = match inner.split_once('/') {
        Some((a, b)) => (a.to_string(), Some(b.trim().to_string())),
        None => (inner.to_string(), None),
    };
    let parts: Vec<String> = rgb.replace(',', " ").split_whitespace().map(String::from).collect();
    let alpha = alpha.or_else(|| parts.get(3).cloned());
    let ch = |x: &str| -> Option<u8> {
        if let Some(p) = x.strip_suffix('%') {
            Some((p.parse::<f32>().ok()? * 2.55).round() as u8)
        } else {
            Some(x.parse::<f32>().ok()?.round().clamp(0.0, 255.0) as u8)
        }
    };
    let a = match alpha {
        Some(a) => {
            let v = if let Some(p) = a.strip_suffix('%') { p.parse::<f32>().ok()? / 100.0 } else { a.parse::<f32>().ok()? };
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        }
        None => 255,
    };
    Some(Color::Rgba([ch(&parts[0])?, ch(&parts[1])?, ch(&parts[2])?, a]))
}

fn is_color(s: &str) -> bool {
    s.starts_with('#') || s.starts_with("rgb") || s.starts_with('$') || s.starts_with("color-mix") || s == "currentColor" || named(s).is_some()
}

pub fn shadows(s: &str, em: f32, current: &Color, vars: &dyn Fn(&str) -> Option<String>) -> Vec<Shadow> {
    if s.trim() == "none" {
        return vec![];
    }
    split_top(s, ',')
        .iter()
        .map(|one| {
            let mut inset = false;
            let mut lens = Vec::new();
            let mut col = None;
            for w in words(one) {
                if w == "inset" {
                    inset = true;
                } else if is_color(&w) {
                    col = color(&w, current, vars);
                } else if let Some(l) = len(&w, em) {
                    lens.push(l);
                }
            }
            let g = |i: usize| lens.get(i).copied().unwrap_or_default();
            Shadow { x: g(0), y: g(1), blur: g(2), spread: g(3), color: col.unwrap_or_else(|| current.clone()), inset }
        })
        .collect()
}

pub fn filters(s: &str, em: f32, current: &Color, vars: &dyn Fn(&str) -> Option<String>) -> Vec<Filter> {
    let mut out = Vec::new();
    for w in words(s) {
        let Some((name, arg)) = w.split_once('(') else { continue };
        let arg = arg.trim_end_matches(')');
        let num = |a: &str| -> f32 {
            if let Some(p) = a.trim().strip_suffix('%') {
                p.parse::<f32>().unwrap_or(100.0) / 100.0
            } else {
                a.trim().parse().unwrap_or(1.0)
            }
        };
        match name {
            "blur" => out.push(Filter::Blur { r: len(arg, em).unwrap_or_default() }),
            "drop-shadow" => {
                if let Some(sh) = shadows(arg, em, current, vars).pop() {
                    out.push(Filter::DropShadow { shadow: sh });
                }
            }
            "saturate" => out.push(Filter::Saturate { v: num(arg) }),
            "grayscale" => out.push(Filter::Grayscale { v: num(arg) }),
            "brightness" => out.push(Filter::Brightness { v: num(arg) }),
            _ => {}
        }
    }
    out
}

pub fn pos2(ws: &[String], em: f32) -> [Len; 2] {
    let kw = |s: &str| match s {
        "left" | "top" => Some(Len::pct(0.0)),
        "center" => Some(Len::pct(50.0)),
        "right" | "bottom" => Some(Len::pct(100.0)),
        _ => len(s, em),
    };
    match ws {
        [] => [Len::pct(50.0), Len::pct(50.0)],
        [a] => {
            let x = kw(a).unwrap_or(Len::pct(50.0));
            if a == "top" || a == "bottom" {
                [Len::pct(50.0), x]
            } else {
                [x, Len::pct(50.0)]
            }
        }
        [a, b, ..] => {
            let (x, y) = (kw(a).unwrap_or_default(), kw(b).unwrap_or_default());
            if a == "top" || a == "bottom" || b == "left" || b == "right" {
                [y, x]
            } else {
                [x, y]
            }
        }
    }
}

fn stops(parts: &[String], em: f32, current: &Color, vars: &dyn Fn(&str) -> Option<String>, angle_unit: bool) -> Vec<Stop> {
    let mut out = Vec::new();
    for p in parts {
        let ws = words(p);
        let Some(c) = ws.first().and_then(|w| color(w, current, vars)) else { continue };
        let at = |w: &String| -> Option<Len> {
            if angle_unit {
                w.strip_suffix("deg").and_then(|v| v.parse::<f32>().ok()).map(|d| Len::pct(d / 3.6)).or_else(|| len(w, em))
            } else {
                len(w, em)
            }
        };
        match ws.len() {
            1 => out.push(Stop { color: c, at: None }),
            2 => out.push(Stop { color: c, at: at(&ws[1]) }),
            _ => {
                out.push(Stop { color: c.clone(), at: at(&ws[1]) });
                out.push(Stop { color: c, at: at(&ws[2]) });
            }
        }
    }
    out
}

pub fn paint(s: &str, em: f32, current: &Color, vars: &dyn Fn(&str) -> Option<String>) -> Option<Paint> {
    let s = s.trim();
    let Some(open) = s.find('(').filter(|_| s.contains("gradient")) else {
        return color(s, current, vars).map(|c| Paint::Solid { color: c });
    };
    let name = &s[..open];
    let inner = &s[open + 1..s.rfind(')')?];
    let parts = split_top(inner, ',');
    let repeat = name.starts_with("repeating-");
    let first = words(&parts[0]);
    match name.trim_start_matches("repeating-") {
        "linear-gradient" => {
            let (angle, rest) = if let Some(d) = first.first().and_then(|w| w.strip_suffix("deg")).and_then(|v| v.parse::<f32>().ok()) {
                (d, &parts[1..])
            } else if first.first().map(|w| w == "to").unwrap_or(false) {
                let a = match first.get(1).map(String::as_str) {
                    Some("right") => 90.0,
                    Some("left") => 270.0,
                    Some("top") => 0.0,
                    _ => 180.0,
                };
                (a, &parts[1..])
            } else {
                (180.0, &parts[..])
            };
            Some(Paint::Linear { angle, stops: stops(rest, em, current, vars, false), repeat })
        }
        "radial-gradient" => {
            let head_is_stop = first.first().map(|w| is_color(w)).unwrap_or(true);
            let (head, rest) = if head_is_stop { (vec![], &parts[..]) } else { (first.clone(), &parts[1..]) };
            let at_i = head.iter().position(|w| w == "at");
            let (shape, at) = match at_i {
                Some(i) => (&head[..i], pos2(&head[i + 1..], em)),
                None => (&head[..], [Len::pct(50.0), Len::pct(50.0)]),
            };
            let circle = shape.iter().any(|w| w == "circle");
            let sizes: Vec<Len> = shape.iter().filter(|w| *w != "circle" && *w != "ellipse").filter_map(|w| len(w, em)).collect();
            let size = match sizes.as_slice() {
                [a] => Some([*a, *a]),
                [a, b] => Some([*a, *b]),
                _ => None,
            };
            Some(Paint::Radial { circle, size, at, stops: stops(rest, em, current, vars, false), repeat })
        }
        "conic-gradient" => {
            let head_is_stop = first.first().map(|w| is_color(w)).unwrap_or(true);
            let (head, rest) = if head_is_stop { (vec![], &parts[..]) } else { (first.clone(), &parts[1..]) };
            let from = head.iter().position(|w| w == "from").and_then(|i| head.get(i + 1)).and_then(|w| w.trim_end_matches("deg").parse().ok()).unwrap_or(0.0);
            let at = head.iter().position(|w| w == "at").map(|i| pos2(&head[i + 1..], em)).unwrap_or([Len::pct(50.0), Len::pct(50.0)]);
            Some(Paint::Conic { from, at, stops: stops(rest, em, current, vars, true), repeat })
        }
        _ => None,
    }
}

pub fn background(s: &str, em: f32, current: &Color, vars: &dyn Fn(&str) -> Option<String>) -> Vec<Fill> {
    if s.trim() == "none" {
        return vec![];
    }
    let mut out = Vec::new();
    for layer in split_top(s, ',') {
        let ws: Vec<String> = words(&layer)
            .into_iter()
            .flat_map(|w| {
                if w.contains('/') && !w.contains('(') {
                    let (a, b) = w.split_once('/').unwrap();
                    [a, "/", b].into_iter().filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>()
                } else {
                    vec![w]
                }
            })
            .collect();
        if ws.is_empty() {
            continue;
        }
        let mut paint_s = None;
        let mut pos = Vec::new();
        let mut size = Vec::new();
        let mut after_slash = false;
        let mut no_repeat = false;
        for w in &ws {
            if w.contains("gradient(") || is_color(w) {
                paint_s = Some(w.clone());
            } else if w == "/" {
                after_slash = true;
            } else if w == "no-repeat" {
                no_repeat = true;
            } else if w == "repeat" {
            } else if after_slash {
                size.push(w.clone());
            } else {
                pos.push(w.clone());
            }
        }
        let Some(p) = paint_s.and_then(|p| paint(&p, em, current, vars)) else { continue };
        let size = match size.as_slice() {
            [a] => len(a, em).map(|l| [l, l]),
            [a, b] => Some([len(a, em).unwrap_or(Len::pct(100.0)), len(b, em).unwrap_or(Len::pct(100.0))]),
            _ => None,
        };
        let pos = if pos.is_empty() { [Len::default(), Len::default()] } else { pos2(&pos, em) };
        out.push(Fill { paint: p, pos, size, tile: size.is_some() && !no_repeat });
    }
    out
}

pub fn clip(s: &str, em: f32) -> Option<ClipShape> {
    let s = s.trim();
    let open = s.find('(')?;
    let inner = &s[open + 1..s.rfind(')')?];
    match &s[..open] {
        "inset" => {
            let ws = words(inner);
            let r = ws.iter().position(|w| w == "round");
            let (vals, round) = match r {
                Some(i) => (&ws[..i], ws.get(i + 1).and_then(|w| len(w, em)).unwrap_or_default()),
                None => (&ws[..], Len::default()),
            };
            let v: Vec<Len> = vals.iter().filter_map(|w| len(w, em)).collect();
            Some(ClipShape::Inset { sides: four(&v), round })
        }
        "circle" => {
            let ws = words(inner);
            let r = ws.first().and_then(|w| len(w, em)).unwrap_or(Len::pct(50.0));
            let at = ws.iter().position(|w| w == "at").map(|i| pos2(&ws[i + 1..], em)).unwrap_or([Len::pct(50.0), Len::pct(50.0)]);
            Some(ClipShape::Circle { r, at })
        }
        "polygon" => {
            let points = split_top(inner, ',')
                .iter()
                .filter_map(|p| {
                    let ws = words(p);
                    Some([len(ws.first()?, em)?, len(ws.get(1)?, em)?])
                })
                .collect();
            Some(ClipShape::Polygon { points })
        }
        "path" => Some(ClipShape::Path { d: inner.trim().trim_matches('"').trim_matches('\'').to_string() }),
        _ => None,
    }
}

pub fn four(v: &[Len]) -> [Len; 4] {
    match v {
        [a] => [*a; 4],
        [a, b] => [*a, *b, *a, *b],
        [a, b, c] => [*a, *b, *c, *b],
        [a, b, c, d, ..] => [*a, *b, *c, *d],
        [] => [Len::default(); 4],
    }
}
