
use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::captions::Word;
use crate::is_han;

pub(crate) static UNIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\p{Han}|[[\p{L}\p{M}\p{N}]--\p{Han}]+(?:['’.][[\p{L}\p{M}\p{N}]--\p{Han}]+)*%?").unwrap());
const OPENER: &str = "“‘「『《〈（([【";
const FEW: usize = 4;
const MOST: usize = 60_000_000;

pub fn units_of(line: &str) -> Vec<String> {
    let starts: Vec<usize> = UNIT
        .find_iter(line)
        .map(|m| {
            let mut i = m.start();
            while let Some(c) = line[..i].chars().last().filter(|&c| OPENER.contains(c)) {
                i -= c.len_utf8();
            }
            i
        })
        .collect();
    (0..starts.len()).map(|i| line[if i > 0 { starts[i] } else { 0 }..starts.get(i + 1).copied().unwrap_or(line.len())].to_string()).collect()
}

fn fold(t: &str) -> String {
    t.chars().map(|c| if ('\u{FF01}'..='\u{FF5E}').contains(&c) { char::from_u32(c as u32 - 0xFEE0).unwrap_or(c) } else { c }).collect()
}

fn bare(t: &str) -> String {
    UNIT.find_iter(&fold(t)).map(|m| m.as_str()).collect::<String>().to_lowercase()
}

fn weight(t: &str) -> f64 {
    if t.chars().any(is_han) { 1.0 } else { (bare(t).chars().count() as f64 * 0.4).max(1.0) }
}

pub fn spaced(words: &[Word]) -> Vec<Word> {
    static END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\p{L}\p{N}]['"’”]?[,.!?;:%]?$"#).unwrap());
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let next = words.get(i + 1).and_then(|n| n.t.chars().next());
            let add = END.is_match(&w.t) && !w.t.chars().any(is_han) && next.is_some_and(|c| c.is_alphanumeric() && !is_han(c));
            Word { t: if add { format!("{} ", w.t) } else { w.t.clone() }, ..w.clone() }
        })
        .collect()
}

fn spread_over(texts: &[String], lo: f64, hi: f64) -> Vec<Word> {
    let total: f64 = texts.iter().map(|t| weight(t)).sum();
    let span = (hi - lo).max(0.0);
    let mut done = 0.0;
    texts
        .iter()
        .map(|t| {
            let s = lo + span * done / total;
            done += weight(t);
            Word { t: t.clone(), s, e: lo + span * done / total }
        })
        .collect()
}

fn same(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let w = b.len() + 1;
    const SAME: f64 = 2.0;
    const WRONG: f64 = -1.0;
    const BREAK: f64 = -1.5;
    const MORE: f64 = -0.01;
    let mut from = vec![0u8; (a.len() + 1) * w];
    let best = |x: f64, y: f64, z: f64| -> usize {
        if x >= y && x >= z {
            0
        } else if y >= z {
            1
        } else {
            2
        }
    };
    let mut was: [Vec<f32>; 3] = [vec![], vec![], vec![]];
    for i in 0..=a.len() {
        let mut now: [Vec<f32>; 3] = [vec![-1e9; w], vec![-1e9; w], vec![-1e9; w]];
        if i == 0 {
            now[0][0] = 0.0;
        }
        for j in 0..=b.len() {
            let open = |edge: bool| if edge { MORE } else { BREAK };
            let (mut m, mut x, mut y) = (0, 0, 0);
            if i > 0 && j > 0 {
                m = best(was[0][j - 1] as f64, was[1][j - 1] as f64, was[2][j - 1] as f64);
                now[0][j] = (was[m][j - 1] as f64 + if a[i - 1] == b[j - 1] { SAME } else { WRONG }) as f32;
            }
            if i > 0 {
                let o = open(j == 0 || j == b.len());
                let v = [was[0][j] as f64 + o, was[1][j] as f64 + MORE, was[2][j] as f64 + o];
                x = best(v[0], v[1], v[2]);
                now[1][j] = v[x] as f32;
            }
            if j > 0 {
                let o = open(i == 0 || i == a.len());
                let v = [now[0][j - 1] as f64 + o, now[1][j - 1] as f64 + o, now[2][j - 1] as f64 + MORE];
                y = best(v[0], v[1], v[2]);
                now[2][j] = v[y] as f32;
            }
            from[i * w + j] = (m | (x << 2) | (y << 4)) as u8;
        }
        was = now;
    }
    let mut out = vec![];
    let (mut i, mut j) = (a.len(), b.len());
    let mut step = best(was[0][j] as f64, was[1][j] as f64, was[2][j] as f64);
    while i > 0 || j > 0 {
        let next = ((from[i * w + j] >> (step * 2)) & 3) as usize;
        match step {
            0 => {
                i -= 1;
                j -= 1;
                if a[i] == b[j] {
                    out.push((i, j));
                }
            }
            1 => i -= 1,
            _ => j -= 1,
        }
        step = next;
    }
    out.reverse();
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptMatch {
    pub lines: Vec<Vec<Word>>,
    pub ratio: f64,
    pub missed: Vec<String>,
    pub extra: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScriptError {
    TooLong,
    Empty,
    Wrong(f64),
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScriptError::TooLong => write!(f, "稿子太长了，分两次来"),
            ScriptError::Empty => write!(f, "稿子里没有字"),
            ScriptError::Wrong(r) => write!(f, "稿子跟视频里说的对不上（只对上 {}%），看看是不是贴错稿子了。字幕没动", (r * 100.0).round()),
        }
    }
}

pub fn match_script(text: &str, heard: &[Word]) -> Result<ScriptMatch, ScriptError> {
    let script: Vec<(String, usize)> =
        text.lines().enumerate().flat_map(|(n, line)| units_of(line.trim()).into_iter().map(move |t| (t, n))).collect();
    let said: Vec<Word> = heard
        .iter()
        .flat_map(|w| {
            let units = units_of(&w.t);
            if units.len() < 2 {
                if units.is_empty() { vec![] } else { vec![w.clone()] }
            } else {
                spread_over(&units, w.s, w.e)
            }
        })
        .collect();
    if script.is_empty() || said.is_empty() {
        return Ok(ScriptMatch { lines: vec![], ratio: 0.0, missed: vec![], extra: vec![] });
    }
    if script.len() * said.len() > MOST {
        return Err(ScriptError::TooLong);
    }
    let a: Vec<String> = script.iter().map(|u| bare(&u.0)).collect();
    let b: Vec<String> = said.iter().map(|w| bare(&w.t)).collect();
    let eq = same(&a, &b);
    let near = |p: Option<&(usize, usize)>, q: &(usize, usize)| p.is_some_and(|p| q.0.abs_diff(p.0) <= 3 && q.1.abs_diff(p.1) <= 3);
    let anchors: Vec<(usize, usize)> = eq
        .iter()
        .enumerate()
        .filter(|(k, x)| script.len() <= 3 || near(k.checked_sub(1).and_then(|p| eq.get(p)), x) || near(eq.get(k + 1), x))
        .map(|(_, x)| *x)
        .collect();

    let mut placed: Vec<Option<Word>> = vec![None; script.len()];
    for &(i, j) in &anchors {
        placed[i] = Some(Word { t: script[i].0.clone(), ..said[j].clone() });
    }
    let mut missed = vec![];
    let mut extra: Vec<Vec<Word>> = vec![];
    let mut edges: Vec<(i64, i64)> = vec![(-1, -1)];
    edges.extend(anchors.iter().map(|&(i, j)| (i as i64, j as i64)));
    edges.push((script.len() as i64, said.len() as i64));
    for k in 1..edges.len() {
        let ((i0, j0), (i1, j1)) = (edges[k - 1], edges[k]);
        let (n, h) = ((i1 - i0 - 1) as usize, (j1 - j0 - 1) as usize);
        let mut texts: Vec<String> = script[(i0 + 1) as usize..i1 as usize].iter().map(|u| u.0.clone()).collect();
        let mut hear: Vec<Word> = said[(j0 + 1) as usize..j1 as usize].to_vec();
        if n >= FEW && (h as f64) < n as f64 * 0.3 {
            missed.push(texts.concat());
            if h >= FEW {
                extra.push(hear);
            }
            continue;
        }
        if n == 0 {
            if h >= FEW {
                extra.push(hear);
            }
            continue;
        }
        if h > n * 4 + 6 {
            extra.push(hear.split_off(n * 4));
        }
        let mut from = i0 + 1;
        let (lo, hi);
        if h > 0 {
            lo = hear[0].s;
            hi = hear[hear.len() - 1].e;
        } else {
            let prev = if i0 >= 0 { placed[i0 as usize].clone() } else { None };
            let next = said.get(j1 as usize);
            let nf = n as f64;
            let mut h2 = next.map_or_else(|| prev.as_ref().map_or(0.0, |p| p.e + 0.2 * nf), |x| x.s);
            let mut l2 = prev.as_ref().map_or((h2 - 0.2 * nf).max(0.0), |p| p.e);
            if let Some(p) = prev.as_ref().filter(|_| h2 - l2 < 0.06 * nf) {
                from = i0;
                l2 = p.s;
                h2 = h2.max(p.e);
                texts.insert(0, script[i0 as usize].0.clone());
            } else if let Some(q) = next.filter(|_| prev.is_none() && h2 <= l2) {
                h2 = q.e;
                texts.push(script[i1 as usize].0.clone());
            }
            lo = l2;
            hi = h2;
        }
        let words = if n == h && from > i0 {
            hear.iter().zip(&texts).map(|(w, t)| Word { t: t.clone(), ..w.clone() }).collect()
        } else {
            spread_over(&texts, lo, hi)
        };
        for (x, w) in words.into_iter().enumerate() {
            placed[from as usize + x] = Some(w);
        }
    }
    let mut rows: BTreeMap<usize, Vec<Word>> = BTreeMap::new();
    for (i, w) in placed.into_iter().enumerate() {
        if let Some(w) = w {
            rows.entry(script[i].1).or_default().push(w);
        }
    }
    let ratio = anchors.len() as f64 / script.len() as f64;
    let extra_text = extra.iter().map(|w| spaced(w).into_iter().map(|x| x.t).collect::<String>()).collect();
    let mut lines: Vec<Vec<Word>> = rows.into_values().collect();
    lines.extend(extra.iter().map(|w| spaced(w)));
    Ok(ScriptMatch { lines, ratio, missed, extra: extra_text })
}

pub fn check_script(text: &str, heard: &[Word]) -> Result<ScriptMatch, ScriptError> {
    let m = match_script(text, heard)?;
    if m.lines.is_empty() && m.missed.is_empty() {
        return Err(ScriptError::Empty);
    }
    if m.ratio < 0.2 {
        return Err(ScriptError::Wrong(m.ratio));
    }
    Ok(m)
}
