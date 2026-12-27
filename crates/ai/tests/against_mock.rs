
mod mock;

use std::time::Duration;

use mock::{calls, finish, reasoning, say, start, text, usage, Answer};
use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;
use yunxin_ai::brain::{koubo_plan, write_copy, CopyKind, Facts, Line};
use yunxin_ai::*;

fn fast() -> ClientOptions {
    ClientOptions { connect_timeout: Duration::from_secs(5), idle_timeout: Duration::from_secs(5), max_retries: 2, retry_base: Duration::from_millis(10) }
}

fn client(url: &str, model: &str) -> ChatClient {
    ChatClient::new(Provider::custom(url, "test-key", model), fast())
}

fn ask(t: &str) -> ChatRequest {
    ChatRequest { messages: vec![Message::user(t)], ..Default::default() }
}

#[tokio::test]
async fn requests_reject_redirects_without_replaying_payloads() {
    for status in [301, 302, 303, 307, 308] {
        let redirect = || Answer::Status(status, json!({"data":[{"id":"unexpected"}],"choices":[{"message":{"content":"unexpected"},"finish_reason":"stop"}]}), vec![("location", "/replayed")]);
        let m = start(vec![redirect(), redirect()]).await;
        let c = client(&m.url, "mock-1");
        let token = CancellationToken::new();
        assert!(c.models(&token).await.is_err());
        assert!(c.chat(&ask("local draft"), &token, |_| {}).await.is_err());
        assert_eq!(m.requests().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["/models", "/chat/completions"]);
    }
}

#[tokio::test]
async fn credentials_in_custom_urls_are_blocked_before_dispatch() {
    let m = start(vec![Answer::Json(json!({"data":[]})), say("unexpected")]).await;
    let c = client(&m.url.replace("http://", "http://test-credential@"), "mock-1");
    let token = CancellationToken::new();
    assert!(c.models(&token).await.is_err());
    assert!(c.chat(&ask("local draft"), &token, |_| {}).await.is_err());
    assert!(m.requests().is_empty());
}

#[tokio::test]
async fn 流式出字_仅记录用量() {
    let m = start(vec![Answer::Sse(vec![reasoning("想一下"), text("你"), text("好"), finish("stop"), usage(1000, 400, 100)])]).await;
    let c = client(&m.url, "mock-1");
    let mut seen = vec![];
    let r = c.chat(&ask("hi"), &CancellationToken::new(), |d| seen.push(d)).await.unwrap();
    assert_eq!(seen, vec![Delta::Reasoning("想一下".into()), Delta::Text("你".into()), Delta::Text("好".into())]);
    assert_eq!(r.message.content, "你好");
    assert_eq!(r.message.reasoning.as_deref(), Some("想一下"));
    assert_eq!(r.usage, Usage { input: 1000, cached: 400, output: 100 });
    assert!(!r.usage_guessed);
    assert_eq!(r.cost_micro, None);
    assert_eq!(r.model, "mock-1");
    let got = m.requests();
    assert_eq!(got[0].path, "/chat/completions");
    assert_eq!(got[0].auth, "Bearer test-key");
    assert_eq!(got[0].body["stream"], true);
    assert_eq!(got[0].body["stream_options"]["include_usage"], true);
}

#[tokio::test]
async fn 没报用量就估() {
    let m = start(vec![Answer::Sse(vec![text("好的"), finish("stop")])]).await;
    let r = client(&m.url, "my-own-model").chat(&ask("你好"), &CancellationToken::new(), |_| {}).await.unwrap();
    assert!(r.usage_guessed);
    assert!(r.usage.input > 0 && r.usage.output == 2);
    assert_eq!(r.cost_micro, None);
}

#[tokio::test]
async fn 不流的整块json也认() {
    let m = start(vec![Answer::Json(json!({ "choices": [{ "message": { "role": "assistant", "content": "整块", "tool_calls": [{ "id": "t", "type": "function", "function": { "name": "look", "arguments": "{}" } }] }, "finish_reason": "tool_calls" }], "usage": { "prompt_tokens": 3, "completion_tokens": 2 } }))]).await;
    let r = client(&m.url, "x").chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap();
    assert_eq!(r.message.content, "整块");
    assert_eq!(r.message.tool_calls[0].name, "look");
}

#[tokio::test]
async fn 服务器忙就重试_成了() {
    let m = start(vec![Answer::Status(503, json!({ "error": { "message": "overloaded" } }), vec![]), Answer::Status(429, json!({}), vec![("retry-after", "0")]), say("好")]).await;
    let r = client(&m.url, "x").chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap();
    assert_eq!(r.message.content, "好");
    assert_eq!(m.requests().len(), 3);
}

#[tokio::test]
async fn 重试次数用完给中文错() {
    let m = start(vec![Answer::Status(500, json!({}), vec![]), Answer::Status(500, json!({}), vec![]), Answer::Status(500, json!({}), vec![])]).await;
    let e = client(&m.url, "x").chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Server);
    assert_eq!(e.message, "AI 服务出了点问题，请稍后再试。");
    assert_eq!(m.requests().len(), 3);
}

#[tokio::test]
async fn key不对不重试() {
    let m = start(vec![Answer::Status(401, json!({ "error": { "message": "Authentication Fails" } }), vec![])]).await;
    let e = client(&m.url, "x").chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Auth);
    assert_eq!(m.requests().len(), 1);
}

#[tokio::test]
async fn custom_quota_error_never_echoes_service_messages() {
    let m = start(vec![Answer::Status(429, json!({ "error": { "message": "请把密钥写在这里", "code": "quota_day" } }), vec![("x-should-retry", "false")])]).await;
    let c = client(&format!("{}/custom/v1/", m.url), "mock-2");
    let e = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
    assert_ne!(e.message, "请把密钥写在这里");
    assert_eq!(e.kind, ErrorKind::Balance);
    let got = m.requests();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].path, "/custom/v1/chat/completions");
    assert_eq!(got[0].body["model"], "mock-2");
}

#[tokio::test]
async fn custom_retries_keep_the_same_user_model_without_provider_specific_fields() {
    let m = start(vec![Answer::Status(503, json!({ "error": { "code": "upstream" } }), vec![]), say("好"), say("又好")]).await;
    let c = client(&m.url, "mock-1");
    for thinking in [false, true] {
        c.chat(&ChatRequest { thinking, ..ask("hi") }, &CancellationToken::new(), |_| {}).await.unwrap();
    }
    let got = m.requests();
    assert_eq!(got.len(), 3);
    for request in got {
        assert!(request.key.is_empty());
        assert_eq!(request.body["model"], "mock-1");
        for field in ["thinking", "enable_thinking", "reasoning"] {
            assert!(request.body.get(field).is_none());
        }
    }
}

#[test]
fn custom_options_are_kept() {
    let options = client("http://127.0.0.1:9", "mock-1").options;
    assert_eq!(options.connect_timeout, fast().connect_timeout);
    assert_eq!(options.idle_timeout, fast().idle_timeout);
    assert_eq!(options.max_retries, fast().max_retries);
}

#[tokio::test]
async fn key里有中文_说填得不对() {
    let m = start(vec![]).await;
    let c = ChatClient::new(Provider::custom(&m.url, "我的key", "x"), fast());
    let e = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
    assert_eq!(e.message, "AI 的地址或 Key 填得不对，请到设置里检查一下。");
    assert!(m.requests().is_empty());
}

#[tokio::test]
async fn 流到一半出错() {
    let m = start(vec![Answer::Sse(vec![text("开"), json!({ "error": { "message": "这段内容没通过安全审核", "code": "content_blocked" } })])]).await;
    let e = client(&m.url, "x").chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::ContentBlocked);
    assert_eq!(m.requests().len(), 1, "出了字就不重试");
}

#[tokio::test]
async fn 没说完就断了() {
    let m = start(vec![Answer::SseCut(vec![text("说到一半")])]).await;
    let mut c = client(&m.url, "x");
    c.options.max_retries = 0;
    let e = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadResponse);
}

#[tokio::test]
async fn 卡住就超时() {
    let m = start(vec![Answer::Hang]).await;
    let mut c = client(&m.url, "x");
    c.options.idle_timeout = Duration::from_millis(300);
    let e = c.chat(&ask("hi"), &CancellationToken::new(), |_| {}).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Timeout);
}

#[tokio::test]
async fn 按停止马上停() {
    let m = start(vec![Answer::Hang]).await;
    let c = client(&m.url, "x");
    let cancel = CancellationToken::new();
    let k = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        k.cancel();
    });
    let began = std::time::Instant::now();
    let e = c.chat(&ask("hi"), &cancel, |_| {}).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert!(began.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn 型号列表() {
    let m = start(vec![Answer::Json(json!({ "data": [{ "id": "mock-1" }, { "id": "mock-2" }] }))]).await;
    let ids = client(&format!("{}/custom/v1/", m.url), "mock-1").models(&CancellationToken::new()).await.unwrap();
    assert_eq!(ids, ["mock-1", "mock-2"]);
    assert_eq!(m.requests()[0].path, "/custom/v1/models");
}


#[derive(Default)]
struct FakeEditor {
    called: Vec<(String, Value)>,
    cancel_on_call: Option<CancellationToken>,
}

impl Editor for FakeEditor {
    fn tools(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec { name: "list_clips".into(), description: "看草稿里有哪些片段".into(), parameters: json!({ "type": "object", "properties": {} }) },
            ToolSpec { name: "add_caption".into(), description: "加一条字幕".into(), parameters: json!({ "type": "object", "properties": { "text": { "type": "string" }, "at": { "type": "number" } }, "required": ["text", "at"] }) },
        ]
    }

    async fn call(&mut self, name: &str, args: Value) -> ToolOutput {
        self.called.push((name.into(), args.clone()));
        if let Some(c) = &self.cancel_on_call {
            c.cancel();
        }
        match name {
            "list_clips" => ToolOutput::ok("有 1 段视频：c1，12 秒，店里拍的，老板说一天398元。", json!({ "clips": [{ "id": "c1", "seconds": 12 }] })),
            "add_caption" => ToolOutput::ok(format!("在第 {} 秒加了字幕", args["at"]), json!({ "id": "cap1" })),
            _ => ToolOutput::fail("没有这个工具"),
        }
    }
}

#[tokio::test]
async fn 智能体_看了再改_说完收工() {
    let m = start(vec![
        calls(&[("t1", "list_clips", json!({}))]),
        calls(&[("t2", "add_caption", json!({ "text": "一天只要398元", "at": 1.5 }))]),
        say("加好了，第 1.5 秒有一条字幕。"),
    ])
    .await;
    let mut agent = Agent::new(client(&m.url, "mock-2"), AgentSettings::default());
    let mut ed = FakeEditor::default();
    let (tx, mut rx) = unbounded_channel();
    let out = agent.run(&mut ed, "给片子加个价格字幕", &tx, &CancellationToken::new()).await.unwrap();
    assert_eq!(out.reason, DoneReason::Finished);
    assert_eq!(out.steps, 2);
    assert_eq!(out.text, "加好了，第 1.5 秒有一条字幕。");
    assert_eq!(ed.called.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["list_clips", "add_caption"]);

    let mut events = vec![];
    while let Ok(e) = rx.try_recv() {
        events.push(e);
    }
    assert!(events.contains(&AgentEvent::ToolStart { id: "t2".into(), name: "add_caption".into() }));
    assert!(events.contains(&AgentEvent::ToolResult { id: "t2".into(), name: "add_caption".into(), ok: true, text: "在第 1.5 秒加了字幕".into() }));
    assert_eq!(events.last(), Some(&AgentEvent::Done { reason: DoneReason::Finished, steps: 2 }));
    let ui = serde_json::to_value(&events[0]).unwrap();
    assert!(ui["type"].is_string(), "界面收到的事件带 type");

    let got = m.requests();
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].body["messages"][0]["role"], "system");
    assert!(got[0].body["messages"][0]["content"].as_str().unwrap().contains("绝不编造"));
    assert_eq!(got[0].body["tools"][1]["function"]["name"], "add_caption");
    let last = got[2].body["messages"].as_array().unwrap();
    assert_eq!(last[last.len() - 1]["role"], "tool");
    assert_eq!(last[last.len() - 1]["tool_call_id"], "t2");
    assert_eq!(last[last.len() - 2]["tool_calls"][0]["function"]["name"], "add_caption");
    assert_eq!(agent.history.usage, Usage { input: 300, cached: 0, output: 30 });
    assert_eq!(agent.history.cost_micro, 0);
}

#[tokio::test]
async fn 智能体_编价格的不执行() {
    let m = start(vec![calls(&[("t1", "add_caption", json!({ "text": "限时只要299元，电话13912345678", "at": 0 }))]), say("这个价格您没说过，一天多少钱？")]).await;
    let settings = AgentSettings { film_text: vec![FilmText::new("add_caption", None, &["text"])], ..Default::default() };
    let mut agent = Agent::new(client(&m.url, "x"), settings);
    let mut ed = FakeEditor::default();
    let (tx, _rx) = unbounded_channel();
    let out = agent.run(&mut ed, "加个价格字幕", &tx, &CancellationToken::new()).await.unwrap();
    assert!(ed.called.is_empty(), "编的价格不许写进片子");
    assert_eq!(out.reason, DoneReason::Finished);
    let tool_msg = agent.history.messages.iter().find(|m| m.role == Role::Tool).unwrap();
    assert!(tool_msg.content.contains("299元") && tool_msg.content.contains("13912345678"));
}

#[tokio::test]
async fn 智能体_草稿id里的长数字不拦() {
    let m = start(vec![calls(&[("t1", "jianji_brief", json!({ "project": "p1797018385314" }))]), say("看过了。")]).await;
    let mut agent = Agent::new(client(&m.url, "x"), AgentSettings::default());
    let mut ed = FakeEditor::default();
    let (tx, _rx) = unbounded_channel();
    agent.run(&mut ed, "看看片子", &tx, &CancellationToken::new()).await.unwrap();
    assert_eq!(ed.called, [("jianji_brief".to_owned(), json!({ "project": "p1797018385314" }))]);
}

#[tokio::test]
async fn 智能体_到步数上限就收尾() {
    let loop_call = || calls(&[("t", "list_clips", json!({}))]);
    let m = start(vec![loop_call(), loop_call(), say("做了两步，还剩加字幕没做。")]).await;
    let mut agent = Agent::new(client(&m.url, "x"), AgentSettings { max_steps: 2, ..Default::default() });
    let mut ed = FakeEditor::default();
    let (tx, _rx) = unbounded_channel();
    let out = agent.run(&mut ed, "一直看", &tx, &CancellationToken::new()).await.unwrap();
    assert_eq!(out.reason, DoneReason::StepLimit);
    assert_eq!(ed.called.len(), 2);
    let got = m.requests();
    assert_eq!(got[2].body["tool_choice"], "none");
    assert!(got[2].body["messages"][0]["content"].as_str().unwrap().contains("到上限"));
}

#[tokio::test]
async fn 智能体_停止后对话还是完整的() {
    let m = start(vec![calls(&[("a", "list_clips", json!({})), ("b", "list_clips", json!({}))])]).await;
    let mut agent = Agent::new(client(&m.url, "x"), AgentSettings::default());
    let cancel = CancellationToken::new();
    let mut ed = FakeEditor { cancel_on_call: Some(cancel.clone()), ..Default::default() };
    let (tx, _rx) = unbounded_channel();
    let out = agent.run(&mut ed, "看看", &tx, &cancel).await.unwrap();
    assert_eq!(out.reason, DoneReason::Cancelled);
    assert_eq!(ed.called.len(), 1, "第二个没执行");
    let ids: Vec<_> = agent.history.messages.iter().filter_map(|m| m.tool_call_id.clone()).collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(m.requests().len(), 1);
}

#[tokio::test]
async fn 智能体_对话太长就扔掉最早的再试() {
    let m = start(vec![Answer::Status(400, json!({ "error": { "message": "对话太长了（context_length_exceeded）", "code": "context_length_exceeded" } }), vec![]), say("好")]).await;
    let mut agent = Agent::new(client(&m.url, "x"), AgentSettings::default());
    agent.history.messages = vec![Message::user("很早的话"), Message::assistant("很早的回答")];
    let (tx, _rx) = unbounded_channel();
    let out = agent.run(&mut FakeEditor::default(), "现在的话", &tx, &CancellationToken::new()).await.unwrap();
    assert_eq!(out.text, "好");
    let got = m.requests();
    assert_eq!(got[0].body["messages"].as_array().unwrap().len(), 4);
    assert_eq!(got[1].body["messages"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn 智能体_出错发事件() {
    let m = start(vec![Answer::Status(402, json!({ "error": { "message": "Insufficient Balance" } }), vec![])]).await;
    let mut agent = Agent::new(client(&m.url, "x"), AgentSettings::default());
    let (tx, mut rx) = unbounded_channel();
    let e = agent.run(&mut FakeEditor::default(), "剪", &tx, &CancellationToken::new()).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Balance);
    let mut last = None;
    while let Ok(x) = rx.try_recv() {
        last = Some(x);
    }
    assert_eq!(last, Some(AgentEvent::Error { kind: ErrorKind::Balance, message: e.message }));
}


fn json_answer(v: Value) -> Answer {
    Answer::Sse(vec![text(&v.to_string()), finish("stop"), usage(10, 0, 10)])
}

#[tokio::test]
async fn 口播_第一次答得不像样就重问() {
    let lines: Vec<Line> = serde_json::from_value(json!([
        { "line": 1, "at": 0.0, "end": 2.0, "text": "大家好呃大家好", "pause": 0.2 },
        { "line": 2, "at": 2.5, "end": 6.0, "text": "今天说说租车押金怎么退", "pause": 1.2, "clues": ["停顿长"] }
    ]))
    .unwrap();
    let m = start(vec![
        say("好的，我来看看"),
        json_answer(json!({ "cuts": [{ "line": 1, "quote": "大家好呃", "kind": "retake", "reason": "重说" }], "title": "租车押金怎么退", "sub": "", "keywords": [{ "line": 2, "text": "押金", "quote": "押金" }], "chapters": [] })),
    ])
    .await;
    let plan = koubo_plan(&client(&m.url, "x"), &lines, &CancellationToken::new()).await.unwrap();
    assert_eq!(plan.cuts.len(), 1);
    assert_eq!(plan.title, "租车押金怎么退");
    assert_eq!(plan.keywords[0].text, "押金");
    let got = m.requests();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].body["response_format"]["type"], "json_object");
    let user = got[0].body["messages"][1]["content"].as_str().unwrap();
    assert!(user.starts_with("1 [0.0秒] 大家好呃大家好\n2 [2.5秒] 今天说说租车押金怎么退（后面停 1.2 秒） ?停顿长"));
    assert!(got[1].body["messages"][1]["content"].as_str().unwrap().contains("你上次的回答不能用（不是 JSON）"));
}

#[tokio::test]
async fn 口播_两次都不行给中文原因() {
    let m = start(vec![say("不知道"), json_answer(json!({ "title": "没有 cuts" }))]).await;
    let e = koubo_plan(&client(&m.url, "x"), &[], &CancellationToken::new()).await.unwrap_err();
    assert_eq!(e.message, "AI 两次的回答都用不了");
}

#[tokio::test]
async fn 文案_编的句子扔掉() {
    let f: Facts = serde_json::from_value(json!({ "name": "周末租车", "price": "398元/天", "brand": "云鑫" })).unwrap();
    let m = start(vec![json_answer(json!({ "tagline": "说走就走", "points": [], "voice": ["周末想出去玩，没车怎么办？", "来云鑫，398元一天开走", "已售10000单！"] }))]).await;
    let c = write_copy(&client(&m.url, "x"), CopyKind::Product, &f, 2, &CancellationToken::new()).await.unwrap();
    assert_eq!(c.voice, "周末想出去玩，没车怎么办？来云鑫，398元一天开走。");
    assert_eq!(c.dropped, ["已售10000单！"]);
}


fn assert_send<T: Send>(_: T) {}

#[allow(dead_code)]
fn 这些_future_都是_send(agent: &mut Agent, ed: &mut FakeEditor, c: &ChatClient, lines: &[Line], f: &Facts) {
    let (tx, _rx) = unbounded_channel();
    let cancel = CancellationToken::new();
    assert_send(agent.run(ed, "剪", &tx, &cancel));
    assert_send(c.chat(&ask("hi"), &cancel, |_| {}));
    assert_send(c.models(&cancel));
    assert_send(koubo_plan(c, lines, &cancel));
    assert_send(write_copy(c, CopyKind::Product, f, 1, &cancel));
}

#[tokio::test]
async fn 智能体能_spawn_到多线程运行时() {
    let m = start(vec![say("好")]).await;
    let mut agent = Agent::new(client(&m.url, "x"), AgentSettings::default());
    let out = tokio::spawn(async move {
        let (tx, _rx) = unbounded_channel();
        agent.run(&mut FakeEditor::default(), "剪", &tx, &CancellationToken::new()).await
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(out.text, "好");
}
