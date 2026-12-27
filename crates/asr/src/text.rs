
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\p{Han}|[[\p{L}\p{M}\p{N}]--\p{Han}]+(?:['’.][[\p{L}\p{M}\p{N}]--\p{Han}]+)*%?|\S").unwrap()
});
static WORDY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]").unwrap());
static HAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Han}").unwrap());
const QUOTES: &str = "“”\"‘’'「」『』《》〈〉()（）[]【】";

pub fn has_han(t: &str) -> bool {
    HAN.is_match(t)
}

pub fn tokens_of(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for m in TOKEN.find_iter(text) {
        let w = m.as_str();
        if WORDY.is_match(w) {
            out.push((w.to_string(), String::new()));
        } else if let Some(last) = out.last_mut() {
            if last.1.is_empty() && !QUOTES.contains(w) {
                last.1 = w.to_string();
            }
        }
    }
    out
}

pub fn hotwords(file: &Path) -> String {
    let Ok(raw) = std::fs::read_to_string(file) else { return String::new() };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) else { return String::new() };
    let mut seen: Vec<String> = vec![];
    for v in map.values() {
        let Some(s) = v.as_str() else { continue };
        let w = s.replace(',', "").trim().to_string();
        if !w.is_empty() && !seen.contains(&w) {
            seen.push(w);
        }
    }
    seen.truncate(100);
    seen.join(",")
}

pub fn pair<A: PartialEq<B>, B>(a: &[A], b: &[B]) -> Vec<Option<usize>> {
    let w = b.len() + 1;
    let mut cost = vec![0u32; (a.len() + 1) * w];
    let diff = |i: usize, j: usize| u32::from(a[i - 1] != b[j - 1]);
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            cost[i * w + j] = if i == 0 || j == 0 {
                (i + j) as u32
            } else {
                (cost[(i - 1) * w + j - 1] + diff(i, j)).min(cost[(i - 1) * w + j] + 1).min(cost[i * w + j - 1] + 1)
            };
        }
    }
    let mut out = vec![None; a.len()];
    let (mut i, mut j) = (a.len(), b.len());
    while i > 0 && j > 0 {
        let c = cost[i * w + j];
        if c == cost[(i - 1) * w + j - 1] + diff(i, j) {
            i -= 1;
            j -= 1;
            out[i] = Some(j);
        } else if c == cost[(i - 1) * w + j] + 1 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out
}
