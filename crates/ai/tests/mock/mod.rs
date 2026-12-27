
#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub enum Answer {
    Sse(Vec<Value>),
    SseCut(Vec<Value>),
    Status(u16, Value, Vec<(&'static str, &'static str)>),
    Hang,
    Json(Value),
    Bytes(&'static str, Vec<u8>),
}

#[derive(Debug, Clone)]
pub struct Got {
    pub method: String,
    pub path: String,
    pub auth: String,
    pub key: String,
    pub body: Value,
}

type Queue = Arc<Mutex<std::collections::VecDeque<Answer>>>;

pub struct Mock {
    pub url: String,
    pub got: Arc<Mutex<Vec<Got>>>,
    queue: Queue,
}

impl Mock {
    pub fn push(&self, a: Answer) {
        self.queue.lock().unwrap().push_back(a);
    }

    pub fn requests(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

pub async fn start(answers: Vec<Answer>) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let got = Arc::new(Mutex::new(vec![]));
    let queue: Queue = Arc::new(Mutex::new(answers.into_iter().collect()));
    let (g, q) = (got.clone(), queue.clone());
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { return };
            let (g, queue) = (g.clone(), q.clone());
            tokio::spawn(async move {
                let mut buf = vec![];
                let mut tmp = [0u8; 8192];
                let head_end = loop {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let header = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_owned())).unwrap_or_default();
                let len: usize = header("content-length").parse().unwrap_or(0);
                while buf.len() < head_end + len {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let first: Vec<&str> = head.lines().next().unwrap_or("").split(' ').collect();
                let body = serde_json::from_slice(&buf[head_end..]).unwrap_or(Value::Null);
                g.lock().unwrap().push(Got { method: first[0].into(), path: first.get(1).copied().unwrap_or("").into(), auth: header("authorization"), key: header("idempotency-key"), body });
                let answer = queue.lock().unwrap().pop_front();
                let sse_head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
                match answer {
                    Some(Answer::Sse(chunks)) => {
                        let _ = sock.write_all(sse_head.as_bytes()).await;
                        for c in chunks {
                            let _ = sock.write_all(format!("data: {c}\n\n").as_bytes()).await;
                            let _ = sock.flush().await;
                        }
                        let _ = sock.write_all(b"data: [DONE]\n\n").await;
                    }
                    Some(Answer::SseCut(chunks)) => {
                        let _ = sock.write_all(sse_head.as_bytes()).await;
                        for c in chunks {
                            let _ = sock.write_all(format!("data: {c}\n\n").as_bytes()).await;
                        }
                    }
                    Some(Answer::Hang) => {
                        let _ = sock.write_all(sse_head.as_bytes()).await;
                        let _ = sock.write_all(format!("data: {}\n\n", text("想")).as_bytes()).await;
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                    Some(Answer::Json(v)) => write(&mut sock, 200, &v, &[]).await,
                    Some(Answer::Bytes(t, b)) => {
                        let head = format!("HTTP/1.1 200 OK\r\ncontent-type: {t}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", b.len());
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(&b).await;
                    }
                    Some(Answer::Status(st, v, h)) => write(&mut sock, st, &v, &h).await,
                    None => write(&mut sock, 500, &json!({ "error": { "message": "mock: no more answers" } }), &[]).await,
                }
                let _ = sock.shutdown().await;
            });
        }
    });
    Mock { url, got, queue }
}

async fn write(sock: &mut tokio::net::TcpStream, status: u16, v: &Value, headers: &[(&str, &str)]) {
    let body = v.to_string();
    let extra: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    let resp = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n{extra}connection: close\r\n\r\n{body}", body.len());
    let _ = sock.write_all(resp.as_bytes()).await;
}


pub fn text(t: &str) -> Value {
    json!({ "choices": [{ "index": 0, "delta": { "content": t }, "finish_reason": null }] })
}

pub fn reasoning(t: &str) -> Value {
    json!({ "choices": [{ "index": 0, "delta": { "reasoning_content": t }, "finish_reason": null }] })
}

pub fn tool(index: u32, id: &str, name: &str, args: &Value) -> Vec<Value> {
    let a = args.to_string();
    let mid = a.char_indices().nth(a.chars().count() / 2).map_or(0, |(i, _)| i);
    vec![
        json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{ "index": index, "id": id, "type": "function", "function": { "name": name, "arguments": &a[..mid] } }] } }] }),
        json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{ "index": index, "function": { "arguments": &a[mid..] } }] } }] }),
    ]
}

pub fn finish(reason: &str) -> Value {
    json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": reason }] })
}

pub fn usage(input: u64, cached: u64, output: u64) -> Value {
    json!({ "choices": [], "usage": { "prompt_tokens": input, "completion_tokens": output, "prompt_tokens_details": { "cached_tokens": cached } } })
}

pub fn say(t: &str) -> Answer {
    let mut v: Vec<Value> = t.chars().map(|c| text(&c.to_string())).collect();
    v.push(finish("stop"));
    v.push(usage(100, 0, 10));
    Answer::Sse(v)
}

pub fn calls(list: &[(&str, &str, Value)]) -> Answer {
    let mut v = vec![];
    for (i, (id, name, args)) in list.iter().enumerate() {
        v.extend(tool(i as u32, id, name, args));
    }
    v.push(finish("tool_calls"));
    v.push(usage(100, 0, 10));
    Answer::Sse(v)
}
