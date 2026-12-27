
use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::captions::{vtt_time, Cue};
use crate::is_han;

static TWO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n(?:<[\d:.]+>)?<c\.two>([\s\S]*)</c>\s*$").unwrap());

pub const TWO_STYLE: &str = "::cue(.two) { font-size: 0.62em; font-weight: 500; -webkit-text-stroke-width: var(--stroke, 0.1em); }";

pub fn split_two(text: &str) -> (String, Option<String>) {
    match TWO.captures(text) {
        Some(m) => (text[..m.get(0).unwrap().start()].to_string(), Some(m[1].to_string())),
        None => (text.to_string(), None),
    }
}

pub fn join_two(text: &str, two: Option<&str>, start: &str) -> String {
    let (main, _) = split_two(text);
    match two {
        Some(t) if !t.is_empty() => {
            let stamp = if main.split('<').skip(1).any(|x| x.starts_with(|c: char| c.is_ascii_digit())) { format!("<{start}>") } else { String::new() };
            format!("{main}\n{stamp}<c.two>{t}</c>")
        }
        _ => main,
    }
}

pub fn is_chinese(text: &str) -> bool {
    let han = text.chars().filter(|&c| is_han(c)).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    han * 2 >= letters
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
    Other(&'static str),
}

pub const LANGS: [(&str, &str, &str, &str); 16] = [
    ("en", "英文", "English", "English"),
    ("zh", "简体中文", "Simplified Chinese", "简体中文"),
    ("zh-TW", "繁体中文", "Traditional Chinese", "繁體中文"),
    ("ja", "日文", "Japanese", "日本語"),
    ("ko", "韩文", "Korean", "한국어"),
    ("es", "西班牙文", "Spanish", "Español"),
    ("fr", "法文", "French", "Français"),
    ("de", "德文", "German", "Deutsch"),
    ("pt", "葡萄牙文", "Portuguese", "Português"),
    ("ru", "俄文", "Russian", "Русский"),
    ("ar", "阿拉伯文", "Arabic", "العربية"),
    ("hi", "印地文", "Hindi", "हिन्दी"),
    ("id", "印尼文", "Indonesian", "Bahasa Indonesia"),
    ("vi", "越南文", "Vietnamese", "Tiếng Việt"),
    ("th", "泰文", "Thai", "ไทย"),
    ("it", "意大利文", "Italian", "Italiano"),
];

impl Lang {
    pub fn of(code: &str) -> Option<Lang> {
        match code {
            "en" => Some(Lang::En),
            "zh" => Some(Lang::Zh),
            c => LANGS.iter().find(|l| l.0 == c).map(|l| Lang::Other(l.0)),
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh",
            Lang::Other(c) => c,
        }
    }
    pub fn name(self) -> &'static str {
        LANGS.iter().find(|l| l.0 == self.code()).map_or("英文", |l| l.1)
    }
    pub fn native(self) -> &'static str {
        LANGS.iter().find(|l| l.0 == self.code()).map_or("English", |l| l.3)
    }
}

pub fn translate_ask(lines: &[String], to: Lang) -> String {
    format!(
        "下面是一条视频的字幕，一共 {n} 条，前后连着看。每一条翻译成{lang}：意思对、口语、尽量短，能一行放下；人名、品牌名、车型照原样或用通行叫法；一条对一条，不合并、不拆开、不漏掉，不加解释。\n\n只回答一个 JSON，别的一个字都不要：{{\"lines\": [\"第 1 条的译文\", …]}}，正好 {n} 个。\n\n{json}",
        n = lines.len(),
        lang = to.name(),
        json = serde_json::to_string(lines).unwrap_or_default()
    )
}

pub fn translations(v: &Value, count: usize) -> Result<Vec<String>, String> {
    let ok = |x: &Value| x.as_str().is_some_and(|s| !s.trim().is_empty());
    match v["lines"].as_array() {
        Some(list) if list.len() == count && list.iter().all(ok) => {
            Ok(list.iter().map(|x| x.as_str().unwrap().split_whitespace().collect::<Vec<_>>().join(" ")).collect())
        }
        list => Err(format!("要 {count} 条译文，来了 {} 条", list.map_or(0, |l| l.iter().filter(|x| ok(x)).count()))),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TwoLine {
    pub id: String,
    pub text: String,
    pub two: String,
}

pub fn apply_two(cues: &[Cue], plain: impl Fn(&str) -> String, lines: &[TwoLine], off: bool, escape: impl Fn(&str) -> String) -> (Vec<Cue>, usize) {
    let said: HashMap<(String, String), String> = lines
        .iter()
        .map(|l| ((l.id.clone(), l.text.trim().to_string()), l.two.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect();
    let mut n = 0;
    let out = cues
        .iter()
        .map(|c| {
            let main = plain(&split_two(&c.text).0).trim().to_string();
            let line = if off { None } else { said.get(&(c.id.clone(), main)).filter(|t| !t.is_empty()) };
            if line.is_some() {
                n += 1;
            }
            if off || line.is_some() {
                Cue { text: join_two(&c.text, line.map(|t| escape(t)).as_deref(), &vtt_time(c.start)), ..c.clone() }
            } else {
                c.clone()
            }
        })
        .collect();
    (out, n)
}

#[cfg(test)]
mod lang_tests {
    use super::*;

    #[test]
    fn langs_by_code() {
        assert_eq!(Lang::of("en"), Some(Lang::En));
        assert_eq!(Lang::of("zh"), Some(Lang::Zh));
        let ja = Lang::of("ja").unwrap();
        assert_eq!((ja.code(), ja.name(), ja.native()), ("ja", "日文", "日本語"));
        assert_eq!(Lang::of("xx"), None);
        assert!(translate_ask(&["你好".into()], ja).contains("翻译成日文"));
        assert_eq!(LANGS.len(), 16);
    }
}
