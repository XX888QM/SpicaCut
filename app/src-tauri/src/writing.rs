use crate::error::{CmdError, Res};
use crate::App;
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
use yunxin_ai::{brain::ask_json, CancellationToken, ChatClient, ClientOptions, Provider};
use yunxin_core::{Project, Source, Us};

fn ask<T: Send + 'static>(
    provider: Provider,
    prompt: String,
    cancel: CancellationToken,
    check: impl Fn(&Value) -> Result<T, String> + Send + 'static,
) -> Res<T> {
    let client = ChatClient::new(provider, ClientOptions { max_retries: 1, ..Default::default() });
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err("已停止检查".to_string()),
                response = tokio::time::timeout(
                    std::time::Duration::from_secs(90),
                    ask_json(&client, &prompt, &[], check, &cancel),
                ) => response.map_err(|_| "AI 等了 90 秒没回话，看看网络或换个型号".to_string())?.map_err(|e| e.message),
            }
        })
    })
    .join()
    .unwrap_or_else(|_| Err("AI 出错了，再试一次".into()))
    .map_err(|m| CmdError::new("ai", m))
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Zh,
    En,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    General,
    Mobility,
    Food,
    Tutorial,
    Product,
    Service,
    Lifestyle,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyAsk {
    pub subject: String,
    #[serde(default)]
    pub points: Vec<String>,
    #[serde(default)]
    pub brand: String,
    #[serde(default)]
    pub category: Option<Category>,
    pub lang: Lang,
    #[serde(default)]
    pub avoid: Vec<String>,
}

fn text_of(v: &Value, max: usize) -> Option<String> {
    let s = v.as_str()?.trim();
    (!s.is_empty() && s.chars().count() <= max).then(|| s.to_owned())
}

fn read_copy(v: &Value) -> Result<Value, String> {
    let titles: Vec<String> = v["titles"].as_array().into_iter().flatten().filter_map(|t| text_of(t, 60)).collect();
    if titles.len() < 5 {
        return Err("titles 要 5 个 60 字以内的标题".into());
    }
    let mut out = json!({ "titles": &titles[..5] });
    for key in ["douyin", "xiaohongshu", "channels"] {
        let p = &v["platforms"][key];
        let caption = text_of(&p["caption"], 1500).ok_or(format!("platforms.{key}.caption 缺了或超过 1500 字"))?;
        let tags: Vec<&str> = match &p["tags"] {
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            Value::String(s) => s.split_whitespace().collect(),
            _ => vec![],
        };
        let cover = text_of(&p["coverTitle"], 30).ok_or(format!("platforms.{key}.coverTitle 缺了或超过 30 字"))?;
        out["platforms"][key] = json!({ "caption": caption, "tags": tags, "coverTitle": cover });
    }
    Ok(out)
}

fn copy_prompt(a: &CopyAsk) -> String {
    let lang = if a.lang == Lang::En { "English" } else { "简体中文" };
    let mut s = format!(
        "为一条短视频写发布文案，语言：{lang}。主题：{}。\n",
        a.subject.trim()
    );
    if let Some(c) = a.category {
        let name = ["通用", "汽车出行", "美食餐饮", "教程技巧", "产品体验", "服务介绍", "生活记录"][c as usize];
        s += &format!("内容品类：{name}。\n");
    }
    if !a.brand.is_empty() {
        s += &format!("品牌名：{}。\n", a.brand);
    }
    if !a.points.is_empty() {
        s += "视频里说到的要点（只能用这些事实，不要编造价格、电话、地址、优惠）：\n";
        for p in a.points.iter().take(30) {
            s += &format!("- {}\n", p.chars().take(180).collect::<String>());
        }
    }
    if !a.avoid.is_empty() {
        s += &format!("上一版标题是：{}。这次的标题和写法要明显不同。\n", a.avoid.join(" / "));
    }
    s += "只回答一个 JSON：{\"titles\":[5 个不同角度的标题，每个 60 字以内],\
\"platforms\":{\"douyin\":{\"caption\":正文,\"tags\":[话题词，不带#，最多 6 个],\"coverTitle\":封面标题 30 字以内},\
\"xiaohongshu\":{同上},\"channels\":{同上}}}。三个平台的口吻各不相同：抖音短促有钩子，小红书分点、亲切，视频号稳重。";
    s
}

pub fn publish_copy(provider: Provider, mut ask_for: CopyAsk) -> Res<Value> {
    let clean = |fields: &[String]| protected_lines(fields.iter()).into_iter().filter(|s| !s.contains("***"));
    let single = |s: &String| clean(std::slice::from_ref(s)).next();
    ask_for.subject = single(&ask_for.subject).ok_or_else(|| CmdError::invalid(subject_problem(&ask_for.subject)))?;
    let filled = |fields: &[String]| fields.iter().filter(|s| !s.trim().is_empty()).count();
    let given = filled(&ask_for.points) + filled(std::slice::from_ref(&ask_for.brand));
    ask_for.brand = single(&ask_for.brand).unwrap_or_default();
    ask_for.points = clean(&ask_for.points).collect();
    ask_for.avoid = clean(&ask_for.avoid).collect();
    let skipped = given - ask_for.points.len() - usize::from(!ask_for.brand.is_empty());
    let mut out = ask(provider, copy_prompt(&ask_for), CancellationToken::new(), read_copy)?;
    out["skipped"] = json!(skipped);
    Ok(out)
}

fn subject_problem(subject: &str) -> &'static str {
    if subject.trim().is_empty() {
        "先填主题或要点"
    } else if crate::brand::SECRET.is_match(&subject.nfkc().collect::<String>()) {
        "主题里有密码或口令，删掉后再生成"
    } else {
        "主题里有联系方式，删掉后再生成"
    }
}

fn protected_lines<'a>(lines: impl Iterator<Item = &'a String>) -> Vec<String> {
    static LONG_DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d(?:[\s().·・•\p{Pd}]*\d){6,}").unwrap());
    static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:19|20)\d\d[-./](?:1[0-2]|0?[1-9])[-./](?:3[01]|[12]\d|0?[1-9])").unwrap());
    static INVISIBLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Cf}").unwrap());
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(concat!(
        r"(?i)(?:(?:微|薇|v)\s*信(?:号|ID)?|微x|加v|QQ\s*号?|[账帐]号|电话|手机号?|联系方式|邮箱|电邮|住址|地址|住在|车牌(?:号(?:码)?)?|身份证(?:号(?:码)?)?|银行卡号|联系人|订单号)\s*(?:[:=是为]\s*)?$",
        r"|(?-u:\b)(?:wechat(?: id)?|wx|vx|whatsapp|telegram|qq|phone(?: number)?|mobile|e-?mail|contact details|address|plate)\s*(?:[:=]|is)?$",
    )).unwrap());
    static PRIVATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(concat!(
        r"(?i)(?:https?://|www\.|(?-u:\b)(?:t\.me|wa\.me)/)\S+",
        r"|(?:^|[^\p{L}\p{N}_])(?:~/|[a-z]:[\\/]|\\\\|/[^/\s]+/)\S+",
        r"|[\p{L}\p{N}._%+-]+@[\p{L}\p{N}.-]+\.\p{L}{2,}|(?:^|[^A-Za-z0-9])@[\p{L}\p{N}._-]+",
        r"|(?-u:\b)(?:(?:wechat|wx|vx|whatsapp|telegram|signal|instagram|discord|qq)(?:\s+(?:id|handle|username))?\s*(?:[:=]|is\s|@|[a-z0-9_.-]+$)|(?:phone|mobile|e-?mail|contact|address|home address|license plate|order number|passport number|account number|card number)\s*(?:[:=]|is\s))",
        r"|(?-u:\b)(?:wechat|wx|vx|whatsapp|telegram|signal|instagram|discord|qq)\s+(?:(?:id|handle|username)(?:\s*[.:=]\s*|\s+)\S|\+?\d)|(?-u:\b)plate[:=\s]+[a-z0-9-]*\d|(?-u:\b)\w+\s+at\s+[\w-]+\s+dot\s+\w+",
        r"|(?:(?:微|薇|v)\s*信(?:号|ID)?|微x|加v|vx|wx|QQ\s*号?|[账帐]号|电话|手机号?|联系方式|邮箱|电邮|住址|详细地址|地址|住在|车牌(?:号(?:码)?)?|身份证(?:号(?:码)?)?|银行卡号|联系人|订单号|门牌号)\s*[:=]\s*\S",
        r"|(?:(?:微|薇|v)\s*信(?:号|ID)?|微x|加v|(?-u:\b)vx|(?-u:\b)wx|QQ\s*号?|[账帐]号|联系方式|邮箱|电邮|联系人|身份证(?:号(?:码)?)?|银行卡号|订单号|车牌(?:号(?:码)?)?)[^\n]{0,12}?[a-z0-9_-]{5,}",
        r"|(?:住在|住址|详细地址|地址|门牌号)[^\n。!?;]{0,30}?\d+(?:\s*(?:号|栋|幢|弄|户|单元|室|楼)|\p{Pd}\d)",
        r"|[京津沪渝冀豫云辽黑湘皖鲁新苏浙赣鄂桂甘晋蒙陕吉闽贵粤青藏川宁琼]\s*[a-z][\s·・•.-]*(?:[a-z0-9]{5,6}|[a-z0-9]{4}[挂学警港澳领使])(?:[^a-z0-9]|$)",
        r"|[零〇一幺二两三四五六七八九][\s.·-]*(?:[零〇一幺二两三四五六七八九][\s.·-]*){6,}",
    )).unwrap());
    let originals = lines
        .map(|s| INVISIBLE.replace_all(&s.trim().nfkc().collect::<String>().replace(['\r', '\n'], " "), "").into_owned())
        .collect::<Vec<_>>();
    let joined = originals.join("\n");
    let masked = LONG_DIGITS.replace_all(&joined, |run: &regex::Captures<'_>| {
        if DATE.replace_all(&run[0], "").chars().filter(|c| c.is_numeric()).count() < 7 {
            run[0].to_owned()
        } else {
            run[0].split('\n').map(|_| "***").collect::<Vec<_>>().join("\n")
        }
    });
    let masked: Vec<&str> = masked.split('\n').collect();
    let secret = |s: &str| crate::brand::SECRET.is_match(s);
    let private = |s: &str| secret(s) || PRIVATE.is_match(s);
    let mut blocked: Vec<bool> = originals.iter().zip(&masked).map(|(o, m)| o.is_empty() || secret(o) || PRIVATE.is_match(m)).collect();
    for i in 1..originals.len() {
        let (a, b) = (&originals[i - 1], &originals[i]);
        let lead = masked[i - 1].trim_end_matches(['.', '!', '?', '。']).trim_end();
        let split_secret = !secret(a) && !secret(b) && secret(&format!("{a} {b}"));
        if split_secret || (LEAD.is_match(lead) && private(&format!("{lead} {}", masked[i]))) {
            blocked[i - 1] = true;
            blocked[i] = true;
        }
    }
    masked.iter().zip(blocked).map(|(m, hit)| if hit { "***".into() } else { (*m).to_owned() }).collect()
}

fn lines_of(p: &Project) -> Vec<(Us, String)> {
    let mut v = vec![];
    for t in p.tracks.iter().filter(|t| !t.hidden && !t.id.0.starts_with("yx-brand-") && t.id.0 != "shop") {
        for c in t.clips.iter().filter(|c| !c.disabled) {
            let texts: Vec<&str> = match &c.source {
                Source::Text(x) => vec![x.text.as_str()],
                Source::Cue(q) => [Some(q.text.as_str()), q.second.as_deref()].into_iter().flatten().collect(),
                _ => continue,
            };
            for s in texts.into_iter().filter(|s| !s.trim().is_empty()) {
                v.push((c.start, s.to_owned()));
            }
        }
    }
    v.sort_by_key(|(at, _)| *at);
    v.truncate(300);
    v
}

pub fn find_typos(provider: Provider, p: &Project, cancel: CancellationToken) -> Res<Value> {
    let lines = lines_of(p);
    if lines.is_empty() {
        return Ok(json!({ "errors": [], "skipped": 0 }));
    }
    let sent: Vec<String> = protected_lines(lines.iter().map(|(_, s)| s))
        .into_iter().map(|s| s.chars().take(200).collect()).collect();
    let skipped = sent.iter().filter(|s| *s == "***").count();
    let mut prompt = String::from(
        "下面是视频字幕或标题，每行前面是行号。只找明显的错别字、同音错字、多字漏字，\
不要改风格、标点、口语或人名店名。没有就回 {\"errors\":[]}。\n只回答 JSON：\
{\"errors\":[{\"line\":行号,\"wrong\":原文里出现的错词,\"right\":正确写法}]}\n\n",
    );
    for (i, s) in sent.iter().enumerate() {
        prompt += &format!("{i}: {s}\n");
    }
    let errors = ask(provider, prompt, cancel, move |v| {
        let list = v["errors"].as_array().ok_or("errors 要是数组")?;
        let mut ok = vec![];
        for e in list {
            let (Some(line), Some(wrong), Some(right)) = (e["line"].as_u64(), e["wrong"].as_str(), e["right"].as_str()) else {
                continue;
            };
            let Some((at, original)) = lines.get(line as usize) else { continue };
            if !wrong.trim().is_empty() && wrong != right && !wrong.contains('*') && !right.contains("***")
                && original.contains(wrong) && sent[line as usize].contains(wrong) {
                ok.push(json!({ "at": at, "wrong": wrong, "right": right }));
            }
        }
        Ok(ok)
    })?;
    Ok(json!({ "errors": errors, "skipped": skipped }))
}

pub fn provider(app: &App) -> Res<Provider> {
    app.chats.provider()
}
