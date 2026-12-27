
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::client::{ChatClient, ChatRequest, Message};
use crate::error::{AiError, ErrorKind};
use crate::facts::{bare, made_up, parse_json, short, tidy_words};

const PATIENCE: Duration = Duration::from_secs(180);

pub async fn ask_json<T>(client: &ChatClient, prompt: &str, inputs: &[String], check: impl Fn(&Value) -> Result<T, String> + Send, cancel: &CancellationToken) -> Result<T, AiError> {
    let mut wrong = String::new();
    for _ in 0..2 {
        let mut text = inputs.join("\n\n");
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(prompt);
        if !wrong.is_empty() {
            text.push_str(&format!("\n\n你上次的回答不能用（{wrong}）。这次只回答一个 JSON，别的一个字都不要。"));
        }
        let req = ChatRequest { messages: vec![Message::system("你是短视频剪辑助手。只回答一个 JSON 对象。"), Message::user(text)], json: true, ..Default::default() };
        let reply = match tokio::time::timeout(PATIENCE, client.chat(&req, cancel, |_| {})).await {
            Ok(r) => r?,
            Err(_) => {
                let mut e = AiError::new(ErrorKind::Timeout, "brain patience");
                e.message = format!("AI 等了 {} 分钟没回话", PATIENCE.as_secs() / 60);
                return Err(e);
            }
        };
        let Some(v) = parse_json(&reply.message.content) else {
            wrong = "不是 JSON".into();
            continue;
        };
        match check(&v) {
            Ok(t) => return Ok(t),
            Err(why) => wrong = why,
        }
    }
    let mut e = AiError::new(ErrorKind::BadResponse, format!("two bad answers: {wrong}"));
    e.message = "AI 两次的回答都用不了".into();
    Err(e)
}


#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub line: i64,
    pub at: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    pub text: String,
    #[serde(default)]
    pub pause: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clues: Vec<String>,
}

pub const CUTTABLE: [&str; 6] = ["retake", "false_start", "misspeak", "stutter", "filler", "aside"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cut {
    pub line: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_line: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<u32>,
    pub kind: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub line: i64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Plan {
    pub cuts: Vec<Cut>,
    pub unsure: Vec<Cut>,
    pub title: String,
    pub sub: String,
    pub keywords: Vec<Mark>,
    pub chapters: Vec<Mark>,
}

pub fn koubo_prompt(lines: &[Line]) -> (String, Vec<String>) {
    let mut inputs = vec![];
    let mut page = String::new();
    for l in lines {
        let mut row = format!("{} [{:.1}秒] {}", l.line, l.at, l.text);
        if l.pause > 0.8 {
            row.push_str(&format!("（后面停 {:.1} 秒）", l.pause));
        }
        if !l.clues.is_empty() {
            row.push_str(&format!(" ?{}", l.clues.join("；")));
        }
        row.push('\n');
        if page.chars().count() + row.chars().count() > 18000 {
            inputs.push(std::mem::take(&mut page));
        }
        page.push_str(&row);
    }
    inputs.push(page);
    (KOUBO_PROMPT.into(), inputs)
}

const KOUBO_PROMPT: &str = r#"你是短视频剪辑师。上面是一条口播视频的逐字稿，一行一句，行首是行号。"?" 后面是机器猜的线索，会漏也会多报，只当参考。

做三件事，只回答一个 JSON，不要别的字：

1. cuts：要剪掉的地方。从头到尾通读再定。
- 同一句话说了几遍（重说）：前面没说完、说错的整行删，只留最后一遍完整的。不许拿前一遍的前半句接后一遍的后半句。
- 当场改口（"不对""重来"）：说错的那句和"不对"都删。
- 卡壳重复的字、没意思的语气词（呃、那个、就是）、跟拍摄的人说的话：删。单独一行只有一两个字、跟前后不搭的，多半是"呃""嗯"听错了，也删。只删一行里的几个字时用 quote，原样照抄这几个字；这几个字在行里不止一处就加 occurrence 说第几处。
- 故意强调的重复、排比不删。
- 拿不准是口误还是故意的：照样写上，sure 写 false，不会真剪，会问本人。
- 数字、人名可能是听错的，不是删它的理由。没有要删的就给空数组。
- kind 只能是 retake（重说）、false_start（起头重来）、misspeak（说错）、stutter（卡壳）、filler（语气词）、aside（闲话）。reason 用大白话，十个字以内。

2. title：开头大标题，最多 12 个字，抓人但只说稿子里有的。sub：副标题，最多 16 个字，可以空着。不许用"最、第一、国家级、100%"这类词。

3. keywords：3 到 6 个重点词，分散在全片，每个最多 8 个字，line 写它在哪一行（没被剪的行），quote 写那一行里说到它的原话。chapters：2 到 5 个章节，每个最多 6 个字，line 写从哪一行开始；不到 30 秒的片子给空数组。

格式：
{"cuts":[{"line":3,"toLine":4,"kind":"retake","reason":"重说，留第5行","sure":true},{"line":7,"quote":"那个","occurrence":1,"kind":"filler","reason":"语气词","sure":true}],"title":"","sub":"","keywords":[{"line":9,"quote":"押金全退","text":"押金全退"}],"chapters":[{"line":1,"text":"开场"}]}"#;

#[derive(Deserialize)]
struct RawPlan {
    cuts: Vec<Value>,
    #[serde(default)]
    title: Value,
    #[serde(default)]
    sub: Value,
    #[serde(default)]
    keywords: Value,
    #[serde(default)]
    chapters: Value,
}

fn text_of(v: &Value) -> String {
    v.as_str().map(|s| s.trim().to_owned()).unwrap_or_default()
}

fn count(text: &str, quote: &str) -> usize {
    let (t, q) = (bare(text), bare(quote));
    if q.is_empty() {
        0
    } else {
        t.matches(q.as_str()).count()
    }
}

pub fn read_plan(v: &Value, lines: &[Line]) -> Result<Plan, String> {
    let raw: RawPlan = serde_json::from_value(v.clone()).map_err(|_| "cuts 要是数组".to_owned())?;
    let source: String = lines.iter().map(|l| l.text.as_str()).collect();
    let row = |n: &Value| n.as_i64().and_then(|n| lines.iter().find(|l| l.line == n));
    let mut plan = Plan::default();
    for x in &raw.cuts {
        let Some(l) = row(&x["line"]) else { continue };
        let kind = text_of(&x["kind"]);
        if !CUTTABLE.contains(&kind.as_str()) {
            continue;
        }
        let mut one = Cut { line: l.line, to_line: None, quote: None, occurrence: None, kind, reason: short(&text_of(&x["reason"]), 40), was: Some(l.text.clone()) };
        let mut sure = x["sure"] != Value::Bool(false);
        let quote = text_of(&x["quote"]);
        if !quote.is_empty() && bare(&quote) != bare(&l.text) {
            let q = short(&quote, 100);
            let n = count(&l.text, &q);
            if n == 0 {
                continue;
            }
            match x["occurrence"].as_u64() {
                Some(o) if o >= 1 && o as usize <= n => one.occurrence = Some(o as u32),
                _ if n > 1 => sure = false,
                _ => {}
            }
            one.quote = Some(q);
        } else if let Some(to) = x["toLine"].as_i64().filter(|&t| t > l.line) {
            if row(&x["toLine"]).is_none() {
                continue;
            }
            one.to_line = Some(to);
        }
        if sure { plan.cuts.push(one) } else { plan.unsure.push(one) }
    }
    let ok = |t: &str| !t.is_empty() && made_up(t, &source).is_empty();
    let words = |list: &Value, n: usize| -> Vec<Mark> {
        list.as_array()
            .into_iter()
            .flatten()
            .filter(|x| row(&x["line"]).is_some() && ok(&text_of(&x["text"])))
            .map(|x| Mark { line: x["line"].as_i64().unwrap_or(0), text: tidy_words(&short(&text_of(&x["text"]), n)).0, quote: Some(text_of(&x["quote"])).filter(|q| !q.is_empty()) })
            .filter(|m| !m.text.is_empty())
            .take(6)
            .collect()
    };
    let line = |t: &Value, n: usize| {
        let t = text_of(t);
        if ok(&t) { tidy_words(&short(&t, n)).0 } else { String::new() }
    };
    plan.title = line(&raw.title, 16);
    plan.sub = line(&raw.sub, 20);
    plan.keywords = words(&raw.keywords, 10);
    plan.chapters = words(&raw.chapters, 8);
    Ok(plan)
}

pub fn usable(cuts: &[Cut], lines: &[Line]) -> Vec<Cut> {
    cuts.iter()
        .filter(|x| lines.iter().any(|l| l.line == x.line && Some(&l.text) == x.was.as_ref()))
        .map(|x| Cut { was: None, ..x.clone() })
        .collect()
}

pub async fn koubo_plan(client: &ChatClient, lines: &[Line], cancel: &CancellationToken) -> Result<Plan, AiError> {
    let (prompt, inputs) = koubo_prompt(lines);
    ask_json(client, &prompt, &inputs, |v| read_plan(v, lines), cancel).await
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub at: f64,
    pub text: String,
}

pub fn on_film(plan: &Plan, lines: &[Line], from: f64) -> (Vec<Placed>, Vec<Placed>) {
    let Some(first) = lines.first() else { return (vec![], vec![]) };
    let start = first.at;
    let end = lines.iter().map(|l| l.end.unwrap_or(l.at)).fold(f64::MIN, f64::max);
    let at = |m: &Mark| -> Option<f64> {
        let l = lines.iter().find(|l| l.line == m.line)?;
        let t = bare(&l.text);
        let i = m.quote.as_deref().and_then(|q| t.find(&bare(q))).map_or(0, |b| t[..b].chars().count());
        let len = t.chars().count().max(1);
        let s = l.at + (l.end.unwrap_or(l.at) - l.at) * (i as f64 / len as f64);
        Some((s * 1000.0).round() / 1000.0)
    };
    let keywords = plan.keywords.iter().filter_map(|m| Some(Placed { at: at(m)?, text: m.text.clone() })).filter(|p| p.at >= start + 3.4 && p.at <= end - 1.5).collect();
    let chapters = if end - start < 20.0 {
        vec![]
    } else {
        plan.chapters.iter().enumerate().filter_map(|(i, m)| Some(Placed { at: if i == 0 { from } else { at(m)? }, text: m.text.clone() })).filter(|p| p.at <= end - 3.0).collect()
    };
    (keywords, chapters)
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CopyKind {
    Product,
    Promo,
}

fn listed<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let v = Value::deserialize(d)?;
    let all: Vec<String> = match &v {
        Value::Array(a) => a.iter().map(|x| x.as_str().map(str::to_owned).unwrap_or_else(|| if x.is_null() { String::new() } else { x.to_string() })).collect(),
        Value::String(s) => s.split('\n').map(str::to_owned).collect(),
        Value::Null | Value::Bool(false) => vec![],
        other => vec![other.to_string()],
    };
    Ok(all.into_iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Facts {
    #[serde(deserialize_with = "listed")]
    pub name: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub title: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub tagline: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub points: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub offers: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub price: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub price_note: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub was: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub now: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub deadline: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub cta: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub button: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub brand: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub address: Vec<String>,
    #[serde(deserialize_with = "listed")]
    pub phone: Vec<String>,
}

impl Facts {
    pub fn lines(&self) -> String {
        let f = self;
        [
            ("产品名", &f.name), ("活动标题", &f.title), ("一句话介绍", &f.tagline), ("卖点", &f.points), ("优惠", &f.offers), ("价格", &f.price), ("价格说明", &f.price_note),
            ("原价", &f.was), ("现价", &f.now), ("截止", &f.deadline), ("行动", &f.cta), ("行动", &f.button), ("店名", &f.brand), ("地址", &f.address), ("电话", &f.phone),
        ]
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}：{}", v.join("；")))
        .collect::<Vec<_>>()
        .join("\n")
    }
}

fn one(v: &[String]) -> String {
    v.join("；")
}

pub fn about(kind: CopyKind, f: &Facts, files: usize) -> f64 {
    match kind {
        CopyKind::Promo => (6.6 + if f.offers.is_empty() { 0.0 } else { 2.6 + 0.5 * f.offers.len() as f64 } + if f.now.is_empty() { 0.0 } else { 3.8 }).max(10.0),
        CopyKind::Product => (3.0 + 2.6 * files.saturating_sub(1) as f64 + (2.0 + f.points.len() as f64).min(6.0) + if f.price.is_empty() { 0.0 } else { 3.6 } + if f.brand.is_empty() { 0.0 } else { 3.8 }).clamp(15.0, 30.0),
    }
}

pub fn copy_prompt(kind: CopyKind, f: &Facts, files: usize) -> String {
    let words = (about(kind, f, files) * 4.2).round();
    let promo = kind == CopyKind::Promo;
    let product_part = if promo {
        ""
    } else {
        "tagline：一句话介绍，最多 14 个字。\npoints：把上面的卖点改成画面上的大字，顺序不变，一条一个，每条 title 最多 8 个字，sub 是小字说明、最多 14 个字、可以空着。没有卖点就给空数组。\n"
    };
    let shape = if promo { r#"{"voice":["…","…"]}"# } else { r#"{"tagline":"…","points":[{"title":"…","sub":"…"}],"voice":["…","…"]}"# };
    format!(
        "你是短视频文案。按下面的事实，给一条{}短视频写文案，口语、实在、像真人说话。\n\n事实（只有这些，一个字都不许多编：没写的价格、数量、功效、销量、好评、时间、电话、承诺都不许提）：\n{}\n\n{product_part}voice：配音稿，一句一个元素，每句最多 25 个字，总共 {} 到 {} 个字。第一句要抓人，最后一句叫人行动。数字照上面原样写，不要改写法。\n不许出现\"最、第一、唯一、顶级、国家级、100%、绝对、永久、全网\"这类广告法不让用的词。\n\n只回答一个 JSON，不要别的字：\n{shape}",
        if promo { "活动促销" } else { "产品介绍" },
        f.lines(),
        (words * 0.75).round(),
        words,
    )
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AdCopy {
    pub voice: String,
    pub tagline: String,
    pub points: Vec<String>,
    pub dropped: Vec<String>,
}

fn strip_end(s: &str) -> &str {
    s.trim_end_matches(['。', '！', '!', '；', ';'])
}

pub fn plain_copy(kind: CopyKind, f: &Facts) -> AdCopy {
    let tidy = |s: &str| tidy_words(s).0;
    let points: Vec<String> = f.points.iter().map(|p| tidy(p)).filter(|p| !p.is_empty()).collect();
    let mut say: Vec<String> = vec![];
    match kind {
        CopyKind::Promo => {
            say.push(one(&f.title));
            say.extend(f.offers.iter().cloned());
            if !f.now.is_empty() {
                let now = one(&f.now);
                let unit = if now.contains(['元', '块', '折', '¥', '￥']) { "" } else { "元" };
                say.push(format!("现价{now}{unit}"));
            }
            if !f.deadline.is_empty() {
                let d = one(&f.deadline);
                let tail = if d.contains("截止") || d.ends_with('前') || d.ends_with("为止") { "" } else { "截止" };
                say.push(format!("{d}{tail}"));
            }
            say.push(one(&f.button));
        }
        CopyKind::Product => {
            say.push(one(&f.name));
            say.push(one(&f.tagline));
            say.extend(points.iter().map(|p| p.replacen(['|', '｜'], "，", 1)));
            if !f.price.is_empty() {
                say.push(format!("价格{}", one(&f.price)));
            }
            say.push(one(&f.cta));
        }
    }
    let voice = say.iter().map(|x| strip_end(&tidy(x.trim())).to_owned()).filter(|x| !x.is_empty()).map(|x| format!("{x}。")).collect();
    AdCopy { voice, tagline: tidy(&one(&f.tagline)), points, dropped: vec![] }
}

pub fn read_copy(kind: CopyKind, v: &Value, f: &Facts) -> Result<AdCopy, String> {
    let facts = f.lines();
    let mut dropped = vec![];
    let mut ok = |t: &Value| -> String {
        let s = text_of(t);
        if s.is_empty() {
            return s;
        }
        let (text, hits) = tidy_words(&s);
        if !made_up(&s, &facts).is_empty() || hits.iter().any(|h| h != "最") {
            dropped.push(s);
            return String::new();
        }
        text
    };
    let lines: Vec<String> = v["voice"]
        .as_array()
        .into_iter()
        .flatten()
        .map(&mut ok)
        .filter(|s| !s.is_empty())
        .map(|s| if s.ends_with(['。', '！', '!', '？', '?', '；', ';', '…']) { s } else { format!("{s}。") })
        .collect();
    let voice = lines.concat();
    let total = voice.chars().count();
    if !(16..=400).contains(&total) {
        return Err("voice 太短或太长，或者编了没给的数字".into());
    }
    if kind == CopyKind::Promo {
        return Ok(AdCopy { voice, dropped, ..Default::default() });
    }
    let mut points = vec![];
    for p in v["points"].as_array().into_iter().flatten() {
        let t = ok(if p.is_string() { p } else { &p["title"] });
        let s = ok(&p["sub"]);
        if !t.is_empty() {
            points.push(if s.is_empty() { short(&t, 14) } else { format!("{}|{}", short(&t, 14), short(&s, 24)) });
        }
    }
    points.truncate(8);
    let tagline_ai = ok(&v["tagline"]);
    let own = plain_copy(kind, f);
    let tagline = if own.tagline.is_empty() { short(&tagline_ai, 20) } else { own.tagline };
    let points = if points.len() >= own.points.len().min(1) { points } else { own.points };
    Ok(AdCopy { voice, tagline, points, dropped })
}

pub async fn write_copy(client: &ChatClient, kind: CopyKind, f: &Facts, files: usize, cancel: &CancellationToken) -> Result<AdCopy, AiError> {
    ask_json(client, &copy_prompt(kind, f, files), &[], |v| read_copy(kind, v, f), cancel).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines() -> Vec<Line> {
        serde_json::from_value(json!([
            { "line": 1, "at": 0.4, "end": 3.1, "text": "大家好，我是小李。", "pause": 0.7 },
            { "line": 2, "at": 3.8, "end": 5.4, "text": "今天给大家介绍", "pause": 1.4 },
            { "line": 3, "at": 6.8, "end": 10.5, "text": "今天给大家介绍一下，怎么租车划算。", "pause": 0.6 },
            { "line": 4, "at": 14.8, "end": 19, "text": "我们的我们的车都是准新车，里程不超过2万公里。", "pause": 2.3 },
            { "line": 5, "at": 21.8, "end": 26, "text": "一天只要99块，不对，一天只要88块。", "pause": 0.5 },
            { "line": 6, "at": 36, "end": 40, "text": "喜欢的朋友点个关注", "pause": 0 }
        ]))
        .unwrap()
    }

    #[test]
    fn 剪辑单_对不上的扔掉_拿不准的另放_编的数字不要() {
        let ls = lines();
        let p = read_plan(&json!({
            "cuts": [{ "line": 2, "kind": "retake", "reason": "重说" }, { "line": 4, "quote": "我们的", "occurrence": 1, "kind": "stutter" },
                { "line": 99, "kind": "retake" }, { "line": 3, "quote": "没这句", "kind": "misspeak" }, { "line": 4, "quote": "我们的", "kind": "stutter" },
                { "line": 5, "quote": "一天只要99块，不对", "kind": "misspeak", "sure": false }, { "line": 1, "kind": "delete" }, { "line": 2, "toLine": 77, "kind": "retake" }],
            "title": "一天只要66块", "sub": "最划算的租车", "keywords": [{ "line": 5, "text": "一天88块" }, { "line": 5, "text": "押金全免" }, { "line": 50, "text": "没有" }], "chapters": "x"
        }), &ls).unwrap();
        assert_eq!(p.cuts.iter().map(|c| c.line).collect::<Vec<_>>(), [2, 4]);
        assert_eq!(p.unsure.iter().map(|c| c.line).collect::<Vec<_>>(), [4, 5]);
        assert_eq!(p.title, "");
        assert_eq!(p.sub, "更划算的租车");
        assert_eq!(p.keywords.iter().map(|k| k.text.as_str()).collect::<Vec<_>>(), ["一天88块"]);
        assert!(p.chapters.is_empty());
        assert!(read_plan(&json!({ "title": "x" }), &ls).is_err());
        let without2: Vec<Line> = ls.iter().filter(|l| l.line != 2).cloned().collect();
        assert_eq!(usable(&p.cuts, &without2).len(), 1);
        let changed: Vec<Line> = ls.iter().map(|l| if l.line == 4 { Line { text: "我们的车都是准新车".into(), ..l.clone() } } else { l.clone() }).collect();
        assert_eq!(usable(&p.cuts, &changed).len(), 1);
        assert!(usable(&p.cuts, &ls)[0].was.is_none());
    }

    #[test]
    fn 重点词章节按剪完的稿子算时间() {
        let after: Vec<Line> = serde_json::from_value(json!([
            { "line": 1, "at": 0.4, "end": 3, "text": "大家好" }, { "line": 3, "at": 4, "end": 8, "text": "一二三四" }, { "line": 6, "at": 22, "end": 26, "text": "再见" }
        ])).unwrap();
        let m = |line, text: &str, quote: Option<&str>| Mark { line, text: text.into(), quote: quote.map(Into::into) };
        let plan = Plan { keywords: vec![m(1, "头", None), m(2, "剪掉的", None), m(3, "中", Some("三四")), m(6, "尾", None)], chapters: vec![m(1, "开场", None), m(3, "正文", None)], ..Default::default() };
        let (k, c) = on_film(&plan, &after, 0.0);
        assert_eq!(k, vec![Placed { at: 6.0, text: "中".into() }, Placed { at: 22.0, text: "尾".into() }]);
        assert_eq!(c, vec![Placed { at: 0.0, text: "开场".into() }, Placed { at: 4.0, text: "正文".into() }]);
    }

    #[test]
    fn 文案_不许编_不许用禁用词() {
        let f: Facts = serde_json::from_value(json!({ "name": "周末租车", "points": ["准新车，里程2万公里以内", "取车十分钟"], "price": "398元/天", "brand": "云鑫" })).unwrap();
        let c = read_copy(CopyKind::Product, &json!({ "tagline": "说走就走", "points": [{ "title": "车况新", "sub": "两万公里以内" }, { "title": "免费送车", "sub": "" }, { "title": "全网第一", "sub": "" }],
            "voice": ["周末想出去玩，没车怎么办？", "来云鑫，398元一天开走", "销量突破10000单。", "只要299元！"] }), &f).unwrap();
        assert_eq!(c.points, ["车况新|两万公里以内"]);
        assert_eq!(c.voice, "周末想出去玩，没车怎么办？来云鑫，398元一天开走。");
        assert_eq!(c.tagline, "说走就走");
        assert!(read_copy(CopyKind::Product, &json!({ "voice": ["只要299元！"] }), &f).is_err());
        let p = copy_prompt(CopyKind::Product, &f, 3);
        assert!(p.contains("价格：398元/天") && p.contains("卖点：准新车，里程2万公里以内；取车十分钟"));
    }

    #[test]
    fn 没有ai时用原话() {
        let f: Facts = serde_json::from_value(json!({ "title": "元旦大促", "offers": "满300减50\n第二件半价", "now": "199", "deadline": "1月3日", "button": "快来抢！" })).unwrap();
        assert_eq!(plain_copy(CopyKind::Promo, &f).voice, "元旦大促。满300减50。第二件半价。现价199元。1月3日截止。快来抢。");
    }
}
