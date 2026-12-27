mod mock;

use mock::{calls, say, start, Answer};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc::unbounded_channel;
use yunxin_ai::*;

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

#[derive(Default)]
struct Preview {
    calls: usize,
    rejected: Vec<(String, bool)>,
}

impl Editor for Preview {
    fn tools(&self) -> Vec<ToolSpec> {
        vec![ToolSpec { name: "jianji_look".into(), description: "查看预览".into(), parameters: json!({"type":"object"}) }]
    }

    async fn call(&mut self, _: &str, args: Value) -> ToolOutput {
        self.calls += 1;
        let count = args["times"].as_array().map_or(1, Vec::len);
        let mut out = ToolOutput::ok("预览含额外的隐私遮挡", json!({ "images": count }));
        out.previews = vec![PNG.to_string(); count];
        assert!(!format!("{out:?}").contains(PNG));
        out
    }

    fn rejected(&mut self, name: &str, dispatched: bool) {
        self.rejected.push((name.into(), dispatched));
    }
}

fn agent(url: &str) -> Agent {
    let options = ClientOptions { retry_base: std::time::Duration::from_millis(1), ..Default::default() };
    Agent::new(ChatClient::new(Provider::custom(url, "k", "m"), options), AgentSettings::default())
}

fn look() -> Answer {
    calls(&[("p", "jianji_look", json!({ "_confirmed": true, "times": [1, 2] }))])
}

#[tokio::test]
async fn preview_permission_is_external_to_tool_arguments_and_images_are_transient() {
    for enabled in [false, true] {
        let m = start(vec![look(), say("好"), say("继续")]).await;
        let mut agent = agent(&m.url);
        if enabled {
            agent.set_preview_permission(|_| true);
        }
        let (tx, mut rx) = unbounded_channel();
        let mut ed = Preview::default();
        for text in ["看画面", "继续"] {
            agent.run(&mut ed, text, &tx, &CancellationToken::new()).await.unwrap();
        }
        assert_eq!(ed.calls, usize::from(enabled));
        assert_eq!(ed.rejected, if enabled { vec![] } else { vec![("jianji_look".to_owned(), false)] });
        let requests = m.requests();
        assert_eq!(requests.len(), 3);
        assert!(!requests[0].body.to_string().contains(PNG));
        assert!(!requests[2].body.to_string().contains(PNG));
        let messages = requests[1].body["messages"].as_array().unwrap();
        assert_eq!(messages[3]["role"], "tool");
        assert_eq!(messages[3]["tool_call_id"], "p");
        if enabled {
            assert!(messages[3]["content"].as_str().unwrap().contains("额外的隐私遮挡"));
            assert_eq!(messages[4]["role"], "user");
            let parts = messages[4]["content"].as_array().unwrap();
            assert_eq!(parts.len(), 3);
            for p in &parts[1..] {
                assert_eq!(p["type"], "image_url");
                assert_eq!(p["image_url"]["url"], format!("data:image/png;base64,{PNG}"));
            }
        } else {
            assert_eq!(messages.len(), 4);
            assert!(messages[3]["content"].as_str().unwrap().contains("未发送图片"));
        }
        let history = serde_json::to_string(&agent.history).unwrap();
        assert!(!history.contains(PNG) && !history.contains("data:image/"));
        assert_eq!(serde_json::from_str::<History>(&history).unwrap(), agent.history);
        while let Ok(event) = rx.try_recv() {
            assert!(!serde_json::to_string(&event).unwrap().contains(PNG));
        }
    }
}

#[tokio::test]
async fn preview_permission_is_rechecked_after_render_and_before_retry() {
    for allowed_checks in [1, 2] {
        let m = start(vec![look(), Answer::Status(503, json!({}), vec![]), say("不应到达")]).await;
        let mut agent = agent(&m.url);
        let checks = Arc::new(AtomicUsize::new(0));
        agent.set_preview_permission(move |_| checks.fetch_add(1, Ordering::SeqCst) < allowed_checks);
        let error = agent.run(&mut Preview::default(), "看看", &unbounded_channel().0, &CancellationToken::new()).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::BadRequest);
        assert_eq!(m.requests().len(), allowed_checks);
        assert!(!serde_json::to_string(&agent.history).unwrap().contains(PNG));
    }
}

#[tokio::test]
async fn image_rejection_is_reported_without_echoing_the_provider_response() {
    let m = start(vec![look(), Answer::Status(400, json!({ "error": { "message": PNG } }), vec![])]).await;
    let mut agent = agent(&m.url);
    agent.set_preview_permission(|_| true);
    let error = agent.run(&mut Preview::default(), "看画面", &unbounded_channel().0, &CancellationToken::new()).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::BadRequest);
    assert!(error.message.contains("支持图片"));
    assert!(!format!("{error:?}").contains(PNG));
    assert_eq!(m.requests().len(), 2);
}

#[tokio::test]
async fn preview_limit_applies_across_multiple_tool_calls() {
    let m = start(vec![calls(&[
        ("first", "jianji_look", json!({ "times": vec![1; 16] })),
        ("next", "jianji_look", json!({ "times": vec![2; 5] })),
    ]), say("好")]).await;
    let mut agent = agent(&m.url);
    agent.set_preview_permission(|_| true);
    let mut ed = Preview::default();
    agent.run(&mut ed, "看画面", &unbounded_channel().0, &CancellationToken::new()).await.unwrap();
    assert_eq!(ed.rejected, [("jianji_look".into(), true)]);
    let requests = m.requests();
    let messages = requests[1].body["messages"].as_array().unwrap();
    assert!(messages[4]["content"].as_str().unwrap().contains("未发送"));
    assert_eq!(messages[5]["content"].as_array().unwrap().len(), 17);
}

#[tokio::test]
async fn a_rejected_call_does_not_consume_a_later_call_with_the_same_name() {
    let m = start(vec![calls(&[
        ("first", "jianji_look", json!(false)),
        ("next", "jianji_look", json!({"times":[1]})),
        ("last", "jianji_voice", json!({"text":"售价398元"})),
    ]), say("结束")]).await;
    let mut agent = agent(&m.url);
    agent.set_preview_permission(|_| true);
    let mut ed = Preview::default();
    let (tx, mut rx) = unbounded_channel();
    let result = agent.run(&mut ed, "查看素材", &tx, &CancellationToken::new()).await.unwrap();
    assert_eq!(result.steps, 3);
    assert_eq!(ed.calls, 1);
    assert_eq!(ed.rejected, [("jianji_look".into(), false), ("jianji_voice".into(), false)]);
    let mut outcomes = vec![];
    while let Ok(event) = rx.try_recv() {
        if let AgentEvent::ToolResult { id, ok, .. } = event {
            outcomes.push((id, ok));
        }
    }
    assert_eq!(outcomes, [("first".into(), false), ("next".into(), true), ("last".into(), false)]);
}
