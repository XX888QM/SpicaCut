
use jieba_rs::Jieba;
use std::sync::OnceLock;

fn jieba() -> &'static Jieba {
    static J: OnceLock<Jieba> = OnceLock::new();
    J.get_or_init(Jieba::new)
}

pub(crate) fn is_punct(c: char) -> bool {
    "，。、！？；：,.!?;:）」』》】”’…—·～%".contains(c)
}
fn is_open(c: char) -> bool {
    "（「『《【“‘(".contains(c)
}
fn is_numeric(w: &str) -> bool {
    !w.is_empty() && w.chars().all(|c| c.is_ascii_digit() || ".,%".contains(c) || "零一二两三四五六七八九十百千万亿几半".contains(c))
}
fn is_cjk_word(w: &str) -> bool {
    w.chars().all(|c| !c.is_ascii() && !is_punct(c) && !is_open(c) && !c.is_whitespace())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Break {
    pub at: usize,
    pub after_punct: bool,
}

pub(crate) fn candidates(chars: &[char]) -> Vec<Break> {
    let text: String = chars.iter().collect();
    let toks: Vec<(usize, String)> = jieba().cut(&text, true).into_iter().map(|t| (t.start, t.word.to_string())).collect();
    let mut out = Vec::new();
    for k in 1..toks.len() {
        let (at, cur) = (&toks[k].0, toks[k].1.as_str());
        let prev = toks[k - 1].1.as_str();
        let first = cur.chars().next().unwrap_or(' ');
        let last = prev.chars().last().unwrap_or(' ');
        if is_punct(first) || first.is_whitespace() || is_open(last) {
            continue;
        }
        let unit = |w: &str| is_cjk_word(w) && w.chars().count() <= 3;
        if is_numeric(prev) && unit(cur) {
            continue;
        }
        if prev.trim().is_empty() && k >= 2 && is_numeric(&toks[k - 2].1) && unit(cur) {
            continue;
        }
        if is_numeric(prev) && is_numeric(cur) {
            continue;
        }
        out.push(Break { at: *at, after_punct: is_punct(last) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cuts(s: &str) -> Vec<String> {
        let chars: Vec<char> = s.chars().collect();
        candidates(&chars).iter().map(|b| chars[..b.at].iter().collect::<String>()).collect()
    }

    #[test]
    fn words_numbers_units_stay_whole() {
        let c = cuts("这台车开了三年只跑了两万公里，内饰跟新车一样干净。");
        assert!(!c.iter().any(|x| x.ends_with("两万公") || x.ends_with("两") || x.ends_with("内")));
        assert!(c.iter().any(|x| x.ends_with("公里，")));
        let c = cuts("一天只要99块，距离3.5 米，iPhone 15");
        assert!(!c.iter().any(|x| x.ends_with("99") || x.ends_with("3.5") || x.ends_with("3.5 ") || x.ends_with("iPh")));
        assert!(!c.iter().any(|x| x.ends_with("只要9")));
    }
}
