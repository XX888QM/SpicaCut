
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

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(total: usize, spans: &[(f64, f64)]) -> Voice {
        let mut m = vec![-20i8; total * 100];
        for &(a, b) in spans {
            m[(a * 100.0).round() as usize..(b * 100.0).round() as usize].fill(20);
        }
        Voice::new(m)
    }
    fn tokens(text: &str) -> Vec<Token> {
        text.chars().map(|c| Token::new(&c.to_string(), "")).collect()
    }
    fn ok(list: &[Token]) -> bool {
        list.iter().enumerate().all(|(i, t)| t.e > t.s && (i == 0 || t.s >= list[i - 1].s)) && list.iter().all(|t| !t.s.is_nan())
    }
    fn r2(x: Option<Range>) -> Option<(f64, f64)> {
        x.map(|(a, b)| ((a * 100.0).round() / 100.0, (b * 100.0).round() / 100.0))
    }

    #[test]
    fn segs() {
        let mut db = vec![-20i8; 6000];
        for s in [10, 13, 25, 40, 47] {
            db[s * 100..s * 100 + 50].fill(-70);
        }
        let segs = segments(&db);
        let n = segs.len();
        assert!(segs.iter().enumerate().all(|(i, (a, b))| b - a <= 20.0 && (i == n - 1 || b - a >= 8.0)));
        assert_eq!(segs[0].0, 0.0);
        assert_eq!(segs[n - 1].1, 60.0);
        for i in 1..n {
            assert_eq!(segs[i].0, segs[i - 1].1);
            assert_eq!(db[(segs[i].0 * 100.0).round() as usize], -70);
        }
        assert_eq!(segments(&[0; 500]), vec![(0.0, 5.0)]);
    }

    fn grid(words: &[(&str, f64, f64)]) -> String {
        let mut s = format!("File type = \"ooTextFile\"\nObject class = \"TextGrid\"\n\nxmin = 0\nxmax = 9\ntiers? <exists>\nsize = 2\nitem []:\n    item [1]:\n        class = \"IntervalTier\"\n        name = \"words\"\n        xmin = 0\n        xmax = 9\n        intervals: size = {}\n", words.len());
        for (i, (t, a, b)) in words.iter().enumerate() {
            s += &format!("        intervals [{}]:\n            xmin = {a}\n            xmax = {b}\n            text = \"{t}\"\n", i + 1);
        }
        s + "    item [2]:\n        class = \"IntervalTier\"\n        name = \"phones\"\n        xmin = 0\n        xmax = 9\n        intervals: size = 1\n        intervals [1]:\n            xmin = 0\n            xmax = 1\n            text = \"j\"\n"
    }

    #[test]
    fn grids_and_times() {
        let words = words_of_grid(&grid(&[("", 0.0, 0.4), ("今天", 0.4, 0.8), ("sil", 0.8, 1.0), ("给", 1.0, 1.2), ("<unk>", 1.2, 1.6), ("好", 1.6, 1.6)]));
        assert_eq!(words.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ["今天", "给", "<unk>", "好"]);
        let t: Vec<_> = times_of(&["今", "天", "给", "iphone", "好"], &words).into_iter().map(r2).collect();
        assert_eq!(t, [Some((0.4, 0.6)), Some((0.6, 0.8)), Some((1.0, 1.2)), Some((1.2, 1.6)), None]);
        let w2 = vec![("里".into(), 4.5, 4.75), ("一".into(), 4.75, 4.79), ("天".into(), 7.19, 7.31)];
        let t2: Vec<_> = times_of(&["里", "一", "天"], &w2).into_iter().map(r2).collect();
        assert_eq!(t2, [Some((4.5, 4.75)), None, Some((7.19, 7.31))]);
        assert!(words_of_grid("坏的").is_empty());
    }

    #[test]
    fn fills() {
        let v = voice(6, &[(1.0, 2.0), (3.0, 4.0)]);
        let mut run = tokens("一二三四");
        (run[0].s, run[0].e, run[3].s, run[3].e) = (1.0, 1.2, 3.8, 4.0);
        fill(&mut run, 0.0, 6.0, &v);
        assert!(ok(&run));
        assert!(run[1].s >= 1.2 && run[2].e <= 3.8 && v.on(run[1].s, run[1].s + 0.02) > 0.0);
        let mut tight = tokens("一二三");
        (tight[0].s, tight[0].e, tight[2].s, tight[2].e) = (1.0, 2.0, 2.0, 2.2);
        fill(&mut tight, 0.0, 6.0, &v);
        assert!(ok(&tight));
        let mut none = tokens("一二三");
        fill(&mut none, 0.0, 6.0, &v);
        assert!(ok(&none) && none[0].s >= 1.0 && none[2].e <= 4.01);
        let mut mute = tokens("一二");
        fill(&mut mute, 0.0, 1.0, &voice(6, &[]));
        assert!(ok(&mute));
        let tail = voice(6, &[(1.0, 2.1), (3.0, 4.0)]);
        let pause = |mark: &str| {
            let mut r = tokens("里一天");
            (r[0].s, r[0].e, r[2].s, r[2].e) = (1.0, 2.0, 3.0, 3.5);
            r[0].mark = mark.into();
            fill(&mut r, 0.0, 6.0, &tail);
            r
        };
        let after = pause("。");
        assert!(ok(&after) && after[1].s >= 3.0);
        let before = pause("");
        assert!(ok(&before) && before[1].e <= 2.11, "没标点照旧：摊在前一个字的尾音上");
        let mut s = tokens("一二");
        spread(&mut s, 1.0, 4.0, &v);
        assert!(s[0].e <= 2.01 && s[1].s >= 3.0);
    }

    #[test]
    fn pauses() {
        let v = voice(6, &[(0.5, 1.5), (2.5, 2.8), (3.5, 5.0)]);
        let mut parts = vec![tokens("大家好呃今天不错")];
        by_pauses(&mut parts, &[(0.0, 6.0)], &v, |islands| {
            assert_eq!(islands.len(), 3);
            let s = |t: &str| t.chars().map(String::from).collect::<Vec<_>>();
            Ok(vec![s("大佳好"), s("呃"), s("今天不错")])
        })
        .unwrap();
        let p = &parts[0];
        assert!(ok(p));
        assert!(p[2].e <= 1.52 && p[3].s >= 2.5 && p[3].e <= 2.82 && p[4].s >= 3.5);
        let mut done = vec![tokens("一二三")];
        done[0][0].s = 1.0;
        done[0][1].s = 1.0;
        by_pauses(&mut done, &[(0.0, 6.0)], &v, |_| panic!("不该再认")).unwrap();
    }
}
