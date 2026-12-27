
mod mock;

use std::time::{Duration, Instant};

use mock::{calls, finish, reasoning, say, start, text, tool, usage, Answer};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc::unbounded_channel;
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
const BITS: [&str; 12] = ["你好", "价格", "a", "b c", "\"", "\\", "😀", "é", "{}", "，", "x", " "];
fn words(r: &mut Rng, max: i64) -> String {
    (0..r.range(0, max)).map(|_| *r.pick(&BITS)).collect()
}
fn cut_str(r: &mut Rng, s: &str, parts: i64) -> Vec<String> {
    let cs: Vec<char> = s.chars().collect();
    let mut at: Vec<usize> = (0..r.range(0, parts - 1)).map(|_| r.range(0, cs.len() as i64) as usize).collect();
    at.push(0);
    at.push(cs.len());
    at.sort();
    at.windows(2).map(|w| cs[w[0]..w[1]].iter().collect()).collect()
}

fn fast(retries: u32) -> ClientOptions {
    ClientOptions { connect_timeout: Duration::from_secs(5), idle_timeout: Duration::from_secs(5), max_retries: retries, retry_base: Duration::from_millis(1) }
}
fn ask(t: &str) -> ChatRequest {
    ChatRequest { messages: vec![Message::user(t)], ..Default::default() }
}

async fn raw_once(head: &'static str, pieces: Vec<Vec<u8>>, gap: Duration) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        let Ok((mut s, _)) = l.accept().await else { return };
        let _ = s.set_nodelay(true);
        let mut buf = vec![];
        let mut tmp = [0u8; 8192];
        let head_end = loop {
            let n = s.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                return;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
        };
        let h = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
        let len: usize = h.lines().find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse().ok())).unwrap_or(0);
        while buf.len() < head_end + len {
            let n = s.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        let _ = s.write_all(head.as_bytes()).await;
        for p in pieces {
            if s.write_all(&p).await.is_err() {
                return;
            }
            let _ = s.flush().await;
            if !gap.is_zero() {
                tokio::time::sleep(gap).await;
            }
        }
        let _ = s.shutdown().await;
    });
    url
}

fn other_provider(base: &str) -> Provider {
    Provider::custom(format!("{base}/v1"), "k", "m")
}

const SSE_HEAD: &str = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";


#[tokio::test]
async fn sse_reply_is_the_same_wherever_the_network_cuts_the_bytes() {
    for seed in 1..=150u64 {
        let mut r = rng(seed);
        let (body_text, body_reason) = (words(&mut r, 8), words(&mut r, 6));
        let calls_plan: Vec<(String, String, Value)> = (0..r.range(0, 2)).map(|i| (format!("c{seed}_{i}"), r.pick(&["cut", "jianji_timeline"]).to_string(), json!({ "text": words(&mut r, 5), "n": r.range(0, 99) }))).collect();
        let mut payloads: Vec<Value> = vec![];
        payloads.extend(cut_str(&mut r, &body_reason, 4).iter().map(|s| reasoning(s)));
        payloads.extend(cut_str(&mut r, &body_text, 5).iter().map(|s| text(s)));
        for (i, (id, name, args)) in calls_plan.iter().enumerate() {
            payloads.extend(tool(i as u32, id, name, args));
        }
        payloads.push(finish("stop"));
        payloads.push(usage(1234, 234, 56));
        let crlf = r.range(0, 1) == 0;
        let nl = if crlf { "\r\n" } else { "\n" };
        let mut bytes: Vec<u8> = vec![];
        for p in &payloads {
            if r.range(0, 3) == 0 {
                bytes.extend_from_slice(format!(": ping{nl}").as_bytes());
            }
            if r.range(0, 5) == 0 {
                bytes.extend_from_slice(format!("event: message{nl}").as_bytes());
            }
            let sep = if r.range(0, 3) == 0 { "data:" } else { "data: " };
            bytes.extend_from_slice(format!("{sep}{p}{nl}{nl}").as_bytes());
        }
        if r.range(0, 1) == 0 {
            bytes.extend_from_slice(format!("data: [DONE]{nl}{nl}").as_bytes());
        }
        let mut cuts: Vec<usize> = (0..r.range(0, 6)).map(|_| r.range(0, bytes.len() as i64) as usize).collect();
        cuts.extend([0, bytes.len()]);
        cuts.sort();
        let pieces: Vec<Vec<u8>> = cuts.windows(2).map(|w| bytes[w[0]..w[1]].to_vec()).collect();
        let url = raw_once(SSE_HEAD, pieces, Duration::from_millis(1)).await;
        let c = ChatClient::new(Provider::custom(&url, "k", "m"), fast(0));
        let (mut t, mut re) = (String::new(), String::new());
        let got = c
            .chat(&ask("hi"), &CancellationToken::new(), |d| match d {
                Delta::Text(x) => t.push_str(&x),
                Delta::Reasoning(x) => re.push_str(&x),
                Delta::ToolStart { .. } => {}
            })
            .await
            .unwrap_or_else(|e| panic!("seed {seed} crlf={crlf} 切点 {cuts:?}: {e:?}"));
        let ctx = format!("seed {seed} crlf={crlf} 切点 {cuts:?}");
        assert_eq!(got.message.content, body_text, "{ctx}");
        assert_eq!(t, body_text, "{ctx}: 界面收到的字");
        assert_eq!(re, body_reason, "{ctx}: 界面收到的思考");
        assert_eq!(got.message.reasoning.as_deref(), (!body_reason.is_empty()).then_some(body_reason.as_str()), "{ctx}");
        let want: Vec<ToolCall> = calls_plan.iter().map(|(id, name, args)| ToolCall { id: id.clone(), name: name.clone(), arguments: args.to_string() }).collect();
        assert_eq!(got.message.tool_calls, want, "{ctx}");
        assert_eq!(got.usage, Usage { input: 1234, cached: 234, output: 56 }, "{ctx}");
        assert!(got.cost_micro.is_none() && !got.usage_guessed, "{ctx}");
    }
}


fn status_answer(status: u16, retry_after: Option<&'static str>, no_retry: bool) -> Answer {
    let mut h: Vec<(&'static str, &'static str)> = vec![];
    if let Some(v) = retry_after {
        h.push(("retry-after", v));
    }
    if no_retry {
        h.push(("x-should-retry", "false"));
    }
    Answer::Status(status, json!({ "error": { "message": "boom" } }), h)
}

#[tokio::test]
async fn custom_retries_follow_the_rules_without_internal_headers() {
    let retryable = [429u16, 500, 502, 503, 504];
    let fatal = [400u16, 401, 402, 403, 404, 422];
    for seed in 1..=120u64 {
        let mut r = rng(seed ^ 0x21);
        let retries = r.range(0, 3) as u32;
        let provider_kind = r.range(0, 2);
        let (fails, fatal_first) = (r.range(0, 4) as usize, r.range(0, 4) == 0);
        let mut answers: Vec<Answer> = (0..fails)
            .map(|i| {
                if fatal_first && i == 0 {
                    status_answer(*r.pick(&fatal), None, false)
                } else {
                    let st = *r.pick(&retryable);
                    status_answer(st, (st == 429).then_some("0"), false)
                }
            })
            .collect();
        answers.push(say("好"));
        answers.push(say("第二次"));
        let m = start(answers).await;
        let provider = match provider_kind {
            0 => Provider::custom(&m.url, "k", "m"),
            1 => other_provider(&m.url),
            _ => Provider::custom(format!("{}/", m.url), "k", "m"),
        };
        let c = ChatClient::new(provider, fast(retries));
        let res = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await;
        let sent = m.requests();
        let ctx = format!("seed {seed} retries={retries} fails={fails} fatal_first={fatal_first} endpoint={provider_kind}");
        let expect_ok = !(fatal_first && fails > 0) && fails as u32 <= retries;
        let expect_requests = if fatal_first && fails > 0 { 1 } else { (fails as u32).min(retries) as usize + 1 };
        assert_eq!(res.is_ok(), expect_ok, "{ctx}: {:?}", res.as_ref().err());
        assert_eq!(sent.len(), expect_requests, "{ctx}: 一共发了几次请求");
        assert!(sent.iter().all(|g| g.key.is_empty()), "{ctx}: 自定义接口不应携带内部标识");
        if expect_ok {
            let again = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap();
            assert_eq!(again.message.content, "第二次", "{ctx}");
            assert!(m.requests().last().unwrap().key.is_empty());
        }
    }
}

#[tokio::test]
async fn never_retry_when_told_not_to_or_when_the_money_is_gone() {
    for seed in 1..=60u64 {
        let mut r = rng(seed ^ 0x22);
        let first = match r.range(0, 2) {
            0 => status_answer(*r.pick(&[500u16, 502, 503, 429]), Some("0"), true),
            1 => Answer::Status(429, json!({ "error": { "message": "额度", "code": "quota_day" } }), vec![("retry-after", "0")]),
            _ => Answer::Status(500, json!({ "error": { "code": "insufficient_balance" } }), vec![]),
        };
        let m = start(vec![first, say("不该走到这里")]).await;
        let c = ChatClient::new(Provider::custom(format!("{}/", m.url), "k", "m"), fast(r.range(1, 5) as u32));
        let e = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
        assert_eq!(m.requests().len(), 1, "seed {seed}: {e:?}");
    }
}

#[tokio::test]
async fn a_stream_error_is_retried_only_if_nothing_was_said_yet() {
    for seed in 1..=60u64 {
        let mut r = rng(seed ^ 0x23);
        let after_text = r.range(0, 1) == 0;
        let err = json!({ "error": { "status": 500, "message": "x" } });
        let first = if after_text { Answer::Sse(vec![text("你"), err]) } else { Answer::Sse(vec![err]) };
        let m = start(vec![first, say("好")]).await;
        let c = ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(r.range(1, 3) as u32));
        let mut seen = vec![];
        let res = c.chat(&ask("hi"), &CancellationToken::new(), |d| seen.push(d)).await;
        if after_text {
            assert_eq!(res.unwrap_err().kind, ErrorKind::Server, "seed {seed}");
            assert_eq!(m.requests().len(), 1, "seed {seed}: 已经出了字不能重试");
        } else {
            assert_eq!(res.unwrap().message.content, "好", "seed {seed}");
            assert_eq!(m.requests().len(), 2, "seed {seed}");
            assert_eq!(seen.len(), 1);
        }
    }
}

#[tokio::test]
async fn incomplete_tool_calls_neither_start_nor_retry() {
    for err in [None, Some(json!({ "error": { "status": 500 } }))] {
        let mut chunks = tool(0, "t", "jianji_", &json!({}));
        chunks.extend(err);
        let m = start(vec![Answer::Sse(chunks), say("好")]).await;
        let c = ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(1));
        let mut seen = vec![];
        assert!(c.chat(&ask("hi"), &CancellationToken::new(), |d| seen.push(d)).await.is_err());
        assert!(seen.is_empty());
        assert_eq!(m.requests().len(), 1);
    }
}


#[tokio::test]
async fn a_cancelled_token_sends_nothing_at_all() {
    let m = start(vec![]).await;
    for seed in 1..=150u64 {
        let mut r = rng(seed ^ 0x24);
        let provider = match r.range(0, 4) {
            0 => Provider::custom(format!("{}/", m.url), "k", "m"),
            1 => Provider::custom(&m.url, "k", "m"),
            2 => other_provider(&m.url),
            3 => Provider::custom("这不是网址", "k", "m"),
            _ => Provider::custom("://x", "k", "m"),
        };
        let c = ChatClient::new(provider, fast(r.range(0, 3) as u32));
        let stop = CancellationToken::new();
        stop.cancel();
        let req = ChatRequest { messages: vec![Message::user(words(&mut r, 4))], thinking: r.range(0, 1) == 0, json: r.range(0, 1) == 0, ..Default::default() };
        let e = if r.range(0, 1) == 0 { c.chat(&req, &stop, |_| {}).await.unwrap_err() } else { c.models(&stop).await.unwrap_err() };
        assert_eq!(e.kind, ErrorKind::Cancelled, "seed {seed}");
    }
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(m.requests().len(), 0, "按了停止之后还是有请求发到了服务器");
}

#[tokio::test]
async fn cancel_during_the_retry_wait_returns_at_once_and_sends_no_more() {
    for seed in 1..=10u64 {
        let m = start(vec![status_answer(429, Some("5"), false), say("不该走到这里")]).await;
        let c = ChatClient::new(Provider::custom(&m.url, "k", "m"), ClientOptions { retry_base: Duration::from_secs(5), ..fast(3) });
        let stop = CancellationToken::new();
        let k = stop.clone();
        let delay = 20 + seed * 7;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            k.cancel();
        });
        let began = Instant::now();
        let e = c.chat(&ask("hi"), &stop, |_| {}).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Cancelled, "seed {seed}");
        assert!(began.elapsed() < Duration::from_secs(2), "seed {seed}: 等了 {:?}", began.elapsed());
        assert_eq!(m.requests().len(), 1, "seed {seed}");
    }
}

#[tokio::test]
async fn a_stalled_stream_stops_on_cancel_or_times_out_without_retry() {
    for seed in 1..=10u64 {
        let mut r = rng(seed ^ 0x25);
        let idle = Duration::from_millis(r.range(40, 120) as u64);
        let m = start(vec![Answer::Hang]).await;
        let c = ChatClient::new(Provider::custom(&m.url, "k", "m"), ClientOptions { connect_timeout: Duration::from_secs(5), idle_timeout: idle, max_retries: 3, retry_base: Duration::from_millis(1) });
        let began = Instant::now();
        let mut seen = String::new();
        let e = c.chat(&ask("hi"), &CancellationToken::new(), |d| if let Delta::Text(t) = d { seen.push_str(&t) }).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Timeout, "seed {seed}");
        assert!(began.elapsed() >= idle && began.elapsed() < idle + Duration::from_secs(2), "seed {seed}: 超时 {idle:?} 实际 {:?}", began.elapsed());
        assert_eq!((seen.as_str(), m.requests().len()), ("想", 1), "seed {seed}: 出了字就不重试");
    }
}

#[tokio::test]
async fn a_silent_server_costs_exactly_retries_plus_one_attempts() {
    for seed in 1..=8u64 {
        let retries = (seed % 3) as u32;
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let a2 = accepted.clone();
        tokio::spawn(async move {
            let mut held = vec![];
            while let Ok((s, _)) = l.accept().await {
                a2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                held.push(s);
            }
        });
        let c = ChatClient::new(Provider::custom(&url, "k", "m"), ClientOptions { connect_timeout: Duration::from_millis(60), idle_timeout: Duration::from_secs(5), max_retries: retries, retry_base: Duration::from_millis(1) });
        let began = Instant::now();
        let e = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Timeout, "seed {seed}");
        assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), retries as usize + 1, "seed {seed}");
        assert!(began.elapsed() >= Duration::from_millis(60 * (retries as u64 + 1)), "seed {seed}");
    }
}


#[derive(Default)]
struct Ed {
    called: Vec<(String, Value)>,
    cancel_on_call: Option<(usize, CancellationToken)>,
    out_chars: usize,
}

impl Editor for Ed {
    fn tools(&self) -> Vec<ToolSpec> {
        ["list_clips", "add_caption", "jianji_timeline", "jianji_voice"].iter().map(|n| ToolSpec { name: (*n).into(), description: "d".into(), parameters: json!({ "type": "object" }) }).collect()
    }
    async fn call(&mut self, name: &str, args: Value) -> ToolOutput {
        self.called.push((name.into(), args));
        if let Some((n, t)) = &self.cancel_on_call {
            if self.called.len() == *n {
                t.cancel();
            }
        }
        ToolOutput::ok("字".repeat(self.out_chars), json!({}))
    }
}

fn calls_raw(list: &[(String, &str, String)]) -> Answer {
    let tc: Vec<Value> = list.iter().enumerate().map(|(i, (id, name, args))| json!({ "index": i, "id": id, "type": "function", "function": { "name": name, "arguments": args } })).collect();
    Answer::Sse(vec![json!({ "choices": [{ "index": 0, "delta": { "tool_calls": tc } }] }), finish("tool_calls"), usage(100, 0, 10)])
}

fn wire_ok(body: &Value) -> Result<(), String> {
    let ms = body["messages"].as_array().ok_or("没有 messages")?;
    let mut i = 0;
    while i < ms.len() {
        if ms[i]["role"] == "tool" {
            return Err(format!("第 {i} 条工具结果前面没有调用"));
        }
        if let Some(tc) = ms[i]["tool_calls"].as_array() {
            for (j, c) in tc.iter().enumerate() {
                if ms.get(i + 1 + j).map(|m| &m["tool_call_id"]) != Some(&c["id"]) {
                    return Err(format!("第 {i} 条的第 {j} 个调用 {} 没有紧跟的结果", c["id"]));
                }
            }
            i += tc.len();
        }
        i += 1;
    }
    Ok(())
}

fn history_ok(m: &[Message]) -> Result<(), String> {
    let mut i = 0;
    while i < m.len() {
        if m[i].role == Role::Tool {
            return Err(format!("历史第 {i} 条是落单的工具结果"));
        }
        if m[i].role == Role::Assistant && !m[i].tool_calls.is_empty() {
            for (j, c) in m[i].tool_calls.iter().enumerate() {
                if m.get(i + 1 + j).and_then(|x| x.tool_call_id.as_deref()) != Some(c.id.as_str()) {
                    return Err(format!("历史第 {i} 条的调用 {} 没有紧跟的结果", c.id));
                }
            }
            i += m[i].tool_calls.len();
        }
        i += 1;
    }
    Ok(())
}

#[tokio::test]
async fn the_tool_loop_keeps_the_conversation_well_formed_in_every_scenario() {
    for seed in 1..=200u64 {
        let mut r = rng(seed ^ 0x31);
        let max_steps = *r.pick(&[1usize, 2, 3, 5, 40]);
        let replies: Vec<Vec<(String, &str, String)>> = (0..r.range(1, 4))
            .map(|ri| {
                (0..r.range(1, 3))
                    .map(|ci| {
                        let args = if r.range(0, 5) == 0 { "{坏的".to_string() } else { json!({ "k": r.range(0, 9) }).to_string() };
                        (format!("t{ri}_{ci}"), *r.pick(&["list_clips", "add_caption"]), args)
                    })
                    .collect()
            })
            .collect();
        let total_calls: usize = replies.iter().map(Vec::len).sum();
        let mut answers: Vec<Answer> = replies.iter().map(|c| calls_raw(c)).collect();
        let fail_at = (r.range(0, 4) == 0).then(|| r.range(0, answers.len() as i64) as usize);
        if let Some(at) = fail_at {
            answers.insert(at, Answer::Status(401, json!({ "error": { "message": "bad key" } }), vec![]));
        }
        answers.push(say("做完了"));
        let m = start(answers).await;
        let stop = CancellationToken::new();
        let cancel_n = (r.range(0, 3) == 0).then(|| r.range(1, total_calls as i64) as usize);
        let mut ed = Ed { out_chars: r.range(0, 30) as usize, cancel_on_call: cancel_n.map(|n| (n, stop.clone())), ..Default::default() };
        let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings { max_steps, ..Default::default() });
        let (tx, mut rx) = unbounded_channel();
        let res = agent.run(&mut ed, "给片子加字幕", &tx, &stop).await;
        let mut events = vec![];
        while let Ok(e) = rx.try_recv() {
            events.push(e);
        }
        let ctx = format!("seed {seed} max_steps={max_steps} 回复={replies:?} 报错位置={fail_at:?} 第几次调用按停止={cancel_n:?}");
        history_ok(&agent.history.messages).unwrap_or_else(|e| panic!("{ctx}: {e}"));
        for (k, g) in m.requests().iter().enumerate() {
            wire_ok(&g.body).unwrap_or_else(|e| panic!("{ctx}: 第 {k} 次请求 {e}"));
        }
        let tool_calls: Vec<&AgentEvent> = events.iter().filter(|e| matches!(e, AgentEvent::ToolCall { .. })).collect();
        let tool_results: Vec<&AgentEvent> = events.iter().filter(|e| matches!(e, AgentEvent::ToolResult { .. })).collect();
        assert_eq!(tool_calls.len(), tool_results.len(), "{ctx}");
        assert!(tool_calls.len() <= max_steps, "{ctx}");
        let mut pending: Option<String> = None;
        for e in &events {
            match e {
                AgentEvent::ToolCall { id, .. } => {
                    assert!(pending.is_none(), "{ctx}: 上一个调用还没结果就来了下一个");
                    pending = Some(id.clone());
                }
                AgentEvent::ToolResult { id, .. } => assert_eq!(pending.take().as_deref(), Some(id.as_str()), "{ctx}"),
                _ => {}
            }
        }
        let dones = events.iter().filter(|e| matches!(e, AgentEvent::Done { .. })).count();
        let errors = events.iter().filter(|e| matches!(e, AgentEvent::Error { .. })).count();
        let (mut ui, mut uc) = (Usage::default(), 0u64);
        for e in &events {
            if let AgentEvent::Usage { usage, cost_micro, .. } = e {
                ui.add(*usage);
                uc += cost_micro.unwrap_or(0);
            }
        }
        assert_eq!((agent.history.usage, agent.history.cost_micro), (ui, uc), "{ctx}: 累计要等于每次之和");
        match res {
            Ok(out) => {
                assert_eq!((dones, errors), (1, 0), "{ctx}");
                assert_eq!(events.last(), Some(&AgentEvent::Done { reason: out.reason, steps: out.steps }), "{ctx}");
                assert_eq!(out.steps, tool_calls.len(), "{ctx}: 步数 = 动手次数");
                assert!(ed.called.len() <= out.steps, "{ctx}");
                match out.reason {
                    DoneReason::Cancelled => {
                        assert!(stop.is_cancelled(), "{ctx}");
                        if let Some(n) = cancel_n {
                            assert!(ed.called.len() <= n, "{ctx}: 按了停止还接着动手 {} 次", ed.called.len());
                        }
                    }
                    DoneReason::StepLimit => {
                        assert!(out.steps >= max_steps, "{ctx}");
                        let reqs = m.requests();
                        let last = reqs.last().unwrap().body.clone();
                        assert_eq!(last["tool_choice"], "none", "{ctx}");
                        assert_eq!(reqs.iter().filter(|g| g.body["tool_choice"] == "none").count(), 1, "{ctx}: 「不许用工具」的那次请求之后不该再有请求（它回的调用不执行）");
                        assert!(agent.history.messages.last().unwrap().tool_calls.is_empty(), "{ctx}: 不许用工具了对话里不能留调用");
                    }
                    DoneReason::Finished => assert_eq!(agent.history.messages.last().unwrap().content, out.text, "{ctx}"),
                }
            }
            Err(e) => {
                assert_eq!((dones, errors), (0, 1), "{ctx}");
                assert!(matches!(events.last(), Some(AgentEvent::Error { kind, .. }) if *kind == e.kind), "{ctx}");
                assert_eq!(e.kind, ErrorKind::Auth, "{ctx}");
            }
        }
    }
}

#[tokio::test]
async fn stop_first_never_asks_the_model_whatever_the_address() {
    let m = start(vec![]).await;
    let real = format!("{}/v1", m.url);
    let addrs = ["这不是网址", "", "http://", "://x", "ftp://x/y", "http://127.0.0.1:1/v1", "http://[::1", real.as_str()];
    for seed in 1..=500u64 {
        let mut r = rng(seed ^ 0x32);
        let addr = *r.pick(&addrs);
        let said = words(&mut r, 5);
        let settings = AgentSettings { english: r.range(0, 1) == 0, thinking: r.range(0, 1) == 0, max_steps: r.range(0, 5) as usize, ..Default::default() };
        let mut agent = Agent::new(ChatClient::new(Provider::custom(addr, "k", "m"), fast(r.range(0, 2) as u32)), settings);
        let (tx, mut rx) = unbounded_channel();
        let stop = CancellationToken::new();
        stop.cancel();
        let listening = r.range(0, 1) == 0;
        if !listening {
            drop(rx);
            let out = agent.run(&mut Ed::default(), &said, &tx, &stop).await;
            assert!(matches!(&out, Ok(o) if o.reason == DoneReason::Cancelled && o.steps == 0 && o.text.is_empty()), "seed {seed} 地址 {addr:?}: {out:?}");
        } else {
            let out = agent.run(&mut Ed::default(), &said, &tx, &stop).await;
            assert!(matches!(&out, Ok(o) if o.reason == DoneReason::Cancelled && o.steps == 0), "seed {seed} 地址 {addr:?}: 按了停止还去问了模型 {out:?}");
            let mut got = vec![];
            while let Ok(e) = rx.try_recv() {
                got.push(e);
            }
            assert_eq!(got, [AgentEvent::Done { reason: DoneReason::Cancelled, steps: 0 }], "seed {seed} 地址 {addr:?}");
        }
        assert_eq!(agent.history.messages, [Message::user(said.as_str())], "seed {seed}");
    }
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(m.requests().len(), 0, "按了停止之后还有请求发到了服务器");
}

#[tokio::test]
async fn cancelling_mid_sentence_keeps_what_was_said() {
    for seed in 1..=8u64 {
        let m = start(vec![Answer::Hang]).await;
        let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings::default());
        let stop = CancellationToken::new();
        let k = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60 + seed * 10)).await;
            k.cancel();
        });
        let (tx, mut rx) = unbounded_channel();
        let out = agent.run(&mut Ed::default(), "说话", &tx, &stop).await.unwrap();
        assert_eq!((out.reason, out.text.as_str(), out.steps), (DoneReason::Cancelled, "想", 0), "seed {seed}");
        assert_eq!(agent.history.messages, [Message::user("说话"), Message::assistant("想")], "seed {seed}");
        let mut last = None;
        while let Ok(e) = rx.try_recv() {
            last = Some(e);
        }
        assert_eq!(last, Some(AgentEvent::Done { reason: DoneReason::Cancelled, steps: 0 }), "seed {seed}");
    }
}

#[tokio::test]
async fn long_tool_results_are_cut_by_characters_never_in_the_middle_of_one() {
    const NOTE: &str = "…（太长，后面截掉了）";
    for seed in 1..=60u64 {
        let mut r = rng(seed ^ 0x33);
        let max = r.range(30, 200) as usize;
        let body_len = |n: usize| serde_json::to_string(&ToolOutput::ok("字".repeat(n), json!({}))).unwrap().chars().count();
        let n = r.range(0, 300) as usize;
        let m = start(vec![calls(&[("t1", "list_clips", json!({}))]), say("好")]).await;
        let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings { max_result_chars: max, ..Default::default() });
        let mut ed = Ed { out_chars: n, ..Default::default() };
        let (tx, _rx) = unbounded_channel();
        agent.run(&mut ed, "看", &tx, &CancellationToken::new()).await.unwrap();
        let tool_msg = agent.history.messages.iter().find(|m| m.role == Role::Tool).unwrap();
        let full = body_len(n);
        if full <= max {
            assert_eq!(tool_msg.content.chars().count(), full, "seed {seed}: 没超限不该动 max={max} n={n}");
            assert!(!tool_msg.content.ends_with(NOTE));
        } else {
            assert_eq!(tool_msg.content.chars().count(), max + NOTE.chars().count(), "seed {seed}: max={max} n={n}");
            assert!(tool_msg.content.ends_with(NOTE), "seed {seed}");
        }
        let wire = m.requests()[1].body["messages"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(wire["content"], tool_msg.content.as_str(), "seed {seed}: 发出去的和存的一致");
    }
}

#[tokio::test]
async fn context_too_long_drops_exactly_one_old_turn_once() {
    let too_long = || Answer::Status(400, json!({ "error": { "message": "maximum context length exceeded" } }), vec![]);
    for seed in 1..=60u64 {
        let mut r = rng(seed ^ 0x34);
        let old_turns = r.range(0, 4) as usize;
        let again_too_long = r.range(0, 3) == 0;
        let mut answers = vec![too_long()];
        if again_too_long {
            answers.push(too_long());
        }
        answers.push(say("好"));
        let m = start(answers).await;
        let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings::default());
        for t in 0..old_turns {
            agent.history.messages.push(Message::user(format!("旧问{t}")));
            agent.history.messages.push(Message::assistant(format!("旧答{t}")));
        }
        let (tx, mut rx) = unbounded_channel();
        let res = agent.run(&mut Ed::default(), "新问", &tx, &CancellationToken::new()).await;
        let got = m.requests();
        let msgs = |g: &mock::Got| g.body["messages"].as_array().unwrap().len();
        let ctx = format!("seed {seed} 旧轮数={old_turns} 重试后又太长={again_too_long}");
        if old_turns == 0 {
            assert_eq!(res.unwrap_err().kind, ErrorKind::ContextTooLong, "{ctx}");
            assert_eq!(got.len(), 1, "{ctx}: 没有可扔的就别再问");
        } else if again_too_long {
            assert_eq!(res.unwrap_err().kind, ErrorKind::ContextTooLong, "{ctx}");
            assert_eq!(got.len(), 2, "{ctx}: 只扔一回");
            assert_eq!(msgs(&got[1]) + 2, msgs(&got[0]), "{ctx}");
        } else {
            assert_eq!(res.unwrap().text, "好", "{ctx}");
            assert_eq!(got.len(), 2, "{ctx}");
            assert_eq!(msgs(&got[1]) + 2, msgs(&got[0]), "{ctx}: 恰好少一问一答");
            let second = got[1].body["messages"].as_array().unwrap();
            assert_eq!(second[1]["content"], if old_turns >= 2 { "旧问1".to_string() } else { "新问".to_string() }, "{ctx}");
            assert_eq!(second.last().unwrap()["content"], "新问", "{ctx}");
            assert_eq!(agent.history.messages.iter().filter(|m| m.role == Role::User).count(), old_turns, "{ctx}");
        }
        let mut errors = 0;
        while let Ok(e) = rx.try_recv() {
            errors += matches!(e, AgentEvent::Error { .. }) as usize;
        }
        assert_eq!(errors, res_is_err(old_turns, again_too_long) as usize, "{ctx}");
    }
}
fn res_is_err(old_turns: usize, again: bool) -> bool {
    old_turns == 0 || again
}

#[tokio::test]
async fn an_invented_price_is_blocked_every_time_it_is_tried() {
    let m = start(vec![calls(&[("t1", "jianji_voice", json!({ "text": "只要299元" }))]), calls(&[("t2", "jianji_voice", json!({ "text": "只要299元" }))]), say("没法写")]).await;
    let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings::default());
    let mut ed = Ed::default();
    let (tx, _rx) = unbounded_channel();
    agent.run(&mut ed, "配个音", &tx, &CancellationToken::new()).await.unwrap();
    assert!(ed.called.is_empty(), "同一个编的价格第二次尝试就放行了：{:?}", ed.called);
    agent.history = serde_json::from_slice(&serde_json::to_vec(&agent.history).unwrap()).unwrap();
    m.push(calls(&[("t3", "jianji_voice", json!({ "text": "只要二百九十九元" }))]));
    m.push(say("没法写"));
    agent.run(&mut ed, "再试一次", &tx, &CancellationToken::new()).await.unwrap();
    assert!(ed.called.is_empty());
    history_ok(&agent.history.messages).unwrap();
}

#[tokio::test]
async fn only_successful_tool_outputs_can_supply_a_price() {
    for ok in [false, true] {
        for truncated in [false, true] {
            let m = start(vec![calls(&[("t2", "jianji_voice", json!({ "text": "只要398元" }))]), say("好")]).await;
            let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings::default());
            let mut call = Message::assistant("");
            call.tool_calls.push(ToolCall { id: "t1".into(), name: "list_clips".into(), arguments: "{}".into() });
            let mut body = serde_json::to_string(&ToolOutput { ok, text: "一天398元，店里拍的".into(), data: Value::Null, previews: vec![] }).unwrap();
            if truncated {
                body.truncate(body.find('，').unwrap());
                body.push_str("…（太长，后面截掉了）");
            }
            agent.history.messages = vec![Message::user("看看素材"), call, Message::tool("t1", body), Message::assistant("好")];
            agent.history.cost_micro = u64::MAX;
            let mut ed = Ed::default();
            let (tx, _rx) = unbounded_channel();
            agent.run(&mut ed, "配音", &tx, &CancellationToken::new()).await.unwrap();
            assert_eq!(ed.called.len(), usize::from(ok));
            assert_eq!(agent.history.cost_micro, u64::MAX);
        }
    }
}

#[tokio::test]
async fn a_price_the_user_gave_runs_and_another_price_does_not() {
    for seed in 1..=40u64 {
        let mut r = rng(seed ^ 0x35);
        let n = r.range(1, 9999) as u64;
        let other = n + r.range(1, 99) as u64;
        let m = start(vec![calls(&[("a", "jianji_voice", json!({ "text": format!("一天{n}元") })), ("b", "jianji_voice", json!({ "text": format!("一天{other}元") }))]), say("好")]).await;
        let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings::default());
        let mut ed = Ed::default();
        let (tx, _rx) = unbounded_channel();
        agent.run(&mut ed, &format!("每天{n}块钱，配个音"), &tx, &CancellationToken::new()).await.unwrap();
        assert_eq!(ed.called.len(), 1, "seed {seed}");
        assert_eq!(ed.called[0].1["text"], format!("一天{n}元"), "seed {seed}");
    }
}

#[tokio::test]
async fn the_step_limit_is_a_real_limit() {
    for max_steps in 0..=4usize {
        for batch in [1usize, 2, 3, 5, 65] {
            let list: Vec<(String, &str, String)> = (0..batch).map(|i| (format!("t{i}"), "list_clips", "{}".to_string())).collect();
            let m = start(vec![calls_raw(&list), say("收尾")]).await;
            let mut agent = Agent::new(ChatClient::new(Provider::custom(&m.url, "k", "m"), fast(0)), AgentSettings { max_steps, ..Default::default() });
            let mut ed = Ed::default();
            let (tx, mut rx) = unbounded_channel();
            let out = agent.run(&mut ed, "看", &tx, &CancellationToken::new()).await.unwrap();
            assert!(out.steps <= max_steps && ed.called.len() <= max_steps, "上限 {max_steps}，一次回复带 {batch} 个调用，实际动手 {}", out.steps);
            assert_eq!(out.steps, batch.min(max_steps));
            assert_eq!(ed.called.len(), out.steps);
            assert_eq!(out.reason, if batch >= max_steps { DoneReason::StepLimit } else { DoneReason::Finished });
            assert_eq!(std::iter::from_fn(|| rx.try_recv().ok()).filter(|ev| matches!(ev, AgentEvent::ToolStart { .. })).count(), out.steps);
            history_ok(&agent.history.messages).unwrap();
            for request in m.requests() {
                wire_ok(&request.body).unwrap();
            }
        }
    }
}
