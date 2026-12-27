
use crate::text::{has_han, pair};
use crate::voice::Voice;
use crate::{Error, Range};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub t: String,
    pub s: f64,
    pub e: f64,
    pub mark: String,
}

impl Token {
    pub fn new(t: &str, mark: &str) -> Self {
        Token { t: t.into(), s: f64::NAN, e: f64::NAN, mark: mark.into() }
    }
}

const SEG_MIN: usize = 8;
const SEG_MAX: usize = 20;

pub fn segments(db: &[i8]) -> Vec<Range> {
    let total = db.len();
    let mut sum = vec![0f64; total + 1];
    for i in 0..total {
        sum[i + 1] = sum[i] + db[i] as f64;
    }
    let mut out = vec![];
    let mut from = 0;
    while total - from > SEG_MAX * 100 {
        let (mut best, mut low) = (from + SEG_MIN * 100, f64::INFINITY);
        for i in from + SEG_MIN * 100..from + SEG_MAX * 100 {
            let (a, b) = (i.saturating_sub(15), (i + 15).min(total));
            let v = (sum[b] - sum[a]) / (b - a) as f64;
            if v < low {
                low = v;
                best = i;
            }
        }
        out.push((from as f64 / 100.0, best as f64 / 100.0));
        from = best;
    }
    out.push((from as f64 / 100.0, total as f64 / 100.0));
    out
}

static TIER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"item\s*\[\d+\]\s*:").unwrap());
static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)name\s*=\s*"words?""#).unwrap());
static IV: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"xmin\s*=\s*([\d.]+)\s*xmax\s*=\s*([\d.]+)\s*text\s*=\s*"((?:[^"]|"")*)""#).unwrap());
static SIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(<eps>|sil|sp|spn?|<sil>)$").unwrap());

pub fn words_of_grid(text: &str) -> Vec<(String, f64, f64)> {
    let tiers: Vec<&str> = TIER.split(text).skip(1).collect();
    let tier = tiers.iter().find(|t| NAME.is_match(t)).or(tiers.first()).copied().unwrap_or("");
    IV.captures_iter(tier)
        .filter_map(|m| {
            let t = m[3].replace("\"\"", "\"").trim().to_string();
            let (s, e) = (m[1].parse().ok()?, m[2].parse().ok()?);
            (!t.is_empty() && !SIL.is_match(&t)).then_some((t, s, e))
        })
        .collect()
}

pub fn times_of(texts: &[&str], words: &[(String, f64, f64)]) -> Vec<Option<Range>> {
    let units: Vec<(String, f64, f64)> = words
        .iter()
        .flat_map(|(w, s, e)| {
            let cs: Vec<String> = if has_han(w) { w.chars().map(String::from).collect() } else { vec![w.clone()] };
            let n = cs.len() as f64;
            cs.into_iter().enumerate().map(move |(i, t)| (t, s + (e - s) * i as f64 / n, s + (e - s) * (i + 1) as f64 / n))
        })
        .collect();
    let names: Vec<&str> = units.iter().map(|u| u.0.as_str()).collect();
    pair(texts, &names)
        .into_iter()
        .map(|j| j.map(|j| &units[j]).filter(|u| u.2 - u.1 >= 0.05).map(|u| (u.1, u.2)))
        .collect()
}

fn weight(t: &str) -> f64 {
    if has_han(t) {
        1.0
    } else {
        (t.chars().count() as f64 * 0.4).max(1.0)
    }
}

pub fn spread(run: &mut [Token], a: f64, b: f64, v: &Voice) {
    let total: f64 = run.iter().map(|t| weight(&t.t)).sum();
    let loud: Vec<f64> = ((a * 100.0).ceil().max(0.0) as usize..(b * 100.0).floor().max(0.0) as usize)
        .filter(|&i| v.m.get(i).is_some_and(|x| *x > 0))
        .map(|i| i as f64 / 100.0)
        .collect();
    let use_loud = loud.len() >= run.len() * 4;
    let when = |x: f64, end: bool| {
        if !use_loud {
            return a + (b - a) * x;
        }
        let i = x * loud.len() as f64;
        if end {
            loud[(i.ceil() as usize).saturating_sub(1)] + 0.01
        } else {
            loud[(i.floor() as usize).min(loud.len() - 1)]
        }
    };
    let mut done = 0.0;
    for t in run.iter_mut() {
        t.s = when(done / total, false);
        done += weight(&t.t);
        t.e = (t.s + 0.01).max(when(done / total, true));
    }
}

pub fn fill(tokens: &mut [Token], a: f64, b: f64, v: &Voice) {
    let mut i = 0;
    while i < tokens.len() {
        if !tokens[i].s.is_nan() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < tokens.len() && tokens[j].s.is_nan() {
            j += 1;
        }
        let mut from = i;
        let mut lo = if i > 0 { tokens[i - 1].e } else { a };
        let hi = if j < tokens.len() { tokens[j].s } else { b };
        let after = if i > 0 && !tokens[i - 1].mark.is_empty() { v.quiet(lo, hi, 0.3).last().map(|q| q.1) } else { None };
        if let Some(x) = after {
            lo = x;
        } else if hi - lo < 0.08 * (j - i) as f64 && i > 0 {
            from = i - 1;
            lo = tokens[i - 1].s;
        }
        let top = hi.max(lo + 0.02 * (j - from) as f64);
        spread(&mut tokens[from..j], lo, top, v);
        i = j;
    }
}

pub fn by_pauses(
    parts: &mut [Vec<Token>],
    segs: &[Range],
    v: &Voice,
    recognize: impl FnOnce(&[Range]) -> Result<Vec<Vec<String>>, Error>,
) -> Result<(), Error> {
    let bad: Vec<usize> = (0..parts.len())
        .filter(|&i| !parts[i].is_empty() && parts[i].iter().filter(|t| t.s.is_nan()).count() * 2 > parts[i].len())
        .collect();
    let mine: Vec<Vec<Range>> = bad
        .iter()
        .map(|&i| {
            let (a, b) = segs[i];
            let mut edges = vec![a];
            for q in v.quiet(a, b, 0.15) {
                edges.extend([q.0, q.1]);
            }
            edges.push(b);
            edges.chunks_exact(2).filter(|e| v.on(e[0], e[1]) > 0.08).map(|e| (e[0], e[1])).collect()
        })
        .collect();
    let islands: Vec<Range> = mine.iter().flatten().copied().collect();
    if islands.is_empty() {
        return Ok(());
    }
    let padded: Vec<Range> = islands.iter().map(|&(a, b)| ((a - 0.1).max(0.0), (b + 0.1).min(v.seconds()))).collect();
    let said = recognize(&padded)?;
    if said.len() != islands.len() {
        return Err(Error::Other("认字的程序没把话说完".into()));
    }
    let mut n = 0;
    for (k, &i) in bad.iter().enumerate() {
        let spots = &mine[k];
        let words = &said[n..n + spots.len()];
        n += spots.len();
        let owner: Vec<usize> = words.iter().enumerate().flat_map(|(o, w)| std::iter::repeat_n(o, w.len())).collect();
        let flat: Vec<&str> = words.iter().flatten().map(String::as_str).collect();
        let texts: Vec<&str> = parts[i].iter().map(|t| t.t.as_str()).collect();
        let mut last = 0;
        let at: Vec<usize> = pair(&texts, &flat)
            .into_iter()
            .map(|j| {
                if let Some(j) = j {
                    last = owner[j];
                }
                last
            })
            .collect();
        for (o, &(a, b)) in spots.iter().enumerate() {
            let idx: Vec<usize> = (0..at.len()).filter(|&x| at[x] == o).collect();
            if idx.is_empty() {
                continue;
            }
            let mut run: Vec<Token> = idx.iter().map(|&x| parts[i][x].clone()).collect();
            spread(&mut run, a, b, v);
            for (x, t) in idx.into_iter().zip(run) {
                parts[i][x] = t;
            }
        }
    }
    Ok(())
}
