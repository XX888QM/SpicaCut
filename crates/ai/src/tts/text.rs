
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};

const CN: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];

fn re(s: &str) -> Regex {
    Regex::new(s).expect("内置正则写错了")
}

fn has_word(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unit {
    pub say: String,
    pub show: String,
}

pub fn sentences(text: &str) -> Vec<String> {
    static SENT: LazyLock<Regex> = LazyLock::new(|| re(r"[^。！？!?；;…]+[。！？!?；;…]*[”’」』）)]*"));
    static PART: LazyLock<Regex> = LazyLock::new(|| re(r"[^，,、：:]+[，,、：:]*"));
    let mut out = vec![];
    for line in text.replace('\r', "").split('\n') {
        for s in SENT.find_iter(line) {
            let mut cur = String::new();
            for part in PART.find_iter(s.as_str().trim()) {
                if !cur.is_empty() && cur.chars().count() + part.as_str().chars().count() > 40 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.push_str(part.as_str());
            }
            if !cur.is_empty() {
                out.push(cur);
            }
        }
    }
    out.into_iter().map(|s| s.trim().to_owned()).filter(|s| has_word(s)).collect()
}

pub fn scripted(list: &[Unit]) -> Vec<Unit> {
    static CUT: LazyLock<Regex> = LazyLock::new(|| re(r"[^。！？!?；;…\n]+[。！？!?；;…]*[”’」』）)]*"));
    let cut = |t: &str| -> Vec<String> { CUT.find_iter(t).map(|m| m.as_str().trim().to_owned()).filter(|s| has_word(s)).collect() };
    list.iter()
        .flat_map(|x| {
            let show = if x.show.trim().is_empty() { x.say.trim() } else { x.show.trim() }.to_owned();
            let say = if x.say.trim().is_empty() { show.clone() } else { x.say.trim().to_owned() };
            let (a, b) = (cut(&say), cut(&show));
            if a.is_empty() {
                vec![]
            } else if a.len() == b.len() {
                a.into_iter().zip(b).map(|(say, show)| Unit { say, show }).collect()
            } else {
                vec![Unit { say, show }]
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub from: f64,
    pub to: f64,
    pub text: String,
}

pub fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

pub fn caption_lines(c: &Cue) -> Vec<Cue> {
    const LIMIT: usize = 16;
    const SEP: &str = "，,、：:；;";
    let chars: Vec<char> = c.text.chars().collect();
    let is_sep = |i: usize| {
        let ch = chars[i];
        SEP.contains(ch) && !((ch == ',' || ch == ':') && i > 0 && chars[i - 1].is_ascii_digit() && chars.get(i + 1).is_some_and(char::is_ascii_digit))
    };
    let mut pieces: Vec<String> = vec![];
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        while i < chars.len() && !is_sep(i) {
            i += 1;
        }
        while i < chars.len() && is_sep(i) {
            i += 1;
        }
        let mut pos = start;
        while i - pos > LIMIT {
            let len = i - pos;
            let target = pos + len.div_ceil(len.div_ceil(LIMIT));
            let word = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, ',' | '.' | ':' | '%');
            let cut = (pos + 1..=pos + LIMIT)
                .filter(|&k| !(word(chars[k - 1]) && word(chars[k])) && !is_sep(k))
                .min_by_key(|&k| k.abs_diff(target))
                .unwrap_or(target);
            pieces.push(chars[pos..cut].iter().collect());
            pos = cut;
        }
        pieces.push(chars[pos..i].iter().collect());
    }
    if pieces.is_empty() {
        pieces.push(c.text.clone());
    }
    let mut parts: Vec<String> = vec![];
    let mut cur = String::new();
    for p in pieces {
        if !cur.is_empty() && cur.chars().count() + p.chars().count() > LIMIT {
            parts.push(std::mem::take(&mut cur));
        }
        cur.push_str(&p);
    }
    parts.push(cur);
    let total: usize = parts.iter().map(|p| p.chars().count()).sum::<usize>().max(1);
    let mut at = c.from;
    let last = parts.len() - 1;
    parts
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let from = at;
            at = if i == last { c.to } else { from + (c.to - c.from) * text.chars().count() as f64 / total as f64 };
            Cue { from: r3(from), to: r3(at), text }
        })
        .collect()
}

pub fn to_cn(n: u64) -> String {
    if n >= 10_000 {
        let rest = n % 10_000;
        let tail = if rest == 0 { String::new() } else { format!("{}{}", if rest < 1000 { "零" } else { "" }, to_cn(rest)) };
        return format!("{}万{tail}", to_cn(n / 10_000));
    }
    if n < 10 {
        return CN[n as usize].to_string();
    }
    let mut out = String::new();
    let mut zero = false;
    for (u, name) in [(1000, "千"), (100, "百"), (10, "十"), (1, "")] {
        let d = (n / u % 10) as usize;
        if d > 0 {
            if zero {
                out.push('零');
            }
            if !(u == 10 && n < 20) {
                out.push(CN[d]);
            }
            out.push_str(name);
            zero = false;
        } else if !out.is_empty() {
            zero = true;
        }
    }
    out
}

fn one_by_one(m: &str) -> String {
    m.chars().filter(char::is_ascii_digit).map(|d| if d == '1' { '幺' } else { CN[d as usize - '0' as usize] }).collect()
}

fn sub(text: &str, re: &Regex, ok: impl Fn(Option<char>, &str) -> bool, to: impl Fn(&Captures) -> String) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut at = 0;
    while at <= text.len() {
        let Some(c) = re.captures_at(text, at) else { break };
        let m = c.get(0).expect("整段");
        let prev = text[..m.start()].chars().next_back();
        if ok(prev, &text[m.end()..]) && !m.as_str().is_empty() {
            out.push_str(&text[last..m.start()]);
            out.push_str(&to(&c));
            last = m.end();
            at = m.end();
        } else {
            at = m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push_str(&text[last..]);
    out
}

fn no_digit(c: Option<char>) -> bool {
    !c.is_some_and(|c| c.is_ascii_digit())
}

fn starts_digit(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_digit())
}

pub fn spoken(text: &str) -> String {
    static PHONE: LazyLock<Regex> = LazyLock::new(|| re(r"1[3-9][0-9][- ]?[0-9]{4}[- ]?[0-9]{4}|0[0-9]{2,3}[- ]?[0-9]{7,8}|0[0-9]{2,3}[- ][0-9]{3,4}[- ][0-9]{4}|[48]00[- ]?(?:[0-9]{3}[- ]?[0-9]{4}|[0-9]{4}[- ]?[0-9]{3})"));
    static MANJIAN: LazyLock<Regex> = LazyLock::new(|| re(r"满\s*([0-9]+)\s*([元块]?)\s*[-－–—]\s*([0-9]+)"));
    static DATE: LazyLock<Regex> = LazyLock::new(|| re(r"((?:19|20)[0-9][0-9])-([0-9]{1,2})-([0-9]{1,2})"));
    static YEAR: LazyLock<Regex> = LazyLock::new(|| re(r"(?:19|20)[0-9][0-9]年"));
    static THOUSANDS: LazyLock<Regex> = LazyLock::new(|| re(r"([0-9]),([0-9]{3})"));
    static YUAN: LazyLock<Regex> = LazyLock::new(|| re(r"[¥￥]\s*([0-9][0-9.]*)"));
    static PER: LazyLock<Regex> = LazyLock::new(|| re(r"([元块])\s*/\s*"));
    static PERCENT: LazyLock<Regex> = LazyLock::new(|| re(r"([0-9]+(?:\.[0-9]+)?)\s*[%％]"));
    static RANGE: LazyLock<Regex> = LazyLock::new(|| re(r"([0-9])\s*[-~～–—]\s*"));
    static RUN: LazyLock<Regex> = LazyLock::new(|| re(r"[0-9]+"));
    static DECIMAL: LazyLock<Regex> = LazyLock::new(|| re(r"([0-9]+)\.([0-9]+)"));
    static TWO: LazyLock<Regex> = LazyLock::new(|| re(r"2"));
    const TWO_UNITS: [&str; 18] = ["个", "天", "件", "块", "元", "人", "次", "家", "小时", "万", "千", "台", "辆", "斤", "份", "张", "位", "年"];

    let any = |_: Option<char>, _: &str| true;
    let mut t = sub(text, &PHONE, |p, rest| no_digit(p) && !starts_digit(rest), |c| one_by_one(&c[0]));
    t = sub(&t, &MANJIAN, any, |c| format!("满{}{}减{}", &c[1], &c[2], &c[3]));
    t = sub(&t, &DATE, |p, rest| no_digit(p) && !starts_digit(rest), |c| format!("{}年{}月{}日", &c[1], &c[2], &c[3]));
    t = sub(&t, &YEAR, |p, _| no_digit(p), |c| format!("{}年", one_by_one(&c[0]).replace('幺', "一")));
    loop {
        let next = sub(&t, &THOUSANDS, |_, rest| !starts_digit(rest), |c| format!("{}{}", &c[1], &c[2]));
        if next == t {
            break;
        }
        t = next;
    }
    t = sub(&t, &YUAN, any, |c| c[1].to_owned() + "\u{1}");
    t = {
        let mut out = String::new();
        let mut rest = t.as_str();
        while let Some(i) = rest.find('\u{1}') {
            out.push_str(&rest[..i]);
            rest = &rest[i + 1..];
            if !rest.trim_start().starts_with(['元', '块']) {
                out.push('元');
            }
        }
        out + rest
    };
    t = t.replace(['¥', '￥'], "");
    t = sub(&t, &PER, |_, rest| rest.chars().next().is_some_and(|c| !c.is_ascii_digit() && !c.is_whitespace()), |c| format!("{}一", &c[1]));
    t = sub(&t, &PERCENT, any, |c| format!("百分之{}", &c[1]));
    t = sub(&t, &RANGE, |_, rest| starts_digit(rest), |c| format!("{}到", &c[1]));
    t = sub(&t, &RUN, |p, _| p != Some('.'), |c| {
        let m = &c[0];
        if m.len() >= 7 || (m.len() >= 2 && m.starts_with('0')) { one_by_one(m) } else { m.to_owned() }
    });
    t = sub(&t, &RUN, |_, _| true, |c| if c[0].len() >= 7 { one_by_one(&c[0]) } else { c[0].to_owned() });
    t = sub(&t, &DECIMAL, any, |c| format!("{}点{}", to_cn(c[1].parse().unwrap_or(0)), c[2].chars().map(|d| CN[d as usize - '0' as usize]).collect::<String>()));
    t = sub(&t, &TWO, |p, rest| no_digit(p) && TWO_UNITS.iter().any(|u| rest.trim_start().starts_with(u)), |_| "两".into());
    sub(&t, &RUN, any, |c| to_cn(c[0].parse().unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 数字念法() {
        assert_eq!(spoken("打138-0000-1111、138 0000 1111、029-88886666、400-800-1234"), "打幺三八零零零零幺幺幺幺、幺三八零零零零幺幺幺幺、零二九八八八八六六六六、四零零八零零幺二三四");
        assert_eq!(spoken("满300-50，满300减50，3-5天，2026年1月3日，1,980元，2天"), "满三百减五十，满三百减五十，三到五天，二零二六年一月三日，一千九百八十元，两天");
        assert_eq!(spoken("398元/天，3.5折，电话13800001111，20%"), "三百九十八元一天，三点五折，电话幺三八零零零零幺幺幺幺，百分之二十");
        assert_eq!(spoken("¥398，￥99元，2026-12-11开业"), "三百九十八元，九十九元，二零二六年十二月十一日开业");
        assert_eq!(spoken("12个人，22天"), "十二个人，二十二天");
    }

    #[test]
    fn 汉字数字来回() {
        for n in [0, 7, 10, 15, 20, 105, 110, 398, 1001, 2026, 10000, 10500, 120003] {
            assert_eq!(crate::facts::from_cn(&to_cn(n)), Some(n as f64), "{n}");
        }
    }

    #[test]
    fn 分句() {
        assert_eq!(sentences("你好！今天天气不错。\n我们出发吧"), ["你好！", "今天天气不错。", "我们出发吧"]);
        let long = "这是一个非常非常长的句子，里面有很多很多的字，一直说一直说一直说，说到超过四十个字为止才停下来，好吧。";
        let got = sentences(long);
        assert!(got.len() >= 2 && got.iter().all(|s| s.chars().count() <= 40), "{got:?}");
        assert_eq!(got.concat(), long);
        assert!(sentences("。。。\n").is_empty());
    }

    #[test]
    fn 念的和显示的分开() {
        let u = |say: &str, show: &str| Unit { say: say.into(), show: show.into() };
        assert_eq!(scripted(&[u("一天三百九十八元。快来！", "一天398元。快来！")]), [u("一天三百九十八元。", "一天398元。"), u("快来！", "快来！")]);
        assert_eq!(scripted(&[u("一句。两句。", "一整句")]), [u("一句。两句。", "一整句")]);
        assert_eq!(scripted(&[u("", "只给了显示")]), [u("只给了显示", "只给了显示")]);
    }

    #[test]
    fn 连续长字幕不撑出竖屏同时保留报价和时间() {
        let c = Cue { from: 1.0, to: 26.0, text: format!("{}1,980元{}10:30到店", "展示".repeat(25), "内饰".repeat(25)) };
        let pieces = caption_lines(&c);
        assert!(pieces.iter().all(|c| c.text.chars().count() <= 16 && c.to > c.from));
        assert!(pieces.iter().any(|c| c.text.contains("1,980")));
        assert!(pieces.iter().any(|c| c.text.contains("10:30")));
        assert_eq!(pieces.iter().map(|c| c.text.as_str()).collect::<String>(), c.text);
        assert_eq!((pieces[0].from, pieces.last().unwrap().to), (1.0, 26.0));
        assert!(pieces.windows(2).all(|p| p[0].to == p[1].from));
    }

    #[test]
    fn 字幕切条() {
        let c = Cue { from: 0.0, to: 3.2, text: "周末想出去玩又没车，来云鑫，一天1,980元就能开走".into() };
        let got = caption_lines(&c);
        assert!(got.len() >= 2);
        assert!(got.iter().all(|x| x.text.chars().count() <= 16), "{got:?}");
        assert!(got.iter().any(|x| x.text.contains("1,980")));
        assert_eq!(got.first().unwrap().from, 0.0);
        assert_eq!(got.last().unwrap().to, 3.2);
        assert_eq!(caption_lines(&Cue { from: 1.0, to: 2.0, text: "短句".into() }), [Cue { from: 1.0, to: 2.0, text: "短句".into() }]);
    }
}
