
use std::path::PathBuf;
use std::sync::Arc;
use yunxin_mcp::{bridge, server::Server, tools::Tools, Edition};

fn app_path(me: &std::path::Path) -> Option<PathBuf> {
    std::env::var_os("YUNXIN_APP").map(PathBuf::from).or_else(|| me.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from))
}

fn main() {
    let setup = "请从帧穗 SpicaCut 的「设置 → 连接 AI」复制 MCP 配置";
    match std::env::args().nth(1).as_deref() {
        None => {
            let Some(data) = std::env::var_os("YUNXIN_DATA_DIR").map(PathBuf::from).filter(|d| d.is_absolute()) else {
                eprintln!("未指定编辑器的数据目录。{setup}");
                std::process::exit(1);
            };
            let edition = Edition::from_env();
            let me = std::env::current_exe().and_then(std::fs::canonicalize).unwrap_or_default();
            let editor = bridge::BridgeEditor::new(edition, data, app_path(&me));
            let rt = tokio::runtime::Runtime::new().expect("起不了 tokio");
            if let Err(e) = rt.block_on(Server::new(Tools::new(Arc::new(editor), edition)).serve_stdio()) {
                eprintln!("MCP 服务停了：{e}");
                std::process::exit(1);
            }
        }
        Some("clients") => {
            eprintln!("{setup}");
            std::process::exit(1);
        }
        Some("connect") => {
            eprintln!("请在自定义客户端中手动管理 MCP 服务。{setup}");
            std::process::exit(1);
        }
        _ => {
            eprintln!("{setup}，启动参数留空");
            std::process::exit(2);
        }
    }
}
