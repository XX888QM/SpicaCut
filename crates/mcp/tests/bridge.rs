#![cfg(unix)]

mod fake;

use fake::{tempdir, Fake};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use yunxin_mcp::bridge::{self, BridgeEditor, BRIDGE_FILE};
use yunxin_mcp::{Edition, Editor, ExportSpec, Note};

const ME: Edition = Edition { customer: false };

#[test]
fn bridge_carries_every_call() {
    let dir = tempdir();
    let data = dir.path().join("data");
    let mut fake = Fake::new(dir.path().to_path_buf());
    fake.slow = std::time::Duration::from_millis(200);
    let fake = Arc::new(fake);
    let handle = bridge::serve(fake.clone(), &data).unwrap();
    assert_eq!(std::fs::metadata(data.join(BRIDGE_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);

    let ed = BridgeEditor::new(ME, data.clone(), None);
    assert_eq!(ed.projects().unwrap().len(), 2);
    assert!(ed.brief("p1").unwrap().lines.join("\n").contains("c1"));
    let op: yunxin_core::Op = serde_json::from_value(json!({ "op": "split", "clip": "c1", "at": 4_000_000 })).unwrap();
    assert!(ed.apply("p1", &[op], &["口误".into()]).unwrap().data["created"].as_array().is_some());
    assert_eq!(fake.called("apply"), [json!(["口误"])]);
    assert_eq!(ed.frames("p1", &[1.0]).unwrap(), vec![fake::PNG.to_vec()]);
    let note = Note::default();
    let got = ed.export("p1", &ExportSpec { uhd: true, ..Default::default() }, &note).unwrap();
    assert_eq!(got.data["spec"]["uhd"], json!(true));
    assert_eq!(note.get(), "画到第 1 帧");
    assert_eq!(ed.run("p1", "yunxin.duck", &json!({}), false, &note).unwrap_err().0, "没找到人声");
    assert_eq!(ed.actions().unwrap().len(), 5 + fake::REAL_INPUTS.len());
    assert!(ed.gate().is_ok());
    assert_eq!(ed.secrets(), [handle.info().token.clone()]);

    let mut raw = std::os::unix::net::UnixStream::connect(&handle.info().socket).unwrap();
    writeln!(raw, "{}", json!({ "token": "guess", "method": "projects" })).unwrap();
    let mut line = String::new();
    BufReader::new(raw).read_line(&mut line).unwrap();
    assert!(line.contains("钥匙不对"), "{line}");

    handle.close();
    assert!(!data.join(BRIDGE_FILE).exists());
    assert!(ed.projects().unwrap_err().0.contains("没打开"));
}

fn reply(out: &mut impl BufRead, id: u64) -> Value {
    loop {
        let mut line = String::new();
        assert!(out.read_line(&mut line).unwrap() > 0, "程序提前退出了");
        let v: Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("标准输出里混进了别的：{line}"));
        if v["id"] == json!(id) {
            return v;
        }
    }
}

#[test]
fn launcher_serves_stdio_through_the_bridge() {
    let dir = tempdir();
    let data = dir.path().join("data");
    let _handle = bridge::serve(Arc::new(Fake::new(dir.path().to_path_buf())), &data).unwrap();
    let rows = yunxin_mcp::clients::list("yunxin-jianji-rs", env!("CARGO_BIN_EXE_yunxin-mcp"));
    let config: Value = serde_json::from_str(&rows[0].config).unwrap();
    let entry = &config["mcpServers"]["yunxin-jianji-rs"];
    let mut child = Command::new(entry["command"].as_str().unwrap())
        .args(entry["args"].as_array().unwrap().iter().map(|arg| arg.as_str().unwrap()))
        .env("YUNXIN_DATA_DIR", &data)
        .env("HOME", dir.path())
        .env_remove("YUNXIN_EDITION")
        .env_remove("YUNXIN_APP")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let send = |input: &mut std::process::ChildStdin, v: Value| writeln!(input, "{v}").unwrap();

    send(&mut input, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } }));
    let init = reply(&mut out, 1);
    assert_eq!(init["result"]["protocolVersion"], json!("2025-06-18"));
    assert_eq!(init["result"]["serverInfo"]["name"], json!("yunxin-jianji"));
    assert_eq!(init["result"]["serverInfo"]["title"], json!("帧穗 SpicaCut"));
    assert!(init["result"]["capabilities"]["tools"].is_object());
    send(&mut input, json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    send(&mut input, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
    assert_eq!(reply(&mut out, 2)["result"]["tools"].as_array().unwrap().len(), 16);
    send(&mut input, json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "jianji_projects", "arguments": {} } }));
    let r = reply(&mut out, 3);
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("测试工程"), "{r}");
    send(&mut input, json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "jianji_look", "arguments": { "times": [1] } } }));
    assert_eq!(reply(&mut out, 4)["result"]["content"][1]["mimeType"], json!("image/png"));
    send(&mut input, json!({ "jsonrpc": "2.0", "id": 5, "method": "no/such" }));
    assert_eq!(reply(&mut out, 5)["error"]["code"], json!(-32601));
    drop(input);
    assert!(child.wait().unwrap().success());
}
