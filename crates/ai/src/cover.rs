
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::brain::ask_json;
use crate::client::ChatClient;
use crate::error::AiError;
use crate::facts::{invented_facts, made_up, short, tidy_words};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CoverAsk {
    pub name: String,
    pub seconds: f64,
    pub size: (u32, u32),
    pub place: String,
    pub words: Vec<String>,
    pub styles: Vec<(String, String)>,
    pub style: Option<String>,
    pub ask: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub style: String,
    pub title: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub why: String,
}

const TITLE: usize = 16;
const SUB: usize = 20;
const WHY: usize = 40;

impl CoverAsk {
    fn source(&self) -> String {
        format!("{}\n{}\n{}", self.name, self.words.join("\n"), self.ask)
    }
}

pub fn prompt(a: &CoverAsk) -> String {
    let (m, s) = ((a.seconds / 60.0).floor() as u64, (a.seconds % 60.0).round() as u64);
    let mut words = String::new();
    for w in a.words.iter().map(|w| short(w, 120)).filter(|w| !w.is_empty()).take(80) {
        if words.chars().count() > 3000 {
            break;
        }
        words += &format!("- {w}\n");
    }
    if words.is_empty() {
        words = "（片子里没有字幕和文字）\n".into();
    }
    let styles = match &a.style {
        Some(id) => format!("样式都用 {id}，你只写字；3 版的字要不一样。\n"),
        None => format!(
            "给 3 版，每版用不同的样式（要求里说了要几版就照要求）。样式（编号：样子）：\n{}",
            a.styles.iter().map(|(id, about)| format!("- {id}：{about}\n")).collect::<String>()
        ),
    };
    let place = if a.place.is_empty() { String::new() } else { format!("，用在{}", a.place) };
    let ask = if a.ask.trim().is_empty() { "给这条片子设计三个不同的封面。" } else { a.ask.trim() };
    format!(
        "你给一条短视频设计封面。只回答一个 JSON，就是这个样子，前后不要别的字：\n\
         {{\"designs\":[{{\"style\":\"<样式编号>\",\"title\":\"<标题>\",\"sub\":\"<副标题，可以是空的>\",\"why\":\"<几个字说这版好在哪>\"}}]}}\n\
         {styles}\
         标题短、抓人，小图上也看得清：一行最多 8 个字，要换行就写 \\n，最多两行；不要表情符号，不要话题标签。\
         sub 是标题下面的一行小字，最多 14 个字，没有合适的就给 \"\"。\n\
         不许出现\"最、第一、唯一、顶级、国家级、100%、绝对、永久、全网\"这类广告法不让用的词。\n\
         封面：{}×{}{place}。\n片子：「{}」，{m}:{s:02} 长。\n\
         片子里说的、写的（只有这些，一个字都不许多编：下面没有的价格、数字、日期、电话、功效、销量、承诺都不许写）：\n{words}\
         用户的要求：{ask}",
        a.size.0, a.size.1, a.name
    )
}

fn checked(text: &str, source: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let (tidy, hits) = tidy_words(t);
    let bad = !made_up(t, source).is_empty() || !invented_facts(t, source).is_empty() || hits.iter().any(|h| h != "最");
    (!bad).then_some(tidy)
}

pub fn read_designs(v: &Value, a: &CoverAsk) -> Result<Vec<Design>, String> {
    let list = v["designs"].as_array().ok_or("没有 designs")?;
    let source = a.source();
    let mut out: Vec<Design> = Vec::new();
    for d in list {
        let said = d["style"].as_str().unwrap_or("").trim();
        let style = match &a.style {
            Some(s) => s.clone(),
            None if a.styles.iter().any(|(id, _)| id == said) => said.to_string(),
            None => continue,
        };
        let text = |k: &str, n: usize| {
            let s = d[k].as_str().unwrap_or("").replace("\\n", "\n");
            s.lines().map(|l| short(l, n)).filter(|l| !l.is_empty()).take(2).collect::<Vec<_>>().join("\n")
        };
        let (Some(title), Some(sub)) = (checked(&text("title", TITLE), &source), checked(&text("sub", SUB), &source)) else { continue };
        if title.is_empty() || out.iter().any(|o| o.title == title && o.style == style) {
            continue;
        }
        out.push(Design { style, title, sub, why: text("why", WHY) });
        if out.len() == 4 {
            break;
        }
    }
    if out.is_empty() {
        return Err("没有能用的设计：样式要用表里的编号，标题不能空，不能写片子里没有的数字、日期、电话".into());
    }
    Ok(out)
}

fn first_clause(s: &str) -> String {
    s.split(['，', ',', '。', '.', '！', '!', '？', '?', '；', ';', '、', '\n']).map(str::trim).find(|x| !x.is_empty()).unwrap_or("").chars().take(14).collect()
}

pub fn plain(a: &CoverAsk) -> Design {
    let clauses: Vec<String> = a.words.iter().map(|w| first_clause(w)).filter(|w| !w.is_empty()).collect();
    let said = clauses.iter().find(|w| w.chars().count() >= 4).or(clauses.first());
    let (title, why) = match said {
        Some(t) => (t.clone(), "没有 AI：用片子里的第一句话"),
        None => (first_clause(&a.name), "没有 AI：用草稿名"),
    };
    Design { style: a.style.clone().unwrap_or_default(), title: tidy_words(&title).0, sub: String::new(), why: why.into() }
}

pub async fn design(client: &ChatClient, a: &CoverAsk, cancel: &CancellationToken) -> Result<Vec<Design>, AiError> {
    ask_json(client, &prompt(a), &[], |v| read_designs(v, a), cancel).await
}
