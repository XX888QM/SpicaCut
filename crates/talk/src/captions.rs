
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::plan::shift;
use crate::two::{join_two, split_two};
use crate::{is_han, js_round, Range};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub t: String,
    pub s: f64,
    pub e: f64,
}

impl Word {
    pub fn new(t: &str, s: f64, e: f64) -> Self {
        Word { t: t.into(), s, e }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub words: Vec<(String, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    pub max_cells: f64,
    pub min_units: usize,
    pub pause: f64,
    pub min_dur: f64,
    pub max_dur: f64,
    pub hold: f64,
    pub close_gap: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { max_cells: 16.0, min_units: 4, pause: 0.5, min_dur: 0.7, max_dur: 7.0, hold: 0.2, close_gap: 0.15 }
    }
}

const SENTENCE: &str = "。！？!?…";
const CLAUSE: &str = "，,；;：:—｜|";
const DROPS: &str = "，,、。．.；;：:";
const LEANS_BACK: &str = "了的着过们地得吗呢吧啊呀嘛么之";
const LEANS_FORWARD: [&str; 10] = ["把", "被", "给", "对", "从", "向", "跟", "用", "在", "将"];
const PARTICLES: &str = "吧呢啊吗呀嘛";
const CONJ: [&str; 22] = ["但是", "但", "所以", "因为", "然后", "而且", "如果", "和", "或", "或者", "还是", "不过", "可是", "并且", "于是", "因此", "虽然", "然而", "而是", "以及", "只要", "即使"];
const MEASURE: &str = "秒分时个只元块岁年月日号天周次倍度米克斤里层件位名条张部本台种点帧行页万亿千百毫厘小十";
const FILLERS: [&str; 3] = ["呃", "嗯", "额"];

fn wide(c: char) -> bool {
    is_han(c) || matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE10..=0xFE19 | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6)
}

pub fn cells(t: &str) -> f64 {
    t.chars().map(|c| if wide(c) { 1.0 } else { 0.5 }).sum()
}

pub fn subtitle_end(text: &str) -> String {
    let t = text.trim_end();
    let cjk = t.chars().any(|c| is_han(c) || "，。、；：！？".contains(c));
    if !cjk || t.ends_with("..") || t.ends_with('…') {
        return t.to_string();
    }
    t.trim_end_matches(|c: char| c.is_whitespace() || DROPS.contains(c)).to_string()
}

struct Bound {
    hard: bool,
    sentence: bool,
    clause: bool,
    glue: bool,
    cost: f64,
    gap: f64,
}

fn core(t: &str) -> &str {
    t.trim_end_matches(|c: char| !c.is_alphanumeric())
}

fn units(w: &Word) -> usize {
    let c = core(&w.t);
    if FILLERS.contains(&c) {
        0
    } else if c.chars().any(is_han) {
        c.chars().count()
    } else {
        2
    }
}

fn bounds(words: &[Word], r: &Rules) -> Vec<Bound> {
    let mut out = vec![Bound { hard: false, sentence: false, clause: false, glue: false, cost: 0.0, gap: 0.0 }];
    for k in 1..words.len() {
        let (a, b) = (&words[k - 1], &words[k]);
        let (ac, bc) = (core(&a.t), core(&b.t));
        let trail = &a.t[ac.len()..];
        let trail = trail.trim();
        let gap = (b.s - a.e).max(0.0);
        let sentence = trail.contains(|c| SENTENCE.contains(c));
        let clause = trail.contains(|c| CLAUSE.contains(c));
        let list = trail.contains('、');
        let (a_cjk, b_cjk) = (ac.chars().any(is_han), bc.chars().any(is_han));
        let number = !ac.is_empty() && ac.chars().all(|c| c.is_ascii_digit() || c == '.');
        let glue = trail.is_empty() && number && b_cjk && bc.starts_with(|c| MEASURE.contains(c));
        let mut cost = 0.0;
        if a_cjk && b_cjk {
            cost += 2.0;
        } else if a_cjk != b_cjk {
            cost += 3.0;
        }
        if b_cjk && bc.chars().count() == 1 && LEANS_BACK.contains(bc) {
            cost += 8.0;
        }
        if trail.is_empty() && LEANS_FORWARD.contains(&ac) {
            cost += 4.0;
        }
        if gap >= 0.12 {
            cost -= 10.0 * ((gap - 0.12) / (r.pause - 0.12).max(0.001)).min(1.0);
        }
        let ahead: String = words[k..words.len().min(k + 2)].iter().map(|w| core(&w.t)).collect();
        if CONJ.iter().any(|c| ahead.starts_with(c)) {
            cost -= 4.0;
        }
        let before: String = words[k.saturating_sub(2)..k].iter().map(|w| core(&w.t)).collect();
        if a_cjk && (before.ends_with("的话") || ac.chars().count() == 1 && PARTICLES.contains(ac)) {
            cost -= 3.0;
        }
        if sentence {
            cost -= 6.0;
        } else if clause || list {
            cost -= 4.0;
        }
        out.push(Bound { hard: gap >= r.pause || sentence, sentence, clause, glue, cost, gap });
    }
    out
}

fn width(words: &[Word], i: usize, j: usize) -> f64 {
    let t: String = words[i..j].iter().map(|w| w.t.as_str()).collect();
    cells(&subtitle_end(t.trim()))
}

fn cut_long(words: &[Word], s: usize, e: usize, b: &[Bound], r: &Rules) -> Vec<usize> {
    let n = e - s;
    let mut best = vec![f64::INFINITY; n + 1];
    let mut back = vec![0usize; n + 1];
    best[0] = 0.0;
    for j in 1..=n {
        for i in (0..j).rev() {
            if !best[i].is_finite() || (i > 0 && b[s + i].glue) {
                continue;
            }
            let w = width(words, s + i, s + j);
            let mut cost = best[i] + 10.0 + 4.0 * (w.min(r.max_cells) / r.max_cells).powi(2);
            if w > r.max_cells {
                cost += 50.0 * (w - r.max_cells);
            }
            if words[s + i..s + j].iter().map(units).sum::<usize>() < r.min_units {
                cost += 6.0;
            }
            let d = words[s + j - 1].e - words[s + i].s;
            if d > r.max_dur {
                cost += 20.0 * (d / r.max_dur);
            }
            if i > 0 {
                cost += b[s + i].cost;
            }
            if cost < best[j] {
                best[j] = cost;
                back[j] = i;
            }
        }
    }
    let mut starts = vec![];
    let mut j = n;
    while j > 0 {
        starts.insert(0, s + back[j]);
        j = back[j];
    }
    starts
}

pub fn segment(words: &[Word], r: &Rules) -> Vec<(usize, usize, f64, f64)> {
    if words.is_empty() {
        return vec![];
    }
    let (line_start, line_end) = (words[0].s, words[words.len() - 1].e);
    let whole = vec![(0, words.len(), line_start, line_end)];
    if words.len() < 2 {
        return whole;
    }
    let b = bounds(words, r);
    let fits = |i: usize, j: usize| width(words, i, j) <= r.max_cells && words[j - 1].e - words[i].s <= r.max_dur;
    let units_of = |i: usize, j: usize| words[i..j].iter().map(units).sum::<usize>();
    let mut starts = vec![];
    let mut sentence = 0;
    for k in 1..=words.len() {
        if k < words.len() && !b[k].hard {
            continue;
        }
        let mut piece = sentence;
        let mut clauses = vec![sentence];
        for (c, bd) in b.iter().enumerate().take(k).skip(sentence + 1) {
            if bd.clause && units_of(piece, c) >= r.min_units && units_of(c, k) >= r.min_units {
                clauses.push(c);
                piece = c;
            }
        }
        for (n, &from) in clauses.iter().enumerate() {
            let to = clauses.get(n + 1).copied().unwrap_or(k);
            if fits(from, to) {
                starts.push(from);
            } else {
                starts.extend(cut_long(words, from, to, &b, r));
            }
        }
        sentence = k;
    }
    let ms = |x: f64| js_round(x * 1000.0);
    let mut pieces: Vec<(usize, usize, f64, f64)> =
        starts.iter().enumerate().map(|(n, &a)| (a, starts.get(n + 1).copied().unwrap_or(words.len()), 0.0, 0.0)).collect();
    let time = |pieces: &mut Vec<(usize, usize, f64, f64)>| {
        for n in 0..pieces.len() {
            pieces[n].2 = if n == 0 { ms(line_start) } else { ms(words[pieces[n].0].s).max(pieces[n - 1].2 + 1.0) };
        }
        for n in 0..pieces.len() {
            if n + 1 == pieces.len() {
                pieces[n].3 = ms(line_end).max(pieces[n].2 + 1.0);
                continue;
            }
            let next = pieces[n + 1].2;
            let p = pieces[n];
            let mut end = next.min(ms(words[p.1 - 1].e).max(p.2 + 1.0) + ms(r.hold));
            if end - p.2 < ms(r.min_dur) {
                end = next.min(p.2 + ms(r.min_dur));
            }
            if next - end < ms(r.close_gap) {
                end = next;
            }
            pieces[n].3 = end;
        }
    };
    time(&mut pieces);
    let strength = |k: usize| if b[k].gap >= r.pause { 3 } else if b[k].sentence { 2 } else if b[k].clause { 1 } else { 0 };
    for _ in 0..pieces.len() {
        let joinable = |pieces: &Vec<(usize, usize, f64, f64)>, n: usize, o: isize| -> bool {
            if o < 0 || o as usize >= pieces.len() {
                return false;
            }
            let (p, q) = (pieces[n], pieces[o as usize]);
            fits(p.0.min(q.0), p.1.max(q.1))
        };
        let short = (0..pieces.len()).find(|&i| {
            pieces[i].3 - pieces[i].2 < ms(r.min_dur) && pieces.len() > 1 && (joinable(&pieces, i, i as isize - 1) || joinable(&pieces, i, i as isize + 1))
        });
        let Some(n) = short else { break };
        let mut options: Vec<usize> = [n as isize - 1, n as isize + 1].into_iter().filter(|&o| joinable(&pieces, n, o)).map(|o| o as usize).collect();
        options.sort_by(|&x, &y| {
            strength(pieces[n.max(x)].0)
                .cmp(&strength(pieces[n.max(y)].0))
                .then(width(words, pieces[x].0, pieces[x].1).total_cmp(&width(words, pieces[y].0, pieces[y].1)))
        });
        let o = options[0];
        let (lo, hi) = if o < n { (o, n) } else { (n, o) };
        let merged = (pieces[lo].0, pieces[hi].1, 0.0, 0.0);
        pieces.splice(lo..=hi, [merged]);
        time(&mut pieces);
    }
    if pieces.len() == 1 {
        return whole;
    }
    pieces.into_iter().map(|(a, b, s, e)| (a, b, s / 1000.0, e / 1000.0)).collect()
}

pub fn cues_of(words: &[Word], r: &Rules) -> Vec<Caption> {
    let mut out: Vec<Caption> = vec![];
    let mut i = 0;
    while i < words.len() {
        let mut j = i + 1;
        while j < words.len() && words[j].s - words[j - 1].e < 2.0 {
            j += 1;
        }
        let part = &words[i..j];
        for (a, b, s, e) in segment(part, r) {
            let mut own: Vec<(String, f64)> = part[a..b].iter().map(|w| (w.t.clone(), w.s)).collect();
            if let Some(last) = own.last_mut() {
                let joined: String = part[a..b].iter().map(|w| w.t.as_str()).collect();
                let cut = joined.len() - subtitle_end(&joined).len();
                last.0.truncate(last.0.len().saturating_sub(cut));
            }
            let first_s = own[0].1;
            own.retain(|w| !w.0.is_empty());
            if own.is_empty() {
                own.push((String::new(), first_s));
            }
            out.push(Caption { id: format!("c{}", out.len() + 1), start: s, end: e, words: own });
        }
        i = j;
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub id: String,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub settings: String,
    pub text: String,
}

pub fn vtt_seconds(text: &str) -> Option<f64> {
    static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:(\d+):)?(\d{1,2}):(\d{2})(?:[.,](\d{1,3}))?$").unwrap());
    let m = TIME.captures(text.trim())?;
    let n = |i: usize| m.get(i).map_or(0.0, |x| x.as_str().parse::<f64>().unwrap_or(0.0));
    let ms = m.get(4).map_or(0.0, |x| format!("{:0<3}", x.as_str()).parse::<f64>().unwrap_or(0.0));
    Some(n(1) * 3600.0 + n(2) * 60.0 + n(3) + ms / 1000.0)
}

pub fn vtt_time(seconds: f64) -> String {
    let ms = js_round(seconds * 1000.0).max(0.0) as u64;
    format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

static STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<((?:\d+:)?\d{1,2}:\d{2}\.\d{3})>").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());

pub fn retime_cues(cues: &[Cue], cuts: &[Range]) -> Vec<Cue> {
    let go = |t: f64| shift(cuts, t);
    let mut out = vec![];
    for c in cues {
        let mut start = go(c.start);
        let end = go(c.end);
        let (main, two) = split_two(&c.text);
        let mut parts: Vec<&str> = vec![];
        let mut at = 0;
        for m in STAMP.captures_iter(&main) {
            let whole = m.get(0).unwrap();
            parts.push(&main[at..whole.start()]);
            parts.push(m.get(1).unwrap().as_str());
            at = whole.end();
        }
        parts.push(&main[at..]);
        let mut text = parts[0].to_string();
        let mut said = TAG.replace_all(parts[0], "").chars().any(|c| !c.is_whitespace());
        for i in (1..parts.len()).step_by(2) {
            let t = vtt_seconds(parts[i]).unwrap_or(f64::NAN);
            let cut = cuts.iter().any(|&(a, b)| t + 0.03 >= a && t + 0.03 < b);
            if cut && !parts[i + 1].contains('<') {
                continue;
            }
            if !said {
                start = start.max(go(t).min(end));
            }
            text += &format!("<{}>{}", vtt_time(go(t)), parts[i + 1]);
            said = said || TAG.replace_all(parts[i + 1], "").chars().any(char::is_alphanumeric);
        }
        if said && end - start >= 0.1 {
            out.push(Cue { start, end, text: join_two(&text, two.as_deref(), &vtt_time(start)), ..c.clone() });
        }
    }
    out
}
