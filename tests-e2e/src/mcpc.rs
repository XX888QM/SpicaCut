
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

fn pending_job(message: &str) -> Option<&str> {
    let (_, id) = message.strip_prefix("还在做：")?.rsplit_once("。用 jianji_job 接着等，id 是 ")?;
    let id = id.strip_suffix("，不用重做。")?;
    let number = id.strip_prefix('j')?;
    (!number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())).then_some(id)
}

#[test]
fn progress_message_is_not_an_export_result() {
    assert_eq!(pending_job("还在做：导出成片（导出 71%），已经 45 秒。用 jianji_job 接着等，id 是 j10，不用重做。"), Some("j10"));
    assert_eq!(pending_job("导出好了：/tmp/还在做.mp4"), None);
    assert_eq!(pending_job("还在做：导出成片。用 jianji_job 接着等，id 是 j，不用重做。"), None);
    assert_eq!(pending_job("旁白：还在做。用 jianji_job 接着等，id 是 j3，不用重做。"), None);
}

pub struct ToolOut {
    pub text: String,
    pub images: usize,
    pub jpeg: Option<String>,
    pub png: Vec<String>,
    pub is_error: bool,
}

pub struct Mcp {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    next: u64,
}

impl Mcp {
    pub fn start(bin: &Path, data_dir: &Path) -> Result<Mcp, String> {
        let mut child = Command::new(bin)
            .env("YUNXIN_DATA_DIR", data_dir)
            .env_remove("YUNXIN_APP")
            .env_remove("YUNXIN_EDITION")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("起不了 yunxin-mcp：{e}"))?;
        let stdin = child.stdin.take().ok_or("没有标准输入")?;
        let out = child.stdout.take().ok_or("没有标准输出")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        Ok(Mcp { child, stdin, rx, next: 1 })
    }

    fn send(&mut self, v: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{v}").map_err(|e| format!("写不进 MCP：{e}"))
    }

    pub fn call(&mut self, method: &str, params: Value, secs: u64) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        let end = std::time::Instant::now() + Duration::from_secs(secs);
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            let line = self.rx.recv_timeout(left).map_err(|_| format!("{method} 等了 {secs} 秒没回"))?;
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if v["id"] == json!(id) {
                return match v.get("error") {
                    Some(e) => Err(format!("{method} 报错：{e}")),
                    None => Ok(v["result"].clone()),
                };
            }
        }
    }

    pub fn initialize(&mut self) -> Result<String, String> {
        let r = self.call("initialize", json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"yunxin-e2e","version":"0"}}), 30)?;
        self.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        Ok(r["serverInfo"]["name"].as_str().unwrap_or("").to_string())
    }

    pub fn tools(&mut self) -> Result<Vec<String>, String> {
        let r = self.call("tools/list", json!({}), 30)?;
        Ok(r["tools"].as_array().map(|a| a.iter().filter_map(|t| t["name"].as_str().map(str::to_string)).collect()).unwrap_or_default())
    }

    pub fn tool(&mut self, name: &str, args: Value, secs: u64) -> Result<ToolOut, String> {
        let mut reply = self.tool_once(name, args, secs)?;
        let end = std::time::Instant::now() + Duration::from_secs(360);
        while !reply.is_error {
            let Some(id) = pending_job(&reply.text) else { break };
            let left = end.saturating_duration_since(std::time::Instant::now()).as_secs();
            if left == 0 {
                return Err(format!("等了 6 分钟还没做完（{id}）"));
            }
            reply = self.tool_once("jianji_job", json!({"id": id}), left.min(120))?;
        }
        Ok(reply)
    }

    fn tool_once(&mut self, name: &str, args: Value, secs: u64) -> Result<ToolOut, String> {
        let r = self.call("tools/call", json!({"name":name,"arguments":args}), secs)?;
        let blocks = r["content"].as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(ToolOut {
            text: blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
            images: blocks.iter().filter(|b| b["type"] == "image").count(),
            jpeg: blocks.iter().find(|b| b["type"] == "image" && b["mimeType"] == "image/jpeg").and_then(|b| b["data"].as_str()).map(str::to_owned),
            png: blocks.iter().filter(|b| b["type"] == "image" && b["mimeType"] == "image/png").filter_map(|b| b["data"].as_str().map(str::to_owned)).collect(),
            is_error: r["isError"].as_bool().unwrap_or(false),
        })
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
