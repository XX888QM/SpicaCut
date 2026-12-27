
use super::html::El;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Decl {
    pub name: String,
    pub value: String,
    pub important: bool,
}

#[derive(Debug, Clone)]
pub struct Sel {
    pub parts: Vec<(char, Compound)>,
    pub pseudo: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Compound {
    pub tag: Option<String>,
    pub classes: Vec<String>,
    pub nth: Option<usize>,
    pub root: bool,
    pub body: bool,
    pub id: Option<String>,
    pub attrs: Vec<(String, Option<String>)>,
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub sel: Sel,
    pub spec: (u32, u32),
    pub decls: Vec<Decl>,
    pub order: usize,
}

pub type Stop = (Vec<f32>, Vec<Decl>);

#[derive(Debug, Default, Clone)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub keyframes: HashMap<String, Vec<Stop>>,
    pub wide: bool,
}

fn strip_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        rest = rest[i..].find("*/").map(|j| &rest[i + j + 2..]).unwrap_or("");
    }
    out.push_str(rest);
    out
}

fn block(s: &str, open: usize) -> usize {
    let mut depth = 0;
    for (i, c) in s[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return open + i;
                }
            }
            _ => {}
        }
    }
    s.len()
}

pub fn split_top(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut cur = String::new();
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => {
                quote = None;
                cur.push(c);
            }
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                cur.push(c);
            }
            (None, '(') => {
                depth += 1;
                cur.push(c);
            }
            (None, ')') => {
                depth -= 1;
                cur.push(c);
            }
            (None, c) if c == sep && depth == 0 => out.push(std::mem::take(&mut cur)),
            (None, c) => cur.push(c),
        }
    }
    out.push(cur);
    out
}

pub fn decls(s: &str) -> Vec<Decl> {
    split_top(s, ';')
        .into_iter()
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let k = k.trim().to_ascii_lowercase();
            let mut v = v.trim().to_string();
            let important = v.ends_with("!important");
            if important {
                v = v.trim_end_matches("!important").trim().to_string();
            }
            (!k.is_empty()).then_some(Decl { name: k, value: v, important })
        })
        .collect()
}

pub fn parse(src: &str, sheet: &mut Sheet) {
    let s = strip_comments(src);
    let mut i = 0;
    while let Some(o) = s[i..].find('{').map(|j| i + j) {
        let head = s[i..o].trim().to_string();
        let close = block(&s, o);
        let body = &s[o + 1..close.min(s.len())];
        i = (close + 1).min(s.len());
        if let Some(name) = head.strip_prefix("@keyframes") {
            let mut stops = Vec::new();
            let mut j = 0;
            while let Some(oo) = body[j..].find('{').map(|k| j + k) {
                let sel = body[j..oo].trim();
                let cc = block(body, oo);
                let at: Vec<f32> = sel
                    .split(',')
                    .map(|x| match x.trim() {
                        "from" => 0.0,
                        "to" => 1.0,
                        p => p.trim_end_matches('%').trim().parse::<f32>().unwrap_or(0.0) / 100.0,
                    })
                    .collect();
                stops.push((at, decls(&body[oo + 1..cc])));
                j = cc + 1;
            }
            sheet.keyframes.insert(name.trim().to_string(), stops);
            continue;
        }
        if head.starts_with("@media") && head.contains(if sheet.wide { "min-aspect-ratio" } else { "max-aspect-ratio" }) {
            parse(body, sheet);
            continue;
        }
        if head.starts_with('@') {
            continue;
        }
        let ds = decls(body);
        for sel in head.split(',') {
            if let Some((sel, spec)) = selector(sel.trim()) {
                let order = sheet.rules.len();
                sheet.rules.push(Rule { sel, spec, decls: ds.clone(), order });
            }
        }
    }
}

fn selector(s: &str) -> Option<(Sel, (u32, u32))> {
    let (s, pseudo) = match s.find("::") {
        Some(i) => (&s[..i], Some(s[i + 2..].to_string())),
        None => (s, None),
    };
    let mut parts = Vec::new();
    let mut comb = ' ';
    let (mut classes, mut tags) = (0, 0);
    for tok in s.replace('>', " > ").split_whitespace() {
        if tok == ">" {
            comb = '>';
            continue;
        }
        let mut c = Compound::default();
        if tok == ":root" || tok == "html" || tok == "body" {
            c.root = true;
            c.body = tok == "body";
            parts.push((comb, c));
            comb = ' ';
            continue;
        }
        let b = tok.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let start = i;
            let kind = b[i];
            if matches!(kind, b'.' | b'#') {
                i += 1;
            }
            if kind == b'[' {
                let end = tok[i..].find(']').map(|j| i + j)?;
                let inner = &tok[i + 1..end];
                let (k, v) = match inner.split_once('=') {
                    Some((k, v)) => (k.to_string(), Some(v.trim_matches('"').trim_matches('\'').to_string())),
                    None => (inner.to_string(), None),
                };
                c.attrs.push((k, v));
                classes += 1;
                i = end + 1;
                continue;
            }
            if kind == b':' {
                let end = tok[i..].find(')').map(|j| i + j + 1).unwrap_or(b.len());
                let pc = &tok[i..end];
                let n = pc.strip_prefix(":nth-child(").or_else(|| pc.strip_prefix(":nth-of-type(")).and_then(|x| x.trim_end_matches(')').parse().ok())?;
                c.nth = Some(n);
                classes += 1;
                i = end;
                continue;
            }
            while i < b.len() && !matches!(b[i], b'.' | b'#' | b'[' | b':') {
                i += 1;
            }
            let word = &tok[start..i];
            match kind {
                b'.' => {
                    c.classes.push(word[1..].to_string());
                    classes += 1;
                }
                b'#' => {
                    c.id = Some(word[1..].to_string());
                    classes += 100;
                }
                _ if word != "*" && !word.is_empty() => {
                    c.tag = Some(word.to_string());
                    tags += 1;
                }
                _ => {}
            }
        }
        parts.push((comb, c));
        comb = ' ';
    }
    if pseudo.is_some() {
        tags += 1;
    }
    Some((Sel { parts, pseudo }, (classes, tags)))
}

fn matches_compound(c: &Compound, e: &El, index: usize) -> bool {
    if c.root {
        return c.body && e.tag == "body";
    }
    if let Some(id) = &c.id {
        if e.attr("id") != Some(id.as_str()) {
            return false;
        }
    }
    for (k, v) in &c.attrs {
        match (e.attr(k), v) {
            (None, _) => return false,
            (Some(a), Some(v)) if a != v => return false,
            _ => {}
        }
    }
    if let Some(t) = &c.tag {
        if &e.tag != t {
            return false;
        }
    }
    if let Some(n) = c.nth {
        if index + 1 != n {
            return false;
        }
    }
    let cls = e.classes();
    c.classes.iter().all(|x| cls.contains(&x.as_str()))
}

pub fn matches(sel: &Sel, chain: &[(&El, usize)]) -> bool {
    let Some(((_, last), rest)) = sel.parts.split_last() else { return false };
    let (me, idx) = chain[chain.len() - 1];
    if !matches_compound(last, me, idx) {
        return false;
    }
    let mut pos = chain.len() - 1;
    let mut comb = sel.parts.last().map(|p| p.0).unwrap_or(' ');
    for (c, comp) in rest.iter().rev() {
        if comb == '>' {
            if pos == 0 {
                return false;
            }
            pos -= 1;
            if !matches_compound(comp, chain[pos].0, chain[pos].1) {
                return false;
            }
        } else {
            let mut found = false;
            while pos > 0 {
                pos -= 1;
                if matches_compound(comp, chain[pos].0, chain[pos].1) {
                    found = true;
                    break;
                }
            }
            if !found {
                return false;
            }
        }
        comb = *c;
    }
    true
}

pub fn cascade(sheet: &Sheet, chain: &[(&El, usize)], pseudo: Option<&str>, inline: &[Decl], attrs: &[Decl]) -> Vec<Decl> {
    let mut hits: Vec<&Rule> = sheet.rules.iter().filter(|r| r.sel.pseudo.as_deref() == pseudo && matches(&r.sel, chain)).collect();
    hits.sort_by_key(|r| (r.spec, r.order));
    let mut normal: Vec<Decl> = attrs.to_vec();
    let mut important = Vec::new();
    for r in hits {
        for d in &r.decls {
            if d.important {
                important.push(d.clone());
            } else {
                normal.push(d.clone());
            }
        }
    }
    normal.extend(inline.iter().cloned());
    normal.extend(important);
    normal
}
