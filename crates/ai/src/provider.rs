use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Custom,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Provider {
    pub kind: ProviderKind,
    pub base_url: String,
    pub key: String,
    pub model: String,
}

impl std::fmt::Debug for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Provider")
            .field("kind", &self.kind)
            .field("has_key", &!self.key.is_empty())
            .field("model", &self.model)
            .finish()
    }
}

impl Provider {
    pub fn custom(base_url: impl Into<String>, key: impl Into<String>, model: impl Into<String>) -> Self {
        Self { kind: ProviderKind::Custom, base_url: base_url.into(), key: key.into(), model: model.into() }
    }

    pub fn chat_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }

    pub fn models_url(&self) -> String {
        format!("{}/models", self.base_url.trim_end_matches('/'))
    }

    pub const INVALID_URL_ZH: &str = "接口地址请使用 HTTPS。只有本机回环地址（localhost、127.0.0.1 或 [::1]）可使用 HTTP。地址中不要包含账号、密码、查询参数或片段。";
    pub const INVALID_URL_EN: &str = "Use HTTPS for the API endpoint. HTTP is only allowed on loopback addresses (localhost, 127.0.0.1 or [::1]). Remove credentials, query parameters and fragments.";

    pub fn valid_base_url(base_url: &str) -> bool {
        let Some((scheme, rest)) = base_url.split_once("://") else { return false };
        let authority = rest.split('/').next().unwrap_or_default();
        if !matches!(scheme, "http" | "https")
            || authority.is_empty()
            || authority.contains('@')
            || base_url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\')
        {
            return false;
        }
        let Ok(url) = reqwest::Url::parse(base_url) else { return false };
        let Some(host) = url.host_str() else { return false };
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && (url.scheme() == "https"
                || matches!(host, "localhost" | "[::1]")
                || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback()))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
}

impl Usage {
    pub fn add(&mut self, o: Usage) {
        self.input = self.input.saturating_add(o.input);
        self.cached = self.cached.saturating_add(o.cached);
        self.output = self.output.saturating_add(o.output);
    }
}

pub fn guess_tokens(text: &str) -> u64 {
    let (mut wide, mut narrow) = (0u64, 0u64);
    for c in text.chars() {
        if c.is_ascii() {
            narrow += 1
        } else {
            wide += 1
        }
    }
    wide + narrow.div_ceil(3)
}
