
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

fn read_request(s: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let head_end = loop {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let len: usize = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse().ok())).unwrap_or(0);
    while buf.len() < head_end + len {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let first = head.lines().next().unwrap_or("").to_string();
    Some((first, head, buf[head_end..].to_vec()))
}

fn respond(s: &mut TcpStream, status: u16, ctype: &str, body: &str) {
    let r = format!("HTTP/1.1 {status} X\r\ncontent-type: {ctype}\r\naccess-control-allow-origin: *\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    let _ = s.write_all(r.as_bytes());
}

#[derive(Default)]
struct Inner {
    cmds: Mutex<VecDeque<String>>,
    cmd_cv: Condvar,
    results: Mutex<VecDeque<String>>,
    res_cv: Condvar,
    hello: AtomicBool,
}

pub struct Hook {
    pub port: u16,
    inner: Arc<Inner>,
}

impl Hook {
    pub fn start() -> std::io::Result<Hook> {
        let l = TcpListener::bind("127.0.0.1:0")?;
        let port = l.local_addr()?.port();
        let inner = Arc::new(Inner::default());
        let i2 = inner.clone();
        std::thread::spawn(move || {
            for conn in l.incoming().flatten() {
                let i = i2.clone();
                std::thread::spawn(move || serve(conn, &i));
            }
        });
        Ok(Hook { port, inner })
    }

    pub fn hello(&self) -> bool {
        self.inner.hello.load(Ordering::SeqCst)
    }

    pub fn run(&self, js: &str, timeout: Duration) -> Result<Value, String> {
        self.inner.results.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.inner.cmds.lock().unwrap_or_else(|e| e.into_inner()).push_back(js.to_string());
        self.inner.cmd_cv.notify_all();
        let end = Instant::now() + timeout;
        let mut q = self.inner.results.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(r) = q.pop_front() {
                let v: Value = serde_json::from_str(&r).map_err(|e| format!("页面回的不是 JSON：{e}：{r}"))?;
                return match v.get("err") {
                    Some(e) => Err(e.as_str().map(str::to_string).unwrap_or_else(|| e.to_string())),
                    None => Ok(v.get("ok").cloned().unwrap_or(Value::Null)),
                };
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("页面 {} 秒没回结果", timeout.as_secs()));
            }
            q = self.inner.res_cv.wait_timeout(q, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

fn serve(mut s: TcpStream, i: &Inner) {
    let Some((first, _, body)) = read_request(&mut s) else { return };
    let path = first.split_whitespace().nth(1).unwrap_or("");
    if first.starts_with("OPTIONS") {
        let r = "HTTP/1.1 204 X\r\naccess-control-allow-origin: *\r\naccess-control-allow-headers: *\r\naccess-control-allow-methods: *\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
        let _ = s.write_all(r.as_bytes());
        return;
    }
    match path {
        "/hello" => {
            i.hello.store(true, Ordering::SeqCst);
            respond(&mut s, 200, "text/plain", "ok");
        }
        "/next" => {
            let end = Instant::now() + Duration::from_secs(20);
            let mut q = i.cmds.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(c) = q.pop_front() {
                    respond(&mut s, 200, "text/plain; charset=utf-8", &c);
                    return;
                }
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    respond(&mut s, 200, "text/plain", "");
                    return;
                }
                q = i.cmd_cv.wait_timeout(q, left).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
        "/result" => {
            i.results.lock().unwrap_or_else(|e| e.into_inner()).push_back(String::from_utf8_lossy(&body).into_owned());
            i.res_cv.notify_all();
            respond(&mut s, 200, "text/plain", "ok");
        }
        _ => respond(&mut s, 404, "text/plain", "no"),
    }
}


type Answers = Arc<Mutex<VecDeque<Vec<Value>>>>;

pub struct Mock {
    pub url: String,
    answers: Answers,
    pub got: Arc<Mutex<Vec<Value>>>,
}

impl Mock {
    pub fn start() -> std::io::Result<Mock> {
        let l = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://127.0.0.1:{}/v1", l.local_addr()?.port());
        let answers: Answers = Arc::default();
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (a2, g2) = (answers.clone(), got.clone());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let (a, g) = (a2.clone(), g2.clone());
                std::thread::spawn(move || {
                    let Some((first, _, body)) = read_request(&mut s) else { return };
                    if !first.contains("/chat/completions") {
                        respond(&mut s, 404, "application/json", r#"{"error":{"message":"mock: only chat/completions"}}"#);
                        return;
                    }
                    g.lock().unwrap_or_else(|e| e.into_inner()).push(serde_json::from_slice(&body).unwrap_or(Value::Null));
                    let next = a.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                    match next {
                        Some(chunks) => {
                            let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n");
                            for c in chunks {
                                let _ = s.write_all(format!("data: {c}\n\n").as_bytes());
                                let _ = s.flush();
                                std::thread::sleep(Duration::from_millis(5));
                            }
                            let _ = s.write_all(b"data: [DONE]\n\n");
                        }
                        None => respond(&mut s, 500, "application/json", r#"{"error":{"message":"mock: no more answers"}}"#),
                    }
                });
            }
        });
        Ok(Mock { url, answers, got })
    }

    pub fn push(&self, chunks: Vec<Value>) {
        self.answers.lock().unwrap_or_else(|e| e.into_inner()).push_back(chunks);
    }
}

pub fn say(t: &str) -> Vec<Value> {
    let mut v: Vec<Value> = t.chars().map(|c| json!({"choices":[{"index":0,"delta":{"content":c.to_string()},"finish_reason":null}]})).collect();
    v.push(json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}));
    v.push(json!({"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":10}}));
    v
}

pub fn calls(list: &[(&str, &str, Value)]) -> Vec<Value> {
    let mut v = Vec::new();
    for (i, (id, name, args)) in list.iter().enumerate() {
        let a = args.to_string();
        let mid = a.char_indices().nth(a.chars().count() / 2).map_or(0, |(k, _)| k);
        v.push(json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":i,"id":id,"type":"function","function":{"name":name,"arguments":&a[..mid]}}]}}]}));
        v.push(json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":i,"function":{"arguments":&a[mid..]}}]}}]}));
    }
    v.push(json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}));
    v.push(json!({"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":10}}));
    v
}


pub fn serve_ui(dist: std::path::PathBuf) -> std::io::Result<u16> {
    let l = TcpListener::bind("127.0.0.1:0")?;
    let port = l.local_addr()?.port();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let dist = dist.clone();
            std::thread::spawn(move || {
                let Some((first, _, _)) = read_request(&mut s) else { return };
                let raw = first.split_whitespace().nth(1).unwrap_or("/").split(['?', '#']).next().unwrap_or("/").to_string();
                let rel = if raw == "/" { "index.html".to_string() } else { raw.trim_start_matches('/').to_string() };
                let path = if rel.split('/').any(|p| p == "..") { dist.join("index.html") } else { dist.join(&rel) };
                let body = std::fs::read(&path).or_else(|_| std::fs::read(dist.join("index.html"))).unwrap_or_default();
                let ctype = match path.extension().and_then(|e| e.to_str()) {
                    Some("js") | Some("mjs") => "text/javascript",
                    Some("css") => "text/css",
                    Some("svg") => "image/svg+xml",
                    Some("png") => "image/png",
                    Some("json") => "application/json",
                    Some("woff2") => "font/woff2",
                    Some("wasm") => "application/wasm",
                    _ => "text/html; charset=utf-8",
                };
                let head = format!("HTTP/1.1 200 OK\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            });
        }
    });
    Ok(port)
}
