use crate::tools::Tools;
use crate::{Edition, Editor, Project};
use serde_json::{json, Value};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use yunxin_ai::{ToolOutput, ToolSpec};

#[derive(Clone)]
pub struct AgentTools(Tools);

impl AgentTools {
    pub fn new(editor: Arc<dyn Editor>, edition: Edition) -> Self {
        AgentTools(Tools::with_wait(editor, edition, Duration::from_secs(6 * 3600)))
    }

    pub fn bound(editor: Arc<dyn Editor>, edition: Edition, project: &str, unsaved: impl Fn() -> Option<Project> + Send + Sync + 'static) -> Self {
        AgentTools(Tools::at_home(editor, edition, Duration::from_secs(6 * 3600), project, unsaved))
    }
}

impl yunxin_ai::Editor for AgentTools {
    fn tools(&self) -> Vec<ToolSpec> {
        self.0.list().into_iter().map(|t| ToolSpec { name: t.name.into(), description: t.description.unwrap_or_default().into(), parameters: Value::Object((*t.input_schema).clone()) }).collect()
    }

    fn call(&mut self, name: &str, args: Value) -> impl Future<Output = ToolOutput> + Send {
        let (tools, name) = (self.0.clone(), name.to_string());
        async move {
            let Some(r) = tools.call(&name, args, |_| {}).await else { return ToolOutput::fail(format!("没有这个工具：{name}")) };
            let text = r.content.iter().filter_map(|c| c.as_text().map(|t| t.text.clone())).collect::<Vec<_>>().join("\n");
            let images = r.content.iter().filter(|c| c.as_image().is_some()).count();
            let previews = if name == "jianji_look" && r.is_error != Some(true) {
                r.content.into_iter().filter_map(|c| match c {
                    rmcp::model::ContentBlock::Image(image) if image.mime_type == "image/png" => Some(image.data),
                    _ => None,
                }).collect()
            } else {
                vec![]
            };
            ToolOutput { ok: r.is_error != Some(true), data: json!({ "images": images }), text, previews }
        }
    }
}
