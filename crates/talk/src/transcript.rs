
use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::voice::{Voice, LONG_PAUSE};
use crate::{is_han, r3, Char};

pub const GAP: f64 = 0.45;
pub const LINE_MAX: usize = 30;

pub(crate) fn is_punct(c: char) -> bool {
    c.is_whitespace() || "，。,.!！？?、：:；;“”\"'…—-".contains(c)
}

pub(crate) fn bare(s: &str) -> String {
    s.chars().filter(|&c| !is_punct(c)).collect()
}

fn full(p: &str) -> String {
    match p {
        "," => "，", "." => "。", "?" => "？", "!" => "！", ";" => "；", ":" => "：", " " => "，",
        other => other,
    }
    .to_string()
}

pub fn chars_of(json: &Value) -> Vec<Char> {
    let mut out: Vec<Char> = vec![];
    let mut lead = String::new();
    for seg in json["segments"].as_array().into_iter().flatten() {
        let mut rest = seg["text"].as_str().unwrap_or("").trim().to_string();
        let first = out.len();
        for w in seg["words"].as_array().into_iter().flatten() {
            let raw = match &w["word"] {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                v => v.to_string(),
            };
            let i = rest.find(&raw);
            let spaced = matches!(i, Some(i) if i > 0 && rest[..i].chars().all(char::is_whitespace));
            if let Some(i) = i {
                rest = rest[i + raw.len()..].to_string();
            }
            let t = bare(&raw);
            let has_last = out.len() > first;
            if spaced && has_last {
                let last = out.last_mut().unwrap();
                if last.3.is_empty() && last.0.chars().last().is_some_and(is_han) {
                    last.3 = "，".into();
                }
            }
            if t.is_empty() {
                if has_last && !raw.trim().is_empty() {
                    out.last_mut().unwrap().3 = full(raw.trim());
                }
                continue;
            }
            if let Some(s) = w["start"].as_f64() {
                let e = w["end"].as_f64().unwrap_or(s);
                out.push(Char(format!("{lead}{t}"), r3(s), r3(e), String::new()));
                lead.clear();
            } else if has_last {
                out.last_mut().unwrap().0.push_str(&t);
            } else {
                lead.push_str(&t);
            }
        }
        if !lead.is_empty() {
            if let Some(last) = out.last_mut() {
                last.0.push_str(&lead);
                lead.clear();
            }
        }
    }
    if !lead.is_empty() {
        out.push(Char(lead, 0.0, 0.0, String::new()));
    }
    out
}

pub fn text_of(chars: &[Char], marks: bool) -> String {
    chars.iter().map(|c| if marks { format!("{}{}", c.0, c.3) } else { c.0.clone() }).collect()
}

pub fn lines_of(chars: &[Char]) -> Vec<(usize, usize)> {
    fn add(chars: &[Char], out: &mut Vec<(usize, usize)>, a: usize, b: usize) {
        if b - a < LINE_MAX {
            out.push((a, b));
            return;
        }
        let (mut cut, mut best) = (a + 4, -1.0);
        for i in a + 4..=b - 4 {
            let gap = chars[i + 1].1 - chars[i].2 + if chars[i].3.is_empty() { 0.0 } else { 1.0 };
            if gap > best {
                best = gap;
                cut = i;
            }
        }
        add(chars, out, a, cut);
        add(chars, out, cut + 1, b);
    }
    let mut out = vec![];
    let mut from = 0;
    for i in 1..=chars.len() {
        if i < chars.len() && chars[i].1 - chars[i - 1].2 <= GAP {
            continue;
        }
        add(chars, &mut out, from, i - 1);
        from = i;
    }
    out
}

pub fn heads(a: &[char], b: &[char]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

pub fn alike(a: &str, b: &str) -> f64 {
    let b: Vec<char> = b.chars().collect();
    let mut row = vec![0usize; b.len() + 1];
    let mut n = 0;
    for x in a.chars() {
        n += 1;
        let mut next = vec![0usize];
        for j in 0..b.len() {
            next.push(if b[j] == x { row[j] + 1 } else { row[j + 1].max(next[j]) });
        }
        row = next;
    }
    let total = n + b.len();
    2.0 * row[b.len()] as f64 / if total == 0 { 1.0 } else { total as f64 }
}

pub fn find_quote(texts: &[String], ids: &[usize], quote: &str) -> Vec<(usize, usize)> {
    let q: Vec<char> = bare(quote).chars().collect();
    let mut own = vec![];
    let mut text = vec![];
    for &k in ids {
        for c in bare(&texts[k]).chars() {
            own.push(k);
            text.push(c);
        }
    }
    let mut out = vec![];
    if q.is_empty() {
        return out;
    }
    let mut i = 0;
    while i + q.len() <= text.len() {
        if text[i..i + q.len()] == q[..] {
            out.push((own[i], own[i + q.len() - 1]));
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

pub fn align(pieces: &[String], text: &str) -> Vec<String> {
    if pieces.is_empty() {
        return vec![];
    }
    let own: Vec<usize> = pieces.iter().enumerate().flat_map(|(i, p)| p.chars().map(move |_| i)).collect();
    let old: Vec<char> = pieces.concat().chars().collect();
    let now: Vec<char> = text.chars().collect();
    let (n, m) = (old.len(), now.len());
    let mut cost = vec![vec![0usize; m]; n];
    let at = |cost: &Vec<Vec<usize>>, i: isize, j: isize| -> usize {
        if i < 0 {
            (j + 1) as usize
        } else if j < 0 {
            (i + 1) as usize
        } else {
            cost[i as usize][j as usize]
        }
    };
    for i in 0..n as isize {
        for j in 0..m as isize {
            let same = if old[i as usize] == now[j as usize] { 0 } else { 1 };
            let v = (at(&cost, i - 1, j - 1) + same).min(at(&cost, i - 1, j) + 1).min(at(&cost, i, j - 1) + 1);
            cost[i as usize][j as usize] = v;
        }
    }
    let mut out = vec![String::new(); pieces.len()];
    let (mut i, mut j) = (n as isize - 1, m as isize - 1);
    while j >= 0 {
        let here = at(&cost, i, j);
        let same = i >= 0 && old[i as usize] == now[j as usize];
        if i >= 0 && here == at(&cost, i - 1, j - 1) + if same { 0 } else { 1 } {
            let k = own[i as usize];
            out[k].insert(0, now[j as usize]);
            i -= 1;
            j -= 1;
        } else if i >= 0 && here == at(&cost, i - 1, j) + 1 {
            i -= 1;
        } else {
            let k = own.get(i.max(0) as usize).copied().unwrap_or(0);
            out[k].insert(0, now[j as usize]);
            j -= 1;
        }
    }
    out
}

pub type WordTable = Vec<(String, String)>;
pub type Fixes = BTreeMap<usize, String>;

pub fn spoken(chars: &[Char], table: &WordTable, fixes: &Fixes) -> Vec<String> {
    let mut out: Vec<String> = chars.iter().map(|c| format!("{}{}", c.0, c.3)).collect();
    let own: Vec<usize> = chars.iter().enumerate().flat_map(|(k, c)| c.0.chars().map(move |_| k)).collect();
    let text: Vec<char> = text_of(chars, false).chars().collect();
    let mut taken = HashSet::new();
    let mut order: Vec<&(String, String)> = table.iter().collect();
    order.sort_by_key(|(from, _)| std::cmp::Reverse(from.chars().count()));
    for (from, to) in order {
        let f: Vec<char> = from.chars().collect();
        if f.is_empty() {
            continue;
        }
        let mut i = 0;
        while i + f.len() <= text.len() {
            if text[i..i + f.len()] != f[..] {
                i += 1;
                continue;
            }
            let (a, b) = (own[i], own[i + f.len() - 1]);
            let first = own.iter().position(|&x| x == a).unwrap();
            let ks: Vec<usize> = (a..=b).collect();
            if !ks.iter().any(|k| taken.contains(k)) {
                let whole: Vec<String> = ks.iter().map(|&k| chars[k].0.clone()).collect();
                let all: Vec<char> = whole.concat().chars().collect();
                let s = i - first;
                let now: String =
                    all[..s].iter().collect::<String>() + to + &all[s + f.len()..].iter().collect::<String>();
                for (n, t) in align(&whole, &now).into_iter().enumerate() {
                    out[ks[n]] = t + &chars[ks[n]].3;
                    taken.insert(ks[n]);
                }
            }
            i += f.len();
        }
    }
    for (&k, t) in fixes {
        if k < chars.len() {
            out[k] = t.clone();
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub chars: Vec<Char>,
    pub lines: Vec<(usize, usize)>,
    #[serde(default)]
    pub fixes: Fixes,
}

impl Transcript {
    pub fn new(chars: Vec<Char>) -> Self {
        let lines = lines_of(&chars);
        Transcript { chars, lines, fixes: Fixes::new() }
    }

    pub fn said(&self, table: &WordTable) -> Vec<String> {
        spoken(&self.chars, table, &self.fixes)
    }

    pub fn line_text(&self, n: usize, table: &WordTable) -> Option<String> {
        let &(a, b) = self.lines.get(n.checked_sub(1)?)?;
        Some(self.said(table)[a..=b].concat())
    }

    pub fn fix_line(&mut self, n: usize, text: &str, table: &WordTable) -> Result<(), String> {
        let &(a, b) = n.checked_sub(1).and_then(|i| self.lines.get(i)).ok_or(format!("没有第 {n} 行"))?;
        let now: String = text.lines().map(str::trim).collect::<String>().trim().to_string();
        if !now.is_empty() && !now.chars().any(crate::is_word_char) {
            return Err("整句不要的话，点一下划掉就行".into());
        }
        let ids: Vec<usize> = (a..=b).collect();
        for k in &ids {
            self.fixes.remove(k);
        }
        let was = spoken(&self.chars, table, &self.fixes);
        if !now.is_empty() {
            let pieces: Vec<String> = ids.iter().map(|&k| was[k].clone()).collect();
            for (i, x) in align(&pieces, &now).into_iter().enumerate() {
                if x != was[ids[i]] {
                    self.fixes.insert(ids[i], x);
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub n: usize,
    pub ids: Vec<usize>,
    pub pause: f64,
    pub noisy: bool,
}

pub(crate) fn twice(t: &[char]) -> Option<(usize, usize)> {
    for s in 0..t.len() {
        for len in (2..=20).rev() {
            if s + 2 * len <= t.len() && t[s..s + len] == t[s + len..s + 2 * len] {
                return Some((s, len));
            }
        }
    }
    None
}

const FILLER_WORDS: [&str; 10] = ["呃", "嗯", "额", "啊", "哦", "那个", "这个", "就是", "然后", "对吧"];

pub(crate) fn only_fillers(t: &str) -> bool {
    let mut rest = t;
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        match FILLER_WORDS.iter().find(|w| rest.starts_with(*w)) {
            Some(w) => rest = &rest[w.len()..],
            None => return false,
        }
    }
    true
}

pub(crate) fn filler_at(t: &[char], i: usize) -> bool {
    match t[i] {
        '呃' | '嗯' => true,
        '额' => !matches!(t.get(i + 1), Some('度' | '外' | '头')),
        _ => false,
    }
}

pub fn suspects(chars: &[Char], rows: &[Row], v: &Voice) -> BTreeMap<usize, Vec<String>> {
    let mut out: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let text_of_row = |r: &Row| -> Vec<char> { r.ids.iter().flat_map(|&k| chars[k].0.chars()).collect() };
    for (i, row) in rows.iter().enumerate() {
        let mut say = |w: String| out.entry(row.n).or_default().push(w);
        let text = text_of_row(row);
        let s: String = text.iter().collect();
        let again = rows.iter().skip(i + 1).take(3).find(|m| {
            let y = text_of_row(m);
            heads(&text, &y) >= 3
                || (text.len().min(y.len()) >= 4 && alike(&s, &y.iter().collect::<String>()) > 0.6)
        });
        if let Some(m) = again {
            say(format!("像是重说（第 {} 行又说了一遍）", m.n));
        }
        if let Some((a, len)) = twice(&text) {
            say(format!("连着说了两遍「{}」", text[a..a + len].iter().collect::<String>()));
        }
        if only_fillers(&s) {
            say("只有语气词".into());
        } else if text.len() < 2 {
            say("就一个字，可能是语气词".into());
        } else if (0..text.len()).any(|i| filler_at(&text, i)) {
            say("有语气词".into());
        }
        if ["不对", "说错", "重来", "再来一遍", "重新说", "不是不是"].iter().any(|w| s.contains(w)) {
            say("像是改口".into());
        }
        for &k in &row.ids {
            let Char(t, a, b, _) = &chars[k];
            if b - a > 0.6 * (t.chars().count().max(1) as f64) && v.on(*a, *b) > 0.45 {
                say(format!("「{t}」拖得长，可能是改口连着说"));
                break;
            }
        }
        if row.pause > LONG_PAUSE {
            say(format!("后面停了 {:.1} 秒", row.pause));
        }
        if row.noisy {
            say("后面有声音没认出字，先听听".into());
        }
    }
    out
}
