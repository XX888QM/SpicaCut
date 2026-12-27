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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn fake(answers: Vec<Value>) -> (Provider, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let got = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let g = got.clone();
        std::thread::spawn(move || {
            for answer in answers {
                let Ok((mut s, _)) = listener.accept() else { return };
                let mut buf = vec![0u8; 1 << 16];
                let mut n = 0;
                loop {
                    let k = s.read(&mut buf[n..]).unwrap_or(0);
                    n += k;
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    if let Some(i) = text.find("\r\n\r\n") {
                        let len = text[..i].to_lowercase().split("content-length:").nth(1)
                            .and_then(|r| r.trim().split_whitespace().next()?.parse::<usize>().ok()).unwrap_or(0);
                        if n >= i + 4 + len || k == 0 {
                            g.lock().unwrap().push(text[i + 4..].to_string());
                            break;
                        }
                    } else if k == 0 {
                        break;
                    }
                }
                let body = json!({ "choices": [{ "message": { "content": answer.to_string() }, "finish_reason": "stop" }] }).to_string();
                let _ = write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            }
        });
        (Provider::custom(url, "test-key", "fake-model"), got)
    }

    fn ask_for(avoid: &[&str]) -> CopyAsk {
        CopyAsk {
            subject: "周末自驾".into(),
            points: vec!["清晨出发".into(), "电话 13800138000".into()],
            brand: String::new(),
            category: Some(Category::Mobility),
            lang: Lang::Zh,
            avoid: avoid.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn copy_json(tag: &str) -> Value {
        let p = |n: &str| json!({ "caption": format!("{tag}{n}正文"), "tags": ["自驾", "周末"], "coverTitle": format!("{tag}{n}封面") });
        json!({ "titles": (1..=5).map(|i| format!("{tag}标题{i}")).collect::<Vec<_>>(),
            "platforms": { "douyin": p("抖"), "xiaohongshu": p("红"), "channels": p("号") } })
    }

    #[test]
    fn rewrite_gets_a_different_version_from_the_model_and_bad_answers_are_refused() {
        let (provider, got) = fake(vec![copy_json("甲"), copy_json("乙"), json!({ "titles": ["只有一个"] }), json!({ "titles": [] })]);
        let first = publish_copy(provider.clone(), ask_for(&[])).unwrap();
        let second = publish_copy(provider.clone(), ask_for(&["甲标题1"])).unwrap();
        assert_ne!(first, second);
        assert_eq!(second["platforms"]["douyin"]["coverTitle"], "乙抖封面");
        assert!(got.lock().unwrap()[1].contains("甲标题1"));
        assert_eq!(publish_copy(provider, ask_for(&[])).unwrap_err().code, "ai");
        assert!(publish_copy(fake(vec![]).0, CopyAsk { subject: " ".into(), ..ask_for(&[]) }).is_err());
    }

    #[test]
    fn filters_manual_titles_and_optional_fields_before_writing() {
        let (provider, got) = fake(vec![copy_json("新")]);
        let mut ask = ask_for(&["保留旧标题", "账号：fixture_user", "微信号", "private_handle", "账号标记 １３８·００１３·８０００"]);
        ask.brand = "Ｖ信：fixture_brand".into();
        ask.avoid.extend(["预约 153", "4321", "5678 号"].map(str::to_owned));
        ask.points.extend(["预约 １３０", "0123", "9876 欢迎新客"].map(str::to_owned));
        ask.points.extend(["whatsapp +86 138", "pwd: fixture_only", "Plate XXX-0000", "住在测试路88号"].map(str::to_owned));
        publish_copy(provider, ask).unwrap();
        let sent = &got.lock().unwrap()[0];
        assert!(sent.contains("清晨出发") && sent.contains("保留旧标题"));
        for private in ["fixture", "private_handle", "账号标记", "0013", "whatsapp", "XXX", "测试路", "153", "4321", "5678", "130", "0123", "9876"] {
            assert!(!sent.contains(private));
        }
        let err = publish_copy(fake(vec![]).0, CopyAsk { subject: "薇信: fixture_subject".into(), ..ask_for(&[]) }).unwrap_err();
        assert_eq!(err.code, "invalid");
    }

    #[test]
    fn separate_copy_fields_do_not_turn_a_year_and_a_headcount_into_a_phone() {
        let (provider, got) = fake(vec![copy_json("新")]);
        let ask = CopyAsk { subject: "相机 2026".into(), points: vec!["3人出行".into()], ..ask_for(&[]) };
        publish_copy(provider, ask).unwrap();
        let sent = &got.lock().unwrap()[0];
        assert!(sent.contains("相机 2026") && sent.contains("3人出行"));
    }

    #[test]
    fn typo_check_keeps_only_words_that_are_really_in_the_text_and_masks_long_numbers() {
        use yunxin_core::{Clip, CueContent, Track, TrackKind, SECOND};
        let mut p = Project::default();
        let mut t = Track::new("sub".into(), TrackKind::Caption);
        for (i, s) in ["租车押今多少", "电话 13800138000 欢迎来电"].iter().enumerate() {
            t.clips.push(Clip::new(format!("c{i}").into(), Source::Cue(CueContent { text: s.to_string(), ..Default::default() }), i as Us * SECOND, 0, SECOND));
        }
        p.tracks.push(t);
        let (provider, got) = fake(vec![json!({ "errors": [
            { "line": 0, "wrong": "押今", "right": "押金" },
            { "line": 1, "wrong": "编造的词", "right": "x" },
            { "line": 9, "wrong": "押今", "right": "押金" }] })]);
        let found = find_typos(provider, &p, CancellationToken::new()).unwrap();
        assert_eq!(found["errors"], json!([{ "at": 0, "wrong": "押今", "right": "押金" }]));
        let sent = got.lock().unwrap()[0].clone();
        assert!(sent.contains("租车押今多少") && !sent.contains("13800138000"));
        assert!(find_typos(fake(vec![]).0, &Project::default(), CancellationToken::new()).unwrap()["errors"].as_array().unwrap().is_empty());
    }

    const KEPT: &[&str] = &[
        "到手价只要12999元", "iPhone 16 128G 现货", "累计服务50000位车主", "账号注册就送券", "住在小区门口的街坊看过来",
        "支持微信支付", "日租 199 元起", "原价 12800 现价 9999", "2026-12-23 开业", "凭身份证免费入园", "抖音账号运营课", "住在山里的民宿",
        "2024 款", "密码8位以上更安全", "住在这里3年了",
        "取车地址在机场，7座商务车现车", "门店地址在曲江，5座7座都有现车",
    ];
    const BLOCKED: &[&str] = &[
        "电话 13812345678", "客服 029-8888 6666", "微信：yunxin_8899", "加V信 abc12345 领券", "QQ 123456789",
        "身份证 610102199001011234", "住在雁塔区科技路 8 号 2 单元", "密码 abc123", "口令 芝麻开门8899", "QQ 123456",
        "门锁密码123456", "验证码482913", "客户住在阳光小区3-2-501", "地址是示例市海棠区春风一路阳光城1幢", "加我抖音@sample888", "关注@星河租车",
    ];

    #[test]
    fn privacy_table_matches_the_interface() {
        let one = |s: &str| protected_lines(std::iter::once(&s.to_string())).remove(0);
        for s in KEPT {
            assert_eq!(one(s), s.nfkc().collect::<String>(), "{s}");
        }
        for s in BLOCKED {
            assert!(one(s).contains("***"), "{s}");
        }
    }

    #[test]
    fn a_price_in_the_subject_is_accepted_and_skipped_points_are_counted() {
        let (provider, got) = fake(vec![copy_json("新")]);
        let ask = CopyAsk {
            subject: "到手价只要12999元".into(),
            points: vec!["累计服务50000位车主".into(), "电话 13812345678".into(), "微信：yunxin_8899".into()],
            ..ask_for(&[])
        };
        assert_eq!(publish_copy(provider, ask).unwrap()["skipped"], 2);
        let sent = &got.lock().unwrap()[0];
        assert!(sent.contains("12999") && sent.contains("50000") && !sent.contains("yunxin_8899"));
        for (subject, kind) in [("密码 abc123", "口令"), ("电话 13812345678", "联系方式")] {
            let err = publish_copy(fake(vec![]).0, CopyAsk { subject: subject.into(), ..ask_for(&[]) }).unwrap_err();
            assert!(err.message.contains(kind), "{}", err.message);
        }
    }

    #[test]
    fn typo_check_reports_how_many_lines_were_not_checked() {
        use yunxin_core::{Clip, CueContent, Track, TrackKind, SECOND};
        let mut p = Project::default();
        let mut t = Track::new("sub".into(), TrackKind::Caption);
        for (i, s) in ["到手价只要12999元", "微信：yunxin_8899", "支持微信支付", "密码 abc123", "门锁密码123456"].iter().enumerate() {
            t.clips.push(Clip::new(format!("c{i}").into(), Source::Cue(CueContent { text: s.to_string(), ..Default::default() }), i as Us * SECOND, 0, SECOND));
        }
        p.tracks.push(t);
        let (provider, got) = fake(vec![json!({ "errors": [] })]);
        assert_eq!(find_typos(provider, &p, CancellationToken::new()).unwrap()["skipped"], 3);
        assert!(!got.lock().unwrap()[0].contains("123456"));
    }
}

#[cfg(test)]
mod props_shell_jobs {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};
    use yunxin_core::{Clip, CueContent, Track, TrackKind, SECOND};

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
        fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
            &v[self.below(v.len() as u64) as usize]
        }
    }

    fn model(answers: Vec<Value>) -> (Provider, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        std::thread::spawn(move || {
            for answer in answers {
                let Ok((mut s, _)) = listener.accept() else { return };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                let body = loop {
                    let k = s.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..k]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(i) = text.find("\r\n\r\n") {
                        let len = text[..i].to_lowercase().split("content-length:").nth(1)
                            .and_then(|r| r.split_whitespace().next()?.parse::<usize>().ok()).unwrap_or(0);
                        if buf.len() >= i + 4 + len || k == 0 {
                            break buf[i + 4..].to_vec();
                        }
                    } else if k == 0 {
                        break Vec::new();
                    }
                };
                let v: Value = serde_json::from_slice(&body).unwrap_or_default();
                let said: String = v["messages"].as_array().into_iter().flatten().filter_map(|m| m["content"].as_str()).collect();
                g.lock().unwrap().push(said);
                let reply = json!({ "choices": [{ "message": { "content": answer.to_string() }, "finish_reason": "stop" }] }).to_string();
                let _ = write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len());
            }
        });
        (Provider::custom(url, "test-key", "fake-model"), got)
    }

    fn captions(lines: &[String]) -> Project {
        let mut p = Project::default();
        let mut t = Track::new("sub".into(), TrackKind::Caption);
        for (i, s) in lines.iter().enumerate() {
            t.clips.push(Clip::new(format!("c{i}").into(), Source::Cue(CueContent { text: s.clone(), ..Default::default() }), i as Us * SECOND, 0, SECOND));
        }
        p.tracks.push(t);
        p
    }

    #[test]
    fn typos_require_visible_original_words_in_the_sent_range() {
        let (provider, got) = model(vec![json!({ "errors": [
            {"line": 0, "wrong": "押今", "right": "押金"},
            {"line": 0, "wrong": "0013", "right": "0000"},
            {"line": 0, "wrong": "押今", "right": "***"},
            {"line": 1, "wrong": "fixture", "right": "x"},
            {"line": 2, "wrong": "天汽", "right": "天气"},
            {"line": 3, "wrong": "旧词", "right": "新词"}
        ] })]);
        let p = captions(&[
            "押今 电话 １３８\u{200b}-0013 · 8000".into(), "pwd: fixture".into(), "天汽良好".into(),
            format!("{}旧词", "文".repeat(200)), "微信号：".into(), "hidden_owner".into()
        ]);
        let errors = find_typos(provider, &p, CancellationToken::new()).unwrap();
        assert_eq!(errors["errors"], json!([
            {"at": 0, "wrong": "押今", "right": "押金"},
            {"at": 2 * SECOND, "wrong": "天汽", "right": "天气"}
        ]));
        let sent = &got.lock().unwrap()[0];
        assert!(sent.contains("押今") && sent.contains("天汽"));
        for private in ["138", "0013", "8000", "fixture", "旧词", "hidden_owner"] {
            assert!(!sent.contains(private));
        }
    }

    #[test]
    fn split_numbers_across_captions_stay_local_without_changing_line_numbers() {
        let (provider, got) = model(vec![json!({ "errors": [
            {"line": 0, "wrong": "押今", "right": "押金"},
            {"line": 1, "wrong": "0013", "right": "0000"},
            {"line": 2, "wrong": "光林", "right": "光临"}
        ] })]);
        let p = captions(&["押今 电话 138".into(), "0013".into(), "8000 欢迎光林".into()]);
        let errors = find_typos(provider, &p, CancellationToken::new()).unwrap();
        let sent = &got.lock().unwrap()[0];
        assert!(!sent.contains("138") && !sent.contains("0013") && !sent.contains("8000"));
        assert_eq!(errors["errors"], json!([
            {"at": 0, "wrong": "押今", "right": "押金"},
            {"at": 2 * SECOND, "wrong": "光林", "right": "光临"}
        ]));
    }

    #[test]
    fn preflight_stop_aborts_the_model_request_and_allows_a_new_run() {
        use crate::preflight::{cancel, with_typo_cancel};
        use std::sync::mpsc;
        use std::time::Duration;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let provider = Provider::custom(format!("http://{}", listener.local_addr().unwrap()), "test-key", "fake-model");
        let (ready, recv) = mpsc::channel();
        let (done, result) = mpsc::channel();
        let limit = Duration::from_secs(5);
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(limit)).unwrap();
            socket.read_exact(&mut [0u8; 1]).unwrap();
            ready.send(socket).unwrap();
        });
        std::thread::spawn(move || {
            let response = with_typo_cancel(Some("waiting_text"), |token| {
                find_typos(provider, &captions(&["文字".into()]), token)
            });
            done.send(response).unwrap();
        });
        let _socket = recv.recv_timeout(limit).unwrap();
        cancel("other_run");
        assert_eq!(with_typo_cancel(Some("waiting_text"), |_| Ok(())).unwrap_err().code, "busy");
        cancel("waiting_text");
        assert_eq!(result.recv_timeout(limit).unwrap().unwrap_err().code, "cancelled");
        assert_eq!(with_typo_cancel(Some("other_run"), |_| Ok(())).unwrap_err().code, "cancelled");
        let (provider, _) = model(vec![json!({ "errors": [] })]);
        let retried = with_typo_cancel(Some("retry_text"), |token| find_typos(provider, &captions(&["文字".into()]), token));
        assert_eq!(retried.unwrap()["errors"], json!([]));
    }

    #[test]
    fn copy_answers_are_only_taken_when_complete() {
        let mut r = Rng(0xC0C0_0001);
        let mut taken = 0;
        for case in 0..3000 {
            let title = |r: &mut Rng| -> Value {
                match r.below(10) {
                    0 => json!(""),
                    1 => json!("   "),
                    2 => json!("长".repeat(61)),
                    3 => json!(7),
                    4 => json!(format!("  标题{}  ", r.below(99))),
                    _ => json!(format!("标题{}", r.below(99))),
                }
            };
            let titles: Vec<Value> = (0..r.below(11)).map(|_| title(&mut r)).collect();
            let mut v = json!({ "titles": titles, "platforms": {} });
            for key in ["douyin", "xiaohongshu", "channels"] {
                if r.below(30) == 0 {
                    continue;
                }
                let caption = *r.pick(&["正文", "正文", "正文", "正文", "正文", "", "  ", "x"]);
                let caption = if r.below(20) == 0 { "字".repeat(1501) } else { caption.to_string() };
                let cover = if r.below(20) == 0 { "封".repeat(31) } else { (*r.pick(&["封面", "封面", "封面", "", "封面标题", "封面标题"])).to_string() };
                let tags = if r.below(2) == 0 { json!(["自驾", 3, "周末"]) } else { json!("自驾 周末") };
                v["platforms"][key] = json!({ "caption": caption, "tags": tags, "coverTitle": cover });
            }
            let Ok(out) = read_copy(&v) else { continue };
            taken += 1;
            let want: Vec<String> = titles.iter().filter_map(|t| t.as_str()).map(str::trim)
                .filter(|t| !t.is_empty() && t.chars().count() <= 60).take(5).map(str::to_string).collect();
            assert_eq!(out["titles"], json!(want), "种子 {case}：{v}");
            assert_eq!(want.len(), 5, "种子 {case}");
            for key in ["douyin", "xiaohongshu", "channels"] {
                let p = &out["platforms"][key];
                let (c, t) = (p["caption"].as_str().unwrap(), p["coverTitle"].as_str().unwrap());
                assert!(!c.trim().is_empty() && c.chars().count() <= 1500 && !t.trim().is_empty() && t.chars().count() <= 30, "种子 {case}：{p}");
                assert!(p["tags"].as_array().unwrap().iter().all(Value::is_string), "种子 {case}");
            }
        }
        assert!(taken > 50, "{taken}");
    }

    fn phone_line(r: &mut Rng, style: u64) -> (String, String) {
        let digits: String = std::iter::once('1').chain(std::iter::once(*r.pick(&['3', '5', '7', '8', '9']))).chain((0..9).map(|_| (b'0' + r.below(10) as u8) as char)).collect();
        let shown = match style {
            0 => digits.clone(),
            1 => digits.chars().map(|c| char::from_u32(c as u32 - '0' as u32 + '０' as u32).unwrap()).collect(),
            s => {
                let sep = [" ", "-", "."][(s - 2) as usize];
                format!("{}{sep}{}{sep}{}", &digits[..3], &digits[3..7], &digits[7..])
            }
        };
        (format!("{}{shown}{}", r.pick(&["电话", "预约 ", "微信同号："]), r.pick(&["", "欢迎来电", "。"])), digits)
    }

    fn leaked(sent: &str, digits: &str) -> bool {
        let fold: String = sent.chars().filter(|c| !matches!(c, ' ' | '-' | '.')).map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap(),
            c => c,
        }).collect();
        fold.contains(digits)
    }

    #[test]
    fn contiguous_phone_numbers_never_leave_the_computer() {
        let mut r = Rng(0xC0C0_0002);
        for case in 0..40 {
            let (line, digits) = phone_line(&mut r, case % 2);
            let (provider, got) = model(vec![json!({ "errors": [] })]);
            find_typos(provider, &captions(&[line.clone()]), CancellationToken::new()).unwrap();
            let sent = got.lock().unwrap()[0].clone();
            assert!(!leaked(&sent, &digits), "种子 {case}：{line:?} 发出去了完整号码");
        }
    }

    #[test]
    fn separated_phone_numbers_never_leave_the_computer() {
        let mut r = Rng(0xC0C0_0003);
        for case in 0..30 {
            let (line, digits) = phone_line(&mut r, 2 + case % 3);
            let (provider, got) = model(vec![json!({ "errors": [] })]);
            find_typos(provider, &captions(&[line.clone()]), CancellationToken::new()).unwrap();
            let sent = got.lock().unwrap()[0].clone();
            assert!(!leaked(&sent, &digits), "种子 {case}：{line:?} 发出去了完整号码");
        }
    }

    #[test]
    fn typos_are_kept_only_when_really_in_that_line() {
        let mut r = Rng(0xC0C0_0004);
        let pool = ["租车押今多少", "今天天汽很好", "欢迎光林", "车况良好", "价格实会"];
        for case in 0..60 {
            let lines: Vec<String> = (0..1 + r.below(4)).map(|_| (*r.pick(&pool)).to_string()).collect();
            let words = ["押今", "天汽", "光林", "实会", "不存在", "", "车况"];
            let errors: Vec<Value> = (0..r.below(6))
                .map(|_| {
                    let w = *r.pick(&words);
                    let right = if r.below(5) == 0 { w.to_string() } else { "改".into() };
                    json!({ "line": r.below(lines.len() as u64 + 2), "wrong": w, "right": right })
                })
                .collect();
            let (provider, _) = model(vec![json!({ "errors": errors })]);
            let got = find_typos(provider, &captions(&lines), CancellationToken::new()).unwrap();
            let want: Vec<Value> = errors.iter().filter_map(|e| {
                let (i, w, right) = (e["line"].as_u64()? as usize, e["wrong"].as_str()?, e["right"].as_str()?);
                (lines.get(i)?.contains(w) && !w.is_empty() && w != right).then(|| json!({ "at": i as i64 * SECOND, "wrong": w, "right": right }))
            }).collect();
            assert_eq!(got["errors"], json!(want), "种子 {case}：{lines:?} {errors:?}");
        }
    }

    #[test]
    fn typos_on_masked_lines_are_in_the_original_text() {
        let line = "电话 13800138000".to_string();
        for wrong in ["***", "话 *", "** "] {
            let (provider, _) = model(vec![json!({ "errors": [{ "line": 0, "wrong": wrong, "right": "x" }] })]);
            let got = find_typos(provider, &captions(&[line.clone()]), CancellationToken::new()).unwrap();
            for e in got["errors"].as_array().unwrap() {
                assert!(line.contains(e["wrong"].as_str().unwrap()), "回给界面的错词 {:?} 原文 {line:?} 里没有", e["wrong"]);
            }
        }
    }
}
