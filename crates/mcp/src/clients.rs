use serde::Serialize;
use serde_json::json;

#[derive(Debug, Clone, Serialize)]
pub struct ClientStatus {
    pub id: String,
    pub name: String,
    pub note: String,
    pub kind: &'static str,
    pub detected: bool,
    pub connected: Option<bool>,
    pub file: String,
    pub config: String,
    pub how: Vec<String>,
    pub hand: String,
}

pub fn list(server: &str, command: &str) -> Vec<ClientStatus> {
    let config = json!({ "mcpServers": { server: { "command": command, "args": [] } } });
    vec![ClientStatus {
        id: "stdio".into(),
        name: "MCP (stdio)".into(),
        note: "使用支持本地 MCP 服务的自定义客户端".into(),
        kind: "json",
        detected: false,
        connected: None,
        file: String::new(),
        config: format!("{config:#}"),
        how: vec!["在客户端添加本地 stdio 服务，使用启动路径，参数留空。".into(), "重新加载服务，确认能列出工程。".into()],
        hand: "如果已有 mcpServers，只合并这项服务，保留其他配置。".into(),
    }]
}
