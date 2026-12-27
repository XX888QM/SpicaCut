
use std::collections::BTreeMap;

pub type Decl = (String, String);

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub selector: String,
    pub decls: Vec<Decl>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub pct: f64,
    pub decls: Vec<Decl>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub keyframes: BTreeMap<String, Vec<Stop>>,
    pub unsupported: Vec<String>,
}

pub fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(j) => rest = &rest[i + 2 + j + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

pub fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    for (i, ch) in s.char_indices() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                '(' => depth += 1,
                ')' => depth -= 1,
                c if c == sep && depth == 0 => {
                    out.push(&s[start..i]);
                    start = i + ch.len_utf8();
                }
                _ => {}
            },
        }
    }
    out.push(&s[start..]);
    out
}

pub fn split_ws(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, None::<usize>);
    for (i, ch) in s.char_indices() {
        let mut boundary = false;
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                '(' => depth += 1,
                ')' => depth -= 1,
                c if c.is_whitespace() && depth == 0 => boundary = true,
                _ => {}
            },
        }
        match (boundary, start) {
            (true, Some(st)) => {
                out.push(&s[st..i]);
                start = None;
            }
            (false, None) if !boundary => start = Some(i),
            _ => {}
        }
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    out
}

pub fn parse_decls(s: &str) -> Vec<Decl> {
    let clean = strip_comments(s);
    split_top(&clean, ';')
        .into_iter()
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let k = k.trim();
            let v = v.trim().trim_end_matches("!important").trim();
            if k.is_empty() || v.is_empty() {
                return None;
            }
            let k = if k.starts_with("--") { k.to_string() } else { k.to_ascii_lowercase() };
            Some((k, v.to_string()))
        })
        .collect()
}

pub fn last<'a>(decls: &'a [Decl], prop: &str) -> Option<&'a str> {
    decls.iter().rev().find(|(k, _)| k == prop).map(|(_, v)| v.as_str())
}

fn match_brace(s: &str, open: usize) -> Option<usize> {
    let (mut depth, mut quote) = (0i32, None::<char>);
    for (i, ch) in s[open..].char_indices() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(open + i);
                    }
                }
                _ => {}
            },
        }
    }
    None
}

fn blocks(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = s[pos..].find('{') {
        let open = pos + rel;
        let Some(close) = match_brace(s, open) else { break };
        out.push((s[pos..open].trim().to_string(), s[open + 1..close].to_string()));
        pos = close + 1;
    }
    out
}

pub fn parse_sheet(css: &str) -> Sheet {
    let mut sheet = Sheet::default();
    sheet_into(&mut sheet, css);
    sheet
}

pub fn sheet_into(sheet: &mut Sheet, css: &str) {
    let clean = strip_comments(css);
    for (pre, body) in blocks(&clean) {
        let pre = pre.rsplit(';').next().unwrap_or("").trim().to_string();
        if let Some(name) = pre.strip_prefix("@keyframes").or_else(|| pre.strip_prefix("@-webkit-keyframes")) {
            let mut stops = Vec::new();
            for (sel, b) in blocks(&body) {
                let d = parse_decls(&b);
                for p in sel.split(',') {
                    let pct = match p.trim() {
                        "from" => Some(0.0),
                        "to" => Some(100.0),
                        x => number(x.trim_end_matches('%')),
                    };
                    if let Some(pct) = pct {
                        stops.push(Stop { pct, decls: d.clone() });
                    }
                }
            }
            stops.sort_by(|a, b| a.pct.total_cmp(&b.pct));
            sheet.keyframes.insert(name.trim().to_string(), stops);
        } else if pre.starts_with('@') {
            sheet.unsupported.push(format!("样式里的 {} 没处理", pre.split_whitespace().next().unwrap_or("@规则")));
        } else {
            let decls = parse_decls(&body);
            for sel in pre.split(',') {
                let sel = sel.trim();
                if !sel.is_empty() {
                    sheet.rules.push(Rule { selector: sel.to_string(), decls: decls.clone() });
                }
            }
        }
    }
}

#[allow(clippy::result_unit_err)]
pub fn selector_matches(sel: &str, tag: &str, id: &str, classes: &[String]) -> Result<Option<u32>, ()> {
    if sel.is_empty() || sel.contains(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~' | '[' | ':' | '(')) {
        return Err(());
    }
    let (mut spec, mut ok) = (0u32, true);
    let mut cur = String::new();
    let mut mode = 't';
    let mut parts: Vec<(char, String)> = Vec::new();
    for ch in sel.chars() {
        if ch == '.' || ch == '#' {
            parts.push((mode, std::mem::take(&mut cur)));
            mode = ch;
        } else {
            cur.push(ch);
        }
    }
    parts.push((mode, cur));
    for (m, name) in parts {
        match m {
            't' if name.is_empty() || name == "*" => {}
            't' => {
                spec += 1;
                ok &= name.eq_ignore_ascii_case(tag);
            }
            '.' => {
                spec += 10;
                ok &= classes.contains(&name);
            }
            _ => {
                spec += 100;
                ok &= name == id;
            }
        }
    }
    Ok(ok.then_some(spec))
}

pub(crate) fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn parse_len(s: &str, stage: (f64, f64)) -> Option<f64> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("px") {
        return number(v);
    }
    if let Some(v) = s.strip_suffix("vw") {
        return number(v).map(|n| n * stage.0 / 100.0).filter(|n| n.is_finite());
    }
    if let Some(v) = s.strip_suffix("vh") {
        return number(v).map(|n| n * stage.1 / 100.0).filter(|n| n.is_finite());
    }
    (s == "0").then_some(0.0)
}

pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("ms") {
        return number(v).map(|n| n / 1000.0);
    }
    number(s.strip_suffix('s')?)
}

pub fn parse_angle(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("deg") {
        return number(v);
    }
    if let Some(v) = s.strip_suffix("turn") {
        return number(v).map(|n| n * 360.0).filter(|n| n.is_finite());
    }
    if let Some(v) = s.strip_suffix("rad") {
        return number(v).map(f64::to_degrees).filter(|n| n.is_finite());
    }
    number(s)
}

pub fn parse_num_pct(s: &str) -> Option<f64> {
    let s = s.trim();
    match s.strip_suffix('%') {
        Some(v) => number(v).map(|n| n / 100.0),
        None => number(s),
    }
}

pub fn parse_color(s: &str) -> Option<[u8; 4]> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        let n = |i: usize, w: usize| u8::from_str_radix(h.get(i..i + w)?, 16).ok();
        return match h.len() {
            3 => Some([n(0, 1)? * 17, n(1, 1)? * 17, n(2, 1)? * 17, 255]),
            6 => Some([n(0, 2)?, n(2, 2)?, n(4, 2)?, 255]),
            8 => Some([n(0, 2)?, n(2, 2)?, n(4, 2)?, n(6, 2)?]),
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")).and_then(|x| x.strip_suffix(')')) {
        let nums: Vec<&str> = inner.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|x| !x.is_empty()).collect();
        if nums.len() < 3 {
            return None;
        }
        let ch = |x: &str| -> Option<u8> {
            let v = match x.strip_suffix('%') {
                Some(p) => number(p)? * 2.55,
                None => number(x)?,
            };
            Some(v.round().clamp(0.0, 255.0) as u8)
        };
        let a = match nums.get(3) {
            Some(x) => (parse_num_pct(x)?.clamp(0.0, 1.0) * 255.0).round() as u8,
            None => 255,
        };
        return Some([ch(nums[0])?, ch(nums[1])?, ch(nums[2])?, a]);
    }
    Some(match s.as_str() {
        "white" => [255, 255, 255, 255],
        "black" => [0, 0, 0, 255],
        "red" => [255, 0, 0, 255],
        "yellow" => [255, 255, 0, 255],
        "transparent" => [0, 0, 0, 0],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 样式表规则和关键帧() {
        let s = parse_sheet(
            "/*x*/ .a, #b { left: 1px; --of-lut: url(a.cube) } @keyframes k { from { opacity: 0 } 50% { opacity: .5; animation-timing-function: ease-out } to { opacity: 1 } } @font-face { font-family: X }",
        );
        assert_eq!(s.rules.len(), 2);
        assert_eq!(last(&s.rules[0].decls, "--of-lut"), Some("url(a.cube)"));
        let k = &s.keyframes["k"];
        assert_eq!(k.iter().map(|x| x.pct).collect::<Vec<_>>(), vec![0.0, 50.0, 100.0]);
        assert_eq!(s.unsupported.len(), 1);
    }

    #[test]
    fn 切分和取值() {
        assert_eq!(split_ws("a calc(var(--x) - .6s) b"), vec!["a", "calc(var(--x) - .6s)", "b"]);
        assert_eq!(split_top("a(1,2),b", ','), vec!["a(1,2)", "b"]);
        assert_eq!(parse_len("10vw", (1000.0, 2000.0)), Some(100.0));
        assert_eq!(parse_time("300ms"), Some(0.3));
        assert_eq!(parse_color("rgba(0,0,0,0.5)"), Some([0, 0, 0, 128]));
        assert_eq!(parse_color("#fff"), Some([255, 255, 255, 255]));
    }

    #[test]
    fn 选择器() {
        let c = vec!["card".to_string()];
        assert_eq!(selector_matches("video.card", "video", "x", &c), Ok(Some(11)));
        assert_eq!(selector_matches(".nope", "video", "x", &c), Ok(None));
        assert_eq!(selector_matches("a b", "video", "x", &c), Err(()));
    }
}
