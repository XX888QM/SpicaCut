
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Say(pub String);

impl std::fmt::Display for Say {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Say {}

pub fn say<T>(text: impl Into<String>) -> Result<T, Say> {
    Err(Say(text.into()))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub opened_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub data: Value,
}

impl Reply {
    pub fn lines<I: IntoIterator<Item = S>, S: Into<String>>(lines: I) -> Self {
        Reply { lines: lines.into_iter().map(Into::into).collect(), data: Value::Null }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input: Value,
    pub effects: String,
}

impl Action {
    pub fn matches(&self, name: &str) -> bool {
        self.id == name || self.id.strip_prefix("yunxin.") == Some(name)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExportSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    #[serde(default)]
    pub uhd: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Note(Arc<Mutex<String>>);

impl Note {
    pub fn set(&self, text: impl Into<String>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
    }
    pub fn get(&self) -> String {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

pub trait Editor: Send + Sync + 'static {
    fn activity(&self, _event: &crate::bridge::Activity) {}
    fn apply_external(&self, project: &str, ops: &[yunxin_core::Op], notes: &[String], _event: &mut crate::bridge::Activity) -> Result<Reply, Say> {
        self.apply(project, ops, notes)
    }
    fn projects(&self) -> Result<Vec<Project>, Say>;
    fn create(&self, name: &str) -> Result<Project, Say>;
    fn open(&self, project: &str) -> Result<(), Say>;
    fn import(&self, project: &str, files: &[String]) -> Result<Vec<String>, Say>;
    fn brief(&self, project: &str) -> Result<Reply, Say>;
    fn apply(&self, project: &str, ops: &[yunxin_core::Op], notes: &[String]) -> Result<Reply, Say>;
    fn undo(&self, project: &str, one_click: bool) -> Result<Reply, Say>;
    fn export(&self, project: &str, spec: &ExportSpec, note: &Note) -> Result<Reply, Say>;
    fn frames(&self, project: &str, times: &[f64]) -> Result<Vec<Vec<u8>>, Say>;
    fn actions(&self) -> Result<Vec<Action>, Say>;
    fn run(&self, project: &str, name: &str, input: &Value, confirmed: bool, note: &Note) -> Result<Reply, Say>;
    fn gate(&self) -> Result<(), Say> {
        Ok(())
    }
    fn secrets(&self) -> Vec<String> {
        Vec::new()
    }
}
