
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
