
use crate::error::{CmdError, Res};
use serde_json::{json, Value};
use std::time::Duration;

pub fn update_url() -> Option<String> {
    let runtime = if cfg!(debug_assertions) {
        std::env::var("YUNXIN_UPDATE_URL").ok()
    } else {
        None
    };
    runtime
        .or_else(|| option_env!("YUNXIN_UPDATE_URL").map(str::to_string))
        .filter(|s| !s.trim().is_empty())
}

pub fn newer(a: &str, b: &str) -> bool {
    let nums = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|x| x.parse().unwrap_or(0))
            .collect()
    };
    let (x, y) = (nums(a), nums(b));
    (0..x.len().max(y.len()))
        .map(|i| (x.get(i).unwrap_or(&0), y.get(i).unwrap_or(&0)))
        .find(|(p, q)| p != q)
        .is_some_and(|(p, q)| p > q)
}

pub async fn check(url: Option<&str>, current: &str) -> Res<Value> {
    let Some(url) = url else {
        return Ok(json!({ "checked": false, "current": current, "newer": false }));
    };
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:");
    let allowed = url.starts_with("https://") || (local && cfg!(debug_assertions));
    if !allowed {
        return Err(CmdError::new("server", "检查更新的网址不对（要 https）"));
    }
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(3))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| CmdError::new("offline", e.to_string()))?;
    let res = http
        .get(url)
        .send()
        .await
        .map_err(|_| CmdError::new("offline", "连不上，看看网络，过一会儿再查"))?;
    let bad = || CmdError::new("server", "版本文件看不懂，过一会儿再查");
    if !res.status().is_success() {
        return Err(bad());
    }
    let v: Value = res.json().await.map_err(|_| bad())?;
    let latest = v
        .get("version")
        .and_then(Value::as_str)
        .filter(|s| s.trim().starts_with(|c: char| c.is_ascii_digit() || c == 'v'))
        .ok_or_else(bad)?;
    let link = v
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://") && !u.chars().any(char::is_whitespace));
    let notes = v
        .get("notes")
        .and_then(Value::as_str)
        .map(|n| n.chars().take(2000).collect::<String>());
    Ok(json!({
        "checked": true, "current": current, "latest": latest, "newer": newer(latest, current),
        "url": link, "notes": notes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn version_order() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("v1.2", "1.1.9"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0-beta", "0.1.0"));
        assert!(!newer("0.0.9", "0.1"));
    }

    #[test]
    fn checks_a_version_file() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let off = check(None, "0.1.0").await.unwrap();
            assert_eq!((off["checked"].clone(), off["newer"].clone()), (json!(false), json!(false)));
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = l.local_addr().unwrap();
            tokio::spawn(async move {
                loop {
                    let (mut s, _) = l.accept().await.unwrap();
                    let mut buf = vec![0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap();
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let body = if req.starts_with("GET /ok") {
                        r#"{"version":"0.2.0","url":"https://example.com/下载","notes":"加了导出字幕"}"#
                    } else {
                        "不是 JSON"
                    };
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                }
            });
            let got = check(Some(&format!("http://127.0.0.1:{}/ok", addr.port())), "0.1.0").await.unwrap();
            assert_eq!(got["newer"], true);
            assert_eq!(got["latest"], "0.2.0");
            assert_eq!(got["url"], "https://example.com/下载");
            let same = check(Some(&format!("http://127.0.0.1:{}/ok", addr.port())), "0.2.0").await.unwrap();
            assert_eq!(same["newer"], false);
            let bad = check(Some(&format!("http://127.0.0.1:{}/bad", addr.port())), "0.1.0").await.unwrap_err();
            assert_eq!(bad.code, "server");
            assert_eq!(check(Some("http://example.com/v.json"), "0.1.0").await.unwrap_err().code, "server");
        });
    }
}
