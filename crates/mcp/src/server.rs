
use crate::tools::{instructions, Tools};
use rmcp::model::{CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult, PaginatedRequestParams, ProgressNotificationParam, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;

#[derive(Clone)]
pub struct Server {
    tools: Tools,
}

impl Server {
    pub fn new(tools: Tools) -> Self {
        Server { tools }
    }

    pub async fn serve_stdio(self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let running = self.serve(rmcp::transport::stdio()).await?;
        running.waiting().await?;
        Ok(())
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let e = self.tools.edition();
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(e.server_name(), env!("CARGO_PKG_VERSION")).with_title(e.app_name()))
            .with_instructions(instructions(e))
    }

    async fn list_tools(&self, _: Option<PaginatedRequestParams>, _: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let tools = self.tools.clone();
        let list = tokio::task::spawn_blocking(move || tools.list()).await.unwrap_or_else(|_| crate::tools::tool_list());
        Ok(ListToolsResult::with_all_items(list))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let args = Value::Object(request.arguments.unwrap_or_default());
        let token = context.meta.get_progress_token();
        let peer = context.peer.clone();
        let step = std::sync::atomic::AtomicU32::new(0);
        let progress = move |text: String| {
            let Some(token) = token.clone() else { return };
            let n = step.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let peer = peer.clone();
            tokio::spawn(async move {
                let _ = peer.notify_progress(ProgressNotificationParam::new(token, f64::from(n)).with_message(text)).await;
            });
        };
        let out = tokio::select! {
            out = self.tools.call(&request.name, args, progress) => out,
            _ = context.ct.cancelled() => return Err(ErrorData::internal_error("cancelled", None)),
        };
        out.map(Into::into).ok_or_else(|| ErrorData::invalid_params(format!("没有这个工具：{}", request.name), None))
    }
}
