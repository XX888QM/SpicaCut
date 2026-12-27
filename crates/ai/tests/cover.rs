
mod mock;

use std::time::Duration;

use mock::{finish, start, text, usage, Answer};
use serde_json::{json, Value};
use yunxin_ai::cover::{design, CoverAsk};
use yunxin_ai::*;

fn client(url: &str) -> ChatClient {
    let fast = ClientOptions { connect_timeout: Duration::from_secs(5), idle_timeout: Duration::from_secs(5), max_retries: 2, retry_base: Duration::from_millis(10) };
    ChatClient::new(Provider::custom(url, "test-key", "x"), fast)
}

fn json_answer(v: Value) -> Answer {
    Answer::Sse(vec![text(&v.to_string()), finish("stop"), usage(10, 0, 10)])
}

fn ask() -> CoverAsk {
    CoverAsk {
        name: "周末租车".into(),
        seconds: 42.0,
        size: (1080, 1920),
        place: "抖音".into(),
        words: vec!["今天说说租车押金怎么退".into(), "一天只要88块".into()],
        styles: vec![("classic".into(), "白字黑边".into()), ("pop".into(), "黄字黑边".into()), ("tag-red".into(), "红底白字".into())],
        ..Default::default()
    }
}

#[tokio::test]
async fn 编的扔掉_都不能用就重问() {
    let m = start(vec![
        json_answer(json!({ "designs": [{ "style": "pop", "title": "只要66元" }, { "style": "classic", "title": "销量第一" }, { "style": "neon", "title": "押金攻略" }] })),
        json_answer(json!({ "designs": [
            { "style": "pop", "title": "押金怎么退", "sub": "一天88块", "why": "大字醒目" },
            { "style": "tag-red", "title": "租车押金", "sub": "只要66块", "why": "副标题编了价格" },
            { "style": "classic", "title": "租车不踩坑", "sub": "", "why": "简洁" }
        ] })),
    ])
    .await;
    let d = design(&client(&m.url), &ask(), &CancellationToken::new()).await.unwrap();
    assert_eq!(d.iter().map(|x| (x.style.as_str(), x.title.as_str())).collect::<Vec<_>>(), [("pop", "押金怎么退"), ("classic", "租车不踩坑")]);
    let got = m.requests();
    assert_eq!(got.len(), 2, "第一次一版都不能用，要重问一次");
    let first = got[0].body["messages"][1]["content"].as_str().unwrap();
    assert!(first.contains("- 今天说说租车押金怎么退") && first.contains("- tag-red：红底白字") && first.contains("1080×1920，用在抖音"));
    assert!(got[1].body["messages"][1]["content"].as_str().unwrap().contains("你上次的回答不能用（没有能用的设计"));
}

#[tokio::test]
async fn 两次都不能用给中文原因() {
    let m = start(vec![json_answer(json!({ "designs": [] })), json_answer(json!({ "designs": [{ "style": "pop", "title": "周六开业" }] }))]).await;
    let e = design(&client(&m.url), &ask(), &CancellationToken::new()).await.unwrap_err();
    assert_eq!(e.message, "AI 两次的回答都用不了");
}
