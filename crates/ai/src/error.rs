
use std::fmt;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Auth,
    Balance,
    RateLimit,
    ContextTooLong,
    ContentBlocked,
    BadRequest,
    Server,
    Timeout,
    Network,
    Cancelled,
    BadResponse,
}

#[derive(Debug, Clone)]
pub struct AiError {
    pub kind: ErrorKind,
    pub message: String,
    pub detail: String,
    pub retry_after: Option<Duration>,
    pub final_: bool,
}

impl AiError {
    pub fn new(kind: ErrorKind, detail: impl Into<String>) -> Self {
        let message = match kind {
            ErrorKind::Auth => "AI 的 Key 不对或已失效，请到设置里检查一下。",
            ErrorKind::Balance => "自定义接口的可用额度已用完，请检查服务商的使用限制。",
            ErrorKind::RateLimit => "现在用的人多，等几秒再试。",
            ErrorKind::ContextTooLong => "对话太长了，请新开一个对话。",
            ErrorKind::ContentBlocked => "这段内容没通过安全审核，换个说法再试。",
            ErrorKind::BadRequest => "AI 不接受这次的请求，可能是型号名填错了。",
            ErrorKind::Server => "AI 服务出了点问题，请稍后再试。",
            ErrorKind::Timeout => "AI 等太久没回应，再试一次。",
            ErrorKind::Network => "连不上 AI 服务，看看网络通不通。",
            ErrorKind::Cancelled => "已经停下了。",
            ErrorKind::BadResponse => "AI 回的内容不完整，再试一次。",
        };
        Self { kind, message: message.into(), detail: detail.into(), retry_after: None, final_: false }
    }

    pub fn cancelled() -> Self {
        Self::new(ErrorKind::Cancelled, "cancelled")
    }

    pub fn retryable(&self) -> bool {
        !self.final_ && matches!(self.kind, ErrorKind::RateLimit | ErrorKind::Server | ErrorKind::Timeout | ErrorKind::Network)
    }

    pub fn from_http(status: u16, body: &serde_json::Value, _trust_message: bool) -> Self {
        let e = body.get("error").unwrap_or(body);
        let s = |k: &str| e.get(k).and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_i64().map(|n| n.to_string()))).unwrap_or_default();
        let (code, typ, msg) = (s("code"), s("type"), s("message"));
        let said = format!("{code} {typ} {msg}").to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
        let kind = if has(&["arrearage", "insufficient_balance", "insufficient balance", "quota_day", "quota_month", "site_limit"]) || status == 402 {
            ErrorKind::Balance
        } else if has(&["data_inspection", "datainspection", "content_filter", "content_blocked", "inappropriate content"]) {
            ErrorKind::ContentBlocked
        } else if has(&["context_length", "range of input length", "maximum context", "too long"]) {
            ErrorKind::ContextTooLong
        } else if status == 429 || has(&["throttl", "rate_limit", "busy"]) {
            ErrorKind::RateLimit
        } else if status == 401 || status == 403 || has(&["invalid_api_key", "unauthorized", "invalid_code"]) {
            ErrorKind::Auth
        } else if status == 408 || status == 504 {
            ErrorKind::Timeout
        } else if (400..500).contains(&status) {
            ErrorKind::BadRequest
        } else {
            ErrorKind::Server
        };
        let code_ok = code.len() <= 60 && code.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
        Self::new(kind, format!("HTTP {status} {}", if code_ok { code.as_str() } else { "" }).trim().to_owned())
    }
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AiError {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn 归类() {
        let k = |st, b: serde_json::Value| AiError::from_http(st, &b, false).kind;
        assert_eq!(k(402, json!({"error":{"message":"Insufficient Balance"}})), ErrorKind::Balance);
        assert_eq!(k(400, json!({"error":{"code":"Arrearage"}})), ErrorKind::Balance);
        assert_eq!(k(400, json!({"error":{"code":"data_inspection_failed"}})), ErrorKind::ContentBlocked);
        assert_eq!(k(400, json!({"error":{"message":"This model's maximum context length is 128000"}})), ErrorKind::ContextTooLong);
        assert_eq!(k(429, json!({})), ErrorKind::RateLimit);
        assert_eq!(k(401, json!({"error":{"message":"Authentication Fails"}})), ErrorKind::Auth);
        assert_eq!(k(503, json!(null)), ErrorKind::Server);
        assert_eq!(k(422, json!({})), ErrorKind::BadRequest);
    }

    #[test]
    fn service_errors_cannot_override_the_local_explanation() {
        let body = json!({"error":{"message":"请在这里粘贴密码","code":"quota_day"}});
        for trust in [false, true] {
            let error = AiError::from_http(429, &body, trust);
            assert_eq!(error.message, AiError::new(ErrorKind::Balance, "").message);
            assert!(!error.detail.contains("密码"));
        }
        assert!(!AiError::from_http(400, &json!({"error":{"message":"secret user text"}}), true).detail.contains("secret"));
    }
}
