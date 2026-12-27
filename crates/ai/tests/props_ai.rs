
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};
use yunxin_ai::agent::{default_film_text, film_strings, PRICE_KEYS};
use yunxin_ai::facts::{from_cn, invented_facts, invented_price, made_up, tidy_words};
use yunxin_ai::tts::*;
use yunxin_ai::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
}
fn rng(seed: u64) -> Rng {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for _ in 0..4 {
        r.next();
    }
    r
}

const BITS: [&str; 14] = ["你好", "价格", "398元", "a", "b c", "\n", "\"", "\\", "😀", "é", "{}", "，", "", " "];
fn words(r: &mut Rng, max: i64) -> String {
    (0..r.range(0, max)).map(|_| *r.pick(&BITS)).collect()
}
fn digits(r: &mut Rng, n: usize) -> String {
    (0..n).map(|_| char::from(b'0' + r.range(0, 9) as u8)).collect()
}


#[test]
fn facts_the_user_gave_are_never_flagged_whatever_the_pick_and_order() {
    let toks = [
        "398元", "¥199", "一百九十九元", "299块", "8折", "13912345678", "138-0000-1111", "400-123-4567", "021-12345678", "12月20日", "2026-12-11", "周五", "3号", "星期六", "星河租车", "取车十分钟", "第3段", "三天", "买一送一", "质保三年", "手工现做",
    ];
    for seed in 1..=4000u64 {
        let mut r = rng(seed);
        let source: Vec<&str> = (0..r.range(1, 10)).map(|_| *r.pick(&toks)).collect();
        let text: Vec<&str> = (0..r.range(1, 6)).map(|_| *r.pick(&source)).collect();
        let (s, t) = (source.join("，"), text.join("，"));
        assert_eq!(invented_facts(&t, &s), Vec::<String>::new(), "seed {seed}: 来源={s:?} 文字={t:?}");
        assert_eq!(invented_price(&t, &s), Vec::<String>::new(), "seed {seed}: 来源={s:?} 文字={t:?}");
        assert_eq!(made_up(&t, &s), Vec::<String>::new(), "seed {seed}: 来源={s:?} 文字={t:?}");
    }
}

#[test]
fn another_spelling_of_a_given_fact_is_not_flagged() {
    let groups: [&[&str]; 11] = [
        &["3号开业", "3日开业", "三号开业", "三日开业"],
        &["12月", "十二月"],
        &["周六见", "星期六见", "礼拜六见"],
        &["周日见", "周天见", "星期日见", "星期天见", "礼拜天见"],
        &["电话13800001111", "电话138-0000-1111", "电话138 0000 1111", "电话 13800001111", "电话138　0000　1111"],
        &["电话（010）00000000", "电话010-00000000", "电话(010) 00000000", "电话010　0000　0000", "电话01000000000"],
        &["电话（0571）　0000000", "电话0571-0000000", "电话(0571)000-0000"],
        &["一天398元", "一天398块", "一天三百九十八元", "一天398 元"],
        &["满300减50", "满三百减五十"],
        &["2026年", "二零二六年"],
        &["8折", "八折"],
    ];
    for g in groups {
        for a in g {
            for b in g {
                let got = invented_facts(b, a);
                assert!(got.is_empty(), "来源写「{a}」、文字写「{b}」被当成编的：{got:?}");
            }
        }
    }
}

#[test]
fn numeric_dates_with_different_separators_are_the_same_date() {
    assert_eq!(invented_facts("2026/12/12开业", "2026-12-11开业"), ["2026/12/12"]);
    for sep_a in ["-", "/", "."] {
        for sep_b in ["-", "/", "."] {
            let (a, b) = (format!("2026{sep_a}12{sep_a}11开业"), format!("2026{sep_b}12{sep_b}11开业"));
            let got = invented_facts(&b, &a);
            assert!(got.is_empty(), "来源写「{a}」、文字写「{b}」被当成编的：{got:?}");
        }
    }
}

#[test]
fn a_price_nobody_gave_is_always_caught_in_every_spelling() {
    for seed in 1..=4000u64 {
        let mut r = rng(seed ^ 0x11);
        let given = r.range(1, 9999) as u64;
        let n = loop {
            let c = r.range(1, 99_999) as u64;
            if c != given && c != given * 10 {
                break c;
            }
        };
        let source = format!("老板说：现价{given}元，电话没给");
        for t in [format!("只要{n}元"), format!("¥{n}"), format!("只要{}元", to_cn(n)), format!("{n}块")] {
            assert_eq!(invented_facts(&t, &source).len(), 1, "seed {seed}: 来源={source:?} 文字={t:?}");
            assert_eq!(invented_price(&t, &source), vec![n.to_string()], "seed {seed}: 来源={source:?} 文字={t:?}");
        }
    }
}

#[test]
fn every_spelling_of_the_same_price_counts_as_given() {
    for n in 1..=8_000u64 {
        let spellings = [n.to_string(), format!("{n}元"), format!("¥{n}"), format!("{}元", to_cn(n))];
        for src in &spellings {
            let source = format!("现价{src}");
            for t in &spellings {
                assert_eq!(invented_price(t, &source), Vec::<String>::new(), "n={n}: 来源 {source:?} 文字 {t:?}");
            }
        }
    }
}

#[test]
fn from_cn_reads_back_whatever_to_cn_writes() {
    for n in 0..=200_000u64 {
        assert_eq!(from_cn(&to_cn(n)), Some(n as f64), "n={n} 写成 {:?}", to_cn(n));
    }
    for seed in 1..=40_000u64 {
        let mut r = rng(seed);
        let n = (r.next() % 1_000_000_000_000) as u64;
        assert_eq!(from_cn(&to_cn(n)), Some(n as f64), "seed {seed} n={n} 写成 {:?}", to_cn(n));
    }
}

#[test]
fn from_cn_handles_yi_followed_by_wan() {
    assert_eq!(from_cn("一亿二千万"), Some(120_000_000.0));
    for seed in 1..=2000u64 {
        let mut r = rng(seed ^ 0x2);
        let (a, b) = (r.range(1, 9999) as u64, r.range(1, 9999) as u64);
        let s = format!("{}亿{}万", to_cn(a), to_cn(b));
        assert_eq!(from_cn(&s), Some((a * 100_000_000 + b * 10_000) as f64), "seed {seed}: {s}");
    }
}

#[test]
fn a_phone_made_by_gluing_unrelated_numbers_is_still_invented() {
    assert_eq!(invented_facts("电话（010）00000001", "电话(010)00000000"), ["（010）00000001"]);
    assert_eq!(invented_facts("电话(010)　00000000", "价格010，编号00000000"), ["(010)　00000000"]);
    for source in ["价格138　数量0000　编号1111", "138\n0000\n1111"] {
        assert_eq!(invented_facts("电话138　0000　1111", source), ["138　0000　1111"]);
    }
    for seed in 1..=2000u64 {
        let mut r = rng(seed ^ 0x3);
        let phone = format!("1{}{}", r.range(3, 9), digits(&mut r, 9));
        let (c1, c2) = (r.range(1, 9) as usize, r.range(1, 9) as usize);
        let (c1, c2) = (c1.min(c2), c1.max(c2) + 1);
        let (a, b, c) = (&phone[..c1 + 1], &phone[c1 + 1..c2 + 1], &phone[c2 + 1..]);
        if b.is_empty() || c.is_empty() {
            continue;
        }
        let source = format!("价格{a}，数量{b}，编号{c}");
        let got = invented_facts(&format!("电话{phone}"), &source);
        assert_eq!(got, vec![phone.clone()], "seed {seed}: 来源={source:?}");
    }
}

#[test]
fn banned_word_cleanup_leaves_no_banned_word() {
    let vocab = ["顶级", "第一", "全网最低", "100%", "百分百", "最近", "最多", "国家级", "绝对", "唯一", "永久", "独一无二", "第一家", "第一个", "价格", "，", "。", " ", "  ", "优质", "终身", "最好", "全国第一", "首选", "万能", "极致", "星河租车", "取车快", "\n"];
    let banned = ["顶级", "国家级", "绝对", "唯一", "永久", "百分百", "百分之百", "100%", "独一无二", "终身", "万能", "极致", "首选", "全网最", "顶尖", "至尊"];
    for seed in 1..=6000u64 {
        let mut r = rng(seed ^ 0x4);
        let text: String = (0..r.range(0, 10)).map(|_| *r.pick(&vocab)).collect();
        let (once, hits) = tidy_words(&text);
        for b in banned {
            assert!(!once.contains(b), "seed {seed}: 换完还有「{b}」。原文 {text:?} → {once:?}");
        }
        let cs: Vec<char> = once.chars().collect();
        for (i, c) in cs.iter().enumerate() {
            if *c == '最' {
                assert!(cs.get(i + 1).is_some_and(|n| "近后多少晚早终初".contains(*n)), "seed {seed}: 留下了夸大的「最」。原文 {text:?} → {once:?}");
            }
        }
        assert!(!once.contains("  ") && once == once.trim(), "seed {seed}: 空白没整理 {once:?}");
        if hits.is_empty() {
            let squeeze = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
            assert_eq!(squeeze(&once), squeeze(&text), "seed {seed}: 没换任何词，字却变了。原文 {text:?} → {once:?}");
        }
    }
}

#[test]
fn banned_word_cleanup_is_idempotent() {
    assert_eq!(tidy_words("我们是第一 ").0, tidy_words(&tidy_words("我们是第一 ").0).0);
    let vocab = ["顶级", "第一", "全网最低", "100%", "百分百", "最近", "最多", "国家级", "绝对", "唯一", "永久", "独一无二", "第一家", "第一个", "价格", "，", "。", " ", "  ", "优质", "终身", "最好", "全国第一", "首选", "万能", "极致", "星河租车", "取车快", "\n"];
    for seed in 1..=6000u64 {
        let mut r = rng(seed ^ 0x4);
        let text: String = (0..r.range(0, 10)).map(|_| *r.pick(&vocab)).collect();
        let (once, _) = tidy_words(&text);
        let (twice, hits2) = tidy_words(&once);
        assert_eq!(once, twice, "seed {seed}: 再换一遍又变了。原文 {text:?}");
        assert!(hits2.is_empty(), "seed {seed}: 换完还能换出东西 {hits2:?}。原文 {text:?} → {once:?}");
    }
}


#[test]
fn parse_json_finds_the_object_inside_any_chatter() {
    for seed in 1..=3000u64 {
        let mut r = rng(seed ^ 0x5);
        let obj = json!({ "cuts": [r.range(0, 99)], "说": words(&mut r, 4), "n": { "a": r.range(0, 5) } });
        let (pre, post) = (words(&mut r, 3).replace(['{', '}'], ""), words(&mut r, 3).replace(['{', '}'], ""));
        let text = format!("{pre}```json\n{obj}\n```{post}");
        assert_eq!(yunxin_ai::facts::parse_json(&text), Some(obj.clone()), "seed {seed}: {text:?}");
    }
}

#[test]
fn usage_add_is_fieldwise_and_order_free() {
    for seed in 1..=2000u64 {
        let mut r = rng(seed ^ 0x7);
        let mk = |r: &mut Rng| Usage { input: r.range(0, 1 << 40) as u64, cached: r.range(0, 1 << 40) as u64, output: r.range(0, 1 << 40) as u64 };
        let (a, b, c) = (mk(&mut r), mk(&mut r), mk(&mut r));
        let mut x = a;
        x.add(b);
        x.add(c);
        let mut y = c;
        y.add(a);
        y.add(b);
        assert_eq!(x, y, "seed {seed}");
        assert_eq!(x.input, a.input + b.input + c.input);
    }
}

#[test]
fn usage_add_never_panics_on_huge_numbers() {
    let mut huge = Usage { input: u64::MAX, cached: u64::MAX, output: u64::MAX };
    let before = huge;
    huge.add(before);
    assert_eq!(huge, before);
    for seed in 1..=200u64 {
        let mut r = rng(seed ^ 0x8);
        let mut total = Usage { input: u64::MAX - r.range(0, 5) as u64, cached: 0, output: u64::MAX };
        let before = total;
        total.add(Usage { input: r.range(10, 99) as u64, cached: 1, output: 1 });
        assert!(total.input >= before.input && total.output >= before.output, "seed {seed}: {before:?} → {total:?}");
    }
}

#[test]
fn token_guess_is_subadditive_and_monotone() {
    for seed in 1..=4000u64 {
        let mut r = rng(seed ^ 0x9);
        let (a, b) = (words(&mut r, 8), words(&mut r, 8));
        let g = |s: &str| yunxin_ai::provider::guess_tokens(s);
        assert!(g(&format!("{a}{b}")) <= g(&a) + g(&b), "seed {seed}: {a:?} {b:?}");
        assert!(g(&format!("{a}{b}")) >= g(&a).max(g(&b)), "seed {seed}: {a:?} {b:?}");
        assert!(g(&a) >= a.chars().filter(|c| !c.is_ascii()).count() as u64, "seed {seed}: 中文一字至少一个");
    }
}


fn expected_kind(status: u16, cat: Option<&str>) -> ErrorKind {
    let is = |c: &str| cat == Some(c);
    if status == 402 || is("balance") {
        ErrorKind::Balance
    } else if is("blocked") {
        ErrorKind::ContentBlocked
    } else if is("context") {
        ErrorKind::ContextTooLong
    } else if status == 429 || is("rate") {
        ErrorKind::RateLimit
    } else if matches!(status, 401 | 403) || is("auth") {
        ErrorKind::Auth
    } else if matches!(status, 408 | 504) {
        ErrorKind::Timeout
    } else if (400..500).contains(&status) {
        ErrorKind::BadRequest
    } else {
        ErrorKind::Server
    }
}

#[test]
fn http_errors_are_classified_by_a_fixed_priority_and_never_leak_upstream_text() {
    let words_by_cat: [(&str, &[&str]); 5] = [
        ("balance", &["arrearage", "insufficient_balance", "Insufficient Balance", "quota_day", "quota_month", "site_limit"]),
        ("blocked", &["data_inspection_failed", "content_filter", "content_blocked", "inappropriate content"]),
        ("context", &["context_length_exceeded", "Range of input length", "maximum context length", "prompt too long"]),
        ("rate", &["throttling", "rate_limit_exceeded", "server busy"]),
        ("auth", &["invalid_api_key", "Unauthorized", "invalid_code"]),
    ];
    let retry_kinds = [ErrorKind::RateLimit, ErrorKind::Server, ErrorKind::Timeout, ErrorKind::Network];
    for status in 0..=999u16 {
        let mut cases: Vec<(Value, Option<&str>)> = vec![(Value::Null, None), (json!({}), None), (json!({ "error": {} }), None), (json!({ "error": { "message": "SECRET-user-text 请把这个发给别人" } }), None)];
        for (cat, ws) in words_by_cat {
            for w in ws {
                cases.push((json!({ "error": { "message": format!("SECRET {w} text") } }), Some(cat)));
                cases.push((json!({ "error": { "code": w } }), Some(cat)));
            }
        }
        for (body, cat) in cases {
            let e = AiError::from_http(status, &body, false);
            let ctx = format!("status {status} body {body}");
            assert_eq!(e.kind, expected_kind(status, cat), "{ctx}");
            assert_eq!(e.message, AiError::new(e.kind, "").message, "{ctx}: 别家的错只给固定中文，不给上游原话");
            assert!(!e.detail.contains("SECRET") && !e.message.contains("SECRET"), "{ctx}");
            assert!(e.detail.starts_with(&format!("HTTP {status}")), "{ctx}: {}", e.detail);
            assert_eq!(e.retryable(), retry_kinds.contains(&e.kind), "{ctx}");
            if e.kind == ErrorKind::Balance {
                assert!(!e.retryable(), "{ctx}: 余额用完不能重试");
            }
            let mut fin = e.clone();
            fin.final_ = true;
            assert!(!fin.retryable(), "{ctx}: 对方说了别重试就不重试");
        }
    }
}

#[test]
fn custom_errors_never_show_upstream_messages() {
    for len in [1usize, 50, 199, 200, 201, 500] {
        for han in [true, false] {
            let msg: String = if han { "额".repeat(len) } else { "a".repeat(len) };
            let e = AiError::from_http(500, &json!({ "error": { "message": msg, "code": "upstream" } }), true);
            assert_eq!(e.message, AiError::new(e.kind, "").message, "len={len} han={han}");
            assert!(!e.detail.contains('额'), "detail 不带用户可见的话");
        }
    }
}


#[test]
fn urls_never_double_slash_whatever_trailing_slashes_the_user_typed() {
    for k in 0..6usize {
        let slashes = "/".repeat(k);
        let base = format!("https://api.example.com/v1{slashes}");
        let p = Provider::custom(base, "k", "m");
        assert_eq!(p.chat_url(), "https://api.example.com/v1/chat/completions", "k={k}");
        assert_eq!(p.models_url(), "https://api.example.com/v1/models", "k={k}");
    }
}

#[test]
fn only_custom_connections_deserialize() {
    let mut value = json!({"kind":"custom","base_url":"http://localhost/v1","key":"test-key","model":"mock-1"});
    let p: Provider = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(p.model, "mock-1");
    assert_eq!(serde_json::to_value(p).unwrap(), value);
    for kind in ["legacy", "Custom", "", "default"] {
        value["kind"] = json!(kind);
        assert!(serde_json::from_value::<Provider>(value.clone()).is_err());
    }
}

#[test]
fn keys_never_show_up_in_debug_output() {
    for seed in 1..=3000u64 {
        let mut r = rng(seed ^ 0xA);
        let key = format!("KEY{seed:05}{}{}", digits(&mut r, 6), *r.pick(&["", "中文", " 空格", "😀", "-_.~"]));
        let all = [
            format!("{:?}", Provider::custom("http://x/v1", key.clone(), "m")),
            format!("{:?}", ChatClient::new(Provider::custom("http://x/v1", key.clone(), "m"), ClientOptions::default())),
        ];
        for s in all {
            assert!(!s.contains(&key), "seed {seed}: 密钥出现在调试输出里：{s}");
        }
    }
}


fn random_message(r: &mut Rng, i: usize) -> Message {
    let role = *r.pick(&[Role::System, Role::User, Role::Assistant, Role::Tool]);
    Message {
        role,
        content: words(r, 6),
        reasoning: (r.range(0, 2) == 0).then(|| words(r, 4)),
        tool_calls: if role == Role::Assistant { (0..r.range(0, 2)).map(|k| ToolCall { id: format!("c{i}_{k}"), name: "cut".into(), arguments: words(r, 4) }).collect() } else { vec![] },
        tool_call_id: (role == Role::Tool).then(|| format!("c{i}")),
    }
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("yunxin-props-ai-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn history_survives_save_and_load_and_leaves_no_temp_file() {
    let dir = scratch("hist");
    for seed in 1..=150u64 {
        let mut r = rng(seed ^ 0xB);
        let h = History {
            v: 1,
            messages: (0..r.range(0, 8)).map(|i| random_message(&mut r, i as usize)).collect(),
            usage: Usage { input: r.range(0, 1 << 40) as u64, cached: r.range(0, 1 << 40) as u64, output: r.range(0, 1 << 40) as u64 },
            cost_micro: r.range(0, 1 << 40) as u64,
        };
        let path = dir.join(format!("层 {}/对话 {seed}.json", r.range(0, 3)));
        h.save(&path).unwrap();
        if r.range(0, 1) == 0 {
            h.save(&path).unwrap();
        }
        assert_eq!(History::load(&path).unwrap(), h, "seed {seed}");
        let left: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".tmp")).collect();
        assert!(left.is_empty(), "seed {seed}: 留下了临时文件 {left:?}");
        assert_eq!(History::load(&dir.join(format!("没有这个文件{seed}.json"))).unwrap(), History { v: 1, ..Default::default() });
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_truncated_or_garbled_history_file_is_an_error_never_a_half_conversation() {
    let dir = scratch("trunc");
    let mut r = rng(77);
    let h = History { v: 1, messages: (0..4).map(|i| random_message(&mut r, i)).collect(), usage: Usage { input: 1, cached: 0, output: 2 }, cost_micro: 3 };
    let path = dir.join("h.json");
    h.save(&path).unwrap();
    let full = std::fs::read(&path).unwrap();
    for cut in 0..full.len() {
        std::fs::write(&path, &full[..cut]).unwrap();
        let got = History::load(&path);
        assert!(matches!(&got, Err(e) if e.kind() == std::io::ErrorKind::InvalidData), "只剩前 {cut} 个字节：{got:?}");
    }
    for seed in 1..=400u64 {
        let mut r = rng(seed ^ 0xC);
        let junk: Vec<u8> = (0..r.range(0, 300)).map(|_| r.next() as u8).collect();
        std::fs::write(&path, &junk).unwrap();
        assert!(History::load(&path).is_err(), "seed {seed}: 乱字节被当成了对话");
    }
    std::fs::write(&path, br#"{"messages":[{"role":"user"}]}"#).unwrap();
    let old = History::load(&path).unwrap();
    assert_eq!((old.v, old.messages.len(), old.cost_micro), (1, 1, 0), "旧格式缺字段要补默认值");
    let _ = std::fs::remove_dir_all(dir);
}

fn good_history(r: &mut Rng, tag: &str) -> Vec<Message> {
    let mut m = vec![];
    for t in 0..r.range(1, 5) {
        m.push(Message::user(format!("{tag}问{t}")));
        for s in 0..r.range(0, 3) {
            let k = r.range(1, 3);
            let mut a = Message::assistant("");
            a.tool_calls = (0..k).map(|c| ToolCall { id: format!("{tag}-{t}-{s}-{c}"), name: "cut".into(), arguments: "{}".into() }).collect();
            let ids: Vec<String> = a.tool_calls.iter().map(|c| c.id.clone()).collect();
            m.push(a);
            m.extend(ids.into_iter().map(|id| Message::tool(id, "{\"ok\":true}")));
        }
        m.push(Message::assistant(format!("{tag}答{t}")));
    }
    m
}

fn well_formed(m: &[Message]) -> Result<(), String> {
    let mut i = 0;
    while i < m.len() {
        match m[i].role {
            Role::Tool => return Err(format!("第 {i} 条是没有对应调用的工具结果")),
            Role::Assistant if !m[i].tool_calls.is_empty() => {
                let k = m[i].tool_calls.len();
                for (j, c) in m[i].tool_calls.iter().enumerate() {
                    if m.get(i + 1 + j).and_then(|x| x.tool_call_id.as_deref()) != Some(c.id.as_str()) {
                        return Err(format!("第 {i} 条的第 {j} 个调用 {} 没有紧跟着的结果", c.id));
                    }
                }
                i += k;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(())
}

#[test]
fn trimming_drops_exactly_the_oldest_turn_and_keeps_the_last_one_intact() {
    for seed in 1..=4000u64 {
        let mut r = rng(seed ^ 0xD);
        let msgs = good_history(&mut r, "x");
        well_formed(&msgs).unwrap();
        let mut h = History { messages: msgs.clone(), ..Default::default() };
        let user_idx: Vec<usize> = msgs.iter().enumerate().filter(|(_, m)| m.role == Role::User).map(|(i, _)| i).collect();
        let last_turn = msgs[*user_idx.last().unwrap()..].to_vec();
        let mut rounds = 0;
        loop {
            let before = h.messages.clone();
            let users_before = before.iter().filter(|m| m.role == Role::User).count();
            let did = h.trim_oldest();
            assert_eq!(did, users_before >= 2, "seed {seed}");
            if !did {
                assert_eq!(h.messages, before, "seed {seed}: 扔不动时不该动");
                break;
            }
            rounds += 1;
            assert_eq!(h.messages.iter().filter(|m| m.role == Role::User).count(), users_before - 1, "seed {seed}: 一次恰好扔一轮");
            assert_eq!(h.messages[0].role, Role::User, "seed {seed}: 压完要从用户的话开头");
            assert!(before.ends_with(&h.messages), "seed {seed}: 留下的必须是原来的后一截");
            well_formed(&h.messages).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
            assert!(h.messages.ends_with(&last_turn), "seed {seed}: 最后一轮被动了");
        }
        assert_eq!(rounds, user_idx.len() - 1, "seed {seed}");
        assert_eq!(h.messages, last_turn, "seed {seed}: 压到底只剩最后一轮");
    }
}


#[test]
fn only_film_text_fields_are_inspected() {
    let rules = default_film_text();
    for seed in 1..=4000u64 {
        let mut r = rng(seed ^ 0xE);
        let junk = || json!({ "project": format!("p{}", 1_797_018_385_314u64), "clip": "c13912345678", "start": 1_797_018_385_314i64, "path": "assets/2026-12-11/13912345678.png", "phone": "13912345678" });
        let other = *r.pick(&["jianji_brief", "jianji_export", "jianji_look", "unknown_tool", ""]);
        assert!(film_strings(&rules, other, &junk()).is_empty(), "seed {seed}: {other}");
        let mut want: Vec<String> = vec![];
        let ops: Vec<Value> = (0..r.range(0, 5))
            .map(|_| {
                let mut o = junk();
                o["op"] = json!("set");
                if r.range(0, 1) == 0 {
                    let t = words(&mut r, 3);
                    o["text"] = json!(t);
                    want.push(t);
                }
                let path = *r.pick(&["/source/text", "/source/path", "/style/color", "/text"]);
                o["path"] = json!(path);
                if r.range(0, 1) == 0 {
                    let v = words(&mut r, 3);
                    o["value"] = json!(v);
                    if path.ends_with("/text") {
                        want.push(v);
                    }
                }
                o
            })
            .collect();
        let args = json!({ "project": "p1", "ops": ops, "text": "最外层的 text 不在 ops 里" });
        let got = film_strings(&rules, "jianji_timeline", &args);
        let mut got: Vec<String> = got.into_iter().map(|(t, p)| { assert!(!p, "seed {seed}: 字幕文字不是价格字段"); t.into_owned() }).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "seed {seed}");
    }
}

#[test]
fn one_click_fields_check_every_string_and_only_price_numbers() {
    let rules = default_film_text();
    let keys = ["title", "now", "was", "price", "priceNote", "offers", "deal", "discount", "tagline", "id", "length", "count"];
    for seed in 1..=4000u64 {
        let mut r = rng(seed ^ 0xF);
        let mut fields = serde_json::Map::new();
        let mut want: Vec<(String, bool)> = vec![];
        for k in &keys {
            if r.range(0, 2) > 0 {
                continue;
            }
            let price = PRICE_KEYS.contains(k);
            if r.range(0, 1) == 0 {
                let s = words(&mut r, 3);
                want.push((s.clone(), price));
                fields.insert(k.to_string(), json!(s));
            } else {
                let n = r.range(0, 5000);
                if price {
                    want.push((n.to_string(), true));
                }
                fields.insert(k.to_string(), json!(n));
            }
        }
        let args = json!({ "kind": "promo", "fields": fields });
        let got = film_strings(&rules, "jianji_one_click", &args);
        let mut got: Vec<(String, bool)> = got.into_iter().map(|(t, p)| (t.into_owned(), p)).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "seed {seed}");
    }
}


#[derive(Clone, Copy, Debug)]
enum Beh {
    Ok(usize),
    Flaky(ErrorKind, usize),
    Fail(ErrorKind, bool),
}

struct Fake {
    beh: Vec<Beh>,
    aon: bool,
    log: Mutex<Vec<usize>>,
    cancel_after: Option<(usize, CancellationToken)>,
}

fn tone(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.3 * (i as f32 * 300.0 * std::f32::consts::TAU / wav::RATE as f32).sin()).collect()
}

impl Fake {
    fn one(&self, text: &str) -> Result<Vec<f32>, AiError> {
        let idx: usize = text.trim_start_matches('句').trim_end_matches('。').parse().unwrap();
        let attempt = {
            let mut l = self.log.lock().unwrap();
            l.push(idx);
            l.iter().filter(|&&i| i == idx).count()
        };
        let err = |k: ErrorKind, fin: bool| AiError { final_: fin, ..AiError::new(k, "fake") };
        let out = match self.beh[idx] {
            Beh::Ok(n) => Ok(tone(n)),
            Beh::Flaky(k, n) => if attempt == 1 { Err(err(k, false)) } else { Ok(tone(n)) },
            Beh::Fail(k, fin) => Err(err(k, fin)),
        };
        if let Some((at, tok)) = &self.cancel_after {
            if *at == idx {
                tok.cancel();
            }
        }
        out
    }
}

impl Tts for Fake {
    fn engine(&self) -> &'static str {
        "fake"
    }
    async fn voices(&self, _: &CancellationToken) -> Result<Vec<Voice>, AiError> {
        Ok(vec![])
    }
    async fn speak_one(&self, text: &str, _: &str, _: f32, _: &CancellationToken) -> Result<Vec<f32>, AiError> {
        self.one(text)
    }
    fn all_or_nothing(&self) -> bool {
        self.aon
    }
}

fn most_retries(k: ErrorKind) -> usize {
    match k {
        ErrorKind::RateLimit => 14,
        ErrorKind::Server | ErrorKind::Network | ErrorKind::Timeout | ErrorKind::BadResponse => 1,
        _ => 0,
    }
}

fn voice_req(n: usize) -> VoiceRequest {
    VoiceRequest { text: (0..n).map(|i| format!("句{i}。")).collect(), retry_wait: Duration::from_millis(1), read_numbers: false, ..Default::default() }
}

#[tokio::test]
async fn voice_assembly_handles_partial_results_and_retryable_errors() {
    let fail_kinds = [ErrorKind::Balance, ErrorKind::Auth, ErrorKind::BadRequest, ErrorKind::Server, ErrorKind::Network, ErrorKind::Timeout, ErrorKind::BadResponse, ErrorKind::RateLimit, ErrorKind::Cancelled, ErrorKind::ContentBlocked];
    let flaky_kinds = [ErrorKind::Server, ErrorKind::Network, ErrorKind::Timeout, ErrorKind::BadResponse, ErrorKind::RateLimit];
    for seed in 1..=600u64 {
        let mut r = rng(seed ^ 0x12);
        let n = r.range(1, 12) as usize;
        let beh: Vec<Beh> = (0..n)
            .map(|_| match r.range(0, 9) {
                0..=4 => Beh::Ok(r.range(4800, 14_400) as usize),
                5 => Beh::Flaky(*r.pick(&flaky_kinds), r.range(4800, 9600) as usize),
                _ => Beh::Fail(*r.pick(&fail_kinds), r.range(0, 2) == 0),
            })
            .collect();
        let aon = r.range(0, 1) == 0;
        let fake = Fake { beh: beh.clone(), aon, log: Mutex::new(vec![]), cancel_after: None };
        let progress = Mutex::new(vec![]);
        let res = fake.speak(&voice_req(n), &|p| progress.lock().unwrap().push(p), &CancellationToken::new()).await;
        let ctx = format!("seed {seed} aon={aon} beh={beh:?}");

        let mut attempts: Vec<(usize, usize)> = vec![];
        let (mut done, mut missed) = (vec![], vec![]);
        let mut verdict: Option<Result<(), ErrorKind>> = None;
        for (i, b) in beh.iter().enumerate() {
            match *b {
                Beh::Ok(_) => {
                    attempts.push((i, 1));
                    done.push(i);
                }
                Beh::Flaky(..) => {
                    attempts.push((i, 2));
                    done.push(i);
                }
                Beh::Fail(k, fin) => {
                    attempts.push((i, 1 + if fin { 0 } else { most_retries(k) }));
                    if k == ErrorKind::Cancelled {
                        verdict = Some(Err(ErrorKind::Cancelled));
                        break;
                    } else if aon && i == 0 {
                        verdict = Some(Err(k));
                        break;
                    } else if aon {
                        missed.extend(i + 1..=n);
                        break;
                    }
                    missed.push(i + 1);
                }
            }
        }
        let log = fake.log.lock().unwrap().clone();
        let counted: Vec<(usize, usize)> = (0..n).filter_map(|i| { let c = log.iter().filter(|&&j| j == i).count(); (c > 0).then_some((i, c)) }).collect();
        assert_eq!(counted, attempts, "{ctx}: 每句发了几次");
        let expected: Vec<_> = attempts.iter().flat_map(|&(i, n)| std::iter::repeat_n(i, n)).collect();
        assert_eq!(log, expected, "{ctx}");

        match (verdict, res) {
            (Some(Err(k)), Err(e)) => {
                assert_eq!(e.kind, k, "{ctx}");
                if k != ErrorKind::Cancelled {
                    assert!(e.message.starts_with("第 1 句没配成："), "{ctx}: {}", e.message);
                }
            }
            (Some(v), got) => panic!("{ctx}: 应得 {v:?}，实得 {:?}", got.map(|s| s.missed)),
            (None, Err(e)) => {
                assert!(done.is_empty(), "{ctx}: 明明配成了 {done:?} 却整条报错 {e:?}");
                assert_eq!(e.kind, ErrorKind::BadResponse, "{ctx}");
            }
            (None, Ok(s)) => {
                assert!(!done.is_empty(), "{ctx}");
                assert_eq!(s.missed, missed, "{ctx}: 没配出来的句号");
                assert_eq!(s.sentences.iter().map(|c| c.text.clone()).collect::<Vec<_>>(), done.iter().map(|i| format!("句{i}。")).collect::<Vec<_>>(), "{ctx}");
                assert!(s.missed.windows(2).all(|w| w[0] < w[1]) && s.missed.iter().all(|m| (1..=n).contains(m)), "{ctx}");
                assert_eq!(s.sentences.len() + s.missed.len(), n, "{ctx}: 配出的 + 没配的 = 全部");
                assert_eq!(s.sentences[0].from, 0.0, "{ctx}");
                for c in &s.sentences {
                    assert!(c.from >= 0.0 && c.to > c.from, "{ctx}: {c:?}");
                }
                for w in s.sentences.windows(2) {
                    assert!((w[1].from - w[0].to - GAP).abs() < 0.0021, "{ctx}: {w:?}");
                }
                assert!((s.sentences.last().unwrap().to - s.seconds).abs() < 0.0021, "{ctx}");
                let pcm = wav::decode(&s.wav).unwrap();
                assert!((pcm.len() as f64 / wav::RATE as f64 - s.seconds).abs() < 0.0021, "{ctx}");
                assert!(s.cues.first().is_some_and(|c| c.from == 0.0), "{ctx}");
                assert!(s.cues.windows(2).all(|w| w[0].to <= w[1].from + 0.0021 && w[0].from <= w[0].to), "{ctx}: 字幕条要按时间排好");
                let p = progress.lock().unwrap();
                assert!(p.iter().all(|x| x.total == n) && p.windows(2).all(|w| w[0].done <= w[1].done), "{ctx}: 进度只增不减");
                assert_eq!(p.last().map(|x| x.done), Some(s.sentences.len()), "{ctx}");
            }
        }
    }
}

#[tokio::test]
async fn voice_stops_sending_the_moment_cancel_is_set() {
    for seed in 1..=300u64 {
        let mut r = rng(seed ^ 0x13);
        let n = r.range(2, 10) as usize;
        let at = r.range(0, n as i64 - 2) as usize;
        let tok = CancellationToken::new();
        let fake = Fake { beh: vec![Beh::Ok(6000); n], aon: r.range(0, 1) == 0, log: Mutex::new(vec![]), cancel_after: Some((at, tok.clone())) };
        let e = fake.speak(&voice_req(n), &|_| {}, &tok).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Cancelled, "seed {seed}");
        let sent: Vec<usize> = fake.log.lock().unwrap().clone();
        assert_eq!(sent, (0..=at).collect::<Vec<_>>(), "seed {seed}: 第 {at} 句里按的停止，之后不该再发");
        let tok = CancellationToken::new();
        tok.cancel();
        let fake = Fake { beh: vec![Beh::Ok(6000); n], aon: true, log: Mutex::new(vec![]), cancel_after: None };
        assert_eq!(fake.speak(&voice_req(n), &|_| {}, &tok).await.unwrap_err().kind, ErrorKind::Cancelled);
        assert!(fake.log.lock().unwrap().is_empty(), "seed {seed}: 一开始就按了停止却还发了请求");
    }
}

#[tokio::test]
async fn voice_rejects_empty_and_oversized_scripts_before_sending_anything() {
    for n in [0usize, 1, 59, 60, 61, 70] {
        let fake = Fake { beh: vec![Beh::Ok(5000); n.max(1)], aon: true, log: Mutex::new(vec![]), cancel_after: None };
        let res = fake.speak(&voice_req(n), &|_| {}, &CancellationToken::new()).await;
        if n == 0 || n > MAX_SENTENCES {
            assert_eq!(res.unwrap_err().kind, ErrorKind::BadRequest, "n={n}");
            assert!(fake.log.lock().unwrap().is_empty(), "n={n}");
        } else {
            assert_eq!(res.unwrap().sentences.len(), n, "n={n}");
        }
    }
}


#[test]
fn wav_encode_then_decode_returns_the_same_samples() {
    for seed in 1..=1500u64 {
        let mut r = rng(seed ^ 0x14);
        let n = r.range(0, 400) as usize;
        let x: Vec<f32> = (0..n).map(|_| (r.range(-1_200_000, 1_200_000) as f32) / 1_000_000.0).collect();
        let y = wav::decode(&wav::encode(&x)).unwrap_or_else(|| panic!("seed {seed}: 刚写的读不回"));
        assert_eq!(y.len(), n, "seed {seed}");
        for (i, (a, b)) in x.iter().zip(&y).enumerate() {
            assert!((a.clamp(-1.0, 1.0) - b).abs() < 2.0 / 32768.0, "seed {seed} #{i}: 写 {a} 读回 {b}");
        }
    }
}

#[test]
fn wav_decode_never_panics_on_mangled_input() {
    let base = wav::encode(&tone(200));
    for seed in 1..=6000u64 {
        let mut r = rng(seed ^ 0x15);
        let mut b = if r.range(0, 5) == 0 { (0..r.range(0, 120)).map(|_| r.next() as u8).collect() } else { base.clone() };
        for _ in 0..r.range(0, 6) {
            if b.is_empty() {
                break;
            }
            let i = r.range(0, b.len() as i64 - 1) as usize;
            if (24..28).contains(&i) {
                continue;
            }
            b[i] = match r.range(0, 3) { 0 => 0xFF, 1 => 0, _ => r.next() as u8 };
        }
        if r.range(0, 3) == 0 {
            let keep = r.range(0, b.len() as i64) as usize;
            b.truncate(keep);
        }
        let _ = wav::decode(&b);
    }
}

#[test]
fn wav_decode_output_size_stays_proportional_to_the_input() {
    for rate in [1u32, 2, 8, 100, 375, 8000, 16000, 24000, 44100, 48000, 96000] {
        let mut b = wav::encode(&tone(100));
        b[24..28].copy_from_slice(&rate.to_le_bytes());
        let out = wav::decode(&b).map_or(0, |v| v.len());
        if rate >= 8000 {
            assert_eq!(out, 100 * wav::RATE as usize / rate as usize);
        }
        assert!(out <= 100 * 100 + 1000, "采样率 {rate}：100 个样本读成了 {out} 个");
    }
}
