
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::transcript::{bare, filler_at, heads, is_punct, Row};
use crate::voice::LONG_PAUSE;
use crate::{Char, Range};

pub const PAUSE_TO: f64 = 0.7;
pub const EDGE: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Retake,
    FalseStart,
    Misspeak,
    Stutter,
    Filler,
    Aside,
    Pause,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Retake => "重说",
            Kind::FalseStart => "起头重来",
            Kind::Misspeak => "说错",
            Kind::Stutter => "卡壳",
            Kind::Filler => "语气词",
            Kind::Aside => "闲话",
            Kind::Pause => "停顿",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cut {
    pub line: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<usize>,
    pub kind: Kind,
    #[serde(default)]
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
}

impl Cut {
    pub fn delete(line: usize, kind: Kind, reason: impl Into<String>, from: usize, to: usize) -> Self {
        Cut { line, to_line: None, quote: None, occurrence: None, kind, reason: reason.into(), from: Some(from), to: Some(to), after: None, keep: None, force: false }
    }
    pub fn pause(line: usize, reason: impl Into<String>, after: i64, keep: f64) -> Self {
        Cut { line, to_line: None, quote: None, occurrence: None, kind: Kind::Pause, reason: reason.into(), from: None, to: None, after: Some(after), keep: Some(keep), force: false }
    }
    pub fn why(&self) -> &str {
        if self.reason.is_empty() { self.kind.label() } else { &self.reason }
    }
}

pub fn deleted(cuts: &[Cut]) -> BTreeSet<usize> {
    cuts.iter().filter_map(|c| Some(c.from?..=c.to?)).flatten().collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rows {
    pub list: Vec<Row>,
    pub head: f64,
    pub head_noisy: bool,
}

pub fn rows_of(chars: &[Char], lines: &[(usize, usize)], live: &[usize], total: f64, odd: &[Range]) -> Rows {
    let noisy = |a: f64, b: f64| odd.iter().any(|r| r.0 < b && r.1 > a);
    let kept: Vec<(usize, Vec<usize>)> = lines
        .iter()
        .enumerate()
        .map(|(i, &(a, b))| (i + 1, live.iter().copied().filter(|&k| k >= a && k <= b).collect::<Vec<_>>()))
        .filter(|(_, ids)| !ids.is_empty())
        .collect();
    let list = kept
        .iter()
        .enumerate()
        .map(|(i, (n, ids))| {
            let end = chars[*ids.last().unwrap()].2;
            let next = kept.get(i + 1).map_or(total, |(_, x)| chars[x[0]].1);
            Row { n: *n, ids: ids.clone(), pause: crate::r3(next - end), noisy: noisy(end, next) }
        })
        .collect::<Vec<_>>();
    let head = list.first().map_or(0.0, |r| chars[r.ids[0]].1.max(0.0));
    Rows { head_noisy: noisy(0.0, head), list, head }
}

struct Clause {
    row: usize,
    ids: Vec<usize>,
    text: Vec<char>,
    own: Vec<usize>,
}

const CLAUSE_GAP: f64 = 0.3;
const STUTTER2: [&str; 14] = ["我们", "你们", "他们", "这个", "那个", "就是", "然后", "因为", "所以", "如果", "但是", "大家", "今天", "我的"];
const CORRECT: [&str; 10] = ["不对", "说错了", "说错", "错了", "不是不是", "重来", "再来一遍", "重新说", "口误", "不是"];
const FILLER_CLAUSE: [&str; 8] = ["那个", "这个", "就是", "呃", "嗯", "额", "啊", "哦"];

fn clauses(rows: &[Row], chars: &[Char], said: &[String]) -> Vec<Clause> {
    let mut out = vec![];
    for (r, row) in rows.iter().enumerate() {
        let mut ids = vec![];
        for (x, &k) in row.ids.iter().enumerate() {
            ids.push(k);
            let ends = said[k].chars().last().is_some_and(is_punct) || !chars[k].3.is_empty();
            let gap = row.ids.get(x + 1).is_some_and(|&n| chars[n].1 - chars[k].2 >= CLAUSE_GAP);
            if ends || gap || x + 1 == row.ids.len() {
                let (mut text, mut own) = (vec![], vec![]);
                for &k in &ids {
                    for ch in bare(&said[k]).chars() {
                        text.push(ch);
                        own.push(k);
                    }
                }
                out.push(Clause { row: r, ids: std::mem::take(&mut ids), text, own });
            }
        }
    }
    out
}

pub fn auto_marks(chars: &[Char], rows: &Rows, said: &[String], pause_to: f64) -> Vec<Cut> {
    let list = &rows.list;
    let mut cuts: Vec<Cut> = vec![];
    let mut del: BTreeSet<usize> = BTreeSet::new();
    let all: Vec<_> = list.iter().flat_map(|r| r.ids.iter().map(move |&k| (k, r.n))).collect();
    let mut add = |cuts: &mut Vec<Cut>, kind: Kind, reason: String, from: usize, to: usize| {
        if from > to || del.range(from..=to).next().is_some() {
            return;
        }
        let ids = &all[all.partition_point(|&(k, _)| k < from)..all.partition_point(|&(k, _)| k <= to)];
        for part in ids.chunk_by(|a, b| a.0 + 1 == b.0) {
            let (start, line) = part[0];
            let end = part[part.len() - 1].0;
            del.extend(start..=end);
            cuts.push(Cut::delete(line, kind, &reason, start, end));
        }
    };
    let row_text = |r: &Row| -> Vec<char> { r.ids.iter().flat_map(|&k| bare(&said[k]).chars().collect::<Vec<_>>()).collect() };

    let mut gone = vec![false; list.len()];
    for (i, r) in list.iter().enumerate() {
        let t: String = row_text(r).into_iter().collect();
        let one = t.chars().count() == 1 && t.chars().all(|c| c.is_ascii_alphanumeric());
        if crate::transcript::only_fillers(&t) || one {
            let reason = if one { "多余单字（像是“呃”认错了）".to_string() } else { format!("只有语气词「{t}」") };
            add(&mut cuts, Kind::Filler, reason, r.ids[0], *r.ids.last().unwrap());
            gone[i] = true;
        }
    }
    for i in 0..list.len() {
        if gone[i] {
            continue;
        }
        let Some(j) = (i + 1..list.len()).find(|&j| !gone[j]) else { break };
        let (a, b) = (row_text(&list[i]), row_text(&list[j]));
        let h = heads(&a, &b);
        let ended = said[*list[i].ids.last().unwrap()].ends_with(['。', '！', '？', '!', '?']);
        if a.len() >= 2 && b.len() > a.len() && (h == a.len() || (h >= 3 && h as f64 >= 0.8 * a.len() as f64 && !ended)) {
            let r = &list[i];
            add(&mut cuts, Kind::Retake, format!("重说，留第{}行", list[j].n), r.ids[0], *r.ids.last().unwrap());
            gone[i] = true;
        }
    }
    let cl = clauses(list, chars, said);
    let first = |c: &Clause| c.ids[0];
    let last = |c: &Clause| *c.ids.last().unwrap();
    for (c, now) in cl.iter().enumerate() {
        if gone[now.row] {
            continue;
        }
        let next = cl.get(c + 1).filter(|x| !gone[x.row]);
        let s: String = now.text.iter().collect();
        let core = s.trim_end_matches(['了', '啊', '呀']);
        if CORRECT.contains(&s.as_str()) || CORRECT.contains(&core) {
            if let (Some(p), Some(n)) = (c.checked_sub(1).map(|p| &cl[p]).filter(|p| !gone[p.row]), next) {
                let from = if heads(&p.text, &n.text) >= 2 {
                    0
                } else {
                    let find = |len: usize| (len <= n.text.len()).then(|| p.text.windows(len).position(|w| w == &n.text[..len])).flatten();
                    find(2).or_else(|| find(1)).unwrap_or(0)
                };
                let keep: String = n.text.iter().collect();
                let start = p.own.get(from).copied().unwrap_or(p.ids[0]);
                add(&mut cuts, Kind::Misspeak, format!("改口，留「{keep}」"), start, last(now));
                continue;
            }
        }
        if let Some(n) = next {
            let h = heads(&now.text, &n.text);
            if now.text.len() >= 2 && h == now.text.len() && n.text.len() > now.text.len() {
                let (kind, why) = if now.text.len() <= 4 { (Kind::Stutter, "重复") } else { (Kind::Retake, "重说") };
                add(&mut cuts, kind, format!("{why}「{s}」"), first(now), last(now));
                continue;
            }
        }
        if FILLER_CLAUSE.contains(&s.as_str()) && list[now.row].ids.len() > now.ids.len() {
            add(&mut cuts, Kind::Filler, format!("语气词「{s}」"), first(now), last(now));
            continue;
        }
        let one_each = now.ids.iter().all(|&k| bare(&said[k]).chars().count() == 1);
        if one_each {
            for (x, &k) in now.ids.iter().enumerate() {
                if filler_at(&now.text, x) {
                    add(&mut cuts, Kind::Filler, format!("语气词「{}」", now.text[x]), k, k);
                }
            }
            if let Some((a, len)) = crate::transcript::twice(&now.text) {
                let unit: String = now.text[a..a + len].iter().collect();
                if len >= 3 || STUTTER2.contains(&unit.as_str()) {
                    add(&mut cuts, Kind::Stutter, format!("重复「{unit}」"), now.ids[a], now.ids[a + len - 1]);
                }
            }
        }
    }
    if !all.is_empty() && all.iter().all(|(k, _)| del.contains(k)) {
        cuts.clear();
        del.clear();
    }
    if rows.head > LONG_PAUSE.max(pause_to) && rows.head <= EDGE && !rows.head_noisy {
        cuts.push(Cut::pause(0, "开头空着", -1, pause_to));
    }
    for (i, r) in list.iter().enumerate() {
        let tail = i + 1 == list.len();
        if r.noisy || (tail && r.pause > EDGE) || r.pause <= LONG_PAUSE.max(pause_to) || r.ids.iter().all(|k| del.contains(k)) {
            continue;
        }
        cuts.push(Cut::pause(r.n, "停顿太长", *r.ids.last().unwrap() as i64, pause_to));
    }
    cuts
}
